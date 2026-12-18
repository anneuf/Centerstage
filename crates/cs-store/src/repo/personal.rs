//! Personal content (ADR-0007) and asset metadata.

use cs_domain::asset::{Asset, AssetHash, AssetMime, DEFAULT_PDF_LIMIT_BYTES};
use cs_domain::id::{ArrangementId, BandId, PersonalContentId};
use cs_domain::page::Page;
use cs_domain::personal::{PersonalBody, PersonalContent, PersonalScope};
use rusqlite::{Connection, OptionalExtension, params};

use super::{check_band, codec, parse, query_vec, refuse_if_referenced, u32_from_sql, validated};
use crate::db::now_ms;
use crate::error::{RecordRef, RecordType, Result, StoreError};
use crate::{Reader, Writer};

// ----- personal content ----------------------------------------------------------------------

pub(crate) fn put_personal(conn: &Connection, c: &PersonalContent) -> Result<()> {
    let (scope, target) = match c.scope {
        PersonalScope::Page { page_id } => ("page", Some(page_id.to_string())),
        PersonalScope::Song => ("song", None),
    };
    let body = serde_json::to_string(&c.body).map_err(codec("personal_contents", "body"))?;
    conn.execute(
        "INSERT INTO personal_contents (band_id, id, member_id, arrangement_id, scope,
                                        target_page_id, body, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (band_id, id) DO UPDATE SET
             member_id = excluded.member_id, arrangement_id = excluded.arrangement_id,
             scope = excluded.scope, target_page_id = excluded.target_page_id,
             body = excluded.body, updated_at = excluded.updated_at",
        params![
            c.band_id.to_string(),
            c.id.to_string(),
            c.member_id.to_string(),
            c.arrangement_id.to_string(),
            scope,
            target,
            body,
            now_ms()
        ],
    )?;
    Ok(())
}

const PERSONAL_COLS: &str = "band_id, id, member_id, arrangement_id, scope, target_page_id, body";

type RawPersonal = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    String,
);

