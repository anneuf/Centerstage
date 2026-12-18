//! Content-addressed asset byte store (M2.9; shared by the stage server and the desktop since
//! M3.2a).
//!
//! - **Location** ([`stage_dir`], [`band_dir`]): the stage box keeps one store
//!   (`<data_dir>/assets/<sha256>`, one band per box); the desktop library keeps one per band
//!   (`<data_dir>/bands/<band_id>/assets/<sha256>`, ADR-0005, ADR-0014: no band reads another
//!   band's files). The functions below take the store directory.
//! - **Content-addressed:** the file name is the SHA-256 of the bytes (64 lowercase hex, no
//!   extension); the MIME type and the size live in the DB (`cs-store` `assets` table,
//!   band-scoped). A name is only ever built from a validated [`AssetHash`], so a request can
//!   never name a path outside the store.
//! - **Atomic writes** like the snapshot files (ADR-0010): temp file `.<hash>.<pid>-<n>.cs-tmp`
//!   in the same directory, bytes hashed while copied, fsync, rename, directory fsync (Unix). A
//!   crash leaves no file or the complete file, never a torn one; temps are removed by
//!   [`remove_stale_temps`].
//! - **Verified on every read** ([`open_verified`]): size and SHA-256 must match before the
//!   bytes are served; [`stream_verified`] hashes again while streaming and holds back the last
//!   chunk until the hash is confirmed, so a file changed between the two passes never reaches
//!   a client as a complete response.
//! - Limit: [`MAX_ASSET_BYTES`] (50 MiB, the band repository's asset limit) per file.
//! - Immutable: a stored file is never modified; a file that fails verification is replaced
//!   by a verified copy on the next import (never deleted otherwise).

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use cs_domain::asset::AssetHash;
use cs_domain::id::BandId;
use sha2::{Digest, Sha256};

/// Largest asset file accepted or served: the band repository limit (50 MiB, ADR-0007).
pub const MAX_ASSET_BYTES: u64 = cs_repo_format::limits::MAX_ASSET_BYTES;

/// Chunk size for hashing, copying and streaming (bounds memory per request).
pub const CHUNK_BYTES: usize = 64 * 1024;

/// Suffix of temp files of an interrupted write.
const TEMP_SUFFIX: &str = ".cs-tmp";

/// Name of the asset folder.
pub const ASSETS_FOLDER: &str = "assets";

/// The stage box's asset store: `<data_dir>/assets`.
#[must_use]
pub fn stage_dir(data_dir: &Path) -> PathBuf {
    data_dir.join(ASSETS_FOLDER)
}

/// The desktop library's asset store of `band`: `<data_dir>/bands/<band_id>/assets`.
#[must_use]
pub fn band_dir(data_dir: &Path, band: BandId) -> PathBuf {
    data_dir
        .join("bands")
        .join(band.to_string())
        .join(ASSETS_FOLDER)
}

/// Why an asset file cannot be used.
#[derive(Debug)]
pub enum AssetFileError {
    Missing(PathBuf),
    Io {
        path: PathBuf,
        source: io::Error,
    },
    /// The bytes are not the ones the name (and the metadata) promise.
    Mismatch {
        path: PathBuf,
        expected_size: u64,
        /// `None`: larger than [`MAX_ASSET_BYTES`] or than the expected size (not hashed
        /// further).
        found: Option<(String, u64)>,
    },
}

impl fmt::Display for AssetFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(p) => write!(f, "asset file {} is missing", p.display()),
            Self::Io { path, source } => write!(f, "asset file {}: {source}", path.display()),
            Self::Mismatch {
                path,
                expected_size,
                found: Some((hash, size)),
            } => write!(
                f,
                "asset file {} has {size} bytes with hash {hash}, expected {expected_size} bytes \
                 with the hash in its name",
                path.display()
            ),
            Self::Mismatch {
                path,
                expected_size,
                found: None,
            } => write!(
                f,
                "asset file {} is larger than expected ({expected_size} bytes, limit \
                 {MAX_ASSET_BYTES})",
                path.display()
            ),
        }
    }
}

impl std::error::Error for AssetFileError {}

/// Path of asset `hash` in `dir`.
#[must_use]
pub fn path_for(dir: &Path, hash: &AssetHash) -> PathBuf {
    dir.join(hash.as_str())
}

