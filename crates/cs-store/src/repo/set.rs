//! Sets (with ordered entries) and shows (with ordered set slots).

use cs_domain::id::{BandId, SetId, ShowId};
use cs_domain::set::{Set, SetEntry};
use cs_domain::show::{Show, ShowDate, ShowSetEntry};
use rusqlite::{Connection, OptionalExtension, params};

use super::{
    bpm_from_sql, bpm_to_sql, check_band, key_from_sql, key_to_sql, parse, parse_opt, query_vec,
    refs, refuse_if_referenced, validated,
};
use crate::db::now_ms;
use crate::error::{RecordRef, RecordType, Result, StoreError};
use crate::{Reader, Writer};

fn position(i: usize) -> i64 {
    i64::try_from(i).unwrap_or(i64::MAX)
}

// ----- sets ----------------------------------------------------------------------------------

pub(crate) fn put_set(conn: &Connection, s: &Set) -> Result<()> {
    let (b, id) = (s.band_id.to_string(), s.id.to_string());
    conn.execute(
        "INSERT INTO sets (band_id, id, name, updated_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (band_id, id) DO UPDATE SET
             name = excluded.name, updated_at = excluded.updated_at",
        params![b, id, s.name, now_ms()],
    )?;
    conn.execute(
        "DELETE FROM set_entries WHERE band_id = ?1 AND set_id = ?2",
        [&b, &id],
    )?;
    let mut stmt = conn.prepare(
        "INSERT INTO set_entries (band_id, set_id, position, id, song_id, arrangement_id,
                                  key_override, bpm_override_hundredths, note)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    for (i, e) in s.entries.iter().enumerate() {
        stmt.execute(params![
            b,
            id,
            position(i),
            e.id.to_string(),
            e.song_id.to_string(),
            e.arrangement_id.map(|a| a.to_string()),
            key_to_sql(e.key_override),
            bpm_to_sql(e.bpm_override),
            e.note
        ])?;
    }
    Ok(())
}

type RawEntry = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
);

