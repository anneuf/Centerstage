//! Band-scoped repositories: typed get/list on [`Reader`](crate::Reader), upsert/delete on
//! [`Writer`](crate::Writer).
//!
//! Conventions for every band-data function:
//! - It takes the [`BandId`] it is scoped to and filters every statement on it; records of
//!   other bands are never returned or modified. A record whose own `band_id` differs is
//!   rejected with [`StoreError::BandMismatch`].
//! - `upsert_*` validates with the record's `validate()` first ([`StoreError::Validation`],
//!   nothing written) and replaces the record including its ordered children (page order, set
//!   entries, show slots).
//! - `get_*` returns `Ok(None)` if the record does not exist in the band; `list_*` returns the
//!   band's records ordered by ID (asset: hash).
//! - `delete_*` returns [`StoreError::NotFound`] for a missing record and
//!   [`StoreError::StillReferenced`] (naming the dependents) instead of cascading.

mod band;
pub(crate) mod library;
mod personal;
mod set;
mod song;

use std::fmt;
use std::str::FromStr;

use cs_domain::ValidationError;
use cs_domain::id::BandId;
use cs_domain::key::{KeyNotation, MusicalKey};
use cs_domain::song::Bpm;
use rusqlite::Connection;

use crate::error::{RecordRef, Result, StoreError};

/// Maps a JSON (de)serialization error of `table.column` to [`StoreError::Codec`].
pub(crate) fn codec(
    table: &'static str,
    column: &'static str,
) -> impl Fn(serde_json::Error) -> StoreError {
    move |e| StoreError::Codec {
        table,
        column,
        detail: e.to_string(),
    }
}

/// Parses a stored text value with the type's canonical `FromStr`.
pub(crate) fn parse<T>(value: &str, table: &'static str, column: &'static str) -> Result<T>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    value.parse().map_err(|e: T::Err| StoreError::Codec {
        table,
        column,
        detail: e.to_string(),
    })
}

/// Optional variant of [`parse`].
pub(crate) fn parse_opt<T>(
    value: Option<&str>,
    table: &'static str,
    column: &'static str,
) -> Result<Option<T>>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    value.map(|v| parse(v, table, column)).transpose()
}

/// Keys are stored in their canonical English form (`F#m`, `Bb`), which `Display` produces.
pub(crate) fn key_to_sql(key: Option<MusicalKey>) -> Option<String> {
    key.map(|k| k.to_string())
}

pub(crate) fn key_from_sql(
    value: Option<&str>,
    table: &'static str,
    column: &'static str,
) -> Result<Option<MusicalKey>> {
    value
        .map(|v| {
            MusicalKey::parse(v, KeyNotation::English).map_err(|e| StoreError::Codec {
                table,
                column,
                detail: e.to_string(),
            })
        })
        .transpose()
}

/// Tempo is stored exactly as hundredths of a BPM.
pub(crate) fn bpm_to_sql(bpm: Option<Bpm>) -> Option<i64> {
    bpm.map(|b| i64::from(b.hundredths()))
}

pub(crate) fn bpm_from_sql(
    value: Option<i64>,
    table: &'static str,
    column: &'static str,
) -> Result<Option<Bpm>> {
    value
        .map(|v| {
            u32::try_from(v)
                .map_err(|e| e.to_string())
                .and_then(|h| Bpm::from_hundredths(h).map_err(|e| e.to_string()))
                .map_err(|detail| StoreError::Codec {
                    table,
                    column,
                    detail,
                })
        })
        .transpose()
}

/// Unsigned integer column → `u32`.
pub(crate) fn u32_from_sql(value: i64, table: &'static str, column: &'static str) -> Result<u32> {
    u32::try_from(value).map_err(|e| StoreError::Codec {
        table,
        column,
        detail: e.to_string(),
    })
}

/// `Err(BandMismatch)` unless the record belongs to the band the call is scoped to.
pub(crate) fn check_band(expected: BandId, found: BandId) -> Result<()> {
    if expected == found {
        Ok(())
    } else {
        Err(StoreError::BandMismatch { expected, found })
    }
}

/// Turns a `validate()` result into [`StoreError::Validation`].
pub(crate) fn validated(r: std::result::Result<(), Vec<ValidationError>>) -> Result<()> {
    r.map_err(StoreError::Validation)
}

/// `Err(StillReferenced)` if `dependents` is non-empty.
pub(crate) fn refuse_if_referenced(record: RecordRef, dependents: Vec<RecordRef>) -> Result<()> {
    if dependents.is_empty() {
        Ok(())
    } else {
        Err(StoreError::StillReferenced { record, dependents })
    }
}

/// Runs a query with parameters and maps every row with `f`; collects into a `Vec`.
pub(crate) fn query_vec<T, P, F>(conn: &Connection, sql: &str, params: P, f: F) -> Result<Vec<T>>
where
    P: rusqlite::Params,
    F: FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
{
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params, f)?;
    Ok(rows.collect::<rusqlite::Result<Vec<T>>>()?)
}

/// IDs (first column, as text) returned by a query, wrapped as [`RecordRef`]s of `kind`.
pub(crate) fn refs<P: rusqlite::Params>(
    conn: &Connection,
    kind: crate::RecordType,
    sql: &str,
    params: P,
) -> Result<Vec<RecordRef>> {
    Ok(query_vec(conn, sql, params, |r| r.get::<_, String>(0))?
        .into_iter()
        .map(|id| RecordRef { kind, id })
        .collect())
}
