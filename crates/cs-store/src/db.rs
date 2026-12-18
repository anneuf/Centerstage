//! Connection setup (ADR-0010 PRAGMAs), integrity check, online backup and the commit helper
//! that turns deferred foreign key failures into a readable error.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::backup::{Backup, StepResult};
use rusqlite::{Connection, OpenFlags};

use crate::error::{FkViolation, Result, StoreError};

/// How long a connection waits for a lock before failing with `SQLITE_BUSY`.
pub const BUSY_TIMEOUT: Duration = Duration::from_millis(5000);
/// Upper bound for the WAL file size kept after a checkpoint (`PRAGMA journal_size_limit`).
pub const JOURNAL_SIZE_LIMIT_BYTES: i64 = 64 * 1024 * 1024;

/// `PRAGMA synchronous` value for FULL.
const SYNCHRONOUS_FULL: i64 = 2;

/// The effective settings of a connection, as reported by SQLite (diagnostics and tests).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionSettings {
    /// `wal` for every store connection.
    pub journal_mode: String,
    /// `2` = FULL.
    pub synchronous: i64,
    pub foreign_keys: bool,
    pub busy_timeout_ms: i64,
    pub journal_size_limit_bytes: i64,
    /// `PRAGMA user_version` (schema version).
    pub user_version: i64,
}

/// Opens the read-write connection (creating the file) and applies the ADR-0010 settings.
pub(crate) fn open_write(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    // `journal_mode` returns the resulting mode: verify WAL really applied (it is refused e.g.
    // on some network file systems).
    let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    if !mode.eq_ignore_ascii_case("wal") {
        return Err(StoreError::Setting {
            pragma: "journal_mode",
            found: mode,
        });
    }
    apply_common(&conn)?;
    Ok(conn)
}

/// Opens a read-only connection to an existing store database.
pub(crate) fn open_read(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.busy_timeout(BUSY_TIMEOUT)?;
    apply_common(&conn)?;
    Ok(conn)
}

/// Settings shared by write and read connections, verified after setting.
fn apply_common(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON;")?;
    conn.query_row(
        &format!("PRAGMA journal_size_limit = {JOURNAL_SIZE_LIMIT_BYTES}"),
        [],
        |r| r.get::<_, i64>(0),
    )?;
    let s = settings(conn)?;
    if s.synchronous != SYNCHRONOUS_FULL {
        return Err(StoreError::Setting {
            pragma: "synchronous",
            found: s.synchronous.to_string(),
        });
    }
    if !s.foreign_keys {
        return Err(StoreError::Setting {
            pragma: "foreign_keys",
            found: "0".into(),
        });
    }
    Ok(())
}

/// Reads the effective connection settings.
pub(crate) fn settings(conn: &Connection) -> Result<ConnectionSettings> {
    let int = |pragma: &str| -> Result<i64> {
        Ok(conn.query_row(&format!("PRAGMA {pragma}"), [], |r| r.get(0))?)
    };
    Ok(ConnectionSettings {
        journal_mode: conn.query_row("PRAGMA journal_mode", [], |r| r.get(0))?,
        synchronous: int("synchronous")?,
        foreign_keys: int("foreign_keys")? == 1,
        busy_timeout_ms: int("busy_timeout")?,
        journal_size_limit_bytes: int("journal_size_limit")?,
        user_version: int("user_version")?,
    })
}

/// `PRAGMA quick_check`: `Ok` if SQLite reports `ok`, otherwise every reported problem.
pub(crate) fn quick_check(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("PRAGMA quick_check")?;
    let msgs = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if msgs.len() == 1 && msgs[0] == "ok" {
        Ok(())
    } else {
        Err(StoreError::IntegrityCheckFailed(msgs))
    }
}

/// Like [`quick_check`], but also maps "file is damaged / not a database" errors raised while
/// checking to [`StoreError::IntegrityCheckFailed`].
pub(crate) fn quick_check_mapped(conn: &Connection) -> Result<()> {
    match quick_check(conn) {
        Err(StoreError::Sqlite(e)) if is_corruption(&e) => {
            Err(StoreError::IntegrityCheckFailed(vec![e.to_string()]))
        }
        other => other,
    }
}

