//! Device-local data of member views (schema v6, M3.9a; ADR-0007, ADR-0013, ADR-0014):
//! drafts of personal content (editor autosave, like page drafts) and the personal layer of
//! the desktop teleprompter's open snapshot.
//!
//! Never synchronized, never part of [`Reader::load_library`](crate::Reader::load_library), no
//! foreign keys into band data: no library change can block, cascade into or discard them.

use cs_domain::id::{BandId, MemberId, PersonalContentId};
use cs_domain::personal::PersonalContent;
use rusqlite::{OptionalExtension, params};

use crate::db::now_ms;
use crate::error::{RecordRef, RecordType, Result, StoreError};
use crate::live::is_snapshot_id;
use crate::local::FitStatus;
use crate::repo::{check_band, codec, parse, query_vec};
use crate::{Reader, Writer};

const D: &str = "personal_drafts";
const L: &str = "local_personal_layers";

/// Editor work in progress for one personal content item: the complete record as edited, so an
/// item that is not in the library yet (e.g. a copy of a shared page that does not fit the
/// personal frame) can be a draft too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalDraft {
    /// The edited record; its `band_id`, `id`, `member_id` and `arrangement_id` locate the
    /// draft.
    pub content: PersonalContent,
    /// Library revision the draft started from; `None` for an item not in the library.
    pub base_revision: Option<String>,
    pub fit_status: FitStatus,
}

/// A stored personal draft with its store-managed timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPersonalDraft {
    pub draft: PersonalDraft,
    /// Last save (UTC ms).
    pub updated_at_ms: i64,
}

/// The personal layer stored with the desktop teleprompter's session (one per band).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalPersonalLayer {
    /// The snapshot the layer belongs to (64 lowercase hex digits).
    pub snapshot_id: String,
    /// The layer's own content hash (64 lowercase hex digits).
    pub layer_id: String,
    pub member_id: MemberId,
    /// Display name of the member when the layer was built.
    pub member_name: String,
    /// Canonical `cs-snapshot` personal layer bytes (verified by the caller on every read).
    pub bytes: Vec<u8>,
}

type RawDraft = (Option<String>, String, String, i64);

fn draft_from_raw((base, record, fit, updated): RawDraft) -> Result<StoredPersonalDraft> {
    Ok(StoredPersonalDraft {
        draft: PersonalDraft {
            content: serde_json::from_str(&record).map_err(codec(D, "record"))?,
            base_revision: base,
            fit_status: FitStatus::from_sql_in(&fit, D)?,
        },
        updated_at_ms: updated,
    })
}

const DRAFT_COLS: &str = "base_revision, record, fit_status, updated_at";

fn draft_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawDraft> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
}

