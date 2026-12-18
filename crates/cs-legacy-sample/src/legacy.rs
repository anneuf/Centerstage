//! Read-only access to the **copy** of a legacy MK1.5 database.
//!
//! This is the only SQL outside `cs-store` (documented exception, see `NOTES.md`): fixed
//! `SELECT` statements against a byte copy opened with `mode=ro&immutable=1`. The original file
//! is never opened by SQLite.

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags};

/// Legacy tables that are read (`song`, `pages`, `show`, `sets`) or only counted.
pub const TABLES: [&str; 7] = [
    "song",
    "pages",
    "show",
    "sets",
    "running_show",
    "pointer",
    "current_show",
];

/// One `song` row.
#[derive(Debug, Clone)]
pub struct LegacySong {
    pub id: Option<i64>,
    pub name: Option<String>,
    pub artist: Option<String>,
    pub duration: Value,
    pub pitch: Option<String>,
    pub tempo: Value,
}

/// One `pages` row.
#[derive(Debug, Clone)]
pub struct LegacyPage {
    pub song: Option<i64>,
    pub page: Option<i64>,
    pub content: Option<String>,
}

/// One `show` row.
#[derive(Debug, Clone)]
pub struct LegacyShow {
    pub id: Option<i64>,
    pub label: Option<String>,
    pub finish: Option<String>,
}

/// One `sets` row (show, set number, position, song).
#[derive(Debug, Clone)]
pub struct LegacySetRow {
    pub show: Option<i64>,
    pub set: Option<i64>,
    pub position: Option<i64>,
    pub song: Option<i64>,
}

/// Everything read from the legacy copy, in `rowid` order.
#[derive(Debug, Clone, Default)]
pub struct LegacyData {
    pub songs: Vec<LegacySong>,
    pub pages: Vec<LegacyPage>,
    pub shows: Vec<LegacyShow>,
    pub sets: Vec<LegacySetRow>,
    /// Row count per present table of [`TABLES`].
    pub row_counts: BTreeMap<String, u64>,
    /// Tables of [`TABLES`] that do not exist in the file.
    pub missing_tables: Vec<String>,
}

/// Builds the read-only, immutable SQLite URI for `path`.
#[must_use]
pub fn readonly_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let raw = raw.strip_prefix(r"\\?\").unwrap_or(&raw).replace('\\', "/");
    let mut encoded = String::new();
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~' | b'/' | b':') {
            encoded.push(char::from(b));
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    let slash = if encoded.starts_with('/') { "" } else { "/" };
    format!("file://{slash}{encoded}?mode=ro&immutable=1")
}

/// Opens the copy at `path` read-only and reads all legacy rows.
pub fn read(path: &Path) -> rusqlite::Result<LegacyData> {
    let conn = Connection::open_with_flags(
        readonly_uri(path),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.pragma_update(None, "query_only", true)?;
    let mut data = LegacyData::default();
    for table in TABLES {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
            [table],
            |r| r.get(0),
        )?;
        if !exists {
            data.missing_tables.push(table.to_owned());
            continue;
        }
        // `table` is one of the fixed names above, never input.
        let n: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM \"{table}\""), [], |r| {
            r.get(0)
        })?;
        data.row_counts
            .insert(table.to_owned(), u64::try_from(n).unwrap_or(0));
    }
    let has = |t: &str| data.row_counts.contains_key(t);
    if has("song") {
        data.songs = rows(
            &conn,
            "SELECT idsong, name, artist, duration, pitch, tempo FROM song ORDER BY rowid",
            |r| {
                Ok(LegacySong {
                    id: int(r.get(0)?),
                    name: text(r.get(1)?),
                    artist: text(r.get(2)?),
                    duration: r.get(3)?,
                    pitch: text(r.get(4)?),
                    tempo: r.get(5)?,
                })
            },
        )?;
    }
    if has("pages") {
        data.pages = rows(
            &conn,
            "SELECT idsong, page, content FROM pages ORDER BY rowid",
            |r| {
                Ok(LegacyPage {
                    song: int(r.get(0)?),
                    page: int(r.get(1)?),
                    content: text(r.get(2)?),
                })
            },
        )?;
    }
    if has("show") {
        data.shows = rows(
            &conn,
            "SELECT idshow, label, finish FROM show ORDER BY rowid",
            |r| {
                Ok(LegacyShow {
                    id: int(r.get(0)?),
                    label: text(r.get(1)?),
                    finish: text(r.get(2)?),
                })
            },
        )?;
    }
    if has("sets") {
        data.sets = rows(
            &conn,
            "SELECT idshow, idset, position, song FROM sets ORDER BY rowid",
            |r| {
                Ok(LegacySetRow {
                    show: int(r.get(0)?),
                    set: int(r.get(1)?),
                    position: int(r.get(2)?),
                    song: int(r.get(3)?),
                })
            },
        )?;
    }
    Ok(data)
}

fn rows<T>(
    conn: &Connection,
    sql: &str,
    f: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> rusqlite::Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    stmt.query_map([], f)?.collect()
}

/// A value as text (numbers formatted, blobs as UTF-8 if valid).
#[must_use]
pub fn text(v: Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Integer(i) => Some(i.to_string()),
        Value::Real(f) => Some(f.to_string()),
        Value::Text(s) => Some(s),
        Value::Blob(b) => String::from_utf8(b).ok(),
    }
}

/// A value as integer (integral reals and numeric text accepted).
#[must_use]
pub fn int(v: Value) -> Option<i64> {
    match v {
        Value::Integer(i) => Some(i),
        #[allow(clippy::cast_possible_truncation)]
        Value::Real(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => Some(f as i64),
        Value::Text(s) => s.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_is_encoded() {
        assert_eq!(
            readonly_uri(Path::new(r"\\?\D:\a b\x#?.sqlite3")),
            "file:///D:/a%20b/x%23%3F.sqlite3?mode=ro&immutable=1"
        );
        assert_eq!(
            readonly_uri(Path::new("/tmp/x.sqlite3")),
            "file:///tmp/x.sqlite3?mode=ro&immutable=1"
        );
    }
}
