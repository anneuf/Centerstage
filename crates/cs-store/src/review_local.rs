//! Device-local "Review changes" state of linked bands (schema v9, M4.6; ADR-0011, ADR-0019
//! §4.2, §4.3).
//!
//! - `sync_review_items`: the open "different versions" of a band library as `cs-app` found
//!   them after a sync (one row per conflict entry, `item` JSON owned by `cs-app`), and the
//!   musician's choice once made. A resolved row stays until the band library no longer holds
//!   the entry ([`Writer::replace_review_items`]), so the next export leaves it out.
//! - `sync_deletion_review`: a sync stopped by the mass deletion guard (`review` JSON owned by
//!   `cs-app`) and the musician's decision (`apply` the removals or `keep` the records), which
//!   the next sync carries out.
//!
//! Each call is one statement inside the caller's write transaction (`cs-app` writes a
//! resolution, the record changes and the outbox rows in one transaction). Never
//! synchronized, never exported, no foreign keys into band data.

use cs_domain::id::BandId;
use rusqlite::{OptionalExtension, params};

use crate::db::now_ms;
use crate::error::{Result, StoreError};
use crate::repo::{parse, query_vec};
use crate::{Reader, Writer};

/// One "different versions" item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewItemRow {
    pub band_id: BandId,
    /// Stable ID of the conflict entry (64 lowercase hex characters).
    pub item_id: String,
    /// JSON owned by `cs-app`.
    pub item: String,
    /// The musician's choice (`cs-app` code); `None` = still open.
    pub resolution: Option<String>,
    /// When the item was first found (UTC ms).
    pub found_at_ms: i64,
    /// When it was resolved (UTC ms).
    pub resolved_at_ms: Option<i64>,
}

/// What the musician decided about a sync stopped by the deletion guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeletionDecision {
    /// Apply the removals (the records go to the trash).
    Apply,
    /// Keep the records and send them back to the band library.
    Keep,
}

impl DeletionDecision {
    fn as_sql(self) -> &'static str {
        match self {
            DeletionDecision::Apply => "apply",
            DeletionDecision::Keep => "keep",
        }
    }

    fn from_sql(s: &str) -> Result<Self> {
        match s {
            "apply" => Ok(DeletionDecision::Apply),
            "keep" => Ok(DeletionDecision::Keep),
            other => Err(StoreError::Codec {
                table: "sync_deletion_review",
                column: "decision",
                detail: format!("unknown decision {other:?}"),
            }),
        }
    }
}

/// A sync stopped by the deletion guard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletionReviewRow {
    pub band_id: BandId,
    /// Identifies the stopped change (opaque to the store, at most 64 characters).
    pub review_id: String,
    /// JSON owned by `cs-app`.
    pub review: String,
    pub decision: Option<DeletionDecision>,
    /// When the sync stopped (UTC ms).
    pub stopped_at_ms: i64,
    /// When the decision was made (UTC ms).
    pub decided_at_ms: Option<i64>,
}

type RawItem = (String, String, String, Option<String>, i64, Option<i64>);

const ITEM_COLS: &str = "band_id, item_id, item, resolution, found_at, resolved_at";

fn item_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawItem> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

fn item_from_raw((band, id, item, resolution, found, resolved): RawItem) -> Result<ReviewItemRow> {
    Ok(ReviewItemRow {
        band_id: parse(&band, "sync_review_items", "band_id")?,
        item_id: id,
        item,
        resolution,
        found_at_ms: found,
        resolved_at_ms: resolved,
    })
}

type RawReview = (String, String, String, Option<String>, i64, Option<i64>);

fn review_from_raw(
    (band, id, review, decision, stopped, decided): RawReview,
) -> Result<DeletionReviewRow> {
    Ok(DeletionReviewRow {
        band_id: parse(&band, "sync_deletion_review", "band_id")?,
        review_id: id,
        review,
        decision: decision
            .as_deref()
            .map(DeletionDecision::from_sql)
            .transpose()?,
        stopped_at_ms: stopped,
        decided_at_ms: decided,
    })
}

