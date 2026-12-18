//! Device-local data: band accounts (ADR-0014) and page drafts (ADR-0013).
//!
//! Kept in their own tables, never synchronized and never part of
//! [`Reader::load_library`](crate::Reader::load_library). They have no foreign keys into band
//! data, so no library change can block, cascade into or discard them.

use cs_domain::id::{BandId, MemberId, PageId};
use cs_domain::page::Page;
use cs_domain::{ValidationError, ValidationErrorKind};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::db::now_ms;
use crate::error::{RecordRef, RecordType, Result, StoreError};
use crate::repo::{check_band, codec, parse, query_vec};
use crate::{Reader, Writer};

/// Where a band account gets its band data from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataSource {
    /// A Git remote (band-data repository), synchronized by `cs-sync`.
    GitRemote,
    /// A paired stage server.
    StageServer,
}

impl DataSource {
    fn as_sql(self) -> &'static str {
        match self {
            DataSource::GitRemote => "git_remote",
            DataSource::StageServer => "stage_server",
        }
    }

    fn from_sql(s: &str) -> Result<Self> {
        match s {
            "git_remote" => Ok(DataSource::GitRemote),
            "stage_server" => Ok(DataSource::StageServer),
            other => Err(StoreError::Codec {
                table: "band_accounts",
                column: "data_source",
                detail: format!("unknown data source {other:?}"),
            }),
        }
    }
}

/// One band membership on this device (ADR-0014). At most one per band.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandAccount {
    pub band_id: BandId,
    pub member_id: MemberId,
    pub display_name: String,
    pub data_source: DataSource,
    /// Name of the OS keystore entry holding the credential – **never the secret itself**.
    pub credential_ref: Option<String>,
    /// When the band was last opened on this device (UTC ms).
    pub last_opened_ms: Option<i64>,
}

impl BandAccount {
    /// Display name must not be empty; a present credential reference must not be empty.
    pub fn validate(&self) -> std::result::Result<(), Vec<ValidationError>> {
        let mut e = Vec::new();
        if self.display_name.trim().is_empty() {
            e.push(ValidationError {
                path: "band_account.display_name".into(),
                kind: ValidationErrorKind::Empty,
            });
        }
        if self
            .credential_ref
            .as_deref()
            .is_some_and(|c| c.trim().is_empty())
        {
            e.push(ValidationError {
                path: "band_account.credential_ref".into(),
                kind: ValidationErrorKind::Empty,
            });
        }
        if e.is_empty() { Ok(()) } else { Err(e) }
    }
}

/// Result of the fit check stored with a draft (ADR-0013).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FitStatus {
    Fits,
    DoesntFit,
}

impl FitStatus {
    pub(crate) fn as_sql(self) -> &'static str {
        match self {
            FitStatus::Fits => "fits",
            FitStatus::DoesntFit => "doesnt_fit",
        }
    }

    fn from_sql(s: &str) -> Result<Self> {
        Self::from_sql_in(s, "page_drafts")
    }

    pub(crate) fn from_sql_in(s: &str, table: &'static str) -> Result<Self> {
        match s {
            "fits" => Ok(FitStatus::Fits),
            "doesnt_fit" => Ok(FitStatus::DoesntFit),
            other => Err(StoreError::Codec {
                table,
                column: "fit_status",
                detail: format!("unknown fit status {other:?}"),
            }),
        }
    }
}

/// Editor work in progress for one page (ADR-0013): the complete page as edited, so a new
/// imported page that is not in the library yet can be a draft too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageDraft {
    /// The edited page; its `band_id`, `id` and `arrangement_id` locate the draft.
    pub page: Page,
    /// Library revision the draft started from; `None` for a new page.
    pub base_revision: Option<String>,
    pub fit_status: FitStatus,
}

/// Where a draft-only page belongs in its arrangement (schema v4, M3.3d text import): next to
/// the pages that were around it when it was created. Set with
/// [`Writer::set_page_draft_position`]; kept by [`Writer::save_page_draft`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftPosition {
    /// The page right before it (`None` = it was meant to be the first page).
    pub after: Option<PageId>,
    /// The page right after it (`None` = it was meant to be the last page).
    pub before: Option<PageId>,
}

/// A stored draft with its store-managed timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPageDraft {
    pub draft: PageDraft,
    /// Last save (UTC ms).
    pub updated_at_ms: i64,
    /// Intended position of a draft-only page; `None` = none recorded.
    pub position: Option<DraftPosition>,
}

type RawAccount = (String, String, String, String, Option<String>, Option<i64>);

fn account_from_raw(raw: RawAccount) -> Result<BandAccount> {
    const T: &str = "band_accounts";
    let (band_id, member_id, display_name, source, credential_ref, last_opened) = raw;
    Ok(BandAccount {
        band_id: parse(&band_id, T, "band_id")?,
        member_id: parse(&member_id, T, "member_id")?,
        display_name,
        data_source: DataSource::from_sql(&source)?,
        credential_ref,
        last_opened_ms: last_opened,
    })
}

const ACCOUNT_COLS: &str =
    "band_id, member_id, display_name, data_source, credential_ref, last_opened";

fn account_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawAccount> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

type RawDraft = (Option<String>, String, String, i64, Option<String>);

fn draft_from_raw((base, page, fit, updated, position): RawDraft) -> Result<StoredPageDraft> {
    Ok(StoredPageDraft {
        draft: PageDraft {
            page: serde_json::from_str(&page).map_err(codec("page_drafts", "page"))?,
            base_revision: base,
            fit_status: FitStatus::from_sql(&fit)?,
        },
        updated_at_ms: updated,
        position: position
            .map(|p| serde_json::from_str(&p))
            .transpose()
            .map_err(codec("page_drafts", "position_hint"))?,
    })
}