impl Reader<'_> {
    /// The local draft of personal content `id` of `band`.
    pub fn get_personal_draft(
        &self,
        band: BandId,
        id: PersonalContentId,
    ) -> Result<Option<StoredPersonalDraft>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {DRAFT_COLS} FROM personal_drafts
                      WHERE band_id = ?1 AND personal_content_id = ?2"
                ),
                [band.to_string(), id.to_string()],
                draft_from_row,
            )
            .optional()?
            .map(draft_from_raw)
            .transpose()
    }

    /// All local personal content drafts of `band` (every member), ordered by item ID.
    pub fn list_personal_drafts(&self, band: BandId) -> Result<Vec<StoredPersonalDraft>> {
        query_vec(
            self.conn,
            &format!(
                "SELECT {DRAFT_COLS} FROM personal_drafts WHERE band_id = ?1
                  ORDER BY personal_content_id"
            ),
            [band.to_string()],
            draft_from_row,
        )?
        .into_iter()
        .map(draft_from_raw)
        .collect()
    }

    /// The personal layer stored with `band`'s teleprompter session, if any (bytes unverified).
    pub fn load_local_personal_layer(&self, band: BandId) -> Result<Option<LocalPersonalLayer>> {
        let row: Option<(String, String, String, String, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT snapshot_id, layer_id, member_id, member_name, bytes
                   FROM local_personal_layers WHERE band_id = ?1",
                [band.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        row.map(
            |(snapshot_id, layer_id, member, member_name, bytes)| -> Result<_> {
                Ok(LocalPersonalLayer {
                    snapshot_id,
                    layer_id,
                    member_id: parse(&member, L, "member_id")?,
                    member_name,
                    bytes,
                })
            },
        )
        .transpose()
    }
}

impl Writer<'_> {
    /// Autosaves a personal content draft (insert or replace) and returns its new `updated_at`
    /// (UTC ms). Like page drafts, the content is **not** validated (never lose edits); the
    /// fit gate decides when it leaves the editor.
    pub fn save_personal_draft(&self, band: BandId, draft: &PersonalDraft) -> Result<i64> {
        check_band(band, draft.content.band_id)?;
        let record = serde_json::to_string(&draft.content).map_err(codec(D, "record"))?;
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO personal_drafts (band_id, personal_content_id, member_id, arrangement_id,
                                          base_revision, record, fit_status, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (band_id, personal_content_id) DO UPDATE SET
                 member_id = excluded.member_id, arrangement_id = excluded.arrangement_id,
                 base_revision = excluded.base_revision, record = excluded.record,
                 fit_status = excluded.fit_status, updated_at = excluded.updated_at",
            params![
                band.to_string(),
                draft.content.id.to_string(),
                draft.content.member_id.to_string(),
                draft.content.arrangement_id.to_string(),
                draft.base_revision,
                record,
                draft.fit_status.as_sql(),
                now
            ],
        )?;
        Ok(now)
    }

    /// Deletes a personal content draft (finished or discarded).
    pub fn delete_personal_draft(&self, band: BandId, id: PersonalContentId) -> Result<()> {
        let n = self.conn.execute(
            "DELETE FROM personal_drafts WHERE band_id = ?1 AND personal_content_id = ?2",
            [band.to_string(), id.to_string()],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(RecordRef::new(
                RecordType::PersonalDraft,
                id,
            )));
        }
        Ok(())
    }

    /// Stores (`Some`) or removes (`None`) the personal layer of `band`'s teleprompter
    /// session. Call it in the same [`crate::Store::write`] as the
    /// [`Writer::save_live_state`] / [`Writer::save_local_snapshot`] it belongs to.
    pub fn set_local_personal_layer(
        &self,
        band: BandId,
        layer: Option<&LocalPersonalLayer>,
    ) -> Result<()> {
        let Some(layer) = layer else {
            self.conn.execute(
                "DELETE FROM local_personal_layers WHERE band_id = ?1",
                [band.to_string()],
            )?;
            return Ok(());
        };
        if !is_snapshot_id(&layer.snapshot_id) || !is_snapshot_id(&layer.layer_id) {
            return Err(StoreError::InvalidLiveSession(
                "personal layer or snapshot ID is not 64 lowercase hex digits",
            ));
        }
        if layer.bytes.is_empty() {
            return Err(StoreError::Codec {
                table: L,
                column: "bytes",
                detail: "empty personal layer".into(),
            });
        }
        self.conn.execute(
            "INSERT INTO local_personal_layers (band_id, snapshot_id, layer_id, member_id,
                                                member_name, bytes, stored_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (band_id) DO UPDATE SET
                 snapshot_id = excluded.snapshot_id, layer_id = excluded.layer_id,
                 member_id = excluded.member_id, member_name = excluded.member_name,
                 bytes = excluded.bytes, stored_at = excluded.stored_at",
            params![
                band.to_string(),
                layer.snapshot_id,
                layer.layer_id,
                layer.member_id.to_string(),
                layer.member_name,
                layer.bytes,
                now_ms()
            ],
        )?;
        Ok(())
    }
}
