//! Songs, arrangements (with their ordered page lists) and pages.
//!
//! A song and its arrangements form one unit: the song references its default arrangement and
//! every arrangement references its song, so both are saved in the same write (foreign keys are
//! checked at commit). Pages are listed in exactly one arrangement (`arrangement_pages`); a new
//! page is saved together with the arrangement that lists it.

use cs_domain::arrangement::Arrangement;
use cs_domain::id::{ArrangementId, BandId, PageId, SongId};
use cs_domain::library::{IntegrityError, IntegrityErrorKind};
use cs_domain::page::{CanvasSize, Layout, Page};
use cs_domain::song::{Song, TimeSignature};
use rusqlite::{Connection, OptionalExtension, params};

use super::{
    bpm_from_sql, bpm_to_sql, check_band, codec, key_from_sql, key_to_sql, parse, parse_opt,
    query_vec, refs, refuse_if_referenced, u32_from_sql, validated,
};
use crate::db::now_ms;
use crate::error::{RecordRef, RecordType, Result, StoreError};
use crate::{Reader, Writer};

// ----- songs ---------------------------------------------------------------------------------

pub(crate) fn put_song(conn: &Connection, s: &Song) -> Result<()> {
    let tags = serde_json::to_string(&s.tags).map_err(codec("songs", "tags"))?;
    let extra = serde_json::to_string(&s.extra).map_err(codec("songs", "extra"))?;
    conn.execute(
        "INSERT INTO songs (band_id, id, title, artist, duration_s, musical_key, bpm_hundredths,
                            time_signature, tags, notes, default_arrangement_id, extra, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT (band_id, id) DO UPDATE SET
             title = excluded.title, artist = excluded.artist, duration_s = excluded.duration_s,
             musical_key = excluded.musical_key, bpm_hundredths = excluded.bpm_hundredths,
             time_signature = excluded.time_signature, tags = excluded.tags,
             notes = excluded.notes, default_arrangement_id = excluded.default_arrangement_id,
             extra = excluded.extra, updated_at = excluded.updated_at",
        params![
            s.band_id.to_string(),
            s.id.to_string(),
            s.title,
            s.artist,
            s.duration_s,
            key_to_sql(s.key),
            bpm_to_sql(s.bpm),
            s.time_signature.map(|t| t.to_string()),
            tags,
            s.notes,
            s.default_arrangement_id.to_string(),
            extra,
            now_ms()
        ],
    )?;
    Ok(())
}

const SONG_COLS: &str = "band_id, id, title, artist, duration_s, musical_key, bpm_hundredths, \
                         time_signature, tags, notes, default_arrangement_id, extra";

struct RawSong {
    band_id: String,
    id: String,
    title: String,
    artist: Option<String>,
    duration_s: Option<i64>,
    key: Option<String>,
    bpm: Option<i64>,
    time_signature: Option<String>,
    tags: String,
    notes: Option<String>,
    default_arrangement_id: String,
    extra: String,
}

fn song_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawSong> {
    Ok(RawSong {
        band_id: r.get(0)?,
        id: r.get(1)?,
        title: r.get(2)?,
        artist: r.get(3)?,
        duration_s: r.get(4)?,
        key: r.get(5)?,
        bpm: r.get(6)?,
        time_signature: r.get(7)?,
        tags: r.get(8)?,
        notes: r.get(9)?,
        default_arrangement_id: r.get(10)?,
        extra: r.get(11)?,
    })
}

fn song_from_raw(r: RawSong) -> Result<Song> {
    const T: &str = "songs";
    Ok(Song {
        id: parse(&r.id, T, "id")?,
        band_id: parse(&r.band_id, T, "band_id")?,
        title: r.title,
        artist: r.artist,
        duration_s: r
            .duration_s
            .map(|d| u32_from_sql(d, T, "duration_s"))
            .transpose()?,
        key: key_from_sql(r.key.as_deref(), T, "musical_key")?,
        bpm: bpm_from_sql(r.bpm, T, "bpm_hundredths")?,
        time_signature: parse_opt::<TimeSignature>(
            r.time_signature.as_deref(),
            T,
            "time_signature",
        )?,
        tags: serde_json::from_str(&r.tags).map_err(codec(T, "tags"))?,
        notes: r.notes,
        default_arrangement_id: parse(&r.default_arrangement_id, T, "default_arrangement_id")?,
        extra: serde_json::from_str(&r.extra).map_err(codec(T, "extra"))?,
    })
}

