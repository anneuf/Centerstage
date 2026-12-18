//! Restoring a bundle into a new directory.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use cs_repo_format::import_dir;

use crate::create::{remove_stale, split_target, sync_dir, tmp_name};
use crate::{BackupError, BundleSummary, read_bundle};

/// Verifies the bundle completely ([`read_bundle`]), then restores the band repository into
/// `target`, which must not exist or be an empty directory. Files are written into a temp
/// sibling directory, synced, re-imported from disk and compared with the verified data, then
/// the directory is renamed to `target`. On any failure the temp directory is removed and
/// `target` is untouched. Existing user data is never modified.
///
/// Stale restore directories of an earlier interrupted call for the same `target` (exactly
/// this function's temp-name pattern, real directories only, never symlinks or junctions) are
/// removed first. Callers must not run two operations on the same `target` concurrently: the
/// second would remove the first's temp directory.
pub fn extract_to_dir<R: Read>(reader: R, target: &Path) -> Result<BundleSummary, BackupError> {
    check_target(target)?;
    let (parent, name) = split_target(target)?;
    remove_stale(&parent, &name, "cs-restore", true);
    let restored = read_bundle(reader)?;

    let tmp = parent.join(tmp_name(&name, "cs-restore"));
    fs::create_dir(&tmp).map_err(|e| BackupError::io(format!("creating {}", tmp.display()), e))?;
    let result = (|| {
        write_files(&tmp, &restored.files)?;
        let reread =
            import_dir(&tmp, Some(restored.summary.band_id)).map_err(BackupError::Import)?;
        if reread.data != restored.outcome.data || reread.assets != restored.outcome.assets {
            return Err(BackupError::RestoreMismatch);
        }
        check_target(target)?;
        if fs::symlink_metadata(target).is_ok() {
            fs::remove_dir(target)
                .map_err(|e| BackupError::io(format!("replacing {}", target.display()), e))?;
        }
        fs::rename(&tmp, target)
            .map_err(|e| BackupError::io(format!("renaming to {}", target.display()), e))
    })();
    match result {
        Ok(()) => {
            sync_dir(&parent)?;
            Ok(restored.summary)
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&tmp);
            Err(e)
        }
    }
}

/// `target` must be missing or an empty real directory.
fn check_target(target: &Path) -> Result<(), BackupError> {
    match fs::symlink_metadata(target) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(BackupError::io(format!("checking {}", target.display()), e)),
        Ok(m) if !m.is_dir() => Err(BackupError::TargetInvalid(target.to_path_buf())),
        Ok(_) => {
            let mut entries = fs::read_dir(target)
                .map_err(|e| BackupError::io(format!("listing {}", target.display()), e))?;
            if entries.next().is_some() {
                Err(BackupError::TargetNotEmpty(target.to_path_buf()))
            } else {
                Ok(())
            }
        }
    }
}

/// Writes every file (paths already verified safe and inside the layout), fsyncs files and,
/// on Unix, the created directories.
fn write_files(
    root: &Path,
    files: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<(), BackupError> {
    let mut dirs: BTreeSet<PathBuf> = BTreeSet::new();
    dirs.insert(root.to_path_buf());
    for (rel, bytes) in files {
        let mut path = root.to_path_buf();
        path.extend(rel.split('/'));
        let io_err = |e| BackupError::io(format!("writing {}", path.display()), e);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(io_err)?;
            let mut d = dir.to_path_buf();
            while d.starts_with(root) && dirs.insert(d.clone()) {
                if !d.pop() {
                    break;
                }
            }
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io_err)?;
        file.write_all(bytes).map_err(io_err)?;
        file.sync_all().map_err(io_err)?;
    }
    for dir in dirs.iter().rev() {
        sync_dir(dir)?;
    }
    Ok(())
}