impl Reader<'_> {
    /// The "different versions" items of `band` (open and resolved), oldest first.
    pub fn list_review_items(&self, band: BandId) -> Result<Vec<ReviewItemRow>> {
        query_vec(
            self.conn,
            &format!(
                "SELECT {ITEM_COLS} FROM sync_review_items WHERE band_id = ?1
                 ORDER BY found_at, item_id"
            ),
            [band.to_string()],
            item_from_row,
        )?
        .into_iter()
        .map(item_from_raw)
        .collect()
    }

    /// One item of `band`.
    pub fn get_review_item(&self, band: BandId, item_id: &str) -> Result<Option<ReviewItemRow>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {ITEM_COLS} FROM sync_review_items WHERE band_id = ?1 AND item_id = ?2"
                ),
                params![band.to_string(), item_id],
                item_from_row,
            )
            .optional()?
            .map(item_from_raw)
            .transpose()
    }

    /// The sync of `band` stopped by the deletion guard, if any.
    pub fn get_deletion_review(&self, band: BandId) -> Result<Option<DeletionReviewRow>> {
        self.conn
            .query_row(
                "SELECT band_id, review_id, review, decision, stopped_at, decided_at
                 FROM sync_deletion_review WHERE band_id = ?1",
                [band.to_string()],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()?
            .map(review_from_raw)
            .transpose()
    }
}

impl Writer<'_> {
    /// Makes the items of `band` match `present` (`(item_id, item JSON)` of every conflict
    /// entry the band library holds now): new ones are added as open, existing rows keep
    /// their resolution, rows not in `present` are removed (the entry left the band library:
    /// resolved here or elsewhere). Returns how many rows were removed.
    pub fn replace_review_items(
        &self,
        band: BandId,
        present: &[(String, String)],
    ) -> Result<usize> {
        let b = band.to_string();
        let now = now_ms();
        for (id, item) in present {
            self.conn.execute(
                "INSERT INTO sync_review_items (band_id, item_id, item, resolution, found_at,
                                                resolved_at)
                 VALUES (?1, ?2, ?3, NULL, ?4, NULL)
                 ON CONFLICT (band_id, item_id) DO NOTHING",
                params![b, id, item, now],
            )?;
        }
        let existing: Vec<String> = query_vec(
            self.conn,
            "SELECT item_id FROM sync_review_items WHERE band_id = ?1",
            [&b],
            |r| r.get(0),
        )?;
        let mut removed = 0;
        for id in existing {
            if !present.iter().any(|(p, _)| *p == id) {
                removed += self.conn.execute(
                    "DELETE FROM sync_review_items WHERE band_id = ?1 AND item_id = ?2",
                    params![b, id],
                )?;
            }
        }
        Ok(removed)
    }

    /// Records `resolution` for an open item; `false` if the item does not exist or is
    /// resolved already (nothing changed).
    pub fn resolve_review_item(
        &self,
        band: BandId,
        item_id: &str,
        resolution: &str,
    ) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE sync_review_items SET resolution = ?3, resolved_at = ?4
             WHERE band_id = ?1 AND item_id = ?2 AND resolution IS NULL",
            params![band.to_string(), item_id, resolution, now_ms()],
        )?;
        Ok(n > 0)
    }

    /// Records a sync of `band` stopped by the deletion guard. The same `review_id` again
    /// keeps the row as it is (stop time, decision); another one replaces it, undecided.
    pub fn put_deletion_review(&self, band: BandId, review_id: &str, review: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sync_deletion_review (band_id, review_id, review, decision, stopped_at,
                                               decided_at)
             VALUES (?1, ?2, ?3, NULL, ?4, NULL)
             ON CONFLICT (band_id) DO UPDATE SET
                 review = excluded.review,
                 decision = CASE WHEN review_id = excluded.review_id THEN decision END,
                 decided_at = CASE WHEN review_id = excluded.review_id THEN decided_at END,
                 stopped_at = CASE WHEN review_id = excluded.review_id THEN stopped_at
                                   ELSE excluded.stopped_at END,
                 review_id = excluded.review_id",
            params![band.to_string(), review_id, review, now_ms()],
        )?;
        Ok(())
    }

    /// Records the decision about the stopped sync `review_id` of `band` (a later decision
    /// replaces an earlier one until a sync carries it out); `false` if no such stop exists.
    pub fn decide_deletion_review(
        &self,
        band: BandId,
        review_id: &str,
        decision: DeletionDecision,
    ) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE sync_deletion_review SET decision = ?3, decided_at = ?4
             WHERE band_id = ?1 AND review_id = ?2",
            params![band.to_string(), review_id, decision.as_sql(), now_ms()],
        )?;
        Ok(n > 0)
    }

    /// Removes the stopped sync of `band` (it was carried out or is moot); returns whether
    /// one existed.
    pub fn delete_deletion_review(&self, band: BandId) -> Result<bool> {
        let n = self.conn.execute(
            "DELETE FROM sync_deletion_review WHERE band_id = ?1",
            [band.to_string()],
        )?;
        Ok(n > 0)
    }
}