// ----- arrangements --------------------------------------------------------------------------

/// Writes the arrangement row only (not its page list).
pub(crate) fn put_arrangement_row(conn: &Connection, a: &Arrangement) -> Result<()> {
    conn.execute(
        "INSERT INTO arrangements (band_id, id, song_id, name, key_override,
                                   bpm_override_hundredths, notes, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT (band_id, id) DO UPDATE SET
             song_id = excluded.song_id, name = excluded.name,
             key_override = excluded.key_override,
             bpm_override_hundredths = excluded.bpm_override_hundredths,
             notes = excluded.notes, updated_at = excluded.updated_at",
        params![
            a.band_id.to_string(),
            a.id.to_string(),
            a.song_id.to_string(),
            a.name,
            key_to_sql(a.key_override),
            bpm_to_sql(a.bpm_override),
            a.notes,
            now_ms()
        ],
    )?;
    Ok(())
}

pub(crate) fn clear_page_list(conn: &Connection, band: BandId, a: ArrangementId) -> Result<()> {
    conn.execute(
        "DELETE FROM arrangement_pages WHERE band_id = ?1 AND arrangement_id = ?2",
        [band.to_string(), a.to_string()],
    )?;
    Ok(())
}

/// Inserts the page list of `a` (which must have been cleared). A page already listed in
/// another arrangement is reported as an integrity error.
pub(crate) fn insert_page_list(conn: &Connection, a: &Arrangement) -> Result<()> {
    let band = a.band_id.to_string();
    let aid = a.id.to_string();
    let mut elsewhere = Vec::new();
    for page in &a.page_ids {
        let listed_in: Option<String> = conn
            .query_row(
                "SELECT arrangement_id FROM arrangement_pages WHERE band_id = ?1 AND page_id = ?2",
                [&band, &page.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(other) = listed_in {
            elsewhere.push(IntegrityError {
                path: format!("pages[{page}]"),
                kind: IntegrityErrorKind::PageListedInOtherArrangement {
                    listed_in: parse(&other, "arrangement_pages", "arrangement_id")?,
                },
            });
        }
    }
    if !elsewhere.is_empty() {
        return Err(StoreError::Integrity(elsewhere));
    }
    let mut stmt = conn.prepare(
        "INSERT INTO arrangement_pages (band_id, arrangement_id, position, page_id)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (pos, page) in a.page_ids.iter().enumerate() {
        let pos = i64::try_from(pos).unwrap_or(i64::MAX);
        stmt.execute(params![band, aid, pos, page.to_string()])?;
    }
    Ok(())
}

const ARRANGEMENT_COLS: &str =
    "band_id, id, song_id, name, key_override, bpm_override_hundredths, notes";

type RawArrangement = (
    String,
    String,
    String,
    String,
    Option<String>,
    Option<i64>,
    Option<String>,
);

fn arrangement_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawArrangement> {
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

fn arrangement_from_raw(conn: &Connection, raw: RawArrangement) -> Result<Arrangement> {
    const T: &str = "arrangements";
    let (band_id, id, song_id, name, key, bpm, notes) = raw;
    let page_ids = query_vec(
        conn,
        "SELECT page_id FROM arrangement_pages
          WHERE band_id = ?1 AND arrangement_id = ?2 ORDER BY position",
        [&band_id, &id],
        |r| r.get::<_, String>(0),
    )?
    .iter()
    .map(|p| parse::<PageId>(p, "arrangement_pages", "page_id"))
    .collect::<Result<Vec<_>>>()?;
    Ok(Arrangement {
        id: parse(&id, T, "id")?,
        band_id: parse(&band_id, T, "band_id")?,
        song_id: parse(&song_id, T, "song_id")?,
        name,
        page_ids,
        key_override: key_from_sql(key.as_deref(), T, "key_override")?,
        bpm_override: bpm_from_sql(bpm, T, "bpm_override_hundredths")?,
        notes,
    })
}

// ----- pages ---------------------------------------------------------------------------------

fn layout_to_sql(l: Layout) -> &'static str {
    match l {
        Layout::Flow => "flow",
        Layout::Canvas => "canvas",
    }
}

fn layout_from_sql(s: &str) -> Result<Layout> {
    match s {
        "flow" => Ok(Layout::Flow),
        "canvas" => Ok(Layout::Canvas),
        other => Err(StoreError::Codec {
            table: "pages",
            column: "layout",
            detail: format!("unknown layout {other:?}"),
        }),
    }
}

pub(crate) fn put_page(conn: &Connection, p: &Page) -> Result<()> {
    let style = serde_json::to_string(&p.style).map_err(codec("pages", "style"))?;
    let document = serde_json::to_string(&p.document).map_err(codec("pages", "document"))?;
    conn.execute(
        "INSERT INTO pages (band_id, id, arrangement_id, layout, design_width, design_height,
                            style, document, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (band_id, id) DO UPDATE SET
             arrangement_id = excluded.arrangement_id, layout = excluded.layout,
             design_width = excluded.design_width, design_height = excluded.design_height,
             style = excluded.style, document = excluded.document,
             updated_at = excluded.updated_at",
        params![
            p.band_id.to_string(),
            p.id.to_string(),
            p.arrangement_id.to_string(),
            layout_to_sql(p.layout),
            p.design.width,
            p.design.height,
            style,
            document,
            now_ms()
        ],
    )?;
    Ok(())
}

const PAGE_COLS: &str =
    "band_id, id, arrangement_id, layout, design_width, design_height, style, document";

type RawPage = (String, String, String, String, i64, i64, String, String);

fn page_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawPage> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
    ))
}

