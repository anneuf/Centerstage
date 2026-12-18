//! Reading and verifying bundles.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use cs_domain::id::BandId;
use cs_repo_format::canonical::to_canonical_bytes;
use cs_repo_format::{ImportOutcome, IssueKind, import_files, sha256_hex};
use serde::Deserialize;
use serde_json::Value;

use crate::{
    BACKUP_JSON, BackupError, BundleSummary, FORMAT, FORMAT_VERSION, Limits, REPO_PREFIX,
    file_limit, unsafe_path_reason,
};

/// A fully verified bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub summary: BundleSummary,
    /// The `cs-repo v1` file set (repository-relative path → bytes).
    pub files: BTreeMap<String, Vec<u8>>,
    /// The imported band data (writable: no blocking issues).
    pub outcome: ImportOutcome,
}

#[derive(Deserialize)]
struct BackupJson {
    created_by: String,
    band_id: BandId,
    files: Vec<ListedFile>,
}

#[derive(Deserialize)]
struct ListedFile {
    path: String,
    size: u64,
    sha256: String,
}

/// Reads and fully verifies a bundle with the default [`Limits`].
pub fn read_bundle<R: Read>(reader: R) -> Result<Restored, BackupError> {
    read_bundle_with_limits(reader, &Limits::default())
}

/// Reads and fully verifies a bundle (see the crate documentation for every check). Holds the
/// file set in memory.
pub fn read_bundle_with_limits<R: Read>(
    reader: R,
    limits: &Limits,
) -> Result<Restored, BackupError> {
    let tar_err = |e| BackupError::io("reading the bundle", e);
    let mut archive = tar::Archive::new(reader);
    let mut entries = archive.entries().map_err(tar_err)?;

    let mut first = entries
        .next()
        .ok_or(BackupError::BackupJsonMissing)?
        .map_err(tar_err)?;
    let path = entry_path(&first)?;
    if path != BACKUP_JSON {
        return Err(BackupError::BackupJsonNotFirst { found: path });
    }
    check_regular(&first, &path)?;
    let bytes = read_entry(&mut first, &path, limits.max_backup_json_bytes)?;
    let (meta, listing) = parse_backup_json(&bytes, limits)?;

    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for entry in entries {
        let mut entry = entry.map_err(tar_err)?;
        let path = entry_path(&entry)?;
        if let Some(reason) = unsafe_path_reason(&path) {
            return Err(BackupError::UnsafePath { path, reason });
        }
        check_regular(&entry, &path)?;
        let Some((rel, (size, sha))) = path
            .strip_prefix(REPO_PREFIX)
            .and_then(|rel| listing.get_key_value(rel))
        else {
            return Err(BackupError::UnlistedEntry { path });
        };
        if files.contains_key(rel) {
            return Err(BackupError::DuplicatePath { path });
        }
        if entry.size() != *size {
            return Err(BackupError::SizeMismatch {
                path,
                listed: *size,
                actual: entry.size(),
            });
        }
        let bytes = read_entry(&mut entry, &path, *size)?;
        if bytes.len() as u64 != *size {
            return Err(BackupError::SizeMismatch {
                path,
                listed: *size,
                actual: bytes.len() as u64,
            });
        }
        if sha256_hex(&bytes) != *sha {
            return Err(BackupError::HashMismatch { path });
        }
        files.insert(rel.clone(), bytes);
    }
    if let Some(missing) = listing.keys().find(|p| !files.contains_key(*p)) {
        return Err(BackupError::MissingEntry {
            path: missing.clone(),
        });
    }

    let outcome = import_files(&files, Some(meta.band_id)).map_err(BackupError::Import)?;
    let rejected: Vec<_> = outcome
        .issues
        .iter()
        .filter(|i| {
            i.kind.blocks_writing()
                || matches!(
                    i.kind,
                    IssueKind::UnsafePath(_) | IssueKind::OutsideLayout | IssueKind::InvalidName
                )
        })
        .cloned()
        .collect();
    if !rejected.is_empty() || !outcome.manifest.is_writable() {
        return Err(BackupError::ImportBlocked { issues: rejected });
    }

    let summary = BundleSummary {
        band_id: meta.band_id,
        created_by: meta.created_by,
        format_version: FORMAT_VERSION,
        file_count: files.len(),
        total_bytes: listing.values().map(|(size, _)| size).sum(),
    };
    Ok(Restored {
        summary,
        files,
        outcome,
    })
}