/// `true` for `SQLITE_CORRUPT` / `SQLITE_NOTADB`.
pub(crate) fn is_corruption(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
    )
}

/// Current time as UTC milliseconds since the Unix epoch (store-managed timestamps).
pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// Copies the database behind `src` to `dest` with SQLite's online backup API.
///
/// Crash-safe: the copy is written to `<dest>.tmp`, switched to a self-contained rollback
/// journal file (`journal_mode=DELETE`, no `-wal` sidecar), closed (SQLite syncs it) and then
/// renamed to `dest` (on Unix the directory is synced as well). Refuses to overwrite an existing
/// `dest`. Concurrent writes are not blocked (WAL); the copy is one consistent snapshot because
/// all pages are copied in a single step.
pub(crate) fn backup(src: &Connection, dest: &Path) -> Result<()> {
    if dest.exists() {
        return Err(StoreError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("backup target {} already exists", dest.display()),
        )));
    }
    let tmp = sibling(dest, ".tmp");
    remove_if_exists(&tmp)?;
    {
        let mut dst = Connection::open(&tmp)?;
        {
            let b = Backup::new(src, &mut dst)?;
            let mut busy_retries = 0;
            loop {
                match b.step(-1)? {
                    StepResult::Done => break,
                    StepResult::More => {}
                    StepResult::Busy | StepResult::Locked => {
                        busy_retries += 1;
                        if busy_retries > 50 {
                            return Err(StoreError::Sqlite(rusqlite::Error::SqliteFailure(
                                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
                                Some("backup source stayed busy".into()),
                            )));
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    // `StepResult` is non-exhaustive.
                    _ => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        }
        dst.query_row("PRAGMA journal_mode = DELETE", [], |r| {
            r.get::<_, String>(0)
        })?;
        dst.close().map_err(|(_, e)| e)?;
    }
    std::fs::rename(&tmp, dest)?;
    sync_parent_dir(dest)?;
    Ok(())
}

/// `<path><suffix>` (suffix appended to the file name).
pub(crate) fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Kind suffix of the temp file a new database is created in.
const NEW_DB_KIND: &str = "cs-new";
/// SQLite sidecar suffixes of a database file.
const SIDECARS: [&str; 3] = ["-wal", "-shm", "-journal"];

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A process-unique temp sibling for creating a new database at `path`:
/// `.{name}.{pid}-{n}.cs-new` in the same directory.
pub(crate) fn new_db_tmp_path(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().and_then(|n| n.to_str()).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("database path {} has no UTF-8 file name", path.display()),
        )
    })?;
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    Ok(path.with_file_name(format!(".{name}.{}-{n}.{NEW_DB_KIND}", std::process::id())))
}

/// `true` if `file_name` is exactly a [`new_db_tmp_path`] name of `name`, optionally with a
/// SQLite sidecar suffix.
fn is_new_db_tmp_name(file_name: &str, name: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let base = SIDECARS
        .iter()
        .find_map(|sc| file_name.strip_suffix(sc))
        .unwrap_or(file_name);
    base.strip_prefix('.')
        .and_then(|s| s.strip_prefix(name))
        .and_then(|s| s.strip_prefix('.'))
        .and_then(|s| s.strip_suffix(NEW_DB_KIND))
        .and_then(|s| s.strip_suffix('.'))
        .and_then(|s| s.split_once('-'))
        .is_some_and(|(pid, n)| digits(pid) && digits(n))
}