fn page_from_raw(raw: RawPage) -> Result<Page> {
    const T: &str = "pages";
    let (band_id, id, arrangement_id, layout, w, h, style, document) = raw;
    Ok(Page {
        id: parse(&id, T, "id")?,
        band_id: parse(&band_id, T, "band_id")?,
        arrangement_id: parse(&arrangement_id, T, "arrangement_id")?,
        layout: layout_from_sql(&layout)?,
        design: CanvasSize {
            width: u32_from_sql(w, T, "design_width")?,
            height: u32_from_sql(h, T, "design_height")?,
        },
        style: serde_json::from_str(&style).map_err(codec(T, "style"))?,
        document: serde_json::from_str(&document).map_err(codec(T, "document"))?,
    })
}

// ----- reader / writer -----------------------------------------------------------------------

impl Reader<'_> {
    /// A song of `band`.
    pub fn get_song(&self, band: BandId, id: SongId) -> Result<Option<Song>> {
        self.conn
            .query_row(
                &format!("SELECT {SONG_COLS} FROM songs WHERE band_id = ?1 AND id = ?2"),
                [band.to_string(), id.to_string()],
                song_from_row,
            )
            .optional()?
            .map(song_from_raw)
            .transpose()
    }

    /// All songs of `band`, ordered by ID.
    pub fn list_songs(&self, band: BandId) -> Result<Vec<Song>> {
        query_vec(
            self.conn,
            &format!("SELECT {SONG_COLS} FROM songs WHERE band_id = ?1 ORDER BY id"),
            [band.to_string()],
            song_from_row,
        )?
        .into_iter()
        .map(song_from_raw)
        .collect()
    }

    /// An arrangement of `band` with its ordered `page_ids`.
    pub fn get_arrangement(&self, band: BandId, id: ArrangementId) -> Result<Option<Arrangement>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {ARRANGEMENT_COLS} FROM arrangements WHERE band_id = ?1 AND id = ?2"
                ),
                [band.to_string(), id.to_string()],
                arrangement_from_row,
            )
            .optional()?
            .map(|raw| arrangement_from_raw(self.conn, raw))
            .transpose()
    }

    /// All arrangements of `band`, ordered by ID.
    pub fn list_arrangements(&self, band: BandId) -> Result<Vec<Arrangement>> {
        query_vec(
            self.conn,
            &format!("SELECT {ARRANGEMENT_COLS} FROM arrangements WHERE band_id = ?1 ORDER BY id"),
            [band.to_string()],
            arrangement_from_row,
        )?
        .into_iter()
        .map(|raw| arrangement_from_raw(self.conn, raw))
        .collect()
    }

    /// IDs of the arrangements of `song` in `band`, ordered by ID (empty if the song has none
    /// or does not exist).
    pub fn list_song_arrangement_ids(
        &self,
        band: BandId,
        song: SongId,
    ) -> Result<Vec<ArrangementId>> {
        query_vec(
            self.conn,
            "SELECT id FROM arrangements WHERE band_id = ?1 AND song_id = ?2 ORDER BY id",
            [band.to_string(), song.to_string()],
            |r| r.get::<_, String>(0),
        )?
        .iter()
        .map(|id| parse(id, "arrangements", "id"))
        .collect()
    }

    /// A page of `band`.
    pub fn get_page(&self, band: BandId, id: PageId) -> Result<Option<Page>> {
        self.conn
            .query_row(
                &format!("SELECT {PAGE_COLS} FROM pages WHERE band_id = ?1 AND id = ?2"),
                [band.to_string(), id.to_string()],
                page_from_row,
            )
            .optional()?
            .map(page_from_raw)
            .transpose()
    }

    /// All pages of `band`, ordered by ID (page order is in [`Arrangement::page_ids`]).
    pub fn list_pages(&self, band: BandId) -> Result<Vec<Page>> {
        query_vec(
            self.conn,
            &format!("SELECT {PAGE_COLS} FROM pages WHERE band_id = ?1 ORDER BY id"),
            [band.to_string()],
            page_from_row,
        )?
        .into_iter()
        .map(page_from_raw)
        .collect()
    }
}