fn hex(digest: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(digest.len() * 2);
    for b in digest {
        s.push(char::from(HEX[usize::from(b >> 4)]));
        s.push(char::from(HEX[usize::from(b & 0xf)]));
    }
    s
}

/// Reads at most `limit` bytes of `reader` in chunks, hashing them and passing every chunk to
/// `sink`. `Ok(None)`: the stream is longer than `limit` (stopped there).
fn hash_stream(
    reader: impl Read,
    limit: u64,
    mut sink: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<Option<(String, u64)>> {
    let mut reader = reader.take(limit.saturating_add(1));
    let mut hasher = Sha256::new();
    let mut buf = vec![0_u8; CHUNK_BYTES];
    let mut size: u64 = 0;
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        size += n as u64;
        if size > limit {
            return Ok(None);
        }
        hasher.update(&buf[..n]);
        sink(&buf[..n])?;
    }
    Ok(Some((hex(&hasher.finalize()), size)))
}

fn check(
    path: &Path,
    hash: &AssetHash,
    expected_size: u64,
    found: Option<(String, u64)>,
) -> Result<(), AssetFileError> {
    match &found {
        Some((h, size)) if h == hash.as_str() && *size == expected_size => Ok(()),
        _ => Err(AssetFileError::Mismatch {
            path: path.to_path_buf(),
            expected_size,
            found,
        }),
    }
}

/// Opens asset `hash` in `dir` and verifies it (size `expected_size`, SHA-256 = name). Returns
/// the open file, rewound to the start, for [`stream_verified`].
pub fn open_verified(
    dir: &Path,
    hash: &AssetHash,
    expected_size: u64,
) -> Result<File, AssetFileError> {
    let path = path_for(dir, hash);
    let io_err = |source| AssetFileError::Io {
        path: path.clone(),
        source,
    };
    let mut file = match File::open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(AssetFileError::Missing(path));
        }
        Err(source) => return Err(io_err(source)),
    };
    if !file.metadata().map_err(io_err)?.is_file() {
        return Err(io_err(io::Error::other("not a regular file")));
    }
    let limit = expected_size.min(MAX_ASSET_BYTES);
    let found = hash_stream(&mut file, limit, |_| Ok(())).map_err(io_err)?;
    check(&path, hash, expected_size, found)?;
    file.seek(SeekFrom::Start(0)).map_err(io_err)?;
    Ok(file)
}

/// Reads asset `hash` from `dir` into memory in one pass and returns the bytes only if size
/// (`expected_size`, at most [`MAX_ASSET_BYTES`]) and SHA-256 match (M3.7c: the desktop
/// teleprompter's asset reads).
pub fn read_verified(
    dir: &Path,
    hash: &AssetHash,
    expected_size: u64,
) -> Result<Vec<u8>, AssetFileError> {
    let path = path_for(dir, hash);
    let io_err = |source| AssetFileError::Io {
        path: path.clone(),
        source,
    };
    let file = match File::open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(AssetFileError::Missing(path));
        }
        Err(source) => return Err(io_err(source)),
    };
    if !file.metadata().map_err(io_err)?.is_file() {
        return Err(io_err(io::Error::other("not a regular file")));
    }
    let limit = expected_size.min(MAX_ASSET_BYTES);
    let mut bytes = Vec::with_capacity(usize::try_from(limit).unwrap_or(0));
    let found = hash_stream(file, limit, |chunk| {
        bytes.extend_from_slice(chunk);
        Ok(())
    })
    .map_err(io_err)?;
    check(&path, hash, expected_size, found)?;
    Ok(bytes)
}

/// Whether asset `hash` is stored intact (exists, `expected_size` bytes, hash matches).
/// `Ok(false)` for a missing or mismatching file; `Err` only for I/O errors.
pub fn is_intact(dir: &Path, hash: &AssetHash, expected_size: u64) -> io::Result<bool> {
    match open_verified(dir, hash, expected_size) {
        Ok(_) => Ok(true),
        Err(AssetFileError::Missing(_) | AssetFileError::Mismatch { .. }) => Ok(false),
        Err(AssetFileError::Io { source, .. }) => Err(source),
    }
}

