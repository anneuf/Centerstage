//! Writing an export into a directory (the working files of a band repository clone).
//!
//! Rules:
//! - Only layout paths are written or removed; everything else in the directory (including
//!   `.git/`) is never touched.
//! - Every file is written atomically: temp file in the same directory, `fsync`, rename
//!   (plus a directory `fsync` on Unix). Files whose bytes are already right are not written.
//! - Record files of records that are no longer in the data set are removed, but only
//!   record-named regular files inside the record folders (the folder is a Git clone, so
//!   history keeps them).
//! - Asset files are never overwritten or deleted. An existing asset file is verified against
//!   its hash; a mismatch stops the write before any record is written.
//! - A repository whose manifest requires a newer reader, belongs to another band or is not a
//!   band repository is refused before anything is written.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use cs_domain::asset::AssetHash;
use cs_domain::id::BandId;

use crate::export::{AssetFile, ExportFiles};
use crate::hash::{Hashed, sha256_hex, sha256_reader};
use crate::layout::{
    ASSETS_FOLDER, FLAT_FOLDERS, LayoutPath, MANIFEST_FILE, NESTED_FOLDERS, classify,
};
use crate::limits::{MAX_ASSET_BYTES, MAX_MANIFEST_BYTES};
use crate::manifest::{ManifestError, SUPPORTED_READER_VERSION, parse_manifest};

/// Provides the bytes of asset files that are not yet in the repository.
pub trait AssetSource {
    /// The complete bytes of `asset` (checked against its hash and size by the caller).
    fn read_asset(&self, asset: &AssetFile) -> io::Result<Vec<u8>>;
}

impl AssetSource for BTreeMap<AssetHash, Vec<u8>> {
    fn read_asset(&self, asset: &AssetFile) -> io::Result<Vec<u8>> {
        self.get(&asset.hash).cloned().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("no bytes for asset {}", asset.hash),
            )
        })
    }
}

/// Reads asset files named `<hash>.<ext>` from a directory (e.g. the app's asset store, or
/// the `assets/` folder of another clone).
#[derive(Debug, Clone)]
pub struct DirAssetSource {
    dir: PathBuf,
}

impl DirAssetSource {
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }
}

impl AssetSource for DirAssetSource {
    fn read_asset(&self, asset: &AssetFile) -> io::Result<Vec<u8>> {
        let path = self.dir.join(&asset.file_name);
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "asset source is not a regular file",
            ));
        }
        if meta.len() > MAX_ASSET_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "asset source is larger than the asset limit",
            ));
        }
        fs::read(path)
    }
}

/// What [`write_to_dir`] did, as relative paths (sorted).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteReport {
    /// Files created or replaced.
    pub written: Vec<String>,
    /// Files that already had the right bytes (assets: the right hash).
    pub unchanged: Vec<String>,
    /// Record files removed because their record is no longer in the data set.
    pub removed: Vec<String>,
    /// Stale temp files (`.<name>.<pid>-<n>.cs-tmp`) left by an interrupted writer and
    /// removed. Not data: they do not count for [`WriteReport::is_noop`].
    pub cleaned: Vec<String>,
}

impl WriteReport {
    /// Whether nothing was written or removed (removed stale temp files do not count).
    #[must_use]
    pub fn is_noop(&self) -> bool {
        self.written.is_empty() && self.removed.is_empty()
    }
}

/// Why a write was refused or failed. Errors detected before writing (all except `Io` during
/// the write phase) leave the directory untouched.
#[derive(Debug)]
pub enum WriteError {
    /// File system error at `path` (relative to the root, or the root itself).
    Io { path: String, source: io::Error },
    /// The root is not an existing directory, or is a symlink.
    InvalidRoot(PathBuf),
    /// A layout folder or file is a symlink or has the wrong type; nothing is written through
    /// it.
    NotALayoutEntry { path: String },
    /// The existing `manifest.json` is unreadable or invalid.
    ExistingManifest(ManifestError),
    /// The existing repository belongs to another band.
    BandMismatch { repository: BandId, data: BandId },
    /// The existing repository requires a newer reader: read-only, update the app.
    ReadOnly { min_reader_version: u32 },
    /// No `manifest.json`, but record files exist: not a repository written by this app.
    UnmanagedLayout { path: String },
    /// An existing asset file does not match its name (never overwritten).
    ExistingAssetMismatch { path: String },
    /// The asset source failed.
    AssetSource { hash: AssetHash, source: io::Error },
    /// The asset source returned bytes that do not match the hash or size.
    AssetSourceMismatch { hash: AssetHash },
}