/// Best effort: removes leftovers of an interrupted database creation at `path` (regular files
/// named exactly like [`new_db_tmp_path`] for this file name, and their sidecars). Symlinks and
/// everything else are never touched. Errors are ignored: a leftover is never opened as data.
pub(crate) fn remove_stale_new_db(path: &Path) {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_str()
            .is_some_and(|f| is_new_db_tmp_name(f, name))
        {
            continue;
        }
        let p = entry.path();
        if std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_file()) {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Removes `path` and its SQLite sidecars (best effort; used for the creation temp file).
pub(crate) fn remove_db_files(path: &Path) {
    let _ = std::fs::remove_file(path);
    for sc in SIDECARS {
        let _ = std::fs::remove_file(sibling(path, sc));
    }
}

/// The first existing `-wal` / `-journal` sidecar of `path` (they may hold committed data).
pub(crate) fn existing_journal(path: &Path) -> Option<PathBuf> {
    ["-wal", "-journal"]
        .into_iter()
        .map(|sc| sibling(path, sc))
        .find(|p| std::fs::symlink_metadata(p).is_ok())
}

fn remove_if_exists(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(unix)]
pub(crate) fn sync_parent_dir(path: &Path) -> Result<()> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::File::open(dir)?.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
pub(crate) fn sync_parent_dir(_path: &Path) -> Result<()> {
    // Windows: no directory fsync with std; NTFS journals the rename. Rename durability on
    // power loss is not proven on Windows (ADR-0010) – relevant to the desktop only.
    Ok(())
}

/// Opens a transaction that takes the write lock immediately.
pub(crate) fn begin_immediate(conn: &Connection) -> Result<()> {
    conn.execute_batch("BEGIN IMMEDIATE")?;
    Ok(())
}

/// Rolls back if a transaction is open (best effort; used on error paths).
pub(crate) fn rollback(conn: &Connection) {
    if !conn.is_autocommit() {
        let _ = conn.execute_batch("ROLLBACK");
    }
}

/// Commits. If the commit fails because of deferred foreign keys, the transaction is still open
/// (SQLite keeps it open in that case): the violations are read with `foreign_key_check`, the
/// transaction is rolled back and [`StoreError::ForeignKeyViolation`] is returned.
pub(crate) fn commit(conn: &Connection) -> Result<()> {
    match conn.execute_batch("COMMIT") {
        Ok(()) => Ok(()),
        Err(e) if e.extended_code() == Some(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY) => {
            let violations = if conn.is_autocommit() {
                Vec::new()
            } else {
                foreign_key_violations(conn).unwrap_or_default()
            };
            rollback(conn);
            Err(StoreError::ForeignKeyViolation(violations))
        }
        Err(e) => {
            rollback(conn);
            Err(e.into())
        }
    }
}

/// All rows of `PRAGMA foreign_key_check`, with the child row's key where known.
pub(crate) fn foreign_key_violations(conn: &Connection) -> Result<Vec<FkViolation>> {
    let mut stmt = conn.prepare("SELECT \"table\", rowid, parent FROM pragma_foreign_key_check")?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for (table, rowid, parent) in rows {
        let row = match (crate::schema::row_key_column(&table), rowid) {
            (Some(col), Some(rowid)) => conn
                .query_row(
                    &format!("SELECT {col} FROM {table} WHERE rowid = ?1"),
                    [rowid],
                    |r| r.get::<_, String>(0),
                )
                .ok(),
            _ => None,
        };
        out.push(FkViolation { table, row, parent });
    }
    Ok(out)
}

/// Extension used only to keep `rusqlite::Error` inspection in one place.
trait ExtendedCode {
    fn extended_code(&self) -> Option<i32>;
}

impl ExtendedCode for rusqlite::Error {
    fn extended_code(&self) -> Option<i32> {
        match self {
            rusqlite::Error::SqliteFailure(e, _) => Some(e.extended_code),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_new_db_tmp_name;

    #[test]
    fn new_db_tmp_name_pattern_is_exact() {
        for ok in [
            ".lib.sqlite3.12-0.cs-new",
            ".lib.sqlite3.12-0.cs-new-wal",
            ".lib.sqlite3.12-0.cs-new-shm",
            ".lib.sqlite3.12-0.cs-new-journal",
        ] {
            assert!(is_new_db_tmp_name(ok, "lib.sqlite3"), "{ok}");
        }
        for other in [
            "lib.sqlite3",
            "lib.sqlite3-wal",
            ".lib.sqlite3.12-0.cs-new.x",
            ".lib.sqlite3.12-0.cs-new-wal-shm",
            ".lib.sqlite3.12.cs-new",
            ".lib.sqlite3.a-0.cs-new",
            ".lib.sqlite3.12-0.cs-tmp",
            ".x.lib.sqlite3.12-0.cs-new",
            "lib.sqlite3.12-0.cs-new",
        ] {
            assert!(!is_new_db_tmp_name(other, "lib.sqlite3"), "{other}");
        }
        assert!(!is_new_db_tmp_name(".lib.sqlite3.12-0.cs-new", "lib"));
    }
}
