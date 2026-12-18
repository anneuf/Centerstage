//! Bands and band members.

use cs_domain::band::{Band, BandMember, BandSettings, MemberRole};
use cs_domain::id::{BandId, MemberId};
use rusqlite::{Connection, OptionalExtension, params};

use super::{check_band, codec, parse, query_vec, refs, refuse_if_referenced, validated};
use crate::db::now_ms;
use crate::error::{RecordRef, RecordType, Result, StoreError};
use crate::{Reader, Writer};

fn role_to_sql(role: MemberRole) -> &'static str {
    match role {
        MemberRole::Admin => "admin",
        MemberRole::Editor => "editor",
        MemberRole::Member => "member",
    }
}

fn role_from_sql(s: &str) -> Result<MemberRole> {
    match s {
        "admin" => Ok(MemberRole::Admin),
        "editor" => Ok(MemberRole::Editor),
        "member" => Ok(MemberRole::Member),
        other => Err(StoreError::Codec {
            table: "members",
            column: "role",
            detail: format!("unknown role {other:?}"),
        }),
    }
}

pub(crate) fn put_band(conn: &Connection, band: &Band) -> Result<()> {
    let settings = serde_json::to_string(&band.settings).map_err(codec("bands", "settings"))?;
    conn.execute(
        "INSERT INTO bands (id, name, settings, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (id) DO UPDATE SET
             name = excluded.name, settings = excluded.settings, updated_at = excluded.updated_at",
        params![band.id.to_string(), band.name, settings, now_ms()],
    )?;
    Ok(())
}

pub(crate) fn put_member(conn: &Connection, m: &BandMember) -> Result<()> {
    let instruments =
        serde_json::to_string(&m.instruments).map_err(codec("members", "instruments"))?;
    // Schema v7: NULL when the member has no host account (most members, all older rows).
    let host_accounts = if m.host_accounts.is_empty() {
        None
    } else {
        Some(serde_json::to_string(&m.host_accounts).map_err(codec("members", "host_accounts"))?)
    };
    conn.execute(
        "INSERT INTO members (band_id, id, display_name, instruments, role, active,
                              host_accounts, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (band_id, id) DO UPDATE SET
             display_name = excluded.display_name, instruments = excluded.instruments,
             role = excluded.role, active = excluded.active,
             host_accounts = excluded.host_accounts, updated_at = excluded.updated_at",
        params![
            m.band_id.to_string(),
            m.id.to_string(),
            m.display_name,
            instruments,
            role_to_sql(m.role),
            m.active,
            host_accounts,
            now_ms()
        ],
    )?;
    Ok(())
}

const BAND_COLS: &str = "id, name, settings";

fn band_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(String, String, String)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
}

fn band_from_raw((id, name, settings): (String, String, String)) -> Result<Band> {
    Ok(Band {
        id: parse(&id, "bands", "id")?,
        name,
        settings: serde_json::from_str::<BandSettings>(&settings)
            .map_err(codec("bands", "settings"))?,
    })
}

type RawMember = (String, String, String, String, String, bool, Option<String>);

const MEMBER_COLS: &str = "band_id, id, display_name, instruments, role, active, host_accounts";

fn member_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawMember> {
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

fn member_from_raw(
    (band_id, id, display_name, instruments, role, active, host_accounts): RawMember,
) -> Result<BandMember> {
    Ok(BandMember {
        id: parse(&id, "members", "id")?,
        band_id: parse(&band_id, "members", "band_id")?,
        display_name,
        instruments: serde_json::from_str(&instruments).map_err(codec("members", "instruments"))?,
        role: role_from_sql(&role)?,
        active,
        host_accounts: host_accounts
            .map(|h| serde_json::from_str(&h))
            .transpose()
            .map_err(codec("members", "host_accounts"))?
            .unwrap_or_default(),
    })
}

impl Reader<'_> {
    /// The band, if it exists.
    pub fn get_band(&self, band: BandId) -> Result<Option<Band>> {
        self.conn
            .query_row(
                &format!("SELECT {BAND_COLS} FROM bands WHERE id = ?1"),
                [band.to_string()],
                band_from_row,
            )
            .optional()?
            .map(band_from_raw)
            .transpose()
    }

    /// All bands in this database, ordered by ID (for a band switcher; band data itself is
    /// only reachable band by band).
    pub fn list_bands(&self) -> Result<Vec<Band>> {
        query_vec(
            self.conn,
            &format!("SELECT {BAND_COLS} FROM bands ORDER BY id"),
            [],
            band_from_row,
        )?
        .into_iter()
        .map(band_from_raw)
        .collect()
    }

    /// A member of `band`.
    pub fn get_member(&self, band: BandId, id: MemberId) -> Result<Option<BandMember>> {
        self.conn
            .query_row(
                &format!("SELECT {MEMBER_COLS} FROM members WHERE band_id = ?1 AND id = ?2"),
                [band.to_string(), id.to_string()],
                member_from_row,
            )
            .optional()?
            .map(member_from_raw)
            .transpose()
    }

    /// All members of `band`, ordered by ID.
    pub fn list_members(&self, band: BandId) -> Result<Vec<BandMember>> {
        query_vec(
            self.conn,
            &format!("SELECT {MEMBER_COLS} FROM members WHERE band_id = ?1 ORDER BY id"),
            [band.to_string()],
            member_from_row,
        )?
        .into_iter()
        .map(member_from_raw)
        .collect()
    }
}

