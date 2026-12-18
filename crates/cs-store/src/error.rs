//! The store's error type ([`StoreError`]) and the record references used in its messages.

use std::fmt;

use cs_domain::ValidationError;
use cs_domain::id::BandId;
use cs_domain::library::IntegrityError;

/// Result alias of this crate.
pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// Record types stored by this crate (band data and device-local data).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordType {
    Band,
    Member,
    Song,
    Arrangement,
    Page,
    Set,
    Show,
    PersonalContent,
    Asset,
    PageDraft,
    /// A device-local draft of personal content (schema v6).
    PersonalDraft,
    BandAccount,
    /// An entry of the device-local undo log (schema v3).
    UndoEntry,
}

impl fmt::Display for RecordType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RecordType::Band => "band",
            RecordType::Member => "member",
            RecordType::Song => "song",
            RecordType::Arrangement => "arrangement",
            RecordType::Page => "page",
            RecordType::Set => "set",
            RecordType::Show => "show",
            RecordType::PersonalContent => "personal content",
            RecordType::Asset => "asset",
            RecordType::PageDraft => "page draft",
            RecordType::PersonalDraft => "personal content draft",
            RecordType::BandAccount => "band account",
            RecordType::UndoEntry => "undo entry",
        })
    }
}

/// A record named in an error: its type and ID (asset: hash; draft: page ID).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RecordRef {
    pub kind: RecordType,
    pub id: String,
}

impl RecordRef {
    pub fn new(kind: RecordType, id: impl fmt::Display) -> Self {
        Self {
            kind,
            id: id.to_string(),
        }
    }
}

impl fmt::Display for RecordRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.kind, self.id)
    }
}

/// One row reported by `PRAGMA foreign_key_check` when a transaction is about to commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FkViolation {
    /// Child table holding the dangling reference.
    pub table: String,
    /// Key of the offending child row (e.g. its `id`), if it could be read.
    pub row: Option<String>,
    /// Parent table the reference should resolve in.
    pub parent: String,
}

impl fmt::Display for FkViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.row {
            Some(row) => write!(
                f,
                "{} {row} references a missing {} row",
                self.table, self.parent
            ),
            None => write!(
                f,
                "a {} row references a missing {} row",
                self.table, self.parent
            ),
        }
    }
}

/// Everything that can go wrong in the store.
#[derive(Debug)]
pub enum StoreError {
    /// SQLite reported an error (I/O, constraint other than a foreign key, busy, ...).
    Sqlite(rusqlite::Error),
    /// File system error outside SQLite (backup rename, directory sync).
    Io(std::io::Error),
    /// The record failed its `validate()`; nothing was written.
    Validation(Vec<ValidationError>),
    /// The library failed `BandLibrary::validate_integrity()`; nothing was written.
    Integrity(Vec<IntegrityError>),
    /// The record does not exist in the given band.
    NotFound(RecordRef),
    /// Delete refused: other records still reference this one (nothing is cascaded).
    StillReferenced {
        record: RecordRef,
        dependents: Vec<RecordRef>,
    },
    /// The record's `band_id` is not the band the call is scoped to.
    BandMismatch { expected: BandId, found: BandId },
    /// The transaction would leave dangling references (checked at commit; rolled back).
    ForeignKeyViolation(Vec<FkViolation>),
    /// The database was written by a newer build (`PRAGMA user_version` above this build's).
    NewerSchema { found: i64, supported: i64 },
    /// The file has `user_version` 0 but contains tables: not a database created by this store.
    NotAStoreDatabase,
    /// `PRAGMA quick_check` reported problems (the database file is damaged).
    IntegrityCheckFailed(Vec<String>),
    /// The database file exists but is empty (zero bytes). A store never leaves a new database
    /// as an empty file, so this means the library was lost (e.g. a file-system fault); it is
    /// not replaced. The caller decides (e.g. offer a restore from backup).
    EmptyDatabaseFile(std::path::PathBuf),
    /// The database file is missing but its journal (`-wal` / `-journal`) is present: the
    /// main file was lost, so no new store is created. Nothing is touched.
    MissingDatabaseFile { sidecar: std::path::PathBuf },
    /// A connection setting did not take effect (e.g. WAL not available on this file system).
    Setting { pragma: &'static str, found: String },
    /// A stored value could not be decoded (or a value could not be encoded) as JSON/text.
    Codec {
        table: &'static str,
        column: &'static str,
        detail: String,
    },
    /// The writer thread has stopped (store closing or writer start failed).
    WriterGone,
    /// A write closure panicked; its transaction was rolled back and the writer keeps running.
    WriterPanicked,
    /// `Store::write` was called from inside a write closure (it would wait for itself).
    NestedWrite,
    /// A live session to save is inconsistent (snapshot ID malformed, or present/absent
    /// although a show is not/is loaded).
    InvalidLiveSession(&'static str),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fn list<T: fmt::Display>(f: &mut fmt::Formatter<'_>, items: &[T]) -> fmt::Result {
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    f.write_str("; ")?;
                }
                write!(f, "{item}")?;
            }
            Ok(())
        }
        match self {
            StoreError::Sqlite(e) => write!(f, "SQLite error: {e}"),
            StoreError::InvalidLiveSession(why) => write!(f, "invalid live session: {why}"),
            StoreError::Io(e) => write!(f, "I/O error: {e}"),
            StoreError::Validation(errs) => {
                f.write_str("validation failed: ")?;
                list(f, errs)
            }
            StoreError::Integrity(errs) => {
                f.write_str("library integrity check failed: ")?;
                list(f, errs)
            }
            StoreError::NotFound(r) => write!(f, "{r} not found"),
            StoreError::StillReferenced { record, dependents } => {
                write!(f, "cannot delete {record}: still referenced by ")?;
                list(f, dependents)
            }
            StoreError::BandMismatch { expected, found } => {
                write!(
                    f,
                    "record belongs to band {found}, call is scoped to {expected}"
                )
            }
            StoreError::ForeignKeyViolation(v) => {
                f.write_str("dangling reference(s), transaction rolled back: ")?;
                list(f, v)
            }
            StoreError::NewerSchema { found, supported } => write!(
                f,
                "database schema version {found} is newer than this build supports \
                 ({supported}); refusing to open it (update the app)"
            ),
            StoreError::NotAStoreDatabase => f.write_str(
                "the file contains tables but no store schema version; refusing to open it",
            ),
            StoreError::IntegrityCheckFailed(msgs) => {
                f.write_str("database integrity check failed: ")?;
                list(f, msgs)
            }
            StoreError::EmptyDatabaseFile(path) => write!(
                f,
                "the database file {} is empty (0 bytes); refusing to open or replace it \
                 (restore from a backup)",
                path.display()
            ),
            StoreError::MissingDatabaseFile { sidecar } => write!(
                f,
                "the database file is missing but its journal {} exists; refusing to create a \
                 new database (restore from a backup)",
                sidecar.display()
            ),
            StoreError::Setting { pragma, found } => {
                write!(f, "PRAGMA {pragma} did not take effect (got {found:?})")
            }
            StoreError::Codec {
                table,
                column,
                detail,
            } => write!(f, "cannot convert {table}.{column}: {detail}"),
            StoreError::WriterGone => f.write_str("the store's writer thread has stopped"),
            StoreError::WriterPanicked => {
                f.write_str("a write operation panicked; its transaction was rolled back")
            }
            StoreError::NestedWrite => f.write_str(
                "Store::write called inside a write closure; use the Writer passed to it",
            ),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StoreError::Sqlite(e) => Some(e),
            StoreError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Sqlite(e)
    }
}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        StoreError::Io(e)
    }
}
