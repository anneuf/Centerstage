//! Device-local edit journal (schema v3, M3.2c): the pending-change outbox and the undo log.
//!
//! Both tables are written by `cs-app` **in the same write transaction as the edit they
//! describe**, so a crash leaves either the edit together with its journal rows or neither.
//! They are never synchronized, never part of [`Reader::load_library`], and have no foreign
//! keys into band data.
//!
//! - **Pending changes (outbox):** one row per band-data record changed locally since the last
//!   export ([`Writer::record_pending_change`]); a later change of the same record replaces the
//!   row with a new, higher [`PendingChangeRow::seq`] (never reused). An exporter (M4,
//!   `cs-sync`) reads [`Reader::list_pending_changes`], writes the records' current state (or
//!   removes the files of deleted ones) and then calls [`Writer::clear_pending_changes`] with
//!   the highest `seq` it exported: rows changed meanwhile have a higher `seq` and stay.
//! - **Undo log:** one entry per undoable edit ([`Writer::push_undo`]) holding the affected
//!   records before and after the edit as JSON text the store does not interpret. Entries
//!   marked `trash` (deletions) stay until removed explicitly; the others are pruned to the
//!   newest N per band ([`Writer::prune_undo`]).

use cs_domain::id::BandId;
use rusqlite::{OptionalExtension, params};

use crate::db::now_ms;
use crate::error::{RecordRef, RecordType, Result, StoreError};
use crate::repo::query_vec;
use crate::{Reader, Writer};

/// What happened to a record that is waiting for export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PendingChange {
    /// Created or changed: export its current state.
    Upsert,
    /// Deleted: remove it from the band repository.
    Delete,
}

impl PendingChange {
    fn as_sql(self) -> &'static str {
        match self {
            PendingChange::Upsert => "upsert",
            PendingChange::Delete => "delete",
        }
    }

    fn from_sql(s: &str) -> Result<Self> {
        match s {
            "upsert" => Ok(PendingChange::Upsert),
            "delete" => Ok(PendingChange::Delete),
            other => Err(StoreError::Codec {
                table: "pending_changes",
                column: "change",
                detail: format!("unknown change {other:?}"),
            }),
        }
    }
}

/// One record waiting for export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingChangeRow {
    /// Order of the changes; never reused, higher = later.
    pub seq: i64,
    /// The record (band data only).
    pub record: RecordRef,
    /// Its latest change.
    pub change: PendingChange,
    /// When it was recorded (UTC ms).
    pub changed_at_ms: i64,
}

/// Synchronized record types and their `pending_changes.record_type` text.
const SYNCED_TYPES: [(RecordType, &str); 9] = [
    (RecordType::Band, "band"),
    (RecordType::Member, "member"),
    (RecordType::Song, "song"),
    (RecordType::Arrangement, "arrangement"),
    (RecordType::Page, "page"),
    (RecordType::Set, "set"),
    (RecordType::Show, "show"),
    (RecordType::PersonalContent, "personal_content"),
    (RecordType::Asset, "asset"),
];

fn record_type_to_sql(kind: RecordType) -> Result<&'static str> {
    SYNCED_TYPES
        .iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, s)| *s)
        .ok_or_else(|| StoreError::Codec {
            table: "pending_changes",
            column: "record_type",
            detail: format!("{kind} records are device-local and never exported"),
        })
}

fn record_type_from_sql(s: &str) -> Result<RecordType> {
    SYNCED_TYPES
        .iter()
        .find(|(_, t)| *t == s)
        .map(|(k, _)| *k)
        .ok_or_else(|| StoreError::Codec {
            table: "pending_changes",
            column: "record_type",
            detail: format!("unknown record type {s:?}"),
        })
}

/// A new undo log entry. `subject`, `before` and `after` must be JSON text (checked by the
/// schema); the store keeps them as they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoRecord {
    /// What the edit did (caller-defined, non-empty), e.g. `delete_song`.
    pub action: String,
    /// Display data for the UI (JSON).
    pub subject: String,
    /// A deletion: kept until removed explicitly, never pruned.
    pub trash: bool,
    /// The affected records before the edit (JSON).
    pub before: String,
    /// The affected records after the edit (JSON).
    pub after: String,
}

/// A stored undo log entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredUndo {
    /// Entry ID; never reused, higher = later.
    pub seq: i64,
    pub record: UndoRecord,
    /// When the edit was made (UTC ms).
    pub created_at_ms: i64,
}

const UNDO_COLS: &str = "seq, action, subject, trash, before, after, created_at";

type RawUndo = (i64, String, String, i64, String, String, i64);

fn undo_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawUndo> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
    ))
}