fn personal_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawPersonal> {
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

fn personal_from_raw(raw: RawPersonal) -> Result<PersonalContent> {
    const T: &str = "personal_contents";
    let (band_id, id, member_id, arrangement_id, scope, target, body) = raw;
    let scope = match (scope.as_str(), target) {
        ("page", Some(p)) => PersonalScope::Page {
            page_id: parse(&p, T, "target_page_id")?,
        },
        ("song", None) => PersonalScope::Song,
        (other, _) => {
            return Err(StoreError::Codec {
                table: T,
                column: "scope",
                detail: format!("inconsistent scope {other:?}"),
            });
        }
    };
    Ok(PersonalContent {
        id: parse(&id, T, "id")?,
        band_id: parse(&band_id, T, "band_id")?,
        member_id: parse(&member_id, T, "member_id")?,
        arrangement_id: parse(&arrangement_id, T, "arrangement_id")?,
        scope,
        body: serde_json::from_str::<PersonalBody>(&body).map_err(codec(T, "body"))?,
    })
}

// ----- assets --------------------------------------------------------------------------------

fn mime_from_sql(s: &str) -> Result<AssetMime> {
    [
        AssetMime::Pdf,
        AssetMime::Png,
        AssetMime::Jpeg,
        AssetMime::Woff2,
    ]
    .into_iter()
    .find(|m| m.mime_type() == s)
    .ok_or_else(|| StoreError::Codec {
        table: "assets",
        column: "mime",
        detail: format!("unknown MIME type {s:?}"),
    })
}

pub(crate) fn put_asset(conn: &Connection, a: &Asset) -> Result<()> {
    let size = i64::try_from(a.size_bytes).map_err(|e| StoreError::Codec {
        table: "assets",
        column: "size_bytes",
        detail: e.to_string(),
    })?;
    conn.execute(
        "INSERT INTO assets (band_id, hash, mime, size_bytes, original_name, pdf_page_count,
                             updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (band_id, hash) DO UPDATE SET
             mime = excluded.mime, size_bytes = excluded.size_bytes,
             original_name = excluded.original_name, pdf_page_count = excluded.pdf_page_count,
             updated_at = excluded.updated_at",
        params![
            a.band_id.to_string(),
            a.hash.as_str(),
            a.mime.mime_type(),
            size,
            a.original_name,
            a.pdf_page_count,
            now_ms()
        ],
    )?;
    Ok(())
}

const ASSET_COLS: &str = "band_id, hash, mime, size_bytes, original_name, pdf_page_count";

type RawAsset = (String, String, String, i64, String, Option<i64>);

fn asset_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawAsset> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

fn asset_from_raw(raw: RawAsset) -> Result<Asset> {
    const T: &str = "assets";
    let (band_id, hash, mime, size, original_name, pdf_pages) = raw;
    Ok(Asset {
        hash: parse(&hash, T, "hash")?,
        band_id: parse(&band_id, T, "band_id")?,
        mime: mime_from_sql(&mime)?,
        size_bytes: u64::try_from(size).map_err(|e| StoreError::Codec {
            table: T,
            column: "size_bytes",
            detail: e.to_string(),
        })?,
        original_name,
        pdf_page_count: pdf_pages
            .map(|n| u32_from_sql(n, T, "pdf_page_count"))
            .transpose()?,
    })
}

/// `true` if the personal body uses `hash`.
fn body_uses(body: &PersonalBody, hash: &AssetHash) -> bool {
    match body {
        PersonalBody::RichText(doc) | PersonalBody::Canvas(doc) => {
            doc.asset_refs().into_iter().any(|h| h == hash)
        }
        PersonalBody::PdfView(v) => &v.asset == hash,
        PersonalBody::ChordPro(_) => false,
    }
}

// ----- reader / writer -----------------------------------------------------------------------

impl Reader<'_> {
    /// A personal content record of `band`.
    pub fn get_personal_content(
        &self,
        band: BandId,
        id: PersonalContentId,
    ) -> Result<Option<PersonalContent>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {PERSONAL_COLS} FROM personal_contents WHERE band_id = ?1 AND id = ?2"
                ),
                [band.to_string(), id.to_string()],
                personal_from_row,
            )
            .optional()?
            .map(personal_from_raw)
            .transpose()
    }

    /// All personal content of `band` (every member), ordered by ID. Includes content whose
    /// page was deleted (unreferenced, ADR-0007).
    pub fn list_personal_contents(&self, band: BandId) -> Result<Vec<PersonalContent>> {
        query_vec(
            self.conn,
            &format!(
                "SELECT {PERSONAL_COLS} FROM personal_contents WHERE band_id = ?1 ORDER BY id"
            ),
            [band.to_string()],
            personal_from_row,
        )?
        .into_iter()
        .map(personal_from_raw)
        .collect()
    }

    /// Personal content of `band` attached to `arrangement` (every member, every scope),
    /// ordered by ID.
    pub fn list_arrangement_personal_contents(
        &self,
        band: BandId,
        arrangement: ArrangementId,
    ) -> Result<Vec<PersonalContent>> {
        query_vec(
            self.conn,
            &format!(
                "SELECT {PERSONAL_COLS} FROM personal_contents
                  WHERE band_id = ?1 AND arrangement_id = ?2 ORDER BY id"
            ),
            [band.to_string(), arrangement.to_string()],
            personal_from_row,
        )?
        .into_iter()
        .map(personal_from_raw)
        .collect()
    }

    /// Asset metadata of `band` by hash.
    pub fn get_asset(&self, band: BandId, hash: &AssetHash) -> Result<Option<Asset>> {
        self.conn
            .query_row(
                &format!("SELECT {ASSET_COLS} FROM assets WHERE band_id = ?1 AND hash = ?2"),
                [band.to_string(), hash.to_string()],
                asset_from_row,
            )
            .optional()?
            .map(asset_from_raw)
            .transpose()
    }

    /// All asset metadata of `band`, ordered by hash.
    pub fn list_assets(&self, band: BandId) -> Result<Vec<Asset>> {
        query_vec(
            self.conn,
            &format!("SELECT {ASSET_COLS} FROM assets WHERE band_id = ?1 ORDER BY hash"),
            [band.to_string()],
            asset_from_row,
        )?
        .into_iter()
        .map(asset_from_raw)
        .collect()
    }
}