impl fmt::Display for WriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WriteError::Io { path, source } => write!(f, "{path}: {source}"),
            WriteError::InvalidRoot(p) => {
                write!(f, "{} is not a directory (or is a symlink)", p.display())
            }
            WriteError::NotALayoutEntry { path } => {
                write!(
                    f,
                    "{path} is a symlink or has the wrong file type; not written"
                )
            }
            WriteError::ExistingManifest(e) => write!(f, "existing repository: {e}"),
            WriteError::BandMismatch { repository, data } => write!(
                f,
                "the repository belongs to band {repository}, the data to band {data}"
            ),
            WriteError::ReadOnly { min_reader_version } => write!(
                f,
                "the repository requires reader version {min_reader_version}, this app supports {SUPPORTED_READER_VERSION}: read-only, update the app"
            ),
            WriteError::UnmanagedLayout { path } => write!(
                f,
                "{path} exists but there is no manifest.json: not a band repository written by this app"
            ),
            WriteError::ExistingAssetMismatch { path } => write!(
                f,
                "{path} does not match its hash; asset files are never overwritten"
            ),
            WriteError::AssetSource { hash, source } => {
                write!(f, "cannot read asset {hash}: {source}")
            }
            WriteError::AssetSourceMismatch { hash } => {
                write!(
                    f,
                    "the bytes supplied for asset {hash} do not match its hash or size"
                )
            }
        }
    }
}

impl std::error::Error for WriteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            WriteError::Io { source, .. } | WriteError::AssetSource { source, .. } => Some(source),
            WriteError::ExistingManifest(e) => Some(e),
            _ => None,
        }
    }
}

fn io_err(path: &str) -> impl FnOnce(io::Error) -> WriteError + '_ {
    move |source| WriteError::Io {
        path: path.to_owned(),
        source,
    }
}

/// Reads and checks asset bytes from the source.
pub(crate) fn read_source(
    source: &dyn AssetSource,
    asset: &AssetFile,
) -> Result<Vec<u8>, WriteError> {
    let bytes = source
        .read_asset(asset)
        .map_err(|source| WriteError::AssetSource {
            hash: asset.hash.clone(),
            source,
        })?;
    if bytes.len() as u64 != asset.size_bytes || sha256_hex(&bytes) != asset.hash.as_str() {
        return Err(WriteError::AssetSourceMismatch {
            hash: asset.hash.clone(),
        });
    }
    Ok(bytes)
}

/// The state of a path that is about to be written.
enum Existing {
    Missing,
    RegularFile(fs::Metadata),
}

