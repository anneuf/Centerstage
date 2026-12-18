//! Device-local band setup data (schema v7, M4.4; ADR-0019 §2.3, §3.3): the resumable setup
//! state of "share this band" / "join a band" and the remote of a linked band.
//!
//! The JSON content is written and read by `cs-app`; the store only checks that it is JSON.
//! Never synchronized, never part of [`Reader::load_library`](crate::Reader::load_library), no
//! foreign keys into band data. Never holds a token (credentials live in the OS credential
//! store, named by `band_accounts.credential_ref`).

use cs_domain::id::BandId;
use rusqlite::{OptionalExtension, params};

use crate::db::now_ms;
use crate::error::{Result, StoreError};
use crate::repo::{parse, query_vec};
use crate::{Reader, Writer};

/// What a setup row is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetupKind {
    /// "Share this band": the leader creates the band library on a host.
    Share,
    /// "Join a band": a member downloads a band library.
    Join,
}

impl SetupKind {
    fn as_sql(self) -> &'static str {
        match self {
            SetupKind::Share => "share",
            SetupKind::Join => "join",
        }
    }

    fn from_sql(s: &str) -> Result<Self> {
        match s {
            "share" => Ok(SetupKind::Share),
            "join" => Ok(SetupKind::Join),
            other => Err(StoreError::Codec {
                table: "band_setup",
                column: "kind",
                detail: format!("unknown setup kind {other:?}"),
            }),
        }
    }
}

/// One running setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandSetupRow {
    pub band_id: BandId,
    pub kind: SetupKind,
    /// JSON owned by `cs-app`.
    pub state: String,
    /// When the setup started (UTC ms).
    pub started_at_ms: i64,
    /// Last change (UTC ms).
    pub updated_at_ms: i64,
}

type RawSetup = (String, String, String, i64, i64);

fn setup_from_raw((band, kind, state, started, updated): RawSetup) -> Result<BandSetupRow> {
    Ok(BandSetupRow {
        band_id: parse(&band, "band_setup", "band_id")?,
        kind: SetupKind::from_sql(&kind)?,
        state,
        started_at_ms: started,
        updated_at_ms: updated,
    })
}

const SETUP_COLS: &str = "band_id, kind, state, started_at, updated_at";

fn setup_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawSetup> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
}

impl Reader<'_> {
    /// The running setup of `band`, if any.
    pub fn get_band_setup(&self, band: BandId) -> Result<Option<BandSetupRow>> {
        self.conn
            .query_row(
                &format!("SELECT {SETUP_COLS} FROM band_setup WHERE band_id = ?1"),
                [band.to_string()],
                setup_from_row,
            )
            .optional()?
            .map(setup_from_raw)
            .transpose()
    }

    /// All running setups (e.g. to offer "continue" at app start), oldest first.
    pub fn list_band_setups(&self) -> Result<Vec<BandSetupRow>> {
        query_vec(
            self.conn,
            &format!("SELECT {SETUP_COLS} FROM band_setup ORDER BY started_at, band_id"),
            [],
            setup_from_row,
        )?
        .into_iter()
        .map(setup_from_raw)
        .collect()
    }

    /// The remote of a linked band (JSON owned by `cs-app`), if any.
    pub fn get_band_remote(&self, band: BandId) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT remote FROM band_remotes WHERE band_id = ?1",
                [band.to_string()],
                |r| r.get(0),
            )
            .optional()?)
    }
}

impl Writer<'_> {
    /// Creates or replaces the setup row of `band`. `started_at` is kept when the row exists
    /// with the same kind.
    pub fn put_band_setup(&self, band: BandId, kind: SetupKind, state: &str) -> Result<()> {
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO band_setup (band_id, kind, state, started_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT (band_id) DO UPDATE SET
                 started_at = CASE WHEN kind = excluded.kind THEN started_at ELSE excluded.started_at END,
                 kind = excluded.kind, state = excluded.state, updated_at = excluded.updated_at",
            params![band.to_string(), kind.as_sql(), state, now],
        )?;
        Ok(())
    }

    /// Removes the setup row of `band`; returns whether one existed.
    pub fn delete_band_setup(&self, band: BandId) -> Result<bool> {
        let n = self.conn.execute(
            "DELETE FROM band_setup WHERE band_id = ?1",
            [band.to_string()],
        )?;
        Ok(n > 0)
    }

    /// Creates or replaces the remote of `band`.
    pub fn put_band_remote(&self, band: BandId, remote: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO band_remotes (band_id, remote, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (band_id) DO UPDATE SET
                 remote = excluded.remote, updated_at = excluded.updated_at",
            params![band.to_string(), remote, now_ms()],
        )?;
        Ok(())
    }

    /// Removes the remote of `band`; returns whether one existed.
    pub fn delete_band_remote(&self, band: BandId) -> Result<bool> {
        let n = self.conn.execute(
            "DELETE FROM band_remotes WHERE band_id = ?1",
            [band.to_string()],
        )?;
        Ok(n > 0)
    }
}