impl Writer<'_> {
    /// Creates or replaces a song. Its default arrangement must exist (or be saved in the same
    /// write) and belong to the song; checked at commit.
    pub fn upsert_song(&self, band: BandId, song: &Song) -> Result<()> {
        check_band(band, song.band_id)?;
        validated(song.validate())?;
        put_song(self.conn, song)
    }

    /// Deletes a song together with its arrangements. Refused while a set uses the song or
    /// any of its arrangements still has pages, personal content or local page drafts (all
    /// named). Pages are deleted explicitly first ([`Writer::delete_page`]).
    pub fn delete_song(&self, band: BandId, id: SongId) -> Result<()> {
        let (b, s) = (band.to_string(), id.to_string());
        let record = RecordRef::new(RecordType::Song, id);
        if self.get_song(band, id)?.is_none() {
            return Err(StoreError::NotFound(record));
        }
        let mut dependents = refs(
            self.conn,
            RecordType::Set,
            "SELECT DISTINCT set_id FROM set_entries WHERE band_id = ?1 AND song_id = ?2
              ORDER BY set_id",
            [&b, &s],
        )?;
        for (kind, sql) in [
            (
                RecordType::Page,
                "SELECT p.id FROM pages p JOIN arrangements a
                     ON a.band_id = p.band_id AND a.id = p.arrangement_id
                  WHERE a.band_id = ?1 AND a.song_id = ?2 ORDER BY p.id",
            ),
            (
                RecordType::PersonalContent,
                "SELECT c.id FROM personal_contents c JOIN arrangements a
                     ON a.band_id = c.band_id AND a.id = c.arrangement_id
                  WHERE a.band_id = ?1 AND a.song_id = ?2 ORDER BY c.id",
            ),
            (
                RecordType::PageDraft,
                "SELECT d.page_id FROM page_drafts d JOIN arrangements a
                     ON a.band_id = d.band_id AND a.id = d.arrangement_id
                  WHERE a.band_id = ?1 AND a.song_id = ?2 ORDER BY d.page_id",
            ),
        ] {
            dependents.extend(refs(self.conn, kind, sql, [&b, &s])?);
        }
        refuse_if_referenced(record, dependents)?;
        self.conn.execute(
            "DELETE FROM arrangement_pages WHERE band_id = ?1 AND arrangement_id IN
                 (SELECT id FROM arrangements WHERE band_id = ?1 AND song_id = ?2)",
            [&b, &s],
        )?;
        self.conn.execute(
            "DELETE FROM arrangements WHERE band_id = ?1 AND song_id = ?2",
            [&b, &s],
        )?;
        self.conn
            .execute("DELETE FROM songs WHERE band_id = ?1 AND id = ?2", [&b, &s])?;
        Ok(())
    }

    /// Creates or replaces an arrangement and its page order. Every listed page must exist
    /// with this `arrangement_id` (or be saved in the same write; checked at commit); a page
    /// listed in another arrangement is refused ([`StoreError::Integrity`]). Dropping a page
    /// from `page_ids` while the page still exists fails at commit: delete or move the page.
    pub fn upsert_arrangement(&self, band: BandId, arrangement: &Arrangement) -> Result<()> {
        check_band(band, arrangement.band_id)?;
        validated(arrangement.validate())?;
        put_arrangement_row(self.conn, arrangement)?;
        clear_page_list(self.conn, band, arrangement.id)?;
        insert_page_list(self.conn, arrangement)
    }

    /// Deletes an arrangement without pages. Refused while it is its song's default
    /// arrangement, still has pages, or is used by a set entry, personal content or a local
    /// page draft (all named).
    pub fn delete_arrangement(&self, band: BandId, id: ArrangementId) -> Result<()> {
        let (b, a) = (band.to_string(), id.to_string());
        let record = RecordRef::new(RecordType::Arrangement, id);
        if self.get_arrangement(band, id)?.is_none() {
            return Err(StoreError::NotFound(record));
        }
        let mut dependents = Vec::new();
        for (kind, sql) in [
            (
                RecordType::Song,
                "SELECT id FROM songs WHERE band_id = ?1 AND default_arrangement_id = ?2",
            ),
            (
                RecordType::Page,
                "SELECT id FROM pages WHERE band_id = ?1 AND arrangement_id = ?2 ORDER BY id",
            ),
            (
                RecordType::Set,
                "SELECT DISTINCT set_id FROM set_entries
                  WHERE band_id = ?1 AND arrangement_id = ?2 ORDER BY set_id",
            ),
            (
                RecordType::PersonalContent,
                "SELECT id FROM personal_contents
                  WHERE band_id = ?1 AND arrangement_id = ?2 ORDER BY id",
            ),
            (
                RecordType::PageDraft,
                "SELECT page_id FROM page_drafts
                  WHERE band_id = ?1 AND arrangement_id = ?2 ORDER BY page_id",
            ),
        ] {
            dependents.extend(refs(self.conn, kind, sql, [&b, &a])?);
        }
        refuse_if_referenced(record, dependents)?;
        self.conn.execute(
            "DELETE FROM arrangement_pages WHERE band_id = ?1 AND arrangement_id = ?2",
            [&b, &a],
        )?;
        self.conn.execute(
            "DELETE FROM arrangements WHERE band_id = ?1 AND id = ?2",
            [&b, &a],
        )?;
        Ok(())
    }

    /// Creates or replaces a page. A new page must be listed by its arrangement in the same
    /// write ([`Writer::upsert_arrangement`]); checked at commit.
    pub fn upsert_page(&self, band: BandId, page: &Page) -> Result<()> {
        check_band(band, page.band_id)?;
        validated(page.validate())?;
        put_page(self.conn, page)
    }

    /// Deletes a page and removes it from its arrangement's page order. Personal content for
    /// the page is **kept** (it becomes unreferenced, ADR-0007) and a local draft of the page
    /// is kept as well (never lose edits).
    pub fn delete_page(&self, band: BandId, id: PageId) -> Result<()> {
        let (b, p) = (band.to_string(), id.to_string());
        if self.get_page(band, id)?.is_none() {
            return Err(StoreError::NotFound(RecordRef::new(RecordType::Page, id)));
        }
        self.conn.execute(
            "DELETE FROM arrangement_pages WHERE band_id = ?1 AND page_id = ?2",
            [&b, &p],
        )?;
        self.conn
            .execute("DELETE FROM pages WHERE band_id = ?1 AND id = ?2", [&b, &p])?;
        Ok(())
    }
}