/// Streams a file returned by [`open_verified`] to `send` in chunks of at most
/// [`CHUNK_BYTES`], hashing it again. The last chunk is held back until the whole file has
/// been read and matches `hash`/`expected_size`; on a mismatch `send` gets an error instead
/// of the last chunk. Stops early (without error) when `send` returns `false` (receiver gone).
pub fn stream_verified(
    file: File,
    hash: &AssetHash,
    expected_size: u64,
    mut send: impl FnMut(io::Result<Vec<u8>>) -> bool,
) {
    let mut held: Option<Vec<u8>> = None;
    let mut gone = false;
    let result = hash_stream(file, expected_size.min(MAX_ASSET_BYTES), |chunk| {
        if let Some(prev) = held.replace(chunk.to_vec())
            && !send(Ok(prev))
        {
            gone = true;
            return Err(io::Error::other("receiver gone"));
        }
        Ok(())
    });
    if gone {
        return;
    }
    let verdict = match result {
        Ok(Some((h, size))) if h == hash.as_str() && size == expected_size => Ok(()),
        Ok(_) => Err(io::Error::other(
            "asset file changed while it was served (hash mismatch)",
        )),
        Err(e) => Err(e),
    };
    match (verdict, held) {
        (Ok(()), Some(last)) => {
            let _ = send(Ok(last));
        }
        (Ok(()), None) => {}
        (Err(e), _) => {
            let _ = send(Err(e));
        }
    }
}

/// A verified copy in a temp file, not yet visible under its final name. Dropping it without
/// [`StagedAsset::commit`] removes the temp file.
#[derive(Debug)]
pub struct StagedAsset {
    tmp: PathBuf,
    path: PathBuf,
    committed: bool,
}

impl StagedAsset {
    /// The final path (`<dir>/<hash>`).
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Renames the temp file over the final name and syncs the directory (Unix).
    pub fn commit(mut self) -> io::Result<PathBuf> {
        std::fs::rename(&self.tmp, &self.path)?;
        self.committed = true;
        sync_dir(self.path.parent().unwrap_or(Path::new(".")))?;
        Ok(self.path.clone())
    }
}

impl Drop for StagedAsset {
    fn drop(&mut self) {
        if !self.committed {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

/// Copies `src` into a temp file in `dir` (created if missing), hashing while copying, and
/// fsyncs it. The copy must be exactly `expected_size` bytes (≤ [`MAX_ASSET_BYTES`]) with
/// SHA-256 `hash`, else [`AssetFileError::Mismatch`] (for `src`) and no file is left behind.
pub fn stage_copy(
    dir: &Path,
    hash: &AssetHash,
    expected_size: u64,
    src: &Path,
) -> Result<StagedAsset, AssetFileError> {
    let path = path_for(dir, hash);
    let dst_err = |source| AssetFileError::Io {
        path: path.clone(),
        source,
    };
    let src_err = |source| AssetFileError::Io {
        path: src.to_path_buf(),
        source,
    };
    std::fs::create_dir_all(dir).map_err(dst_err)?;
    let input = File::open(src).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            AssetFileError::Missing(src.to_path_buf())
        } else {
            src_err(e)
        }
    })?;
    // From here on the guard removes the temp file on every early return.
    let (staged, mut out) = create_temp(dir, hash)?;
    let mut write_failed = None;
    let found = hash_stream(input, expected_size.min(MAX_ASSET_BYTES), |chunk| {
        out.write_all(chunk).inspect_err(|e| {
            write_failed = Some(io::Error::new(e.kind(), e.to_string()));
        })
    });
    if let Some(e) = write_failed {
        return Err(dst_err(e));
    }
    let found = found.map_err(src_err)?;
    check(src, hash, expected_size, found)?;
    out.sync_all().map_err(dst_err)?;
    drop(out);
    Ok(staged)
}