impl Writer<'_> {
    /// Creates or replaces a personal content record. Member and arrangement must exist in
    /// the band (checked at commit); the target page need not (ADR-0007).
    pub fn upsert_personal_content(&self, band: BandId, content: &PersonalContent) -> Result<()> {
        check_band(band, content.band_id)?;
        validated(content.validate())?;
        put_personal(self.conn, content)
    }

    /// Deletes a personal content record (nothing references it).
    pub fn delete_personal_content(&self, band: BandId, id: PersonalContentId) -> Result<()> {
        let n = self.conn.execute(
            "DELETE FROM personal_contents WHERE band_id = ?1 AND id = ?2",
            [band.to_string(), id.to_string()],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(RecordRef::new(
                RecordType::PersonalContent,
                id,
            )));
        }
        Ok(())
    }

    /// Creates or replaces asset metadata (validated with the default PDF size limit,
    /// [`DEFAULT_PDF_LIMIT_BYTES`]). The bytes are not handled by the store.
    pub fn upsert_asset(&self, band: BandId, asset: &Asset) -> Result<()> {
        check_band(band, asset.band_id)?;
        validated(asset.validate(DEFAULT_PDF_LIMIT_BYTES))?;
        put_asset(self.conn, asset)
    }

    /// Deletes asset metadata. Refused while a page, personal content, local page draft or
    /// local personal content draft (v6) of
    /// the band uses the asset (all named).
    pub fn delete_asset(&self, band: BandId, hash: &AssetHash) -> Result<()> {
        let b = band.to_string();
        let record = RecordRef::new(RecordType::Asset, hash);
        if self.get_asset(band, hash)?.is_none() {
            return Err(StoreError::NotFound(record));
        }
        // `instr` is a cheap pre-filter on the JSON text; the parsed documents decide.
        let mut dependents = Vec::new();
        let pages: Vec<(String, String)> = query_vec(
            self.conn,
            "SELECT id, document FROM pages WHERE band_id = ?1 AND instr(document, ?2) > 0
              ORDER BY id",
            [b.as_str(), hash.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        for (id, doc) in pages {
            let doc: cs_domain::document::PageDocument =
                serde_json::from_str(&doc).map_err(codec("pages", "document"))?;
            if doc.asset_refs().into_iter().any(|h| h == hash) {
                dependents.push(RecordRef {
                    kind: RecordType::Page,
                    id,
                });
            }
        }
        let bodies: Vec<(String, String)> = query_vec(
            self.conn,
            "SELECT id, body FROM personal_contents WHERE band_id = ?1 AND instr(body, ?2) > 0
              ORDER BY id",
            [b.as_str(), hash.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        for (id, body) in bodies {
            let body: PersonalBody =
                serde_json::from_str(&body).map_err(codec("personal_contents", "body"))?;
            if body_uses(&body, hash) {
                dependents.push(RecordRef {
                    kind: RecordType::PersonalContent,
                    id,
                });
            }
        }
        let drafts: Vec<(String, String)> = query_vec(
            self.conn,
            "SELECT page_id, page FROM page_drafts WHERE band_id = ?1 AND instr(page, ?2) > 0
              ORDER BY page_id",
            [b.as_str(), hash.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        for (id, page) in drafts {
            // A draft that does not parse any more is kept as a dependent (never lose edits).
            let uses = serde_json::from_str::<Page>(&page).map_or(true, |p| {
                p.document.asset_refs().into_iter().any(|h| h == hash)
            });
            if uses {
                dependents.push(RecordRef {
                    kind: RecordType::PageDraft,
                    id,
                });
            }
        }
        let personal_drafts: Vec<(String, String)> = query_vec(
            self.conn,
            "SELECT personal_content_id, record FROM personal_drafts
              WHERE band_id = ?1 AND instr(record, ?2) > 0 ORDER BY personal_content_id",
            [b.as_str(), hash.as_str()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        for (id, record) in personal_drafts {
            // Same rule as page drafts: an unreadable draft counts as a dependent.
            let uses = serde_json::from_str::<PersonalContent>(&record)
                .map_or(true, |c| body_uses(&c.body, hash));
            if uses {
                dependents.push(RecordRef {
                    kind: RecordType::PersonalDraft,
                    id,
                });
            }
        }
        refuse_if_referenced(record, dependents)?;
        self.conn.execute(
            "DELETE FROM assets WHERE band_id = ?1 AND hash = ?2",
            [b.as_str(), hash.as_str()],
        )?;
        Ok(())
    }
}
