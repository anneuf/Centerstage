//! Error type.

use std::fmt;
use std::io;
use std::path::PathBuf;

use cs_repo_format::{ExportError, ImportError, ImportIssue};

/// Every way creating, reading or extracting a bundle can fail. Reading errors reject the whole
/// bundle; nothing is written.
#[derive(Debug)]
pub enum BackupError {
    /// The band data cannot be exported (create).
    Export(ExportError),
    /// An asset's bytes are unavailable or do not match their hash/size (create).
    Asset { path: String, reason: String },
    /// I/O error, including a malformed tar archive.
    Io { context: String, source: io::Error },
    /// The archive has no entries.
    BackupJsonMissing,
    /// The first entry is not `backup.json`.
    BackupJsonNotFirst { found: String },
    /// `backup.json` is invalid, not canonical, or has invalid values.
    BackupJsonInvalid(String),
    /// `format` is not `cs-backup`.
    UnsupportedFormat(String),
    /// `format_version` is higher than this reader supports.
    UnsupportedVersion(u64),
    /// An unsafe path (traversal, absolute, drive/UNC, backslash, colon, NUL, ...).
    UnsafePath { path: String, reason: &'static str },
    /// A non-UTF-8 path.
    NonUtf8Path,
    /// Not a regular file (symlink, hard link, directory, device, FIFO, ...).
    NonRegularEntry { path: String },
    /// A path appears twice (exactly or case-insensitively).
    DuplicatePath { path: String },
    /// `files` is not sorted by path.
    UnsortedListing { path: String },
    /// An entry not listed in `backup.json`.
    UnlistedEntry { path: String },
    /// A listed file without entry.
    MissingEntry { path: String },
    /// Entry size differs from the listing.
    SizeMismatch {
        path: String,
        listed: u64,
        actual: u64,
    },
    /// Entry SHA-256 differs from the listing.
    HashMismatch { path: String },
    /// More listed files than allowed.
    TooManyEntries { limit: usize },
    /// Listed sizes add up to more than allowed.
    TotalTooLarge { limit: u64 },
    /// A file (or `backup.json`) is larger than its limit.
    FileTooLarge { path: String, size: u64, limit: u64 },
    /// The band repository cannot be imported at all.
    Import(ImportError),
    /// The band repository imports with issues that make it unsafe to restore (issues that
    /// block writing, files outside the layout, or a manifest needing a newer reader).
    ImportBlocked { issues: Vec<ImportIssue> },
    /// The restore target exists and is not an empty directory.
    TargetNotEmpty(PathBuf),
    /// The restore target or its parent is unusable (no name, parent missing, not a directory).
    TargetInvalid(PathBuf),
    /// The files written to disk did not import to the verified data (restore aborted).
    RestoreMismatch,
}

impl BackupError {
    pub(crate) fn io(context: impl Into<String>, source: io::Error) -> Self {
        Self::Io {
            context: context.into(),
            source,
        }
    }
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use BackupError as E;
        match self {
            E::Export(e) => write!(f, "cannot export the band data: {e}"),
            E::Asset { path, reason } => write!(f, "asset {path}: {reason}"),
            E::Io { context, source } => write!(f, "{context}: {source}"),
            E::BackupJsonMissing => write!(f, "not a backup bundle: the archive is empty"),
            E::BackupJsonNotFirst { found } => {
                write!(
                    f,
                    "not a backup bundle: first entry is {found:?}, not backup.json"
                )
            }
            E::BackupJsonInvalid(why) => write!(f, "backup.json is invalid: {why}"),
            E::UnsupportedFormat(fmt_name) => write!(f, "unknown bundle format {fmt_name:?}"),
            E::UnsupportedVersion(v) => write!(
                f,
                "bundle format version {v} needs a newer app (supported: {})",
                crate::FORMAT_VERSION
            ),
            E::UnsafePath { path, reason } => write!(f, "unsafe path {path:?}: {reason}"),
            E::NonUtf8Path => write!(f, "entry path is not UTF-8"),
            E::NonRegularEntry { path } => write!(f, "{path:?} is not a regular file"),
            E::DuplicatePath { path } => write!(f, "duplicate path {path:?}"),
            E::UnsortedListing { path } => write!(f, "backup.json files not sorted at {path:?}"),
            E::UnlistedEntry { path } => write!(f, "{path:?} is not listed in backup.json"),
            E::MissingEntry { path } => write!(f, "listed file {path:?} is missing"),
            E::SizeMismatch {
                path,
                listed,
                actual,
            } => write!(f, "{path:?}: size {actual}, listed {listed}"),
            E::HashMismatch { path } => write!(f, "{path:?}: SHA-256 does not match"),
            E::TooManyEntries { limit } => write!(f, "more than {limit} files"),
            E::TotalTooLarge { limit } => write!(f, "files larger than {limit} bytes in total"),
            E::FileTooLarge { path, size, limit } => {
                write!(f, "{path:?}: {size} bytes, limit {limit}")
            }
            E::Import(e) => write!(f, "band repository: {e}"),
            E::ImportBlocked { issues } => {
                write!(f, "band repository has {} blocking issue(s)", issues.len())?;
                for i in issues.iter().take(5) {
                    write!(f, "; {}: {}", i.path, i.kind)?;
                }
                Ok(())
            }
            E::TargetNotEmpty(p) => write!(f, "{} exists and is not empty", p.display()),
            E::TargetInvalid(p) => write!(f, "{} cannot be used as restore target", p.display()),
            E::RestoreMismatch => write!(f, "restored files do not match the bundle"),
        }
    }
}

impl std::error::Error for BackupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            BackupError::Export(e) => Some(e),
            BackupError::Io { source, .. } => Some(source),
            BackupError::Import(e) => Some(e),
            _ => None,
        }
    }
}