fn set_from_raw(conn: &Connection, band_id: &str, id: &str, name: String) -> Result<Set> {
    const T: &str = "set_entries";
    let raw: Vec<RawEntry> = query_vec(
        conn,
        "SELECT id, song_id, arrangement_id, key_override, bpm_override_hundredths, note
           FROM set_entries WHERE band_id = ?1 AND set_id = ?2 ORDER BY position",
        [band_id, id],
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
    )?;
    let entries = raw
        .into_iter()
        .map(|(eid, song, arr, key, bpm, note)| {
            Ok(SetEntry {
                id: parse(&eid, T, "id")?,
                song_id: parse(&song, T, "song_id")?,
                arrangement_id: parse_opt(arr.as_deref(), T, "arrangement_id")?,
                key_override: key_from_sql(key.as_deref(), T, "key_override")?,
                bpm_override: bpm_from_sql(bpm, T, "bpm_override_hundredths")?,
                note,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Set {
        id: parse(id, "sets", "id")?,
        band_id: parse(band_id, "sets", "band_id")?,
        name,
        entries,
    })
}

// ----- shows ---------------------------------------------------------------------------------

pub(crate) fn put_show(conn: &Connection, s: &Show) -> Result<()> {
    let (b, id) = (s.band_id.to_string(), s.id.to_string());
    conn.execute(
        "INSERT INTO shows (band_id, id, name, show_date, venue, notes, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (band_id, id) DO UPDATE SET
             name = excluded.name, show_date = excluded.show_date, venue = excluded.venue,
             notes = excluded.notes, updated_at = excluded.updated_at",
        params![
            b,
            id,
            s.name,
            s.date.map(|d| d.to_string()),
            s.venue,
            s.notes,
            now_ms()
        ],
    )?;
    conn.execute(
        "DELETE FROM show_set_entries WHERE band_id = ?1 AND show_id = ?2",
        [&b, &id],
    )?;
    let mut stmt = conn.prepare(
        "INSERT INTO show_set_entries (band_id, show_id, position, id, set_id, label)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (i, slot) in s.sets.iter().enumerate() {
        stmt.execute(params![
            b,
            id,
            position(i),
            slot.id.to_string(),
            slot.set_id.to_string(),
            slot.label
        ])?;
    }
    Ok(())
}

type RawShow = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn show_from_raw(conn: &Connection, raw: RawShow) -> Result<Show> {
    const T: &str = "show_set_entries";
    let (band_id, id, name, date, venue, notes) = raw;
    let sets = query_vec(
        conn,
        "SELECT id, set_id, label FROM show_set_entries
          WHERE band_id = ?1 AND show_id = ?2 ORDER BY position",
        [&band_id, &id],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        },
    )?
    .into_iter()
    .map(|(sid, set_id, label)| {
        Ok(ShowSetEntry {
            id: parse(&sid, T, "id")?,
            set_id: parse(&set_id, T, "set_id")?,
            label,
        })
    })
    .collect::<Result<Vec<_>>>()?;
    Ok(Show {
        id: parse(&id, "shows", "id")?,
        band_id: parse(&band_id, "shows", "band_id")?,
        name,
        date: parse_opt::<ShowDate>(date.as_deref(), "shows", "show_date")?,
        venue,
        notes,
        sets,
    })
}

const SHOW_COLS: &str = "band_id, id, name, show_date, venue, notes";

fn show_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawShow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

// ----- reader / writer -----------------------------------------------------------------------

impl Reader<'_> {
    /// A set of `band` with its ordered entries.
    pub fn get_set(&self, band: BandId, id: SetId) -> Result<Option<Set>> {
        let b = band.to_string();
        let i = id.to_string();
        let name: Option<String> = self
            .conn
            .query_row(
                "SELECT name FROM sets WHERE band_id = ?1 AND id = ?2",
                [&b, &i],
                |r| r.get(0),
            )
            .optional()?;
        name.map(|n| set_from_raw(self.conn, &b, &i, n)).transpose()
    }

    /// All sets of `band`, ordered by ID.
    pub fn list_sets(&self, band: BandId) -> Result<Vec<Set>> {
        let b = band.to_string();
        query_vec(
            self.conn,
            "SELECT id, name FROM sets WHERE band_id = ?1 ORDER BY id",
            [&b],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )?
        .into_iter()
        .map(|(id, name)| set_from_raw(self.conn, &b, &id, name))
        .collect()
    }

    /// A show of `band` with its ordered set slots.
    pub fn get_show(&self, band: BandId, id: ShowId) -> Result<Option<Show>> {
        self.conn
            .query_row(
                &format!("SELECT {SHOW_COLS} FROM shows WHERE band_id = ?1 AND id = ?2"),
                [band.to_string(), id.to_string()],
                show_from_row,
            )
            .optional()?
            .map(|raw| show_from_raw(self.conn, raw))
            .transpose()
    }

    /// All shows of `band`, ordered by ID.
    pub fn list_shows(&self, band: BandId) -> Result<Vec<Show>> {
        query_vec(
            self.conn,
            &format!("SELECT {SHOW_COLS} FROM shows WHERE band_id = ?1 ORDER BY id"),
            [band.to_string()],
            show_from_row,
        )?
        .into_iter()
        .map(|raw| show_from_raw(self.conn, raw))
        .collect()
    }
}

impl Writer<'_> {
    /// Creates or replaces a set and its entries. Entry songs/arrangements must exist in the
    /// band (an entry's arrangement must belong to its song); checked at commit.
    pub fn upsert_set(&self, band: BandId, set: &Set) -> Result<()> {
        check_band(band, set.band_id)?;
        validated(set.validate())?;
        put_set(self.conn, set)
    }

    /// Deletes a set. Refused while a show uses it (the shows are named).
    pub fn delete_set(&self, band: BandId, id: SetId) -> Result<()> {
        let (b, s) = (band.to_string(), id.to_string());
        let record = RecordRef::new(RecordType::Set, id);
        if self.get_set(band, id)?.is_none() {
            return Err(StoreError::NotFound(record));
        }
        let dependents = refs(
            self.conn,
            RecordType::Show,
            "SELECT DISTINCT show_id FROM show_set_entries WHERE band_id = ?1 AND set_id = ?2
              ORDER BY show_id",
            [&b, &s],
        )?;
        refuse_if_referenced(record, dependents)?;
        self.conn.execute(
            "DELETE FROM set_entries WHERE band_id = ?1 AND set_id = ?2",
            [&b, &s],
        )?;
        self.conn
            .execute("DELETE FROM sets WHERE band_id = ?1 AND id = ?2", [&b, &s])?;
        Ok(())
    }

    /// Creates or replaces a show and its set slots (sets must exist; checked at commit).
    pub fn upsert_show(&self, band: BandId, show: &Show) -> Result<()> {
        check_band(band, show.band_id)?;
        validated(show.validate())?;
        put_show(self.conn, show)
    }

    /// Deletes a show and its set slots (nothing references a show).
    pub fn delete_show(&self, band: BandId, id: ShowId) -> Result<()> {
        let (b, s) = (band.to_string(), id.to_string());
        if self.get_show(band, id)?.is_none() {
            return Err(StoreError::NotFound(RecordRef::new(RecordType::Show, id)));
        }
        self.conn.execute(
            "DELETE FROM show_set_entries WHERE band_id = ?1 AND show_id = ?2",
            [&b, &s],
        )?;
        self.conn
            .execute("DELETE FROM shows WHERE band_id = ?1 AND id = ?2", [&b, &s])?;
        Ok(())
    }
}
