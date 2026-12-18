//! Whole-library save and load (`BandLibrary`): import, export and snapshots.

use cs_domain::ValidationError;
use cs_domain::asset::DEFAULT_PDF_LIMIT_BYTES;
use cs_domain::id::{BandId, SongId};
use cs_domain::library::BandLibrary;
use rusqlite::OptionalExtension;

use super::band::{put_band, put_member};
use super::personal::{put_asset, put_personal};
use super::set::{put_set, put_show};
use super::song::{clear_page_list, insert_page_list, put_arrangement_row, put_page, put_song};
use super::{parse, query_vec};
use crate::error::{RecordRef, RecordType, Result, StoreError};
use crate::{Reader, Writer};

/// Collects `validate()` errors of one record, prefixing paths with `<collection>[<id>]`.
fn collect(
    errors: &mut Vec<ValidationError>,
    prefix: impl FnOnce() -> String,
    r: std::result::Result<(), Vec<ValidationError>>,
) {
    if let Err(errs) = r {
        let prefix = prefix();
        errors.extend(errs.into_iter().map(|e| ValidationError {
            path: format!("{prefix}.{}", e.path),
            kind: e.kind,
        }));
    }
}

fn validate_all(lib: &BandLibrary) -> Result<()> {
    let mut e = Vec::new();
    collect(&mut e, || "band".into(), lib.band.validate());
    for m in &lib.members {
        collect(&mut e, || format!("members[{}]", m.id), m.validate());
    }
    for s in &lib.songs {
        collect(&mut e, || format!("songs[{}]", s.id), s.validate());
    }
    for a in &lib.arrangements {
        collect(&mut e, || format!("arrangements[{}]", a.id), a.validate());
    }
    for p in &lib.pages {
        collect(&mut e, || format!("pages[{}]", p.id), p.validate());
    }
    for s in &lib.sets {
        collect(&mut e, || format!("sets[{}]", s.id), s.validate());
    }
    for s in &lib.shows {
        collect(&mut e, || format!("shows[{}]", s.id), s.validate());
    }
    for c in &lib.personal_contents {
        collect(
            &mut e,
            || format!("personal_contents[{}]", c.id),
            c.validate(),
        );
    }
    for a in &lib.assets {
        collect(
            &mut e,
            || format!("assets[{}]", a.hash),
            a.validate(DEFAULT_PDF_LIMIT_BYTES),
        );
    }
    if e.is_empty() {
        Ok(())
    } else {
        Err(StoreError::Validation(e))
    }
}

impl Reader<'_> {
    /// The complete band data of `band` in one consistent snapshot: every collection ordered
    /// by ID (assets by hash), ordered children (page order, set entries, show slots) as
    /// stored. Device-local data (band accounts, page drafts) is never included.
    pub fn load_library(&self, band: BandId) -> Result<BandLibrary> {
        let band_rec = self
            .get_band(band)?
            .ok_or_else(|| StoreError::NotFound(RecordRef::new(RecordType::Band, band)))?;
        Ok(BandLibrary {
            band: band_rec,
            members: self.list_members(band)?,
            songs: self.list_songs(band)?,
            arrangements: self.list_arrangements(band)?,
            pages: self.list_pages(band)?,
            sets: self.list_sets(band)?,
            shows: self.list_shows(band)?,
            personal_contents: self.list_personal_contents(band)?,
            assets: self.list_assets(band)?,
        })
    }
}

/// Record counts of one band, counted in SQL (no record is loaded).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RecordCounts {
    pub songs: usize,
    pub arrangements: usize,
    pub pages: usize,
    pub sets: usize,
    pub shows: usize,
    pub assets: usize,
}

fn to_count(n: i64) -> Result<usize> {
    usize::try_from(n).map_err(|_| StoreError::Codec {
        table: "count",
        column: "count",
        detail: format!("invalid count {n}"),
    })
}

impl Reader<'_> {
    /// Record counts of `band`; `Ok(None)` if the band does not exist. One statement, so the
    /// counts are consistent with each other.
    pub fn count_records(&self, band: BandId) -> Result<Option<RecordCounts>> {
        let raw = self
            .conn
            .query_row(
                "SELECT                    (SELECT COUNT(*) FROM songs WHERE band_id = ?1),                    (SELECT COUNT(*) FROM arrangements WHERE band_id = ?1),                    (SELECT COUNT(*) FROM pages WHERE band_id = ?1),                    (SELECT COUNT(*) FROM sets WHERE band_id = ?1),                    (SELECT COUNT(*) FROM shows WHERE band_id = ?1),                    (SELECT COUNT(*) FROM assets WHERE band_id = ?1)                  FROM bands WHERE id = ?1",
                [band.to_string()],
                |r| {
                    Ok([
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, i64>(5)?,
                    ])
                },
            )
            .optional()?;
        raw.map(|[songs, arrangements, pages, sets, shows, assets]| {
            Ok(RecordCounts {
                songs: to_count(songs)?,
                arrangements: to_count(arrangements)?,
                pages: to_count(pages)?,
                sets: to_count(sets)?,
                shows: to_count(shows)?,
                assets: to_count(assets)?,
            })
        })
        .transpose()
    }

    /// Number of arrangements per song of `band` (songs without arrangements are absent),
    /// ordered by song ID.
    pub fn arrangement_counts(&self, band: BandId) -> Result<Vec<(SongId, usize)>> {
        query_vec(
            self.conn,
            "SELECT song_id, COUNT(*) FROM arrangements WHERE band_id = ?1              GROUP BY song_id ORDER BY song_id",
            [band.to_string()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        )?
        .into_iter()
        .map(|(id, n)| Ok((parse(&id, "arrangements", "song_id")?, to_count(n)?)))
        .collect()
    }
}

impl Writer<'_> {
    /// Saves every record of `lib` (insert or replace) in this write.
    ///
    /// First every record is validated ([`StoreError::Validation`], paths prefixed with
    /// `<collection>[<id>]`) and the library must pass `validate_integrity()`
    /// ([`StoreError::Integrity`]); nothing is written if either fails. Records stored for the
    /// band but absent from `lib` are **not** deleted (deletion is always explicit); if that
    /// leaves the band inconsistent (e.g. a stored page no longer listed by its arrangement)
    /// the commit fails with [`StoreError::ForeignKeyViolation`].
    pub fn save_library(&self, lib: &BandLibrary) -> Result<()> {
        validate_all(lib)?;
        lib.validate_integrity().map_err(StoreError::Integrity)?;
        let band = lib.band.id;
        put_band(self.conn, &lib.band)?;
        for m in &lib.members {
            put_member(self.conn, m)?;
        }
        for s in &lib.songs {
            put_song(self.conn, s)?;
        }
        // Page lists in two phases so pages can move between arrangements.
        for a in &lib.arrangements {
            put_arrangement_row(self.conn, a)?;
            clear_page_list(self.conn, band, a.id)?;
        }
        for a in &lib.arrangements {
            insert_page_list(self.conn, a)?;
        }
        for p in &lib.pages {
            put_page(self.conn, p)?;
        }
        for s in &lib.sets {
            put_set(self.conn, s)?;
        }
        for s in &lib.shows {
            put_show(self.conn, s)?;
        }
        for c in &lib.personal_contents {
            put_personal(self.conn, c)?;
        }
        for a in &lib.assets {
            put_asset(self.conn, a)?;
        }
        Ok(())
    }
}