type Listing = BTreeMap<String, (u64, String)>;

fn parse_backup_json(bytes: &[u8], limits: &Limits) -> Result<(BackupJson, Listing), BackupError> {
    let invalid = |why: String| BackupError::BackupJsonInvalid(why);
    let value: Value = serde_json::from_slice(bytes).map_err(|e| invalid(e.to_string()))?;
    let format = value
        .get("format")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("no \"format\"".to_owned()))?;
    if format != FORMAT {
        return Err(BackupError::UnsupportedFormat(format.to_owned()));
    }
    let version = value
        .get("format_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid("no \"format_version\"".to_owned()))?;
    if version > u64::from(FORMAT_VERSION) {
        return Err(BackupError::UnsupportedVersion(version));
    }
    if version == 0 {
        return Err(invalid("format_version 0".to_owned()));
    }
    // Canonical bytes only: also rejects duplicate keys (they would collapse) and padding.
    if to_canonical_bytes(&value) != bytes {
        return Err(invalid("not canonical JSON".to_owned()));
    }
    let meta: BackupJson = serde_json::from_value(value).map_err(|e| invalid(e.to_string()))?;
    if meta.files.len() > limits.max_entries {
        return Err(BackupError::TooManyEntries {
            limit: limits.max_entries,
        });
    }

    let mut listing = Listing::new();
    let mut folded = BTreeSet::new();
    let mut total: u64 = 0;
    let mut previous: Option<&str> = None;
    for f in &meta.files {
        let path = f.path.clone();
        if let Some(reason) = unsafe_path_reason(&path) {
            return Err(BackupError::UnsafePath { path, reason });
        }
        if listing.contains_key(&path) || !folded.insert(path.to_lowercase()) {
            return Err(BackupError::DuplicatePath { path });
        }
        if previous.is_some_and(|p| p >= f.path.as_str()) {
            return Err(BackupError::UnsortedListing { path });
        }
        previous = Some(&f.path);
        let limit = file_limit(&path);
        if f.size > limit {
            return Err(BackupError::FileTooLarge {
                path,
                size: f.size,
                limit,
            });
        }
        total = total.saturating_add(f.size);
        if total > limits.max_total_bytes {
            return Err(BackupError::TotalTooLarge {
                limit: limits.max_total_bytes,
            });
        }
        let hex_ok = f.sha256.len() == 64
            && f.sha256
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !hex_ok {
            return Err(invalid(format!(
                "{path}: sha256 is not 64 lowercase hex digits"
            )));
        }
        listing.insert(path, (f.size, f.sha256.clone()));
    }
    Ok((meta, listing))
}

fn entry_path<R: Read>(entry: &tar::Entry<'_, R>) -> Result<String, BackupError> {
    String::from_utf8(entry.path_bytes().into_owned()).map_err(|_| BackupError::NonUtf8Path)
}

fn check_regular<R: Read>(entry: &tar::Entry<'_, R>, path: &str) -> Result<(), BackupError> {
    if entry.header().entry_type() != tar::EntryType::Regular || entry.link_name_bytes().is_some() {
        return Err(BackupError::NonRegularEntry {
            path: path.to_owned(),
        });
    }
    Ok(())
}

/// Reads an entry, refusing more than `limit` bytes (header size checked first).
fn read_entry<R: Read>(
    entry: &mut tar::Entry<'_, R>,
    path: &str,
    limit: u64,
) -> Result<Vec<u8>, BackupError> {
    let too_large = |size| BackupError::FileTooLarge {
        path: path.to_owned(),
        size,
        limit,
    };
    if entry.size() > limit {
        return Err(too_large(entry.size()));
    }
    let mut buf = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
    entry
        .take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| BackupError::io(format!("reading {path}"), e))?;
    if buf.len() as u64 > limit {
        return Err(too_large(buf.len() as u64));
    }
    Ok(buf)
}