/// Writes `bytes` (≤ [`MAX_ASSET_BYTES`], SHA-256 `hash`) into a temp file in `dir` (created
/// if missing) and fsyncs it (M3.5a, adding a PDF). The bytes are hashed again first; a
/// mismatch is [`AssetFileError::Mismatch`] and no file is left behind. Commit with
/// [`StagedAsset::commit`].
pub fn stage_bytes(
    dir: &Path,
    hash: &AssetHash,
    bytes: &[u8],
) -> Result<StagedAsset, AssetFileError> {
    let path = path_for(dir, hash);
    let size = bytes.len() as u64;
    let found =
        hash_stream(bytes, MAX_ASSET_BYTES, |_| Ok(())).map_err(|source| AssetFileError::Io {
            path: path.clone(),
            source,
        })?;
    check(&path, hash, size, found)?;
    let (staged, mut out) = create_temp(dir, hash)?;
    let dst_err = |source| AssetFileError::Io {
        path: path.clone(),
        source,
    };
    out.write_all(bytes).map_err(dst_err)?;
    out.sync_all().map_err(dst_err)?;
    drop(out);
    Ok(staged)
}

/// A new temp file for `hash` in `dir` (created if missing), guarded by the returned
/// [`StagedAsset`] (dropping it removes the temp file).
fn create_temp(dir: &Path, hash: &AssetHash) -> Result<(StagedAsset, File), AssetFileError> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let path = path_for(dir, hash);
    let tmp = dir.join(format!(
        ".{hash}.{}-{}{TEMP_SUFFIX}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let dst_err = |source| AssetFileError::Io {
        path: path.clone(),
        source,
    };
    std::fs::create_dir_all(dir).map_err(dst_err)?;
    let out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(dst_err)?;
    Ok((
        StagedAsset {
            tmp,
            path: path.clone(),
            committed: false,
        },
        out,
    ))
}