const DRAFT_COLS: &str = "base_revision, page, fit_status, updated_at, position_hint";

fn draft_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawDraft> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
}

impl Reader<'_> {
    /// The band account for `band` on this device.
    pub fn get_band_account(&self, band: BandId) -> Result<Option<BandAccount>> {
        self.conn
            .query_row(
                &format!("SELECT {ACCOUNT_COLS} FROM band_accounts WHERE band_id = ?1"),
                [band.to_string()],
                account_from_row,
            )
            .optional()?
            .map(account_from_raw)
            .transpose()
    }

    /// All band accounts on this device (band switcher), most recently opened first.
    pub fn list_band_accounts(&self) -> Result<Vec<BandAccount>> {
        query_vec(
            self.conn,
            &format!(
                "SELECT {ACCOUNT_COLS} FROM band_accounts
                  ORDER BY last_opened IS NULL, last_opened DESC, band_id"
            ),
            [],
            account_from_row,
        )?
        .into_iter()
        .map(account_from_raw)
        .collect()
    }

    /// The local draft of page `page` of `band`.
    pub fn get_page_draft(&self, band: BandId, page: PageId) -> Result<Option<StoredPageDraft>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {DRAFT_COLS} FROM page_drafts WHERE band_id = ?1 AND page_id = ?2"
                ),
                [band.to_string(), page.to_string()],
                draft_from_row,
            )
            .optional()?
            .map(draft_from_raw)
            .transpose()
    }

    /// All local drafts of `band`, ordered by page ID.
    pub fn list_page_drafts(&self, band: BandId) -> Result<Vec<StoredPageDraft>> {
        query_vec(
            self.conn,
            &format!("SELECT {DRAFT_COLS} FROM page_drafts WHERE band_id = ?1 ORDER BY page_id"),
            [band.to_string()],
            draft_from_row,
        )?
        .into_iter()
        .map(draft_from_raw)
        .collect()
    }
}

impl Writer<'_> {
    /// Creates or replaces the account for `account.band_id`.
    pub fn upsert_band_account(&self, account: &BandAccount) -> Result<()> {
        account.validate().map_err(StoreError::Validation)?;
        self.conn.execute(
            "INSERT INTO band_accounts (band_id, member_id, display_name, data_source,
                                        credential_ref, last_opened, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (band_id) DO UPDATE SET
                 member_id = excluded.member_id, display_name = excluded.display_name,
                 data_source = excluded.data_source, credential_ref = excluded.credential_ref,
                 last_opened = excluded.last_opened, updated_at = excluded.updated_at",
            params![
                account.band_id.to_string(),
                account.member_id.to_string(),
                account.display_name,
                account.data_source.as_sql(),
                account.credential_ref,
                account.last_opened_ms,
                now_ms()
            ],
        )?;
        Ok(())
    }

    /// Removes the account (the band's data and drafts are not touched).
    pub fn delete_band_account(&self, band: BandId) -> Result<()> {
        let n = self.conn.execute(
            "DELETE FROM band_accounts WHERE band_id = ?1",
            [band.to_string()],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(RecordRef::new(
                RecordType::BandAccount,
                band,
            )));
        }
        Ok(())
    }

    /// Autosaves a draft (insert or replace) and returns its new `updated_at` (UTC ms). The
    /// intended position ([`DraftPosition`]) of an existing draft is kept.
    ///
    /// Drafts are **not** validated: autosave must never fail because work in progress breaks
    /// a rule (never lose edits). Validation and the fit check gate leaving the editor.
    pub fn save_page_draft(&self, band: BandId, draft: &PageDraft) -> Result<i64> {
        check_band(band, draft.page.band_id)?;
        let page = serde_json::to_string(&draft.page).map_err(codec("page_drafts", "page"))?;
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO page_drafts (band_id, page_id, arrangement_id, base_revision, page,
                                      fit_status, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (band_id, page_id) DO UPDATE SET
                 arrangement_id = excluded.arrangement_id,
                 base_revision = excluded.base_revision, page = excluded.page,
                 fit_status = excluded.fit_status, updated_at = excluded.updated_at",
            params![
                band.to_string(),
                draft.page.id.to_string(),
                draft.page.arrangement_id.to_string(),
                draft.base_revision,
                page,
                draft.fit_status.as_sql(),
                now
            ],
        )?;
        Ok(now)
    }

    /// Records (or clears) the intended position of the draft of `page` (schema v4). Refused
    /// with [`StoreError::NotFound`] if there is no such draft.
    pub fn set_page_draft_position(
        &self,
        band: BandId,
        page: PageId,
        position: Option<&DraftPosition>,
    ) -> Result<()> {
        let json = position
            .map(serde_json::to_string)
            .transpose()
            .map_err(codec("page_drafts", "position_hint"))?;
        let n = self.conn.execute(
            "UPDATE page_drafts SET position_hint = ?3 WHERE band_id = ?1 AND page_id = ?2",
            params![band.to_string(), page.to_string(), json],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(RecordRef::new(
                RecordType::PageDraft,
                page,
            )));
        }
        Ok(())
    }

    /// Deletes a draft (after it became the library version, or "discard changes").
    pub fn delete_page_draft(&self, band: BandId, page: PageId) -> Result<()> {
        let n = self.conn.execute(
            "DELETE FROM page_drafts WHERE band_id = ?1 AND page_id = ?2",
            [band.to_string(), page.to_string()],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(RecordRef::new(
                RecordType::PageDraft,
                page,
            )));
        }
        Ok(())
    }
}