impl Writer<'_> {
    /// Creates or replaces the band record (name, settings incl. voice palette).
    pub fn upsert_band(&self, band: &Band) -> Result<()> {
        validated(band.validate())?;
        put_band(self.conn, band)
    }

    /// Deletes a band that has no data left. Refused while any member, song, set, show,
    /// personal content, asset, page draft or personal content draft (v6) of the band exists (all are named); band data is
    /// never cascaded away.
    pub fn delete_band(&self, band: BandId) -> Result<()> {
        let b = band.to_string();
        if self.get_band(band)?.is_none() {
            return Err(StoreError::NotFound(RecordRef::new(RecordType::Band, band)));
        }
        let mut dependents = Vec::new();
        for (kind, sql) in [
            (
                RecordType::Member,
                "SELECT id FROM members WHERE band_id = ?1 ORDER BY id",
            ),
            (
                RecordType::Song,
                "SELECT id FROM songs WHERE band_id = ?1 ORDER BY id",
            ),
            (
                RecordType::Set,
                "SELECT id FROM sets WHERE band_id = ?1 ORDER BY id",
            ),
            (
                RecordType::Show,
                "SELECT id FROM shows WHERE band_id = ?1 ORDER BY id",
            ),
            (
                RecordType::PersonalContent,
                "SELECT id FROM personal_contents WHERE band_id = ?1 ORDER BY id",
            ),
            (
                RecordType::Asset,
                "SELECT hash FROM assets WHERE band_id = ?1 ORDER BY hash",
            ),
            (
                RecordType::PageDraft,
                "SELECT page_id FROM page_drafts WHERE band_id = ?1 ORDER BY page_id",
            ),
            (
                RecordType::PersonalDraft,
                "SELECT personal_content_id FROM personal_drafts WHERE band_id = ?1
                  ORDER BY personal_content_id",
            ),
        ] {
            dependents.extend(refs(self.conn, kind, sql, [&b])?);
        }
        refuse_if_referenced(RecordRef::new(RecordType::Band, band), dependents)?;
        self.conn.execute("DELETE FROM bands WHERE id = ?1", [&b])?;
        Ok(())
    }

    /// Creates or replaces a member of `band`.
    pub fn upsert_member(&self, band: BandId, member: &BandMember) -> Result<()> {
        check_band(band, member.band_id)?;
        validated(member.validate())?;
        put_member(self.conn, member)
    }

    /// Deletes a member. Refused while personal content of the member exists (leaving
    /// members are normally kept with `active = false`).
    pub fn delete_member(&self, band: BandId, id: MemberId) -> Result<()> {
        let (b, i) = (band.to_string(), id.to_string());
        let record = RecordRef::new(RecordType::Member, id);
        if self.get_member(band, id)?.is_none() {
            return Err(StoreError::NotFound(record));
        }
        let dependents = refs(
            self.conn,
            RecordType::PersonalContent,
            "SELECT id FROM personal_contents WHERE band_id = ?1 AND member_id = ?2 ORDER BY id",
            [&b, &i],
        )?;
        refuse_if_referenced(record, dependents)?;
        self.conn.execute(
            "DELETE FROM members WHERE band_id = ?1 AND id = ?2",
            [&b, &i],
        )?;
        Ok(())
    }
}
