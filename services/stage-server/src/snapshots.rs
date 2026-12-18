//! Show snapshot files: `<data_dir>/snapshots/<snapshot_id>.json`, written atomically
//! (temp + fsync + rename), verified with [`Snapshot::from_bytes`] and the file-name ID on
//! every read.

use std::fmt;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use cs_snapshot::{Snapshot, SnapshotError};
use cs_store::is_snapshot_id;

/// Suffix of temp files of an interrupted write (removed on start).
const TEMP_SUFFIX: &str = ".cs-tmp";

/// Why a snapshot file cannot be used.
#[derive(Debug)]
pub enum SnapshotFileError {
    /// The ID is not a snapshot ID (never turned into a path).
    InvalidId,
    Missing(PathBuf),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The bytes fail verification (malformed, hash mismatch, ...).
    Invalid {
        path: PathBuf,
        source: SnapshotError,
    },
    /// A valid snapshot, but not the one the file name promises.
    WrongId {
        path: PathBuf,
        found: String,
    },
}

impl fmt::Display for SnapshotFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId => f.write_str("not a snapshot ID"),
            Self::Missing(p) => write!(f, "snapshot file {} is missing", p.display()),
            Self::Io { path, source } => write!(f, "snapshot file {}: {source}", path.display()),
            Self::Invalid { path, source } => {
                write!(f, "snapshot file {} is invalid: {source}", path.display())
            }
            Self::WrongId { path, found } => write!(
                f,
                "snapshot file {} contains snapshot {found}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for SnapshotFileError {}

/// Path of snapshot `id` in `dir`; `None` for a string that is not a snapshot ID.
#[must_use]
pub fn path_for(dir: &Path, id: &str) -> Option<PathBuf> {
    is_snapshot_id(id).then(|| dir.join(format!("{id}.json")))
}

/// Reads and verifies snapshot `id` from `dir`.
pub fn read(dir: &Path, id: &str) -> Result<Snapshot, SnapshotFileError> {
    read_verified(dir, id).map(|(snap, _)| snap)
}

/// Reads snapshot `id` from `dir` and returns the file bytes after the same verification as
/// [`read`] (hash and file-name ID): what `GET /api/v1/snapshots/{id}` serves.
pub fn read_verified_bytes(dir: &Path, id: &str) -> Result<Vec<u8>, SnapshotFileError> {
    read_verified(dir, id).map(|(_, bytes)| bytes)
}

fn read_verified(dir: &Path, id: &str) -> Result<(Snapshot, Vec<u8>), SnapshotFileError> {
    let path = path_for(dir, id).ok_or(SnapshotFileError::InvalidId)?;
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(SnapshotFileError::Missing(path));
        }
        Err(source) => return Err(SnapshotFileError::Io { path, source }),
    };
    let snap = Snapshot::from_bytes(&bytes).map_err(|source| SnapshotFileError::Invalid {
        path: path.clone(),
        source,
    })?;
    if snap.id() != id {
        return Err(SnapshotFileError::WrongId {
            path,
            found: snap.id().to_owned(),
        });
    }
    Ok((snap, bytes))
}

/// Writes `snap` to `dir/<id>.json`: temp file in the same directory, fsync, rename over the
/// target, fsync of the directory (Unix). A crash leaves the old file or the new one, never a
/// torn one; leftover temp files are removed by [`remove_stale_temps`].
pub fn write(dir: &Path, snap: &Snapshot) -> Result<PathBuf, SnapshotFileError> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let path = path_for(dir, snap.id()).ok_or(SnapshotFileError::InvalidId)?;
    let tmp = dir.join(format!(
        ".{}.{}-{}{TEMP_SUFFIX}",
        snap.id(),
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let io = |source| SnapshotFileError::Io {
        path: path.clone(),
        source,
    };
    let result = (|| {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(&snap.to_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &path)?;
        sync_dir(dir)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(io)?;
    Ok(path)
}

/// Removes temp files of interrupted [`write`]s (exact name pattern only).
pub fn remove_stale_temps(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let is_temp = name
            .strip_prefix('.')
            .and_then(|n| n.strip_suffix(TEMP_SUFFIX))
            .and_then(|n| n.split_once('.'))
            .is_some_and(|(id, counters)| {
                is_snapshot_id(id)
                    && counters.split_once('-').is_some_and(|(a, b)| {
                        [a, b]
                            .iter()
                            .all(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
                    })
            });
        if is_temp && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn sync_dir(_dir: &Path) -> std::io::Result<()> {
    // Windows cannot open a directory to flush it; NTFS journals the rename (ADR-0010: the
    // stage box is Linux).
    Ok(())
}