fn existing(root: &Path, rel: &str) -> Result<Existing, WriteError> {
    match fs::symlink_metadata(root.join(rel)) {
        Ok(m) if m.file_type().is_file() => Ok(Existing::RegularFile(m)),
        Ok(_) => Err(WriteError::NotALayoutEntry {
            path: rel.to_owned(),
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Existing::Missing),
        Err(e) => Err(io_err(rel)(e)),
    }
}

/// Checks that `rel` (a layout folder) is a real directory if it exists. Returns whether it
/// exists.
fn check_dir(root: &Path, rel: &str) -> Result<bool, WriteError> {
    match fs::symlink_metadata(root.join(rel)) {
        Ok(m) if m.file_type().is_dir() => Ok(true),
        Ok(_) => Err(WriteError::NotALayoutEntry {
            path: rel.to_owned(),
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_err(rel)(e)),
    }
}

/// Checks that every existing parent folder of `rel` is a real directory (no symlinks).
fn check_parents(root: &Path, rel: &str) -> Result<(), WriteError> {
    let parts: Vec<&str> = rel.split('/').collect();
    for n in 1..parts.len() {
        if !check_dir(root, &parts[..n].join("/"))? {
            break;
        }
    }
    Ok(())
}

/// Creates the parent folders of `rel` (each must be a real directory).
fn ensure_parents(root: &Path, rel: &str) -> Result<(), WriteError> {
    let parts: Vec<&str> = rel.split('/').collect();
    let mut dir = String::new();
    for part in &parts[..parts.len().saturating_sub(1)] {
        if !dir.is_empty() {
            dir.push('/');
        }
        dir.push_str(part);
        if !check_dir(root, &dir)? {
            fs::create_dir(root.join(&dir)).map_err(io_err(&dir))?;
        }
    }
    Ok(())
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
#[allow(clippy::unnecessary_wraps)]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    // Windows cannot open a directory as a file to flush it; NTFS journals the rename.
    Ok(())
}

/// Whether `file_name` (in layout folder `dir`, `""` for the root) is exactly a temp file name
/// produced by [`atomic_write`]: `.<layout file name>.<digits>-<digits>.cs-tmp`.
fn is_own_temp_name(dir: &str, file_name: &str) -> bool {
    let Some(inner) = file_name
        .strip_prefix('.')
        .and_then(|n| n.strip_suffix(".cs-tmp"))
    else {
        return false;
    };
    let Some((name, counters)) = inner.rsplit_once('.') else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some((pid, n)) = counters.split_once('-') else {
        return false;
    };
    if !digits(pid) || !digits(n) {
        return false;
    }
    let rel = if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    };
    classify(&rel).is_ok()
}

/// Removes stale temp files of [`atomic_write`] (regular files with exactly this crate's temp
/// name pattern) from the root and the existing layout folders, including the nested
/// `pages/<id>/` and `personal-content/<id>/` folders. Symlinks and anything else are never
/// touched; symlinked folders are never entered. Returns the removed paths.
fn remove_stale_temps(root: &Path) -> Result<Vec<String>, WriteError> {
    let mut dirs = vec![String::new(), ASSETS_FOLDER.to_owned()];
    dirs.extend(FLAT_FOLDERS.iter().map(|(f, _)| (*f).to_owned()));
    for (folder, _) in NESTED_FOLDERS {
        if check_dir(root, folder)? {
            for entry in fs::read_dir(root.join(folder)).map_err(io_err(folder))? {
                let entry = entry.map_err(io_err(folder))?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let sub = format!("{folder}/{name}");
                if entry.file_type().map_err(io_err(folder))?.is_dir()
                    && crate::layout::classify_dir(&sub).is_ok()
                {
                    dirs.push(sub);
                }
            }
        }
    }
    let mut cleaned = Vec::new();
    for dir in dirs {
        let label = if dir.is_empty() { "." } else { dir.as_str() };
        if !dir.is_empty() && !check_dir(root, &dir)? {
            continue;
        }
        for entry in fs::read_dir(root.join(&dir)).map_err(io_err(label))? {
            let entry = entry.map_err(io_err(label))?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            // `DirEntry::file_type` does not follow symlinks.
            if !entry.file_type().map_err(io_err(label))?.is_file()
                || !is_own_temp_name(&dir, &name)
            {
                continue;
            }
            let rel = if dir.is_empty() {
                name
            } else {
                format!("{dir}/{name}")
            };
            fs::remove_file(root.join(&rel)).map_err(io_err(&rel))?;
            cleaned.push(rel);
        }
    }
    cleaned.sort();
    Ok(cleaned)
}

/// Writes `bytes` to `root/rel` atomically (temp file in the same directory + rename).
fn atomic_write(root: &Path, rel: &str, bytes: &[u8]) -> Result<(), WriteError> {
    let target = root.join(rel);
    let dir = target.parent().unwrap_or(root).to_path_buf();
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let tmp = dir.join(format!(
        ".{name}.{}-{}.cs-tmp",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> io::Result<()> {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &target)?;
        sync_dir(&dir)
    })();
    if result.is_err() {
        // Best effort: never leave a temp file behind on failure.
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(io_err(rel))
}

fn same_bytes(
    root: &Path,
    rel: &str,
    meta: &fs::Metadata,
    bytes: &[u8],
) -> Result<bool, WriteError> {
    if meta.len() != bytes.len() as u64 {
        return Ok(false);
    }
    Ok(fs::read(root.join(rel)).map_err(io_err(rel))? == bytes)
}

/// Checks the existing manifest (if any) before anything is written.
fn preflight_manifest(root: &Path, band: BandId) -> Result<bool, WriteError> {
    let meta = match existing(root, MANIFEST_FILE)? {
        Existing::Missing => return Ok(false),
        Existing::RegularFile(m) => m,
    };
    if meta.len() > MAX_MANIFEST_BYTES {
        return Err(WriteError::ExistingManifest(ManifestError::Invalid(
            "manifest.json is too large".into(),
        )));
    }
    let bytes = fs::read(root.join(MANIFEST_FILE)).map_err(io_err(MANIFEST_FILE))?;
    let manifest = parse_manifest(&bytes).map_err(WriteError::ExistingManifest)?;
    if !manifest.is_writable() {
        return Err(WriteError::ReadOnly {
            min_reader_version: manifest.min_reader_version,
        });
    }
    if manifest.band_id != band {
        return Err(WriteError::BandMismatch {
            repository: manifest.band_id,
            data: band,
        });
    }
    Ok(true)
}

/// Record-named regular files currently in the record folders (relative paths), plus the
/// nested subfolders that contain them.
fn existing_record_files(root: &Path) -> Result<Vec<String>, WriteError> {
    let mut out = Vec::new();
    let list =
        |rel: &str, out: &mut Vec<String>| -> Result<Vec<(String, fs::FileType)>, WriteError> {
            let mut entries = Vec::new();
            for entry in fs::read_dir(root.join(rel)).map_err(io_err(rel))? {
                let entry = entry.map_err(io_err(rel))?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let ft = entry.file_type().map_err(io_err(rel))?;
                let child = format!("{rel}/{name}");
                if ft.is_file() && matches!(classify(&child), Ok(LayoutPath::Record { .. })) {
                    out.push(child.clone());
                }
                entries.push((child, ft));
            }
            Ok(entries)
        };
    for (folder, _) in FLAT_FOLDERS {
        if check_dir(root, folder)? {
            list(folder, &mut out)?;
        }
    }
    for (folder, _) in NESTED_FOLDERS {
        if check_dir(root, folder)? {
            for (sub, ft) in list(folder, &mut Vec::new())? {
                // Real subdirectories only; symlinked folders are never entered.
                if ft.is_dir() && crate::layout::classify_dir(&sub).is_ok() {
                    list(&sub, &mut out)?;
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Writes `files` into `root` (an existing directory, normally a Git clone's working tree).
///
/// Order: preflight (manifest, layout folders, existing assets) → removal of stale temp files
/// → new asset files → records and generated files → manifest → removal of stale record files.
/// Errors before the write phase leave the directory untouched.
///
/// Stale temp files (`.<layout file name>.<pid>-<n>.cs-tmp`, left by a writer that was killed
/// mid-write) are removed from the root and the layout folders. **The caller must hold the
/// clone's sync lock**: a concurrent writer's in-flight temp file would be removed too (its
/// rename would then fail and that write would report an error; no data file is affected).
pub fn write_to_dir(
    root: &Path,
    files: &ExportFiles,
    assets: &dyn AssetSource,
) -> Result<WriteReport, WriteError> {
    match fs::symlink_metadata(root) {
        Ok(m) if m.file_type().is_dir() => {}
        _ => return Err(WriteError::InvalidRoot(root.to_path_buf())),
    }
    let mut report = WriteReport::default();

    // Preflight: nothing is written until all of this passed.
    let has_manifest = preflight_manifest(root, files.band_id())?;
    check_dir(root, ASSETS_FOLDER)?;
    let existing_records = existing_record_files(root)?;
    if !has_manifest && let Some(path) = existing_records.first() {
        return Err(WriteError::UnmanagedLayout { path: path.clone() });
    }
    let mut new_assets = Vec::new();
    for asset in files.assets() {
        check_parents(root, &asset.path)?;
        match existing(root, &asset.path)? {
            Existing::Missing => new_assets.push(asset),
            Existing::RegularFile(_) => {
                let f = File::open(root.join(&asset.path)).map_err(io_err(&asset.path))?;
                match sha256_reader(f, MAX_ASSET_BYTES).map_err(io_err(&asset.path))? {
                    Hashed::Done { hash, .. } if hash == asset.hash.as_str() => {
                        report.unchanged.push(asset.path.clone());
                    }
                    _ => {
                        return Err(WriteError::ExistingAssetMismatch {
                            path: asset.path.clone(),
                        });
                    }
                }
            }
        }
    }
    // Every text target must be a regular file or missing (no symlinks, no folders).
    let mut text_targets = Vec::new();
    for (rel, bytes) in files.files() {
        check_parents(root, rel)?;
        let state = existing(root, rel)?;
        text_targets.push((rel, bytes, state));
    }

    // Write phase. Stale temp files go first: this run has no temp files of its own yet, and
    // they are removed even if a later step fails.
    report.cleaned = remove_stale_temps(root)?;
    for asset in new_assets {
        let bytes = read_source(assets, asset)?;
        ensure_parents(root, &asset.path)?;
        atomic_write(root, &asset.path, &bytes)?;
        report.written.push(asset.path.clone());
    }
    let mut manifest = None;
    for (rel, bytes, state) in text_targets {
        if rel == MANIFEST_FILE {
            manifest = Some((rel, bytes, state));
            continue;
        }
        write_text(root, rel, bytes, &state, &mut report)?;
    }
    if let Some((rel, bytes, state)) = manifest {
        write_text(root, rel, bytes, &state, &mut report)?;
    }

    // Stale record files (never assets, never anything outside the record folders).
    let mut touched_subdirs = Vec::new();
    for rel in existing_records {
        if files.contains(&rel) {
            continue;
        }
        fs::remove_file(root.join(&rel)).map_err(io_err(&rel))?;
        if let Some((dir, _)) = rel.rsplit_once('/')
            && dir.contains('/')
        {
            touched_subdirs.push(dir.to_owned());
        }
        report.removed.push(rel);
    }
    touched_subdirs.dedup();
    for dir in touched_subdirs {
        let path = root.join(&dir);
        let empty = fs::read_dir(&path).map_err(io_err(&dir))?.next().is_none();
        if empty {
            fs::remove_dir(&path).map_err(io_err(&dir))?;
        }
    }

    report.written.sort();
    report.unchanged.sort();
    report.removed.sort();
    Ok(report)
}

fn write_text(
    root: &Path,
    rel: &str,
    bytes: &[u8],
    state: &Existing,
    report: &mut WriteReport,
) -> Result<(), WriteError> {
    if let Existing::RegularFile(meta) = state
        && same_bytes(root, rel, meta, bytes)?
    {
        report.unchanged.push(rel.to_owned());
        return Ok(());
    }
    ensure_parents(root, rel)?;
    atomic_write(root, rel, bytes)?;
    report.written.push(rel.to_owned());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_own_temp_name;

    const U: &str = "0193c3f0-0000-7000-8000-000000000001";

    #[test]
    fn own_temp_names_are_recognised_exactly() {
        assert!(is_own_temp_name("", ".manifest.json.12-0.cs-tmp"));
        assert!(is_own_temp_name("", "..gitignore.1-2.cs-tmp"));
        assert!(!is_own_temp_name("", ".gitignore.1-2.cs-tmp"));
        assert!(is_own_temp_name("songs", &format!(".{U}.json.7-99.cs-tmp")));
        assert!(is_own_temp_name(
            &format!("pages/{U}"),
            &format!(".{U}.json.7-3.cs-tmp")
        ));
        let asset = format!("{}.pdf", "a".repeat(64));
        assert!(is_own_temp_name("assets", &format!(".{asset}.1-1.cs-tmp")));

        for (dir, name) in [
            ("songs", format!("{U}.json.7-99.cs-tmp")), // no leading dot
            ("songs", format!(".{U}.json.7-99.tmp")),   // other suffix
            ("songs", format!(".{U}.json.7_99.cs-tmp")), // no dash
            ("songs", format!(".{U}.json.-99.cs-tmp")), // empty pid
            ("songs", format!(".{U}.json.7-.cs-tmp")),  // empty counter
            ("songs", format!(".{U}.json.7-9a.cs-tmp")), // non-digit
            ("songs", ".stale.json.1-0.cs-tmp".into()), // not a layout name
            ("songs", ".manifest.json.1-0.cs-tmp".into()), // wrong folder
            ("", format!(".{U}.json.1-0.cs-tmp")),      // record name in root
            ("songs", ".cs-tmp".into()),
        ] {
            assert!(!is_own_temp_name(dir, &name), "{dir}/{name}");
        }
    }
}