/// Removes temp files of interrupted writes in `dir` (exact name pattern only).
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
            .is_some_and(|(hash, counters)| {
                hash.parse::<AssetHash>().is_ok()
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
pub(crate) fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn sync_dir(_dir: &Path) -> io::Result<()> {
    // Windows cannot open a directory to flush it; NTFS journals the rename (ADR-0010: the
    // stage box is Linux; Windows rename durability on power loss is not proven).
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(bytes: &[u8]) -> AssetHash {
        cs_repo_format::sha256_hex(bytes).parse().expect("hash")
    }

    #[test]
    fn stage_commit_and_verify() {
        let tmp = tempfile::tempdir().expect("tmp");
        let dir = tmp.path().join("assets");
        let src = tmp.path().join("src.pdf");
        let data: Vec<u8> = (0..200_000_u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&src, &data).expect("src");
        let hash = sha(&data);
        assert!(!is_intact(&dir, &hash, data.len() as u64).expect("check"));
        let staged = stage_copy(&dir, &hash, data.len() as u64, &src).expect("stage");
        assert!(!staged.path().exists(), "invisible until commit");
        let path = staged.commit().expect("commit");
        assert_eq!(std::fs::read(&path).expect("read"), data);
        assert!(is_intact(&dir, &hash, data.len() as u64).expect("check"));
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 1, "no temps");

        let file = open_verified(&dir, &hash, data.len() as u64).expect("verified");
        let mut out = Vec::new();
        let mut chunks = 0;
        stream_verified(file, &hash, data.len() as u64, |c| {
            out.extend(c.expect("chunk"));
            chunks += 1;
            true
        });
        assert_eq!(out, data);
        assert_eq!(chunks, data.len().div_ceil(CHUNK_BYTES));
    }

    #[test]
    fn mismatches_leave_nothing_behind() {
        let tmp = tempfile::tempdir().expect("tmp");
        let dir = tmp.path().join("assets");
        let src = tmp.path().join("src.pdf");
        std::fs::write(&src, b"real bytes").expect("src");
        let other = sha(b"other bytes");
        assert!(matches!(
            stage_copy(&dir, &other, 10, &src),
            Err(AssetFileError::Mismatch { .. })
        ));
        let right = sha(b"real bytes");
        assert!(matches!(
            stage_copy(&dir, &right, 9, &src),
            Err(AssetFileError::Mismatch { found: None, .. })
        ));
        assert!(matches!(
            stage_copy(&dir, &right, 11, &src),
            Err(AssetFileError::Mismatch { .. })
        ));
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 0);
        // Dropping an uncommitted copy removes its temp file.
        drop(stage_copy(&dir, &right, 10, &src).expect("stage"));
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 0);
    }

    #[test]
    fn staged_bytes_are_invisible_until_commit() {
        let tmp = tempfile::tempdir().expect("tmp");
        let dir = tmp.path().join("assets");
        let data = b"%PDF-1.4 synthetic".to_vec();
        let hash = sha(&data);
        assert!(matches!(
            stage_bytes(&dir, &sha(b"other"), &data),
            Err(AssetFileError::Mismatch { .. })
        ));
        let staged = stage_bytes(&dir, &hash, &data).expect("stage");
        assert!(!staged.path().exists());
        assert_eq!(
            std::fs::read_dir(&dir).expect("dir").count(),
            1,
            "temp only"
        );
        drop(staged);
        assert_eq!(
            std::fs::read_dir(&dir).expect("dir").count(),
            0,
            "temp removed"
        );
        let path = stage_bytes(&dir, &hash, &data)
            .expect("stage")
            .commit()
            .expect("commit");
        assert_eq!(std::fs::read(path).expect("read"), data);
        assert!(is_intact(&dir, &hash, data.len() as u64).expect("check"));
    }

    #[test]
    fn tampered_files_fail_verification() {
        let tmp = tempfile::tempdir().expect("tmp");
        let dir = tmp.path();
        let hash = sha(b"abc");
        assert!(matches!(
            open_verified(dir, &hash, 3),
            Err(AssetFileError::Missing(_))
        ));
        std::fs::write(path_for(dir, &hash), b"abd").expect("write");
        assert!(matches!(
            open_verified(dir, &hash, 3),
            Err(AssetFileError::Mismatch { .. })
        ));
        std::fs::write(path_for(dir, &hash), b"abcd").expect("write");
        assert!(matches!(
            open_verified(dir, &hash, 3),
            Err(AssetFileError::Mismatch { found: None, .. })
        ));
        assert!(!is_intact(dir, &hash, 3).expect("check"));
    }

    #[test]
    fn a_file_changed_after_verification_never_completes() {
        let tmp = tempfile::tempdir().expect("tmp");
        let dir = tmp.path();
        let data = vec![1_u8; CHUNK_BYTES * 2 + 10];
        let hash = sha(&data);
        let path = path_for(dir, &hash);
        std::fs::write(&path, &data).expect("write");
        let file = open_verified(dir, &hash, data.len() as u64).expect("verified");
        // Changed in place after the first pass (same size).
        let mut changed = data.clone();
        changed[CHUNK_BYTES * 2 + 5] = 2;
        std::fs::write(&path, &changed).expect("tamper");
        let mut ok_bytes = 0;
        let mut failed = false;
        stream_verified(file, &hash, data.len() as u64, |c| {
            match c {
                Ok(b) => ok_bytes += b.len(),
                Err(_) => failed = true,
            }
            true
        });
        assert!(failed, "the stream ends with an error");
        assert!(ok_bytes < data.len(), "the last chunk is held back");
    }

    #[test]
    fn store_layouts() {
        let data = Path::new("data");
        let band: BandId = "0190a000-0000-7000-8000-000000000001"
            .parse()
            .expect("band");
        assert_eq!(stage_dir(data), data.join("assets"));
        assert_eq!(
            band_dir(data, band),
            data.join("bands")
                .join("0190a000-0000-7000-8000-000000000001")
                .join("assets")
        );
    }

    #[test]
    fn is_intact_checks_the_size() {
        let tmp = tempfile::tempdir().expect("tmp");
        let dir = tmp.path();
        let hash = sha(b"abc");
        std::fs::write(path_for(dir, &hash), b"abc").expect("write");
        assert!(is_intact(dir, &hash, 3).expect("check"));
        assert!(!is_intact(dir, &hash, 4).expect("check"));
    }

    #[test]
    fn stale_temps_are_removed_by_exact_pattern() {
        let tmp = tempfile::tempdir().expect("tmp");
        let dir = tmp.path();
        let hash = sha(b"x");
        let stale = dir.join(format!(".{hash}.12-3.cs-tmp"));
        let keep = [
            dir.join(format!(".{hash}.12.cs-tmp")),
            dir.join(".notahash.1-2.cs-tmp"),
            dir.join(hash.as_str()),
        ];
        std::fs::write(&stale, b"x").expect("stale");
        for k in &keep {
            std::fs::write(k, b"x").expect("keep");
        }
        remove_stale_temps(dir);
        assert!(!stale.exists());
        assert!(keep.iter().all(|k| k.exists()));
    }
}