fn undo_from_raw(raw: RawUndo) -> StoredUndo {
    let (seq, action, subject, trash, before, after, created_at_ms) = raw;
    StoredUndo {
        seq,
        record: UndoRecord {
            action,
            subject,
            trash: trash != 0,
            before,
            after,
        },
        created_at_ms,
    }
}

impl Reader<'_> {
    /// The records of `band` waiting for export, oldest change first.
    pub fn list_pending_changes(&self, band: BandId) -> Result<Vec<PendingChangeRow>> {
        query_vec(
            self.conn,
            "SELECT seq, record_type, record_id, change, changed_at FROM pending_changes
              WHERE band_id = ?1 ORDER BY seq",
            [band.to_string()],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )?
        .into_iter()
        .map(|(seq, kind, id, change, at)| {
            Ok(PendingChangeRow {
                seq,
                record: RecordRef {
                    kind: record_type_from_sql(&kind)?,
                    id,
                },
                change: PendingChange::from_sql(&change)?,
                changed_at_ms: at,
            })
        })
        .collect()
    }

    /// Undo log entry `seq` of `band`.
    pub fn get_undo(&self, band: BandId, seq: i64) -> Result<Option<StoredUndo>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {UNDO_COLS} FROM undo_log WHERE band_id = ?1 AND seq = ?2"),
                params![band.to_string(), seq],
                undo_from_row,
            )
            .optional()?
            .map(undo_from_raw))
    }

    /// Undo log entries of `band`, newest first, at most `limit`; only deletions if
    /// `trash_only`.
    pub fn list_undo(
        &self,
        band: BandId,
        trash_only: bool,
        limit: usize,
    ) -> Result<Vec<StoredUndo>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        Ok(query_vec(
            self.conn,
            &format!(
                "SELECT {UNDO_COLS} FROM undo_log
                  WHERE band_id = ?1 AND (?2 = 0 OR trash = 1)
                  ORDER BY seq DESC LIMIT ?3"
            ),
            params![band.to_string(), i64::from(trash_only), limit],
            undo_from_row,
        )?
        .into_iter()
        .map(undo_from_raw)
        .collect())
    }
}

impl Writer<'_> {
    /// Records that `record` of `band` changed locally and needs export; replaces an older row
    /// of the same record. Returns the new `seq`. Device-local record types are refused
    /// ([`StoreError::Codec`]).
    pub fn record_pending_change(
        &self,
        band: BandId,
        record: &RecordRef,
        change: PendingChange,
    ) -> Result<i64> {
        let kind = record_type_to_sql(record.kind)?;
        let b = band.to_string();
        self.conn.execute(
            "DELETE FROM pending_changes WHERE band_id = ?1 AND record_type = ?2 AND record_id = ?3",
            params![b, kind, record.id],
        )?;
        self.conn.execute(
            "INSERT INTO pending_changes (band_id, record_type, record_id, change, changed_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![b, kind, record.id, change.as_sql(), now_ms()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Removes the pending changes of `band` with `seq <= up_to_seq` (after they were
    /// exported). Returns how many were removed.
    pub fn clear_pending_changes(&self, band: BandId, up_to_seq: i64) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM pending_changes WHERE band_id = ?1 AND seq <= ?2",
            params![band.to_string(), up_to_seq],
        )?)
    }

    /// Appends an undo log entry for `band`; returns its `seq`.
    pub fn push_undo(&self, band: BandId, entry: &UndoRecord) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO undo_log (band_id, action, subject, trash, before, after, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                band.to_string(),
                entry.action,
                entry.subject,
                i64::from(entry.trash),
                entry.before,
                entry.after,
                now_ms()
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Removes undo log entry `seq` of `band` (undone or purged).
    pub fn remove_undo(&self, band: BandId, seq: i64) -> Result<()> {
        let n = self.conn.execute(
            "DELETE FROM undo_log WHERE band_id = ?1 AND seq = ?2",
            params![band.to_string(), seq],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(RecordRef::new(
                RecordType::UndoEntry,
                seq,
            )));
        }
        Ok(())
    }

    /// Keeps the newest `keep` non-trash entries of `band` and removes older ones; trash
    /// entries are never pruned. Returns how many were removed.
    pub fn prune_undo(&self, band: BandId, keep: usize) -> Result<usize> {
        let keep = i64::try_from(keep).unwrap_or(i64::MAX);
        Ok(self.conn.execute(
            "DELETE FROM undo_log WHERE band_id = ?1 AND trash = 0 AND seq NOT IN
                 (SELECT seq FROM undo_log WHERE band_id = ?1 AND trash = 0
                   ORDER BY seq DESC LIMIT ?2)",
            params![band.to_string(), keep],
        )?)
    }
}
