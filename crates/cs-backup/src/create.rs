//! Writing bundles.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use cs_repo_format::canonical::to_canonical_bytes;
use cs_repo_format::{AssetFile, AssetSource, BandData, export, sha256_hex};
use serde_json::json;

use crate::{
    BACKUP_JSON, BackupError, BundleSummary, CREATED_BY, FORMAT, FORMAT_VERSION, REPO_PREFIX,
};

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A process-unique temp name next to `name`.
pub(crate) fn tmp_name(name: &str, kind: &str) -> String {
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(".{name}.{}-{n}.{kind}", std::process::id())
}

/// `true` if `file_name` is exactly a [`tmp_name`] of `name` and `kind`
/// (`.{name}.{digits}-{digits}.{kind}`).
pub(crate) fn is_tmp_name(file_name: &str, name: &str, kind: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    file_name
        .strip_prefix('.')
        .and_then(|s| s.strip_prefix(name))
        .and_then(|s| s.strip_prefix('.'))
        .and_then(|s| s.strip_suffix(kind))
        .and_then(|s| s.strip_suffix('.'))
        .and_then(|s| s.split_once('-'))
        .is_some_and(|(pid, n)| digits(pid) && digits(n))
}

/// Best effort: removes leftovers of an interrupted operation on the same target, i.e. entries
/// in `parent` named exactly [`tmp_name`]`(name, kind)`. Only regular files (`dirs == false`)
/// or only real directories (`dirs == true`) are removed; symlinks, junctions and anything
/// else are never touched or followed. Errors are ignored (a leftover is never read as data).
pub(crate) fn remove_stale(parent: &Path, name: &str, kind: &str, dirs: bool) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        if !file_name
            .to_str()
            .is_some_and(|f| is_tmp_name(f, name, kind))
        {
            continue;
        }
        let path = entry.path();
        // `symlink_metadata` does not follow links; on Windows, junctions report as symlinks.
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let ft = meta.file_type();
        if ft.is_symlink() {
            continue;
        }
        if dirs && ft.is_dir() {
            let _ = fs::remove_dir_all(&path);
        } else if !dirs && ft.is_file() {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Writes a bundle of `data` to `writer`. Asset bytes come from `assets` one at a time and are
/// checked against their hash and size. The writer is flushed, not synced.
pub fn create_bundle<W: Write>(
    data: &BandData,
    assets: &dyn AssetSource,
    writer: W,
) -> Result<BundleSummary, BackupError> {
    let files = export(data).map_err(BackupError::Export)?;
    let asset_by_path: BTreeMap<&str, &AssetFile> = files
        .assets()
        .iter()
        .map(|a| (a.path.as_str(), a))
        .collect();

    // path -> (size, sha256)
    let mut listing: BTreeMap<&str, (u64, String)> = BTreeMap::new();
    for (path, bytes) in files.files() {
        listing.insert(path, (bytes.len() as u64, sha256_hex(bytes)));
    }
    for (path, asset) in &asset_by_path {
        listing.insert(path, (asset.size_bytes, asset.hash.as_str().to_owned()));
    }
    let summary = BundleSummary {
        band_id: files.band_id(),
        created_by: CREATED_BY.to_owned(),
        format_version: FORMAT_VERSION,
        file_count: listing.len(),
        total_bytes: listing.values().map(|(size, _)| size).sum(),
    };
    let entries: Vec<_> = listing
        .iter()
        .map(|(path, (size, sha))| json!({"path": path, "size": size, "sha256": sha}))
        .collect();
    let backup_json = to_canonical_bytes(&json!({
        "format": FORMAT,
        "format_version": FORMAT_VERSION,
        "created_by": CREATED_BY,
        "band_id": summary.band_id.to_string(),
        "files": entries,
    }));

    let mut builder = tar::Builder::new(writer);
    append(&mut builder, BACKUP_JSON, &backup_json)?;
    for path in listing.keys() {
        let name = format!("{REPO_PREFIX}{path}");
        if let Some(bytes) = files.files().get(*path) {
            append(&mut builder, &name, bytes)?;
        } else if let Some(asset) = asset_by_path.get(path) {
            let bytes = assets.read_asset(asset).map_err(|e| BackupError::Asset {
                path: asset.path.clone(),
                reason: e.to_string(),
            })?;
            if bytes.len() as u64 != asset.size_bytes || sha256_hex(&bytes) != asset.hash.as_str() {
                return Err(BackupError::Asset {
                    path: asset.path.clone(),
                    reason: "bytes do not match the asset's hash and size".to_owned(),
                });
            }
            append(&mut builder, &name, &bytes)?;
        }
    }
    let mut writer = builder
        .into_inner()
        .map_err(|e| BackupError::io("finishing the bundle", e))?;
    writer
        .flush()
        .map_err(|e| BackupError::io("flushing the bundle", e))?;
    Ok(summary)
}

/// Appends one regular-file entry with fixed metadata (deterministic bytes).
fn append<W: Write>(
    builder: &mut tar::Builder<W>,
    path: &str,
    bytes: &[u8],
) -> Result<(), BackupError> {
    let mut header = tar::Header::new_ustar();
    header
        .set_path(path)
        .map_err(|e| BackupError::io(format!("tar header for {path}"), e))?;
    header.set_entry_type(tar::EntryType::Regular);
    header.set_size(bytes.len() as u64);
    header.set_mode(0o644);
    header.set_uid(0);
    header.set_gid(0);
    header.set_mtime(0);
    header.set_cksum();
    builder
        .append(&header, bytes)
        .map_err(|e| BackupError::io(format!("writing {path}"), e))
}

/// Writes a bundle to `path` atomically: temp file in the same directory, fsync, rename (and a
/// directory fsync on Unix). An existing file at `path` is replaced only on success.
///
/// Stale temp files of an earlier interrupted call for the same `path` (exactly this
/// function's temp-name pattern, regular files only) are removed first. Callers must not run
/// two operations on the same `path` concurrently: the second would remove the first's temp file.
pub fn create_bundle_file(
    data: &BandData,
    assets: &dyn AssetSource,
    path: &Path,
) -> Result<BundleSummary, BackupError> {
    let (parent, name) = split_target(path)?;
    remove_stale(&parent, &name, "cs-tmp", false);
    let tmp = parent.join(tmp_name(&name, "cs-tmp"));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| BackupError::io(format!("creating {}", tmp.display()), e))?;
    let result = (|| {
        let mut writer = BufWriter::new(file);
        let summary = create_bundle(data, assets, &mut writer)?;
        let file = writer
            .into_inner()
            .map_err(|e| BackupError::io("flushing the bundle", e.into_error()))?;
        file.sync_all()
            .map_err(|e| BackupError::io("syncing the bundle", e))?;
        drop(file);
        fs::rename(&tmp, path)
            .map_err(|e| BackupError::io(format!("renaming to {}", path.display()), e))?;
        Ok(summary)
    })();
    match result {
        Ok(summary) => {
            sync_dir(&parent)?;
            Ok(summary)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Parent directory (`.` for a bare name) and file name of a target path.
pub(crate) fn split_target(path: &Path) -> Result<(std::path::PathBuf, String), BackupError> {
    let invalid = || BackupError::TargetInvalid(path.to_path_buf());
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(invalid)?
        .to_owned();
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    if !fs::metadata(&parent).is_ok_and(|m| m.is_dir()) {
        return Err(invalid());
    }
    Ok((parent, name))
}

/// Makes a rename durable (Unix); Windows has no directory fsync.
pub(crate) fn sync_dir(dir: &Path) -> Result<(), BackupError> {
    #[cfg(unix)]
    {
        fs::File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(|e| BackupError::io(format!("syncing {}", dir.display()), e))?;
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{is_tmp_name, tmp_name};

    #[test]
    fn tmp_name_pattern_is_exact() {
        assert!(is_tmp_name(
            &tmp_name("a.csbackup", "cs-tmp"),
            "a.csbackup",
            "cs-tmp"
        ));
        assert!(is_tmp_name(
            ".a.csbackup.1-0.cs-tmp",
            "a.csbackup",
            "cs-tmp"
        ));
        for other in [
            ".a.csbackup.1-0.cs-tmp.x",
            "a.csbackup.1-0.cs-tmp",
            ".a.csbackup.1-0.cs-restore",
            ".a.csbackup.1-.cs-tmp",
            ".a.csbackup.-0.cs-tmp",
            ".a.csbackup.1-0-2.cs-tmp",
            ".a.csbackup.x-0.cs-tmp",
            ".a.csbackup.1.cs-tmp",
            ".b.a.csbackup.1-0.cs-tmp",
            ".A.CSBACKUP.1-0.cs-tmp",
        ] {
            assert!(!is_tmp_name(other, "a.csbackup", "cs-tmp"), "{other}");
        }
        // A temp file of target `a.csbackup` is not one of target `a`.
        assert!(!is_tmp_name(".a.csbackup.1-0.cs-tmp", "a", "cs-tmp"));
    }
}
