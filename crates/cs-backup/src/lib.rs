//! Centerstage portable backup bundle, format `cs-backup` version 1 (M1.7).
//!
//! A bundle is **one file**: an uncompressed POSIX (ustar) tar archive holding the band's
//! `cs-repo v1` file set as produced by [`cs_repo_format::export`]. It contains no SQLite file,
//! so it is independent of the local database schema version and can be restored by any app
//! that reads `cs-repo v1`.
//!
//! # Layout
//!
//! ```text
//! backup.json                 first entry, canonical JSON (see below)
//! repo/<cs-repo path>         one regular-file entry per listed file, sorted by path
//! ```
//!
//! `backup.json`:
//!
//! ```json
//! {
//!   "band_id": "<uuid>",
//!   "created_by": "centerstage-mk4/<version>",
//!   "files": [{ "path": "band.json", "sha256": "<64 hex>", "size": 123 }],
//!   "format": "cs-backup",
//!   "format_version": 1
//! }
//! ```
//!
//! `files` is sorted by path (UTF-8 byte order) and lists every `repo/` entry with its size and
//! SHA-256. The JSON is written with [`cs_repo_format::canonical::to_canonical_bytes`]. Tar
//! headers carry no timestamps or owners (mtime 0, uid/gid 0, mode 0644, empty user/group
//! names), so the same data gives byte-identical bundles on every OS.
//!
//! # Reading
//!
//! [`read_bundle`] verifies the whole bundle in memory before returning anything; any problem
//! rejects the whole bundle with a typed [`BackupError`]. Checked: `backup.json` present, first,
//! canonical, known format and version; every path safe (no `..`, absolute, drive, UNC,
//! backslash, colon, NUL or control characters); only regular-file entries; no duplicate paths
//! (also case-insensitively); listing and entries match exactly (no unlisted, no missing
//! entries; size and SHA-256 equal); limits ([`Limits`] and the per-file limits of
//! `cs-repo-format`); finally the file set is imported with [`cs_repo_format::import_files`]
//! and rejected if any issue blocks writing or names a file outside the layout.
//!
//! [`extract_to_dir`] restores into a **new or empty** directory only: it writes into a temp
//! sibling directory, re-imports it from disk, and renames it into place. A failed restore leaves
//! nothing behind. Replacing a live library from a bundle is an app-level decision for later.

mod create;
mod error;
mod extract;
mod read;

use cs_domain::id::BandId;

pub use create::{create_bundle, create_bundle_file};
pub use error::BackupError;
pub use extract::extract_to_dir;
pub use read::{Restored, read_bundle, read_bundle_with_limits};

/// Value of `backup.json`'s `format` field.
pub const FORMAT: &str = "cs-backup";
/// Bundle format version written by this crate and highest version it reads.
pub const FORMAT_VERSION: u32 = 1;
/// Name of the first entry.
pub const BACKUP_JSON: &str = "backup.json";
/// Prefix of the band repository entries.
pub const REPO_PREFIX: &str = "repo/";
/// `created_by` written into new bundles.
pub const CREATED_BY: &str = concat!("centerstage-mk4/", env!("CARGO_PKG_VERSION"));

/// Limits applied when reading a bundle (per-file limits come from
/// [`cs_repo_format::limits`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most listed files (default: `cs_repo_format::limits::MAX_ENTRIES`, 200 000).
    pub max_entries: usize,
    /// Largest sum of listed file sizes (default 4 GiB).
    pub max_total_bytes: u64,
    /// Largest `backup.json` (default 64 MiB; 200 000 entries need about 30 MB).
    pub max_backup_json_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_entries: cs_repo_format::limits::MAX_ENTRIES,
            max_total_bytes: 4 * 1024 * 1024 * 1024,
            max_backup_json_bytes: 64 * 1024 * 1024,
        }
    }
}

/// Facts about a bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleSummary {
    pub band_id: BandId,
    pub created_by: String,
    pub format_version: u32,
    /// Number of `repo/` files.
    pub file_count: usize,
    /// Sum of the `repo/` file sizes.
    pub total_bytes: u64,
}

/// Checks a bundle path (relative, `/`-separated). Returns the reason when unsafe.
pub(crate) fn unsafe_path_reason(path: &str) -> Option<&'static str> {
    if path.is_empty() {
        return Some("empty path");
    }
    if path.contains('\0') {
        return Some("NUL character");
    }
    if path.contains('\\') {
        return Some("backslash (Windows or UNC path)");
    }
    if path.contains(':') {
        return Some("colon (drive letter or alternate stream)");
    }
    if path.starts_with('/') {
        return Some("absolute path");
    }
    if path.chars().any(char::is_control) {
        return Some("control character");
    }
    for part in path.split('/') {
        match part {
            "" => return Some("empty path component"),
            "." | ".." => return Some("dot path component"),
            _ => {}
        }
    }
    None
}

/// Per-file size limit of a `repo/` path (the limits `cs-repo-format` applies on import).
pub(crate) fn file_limit(path: &str) -> u64 {
    use cs_repo_format::limits::{MAX_ASSET_BYTES, MAX_MANIFEST_BYTES, MAX_RECORD_BYTES};
    if path == "manifest.json" {
        MAX_MANIFEST_BYTES
    } else if path.starts_with("assets/") {
        MAX_ASSET_BYTES
    } else {
        MAX_RECORD_BYTES
    }
}

#[cfg(test)]
mod tests {
    use super::unsafe_path_reason;

    #[test]
    fn path_rules() {
        for ok in ["band.json", "pages/a/b.json", "assets/x.pdf"] {
            assert_eq!(unsafe_path_reason(ok), None, "{ok}");
        }
        for bad in [
            "",
            "../x",
            "a/../x",
            "./x",
            "/x",
            "//server/share",
            "\\\\server\\share",
            "C:/x",
            "a\\b",
            "a:b",
            "a\0b",
            "a//b",
            "a/",
            "a\nb",
        ] {
            assert!(unsafe_path_reason(bad).is_some(), "{bad:?}");
        }
    }
}
