//! Import: repository files → band data set plus a list of issues.
//!
//! Only layout paths are read. Symlinks are never followed, nothing is executed, and every
//! file is size-checked before it is read. See the crate documentation for which problems are
//! fatal ([`ImportError`]) and which are reported ([`ImportIssue`]), and which issues make the
//! repository read-only ([`IssueKind::blocks_writing`]).

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use cs_domain::ValidationError;
use cs_domain::arrangement::Arrangement;
use cs_domain::asset::{Asset, AssetHash};
use cs_domain::band::{Band, BandMember};
use cs_domain::id::BandId;
use cs_domain::library::{BandLibrary, IntegrityError, RecordKind};
use cs_domain::page::Page;
use cs_domain::personal::PersonalContent;
use cs_domain::set::Set;
use cs_domain::show::Show;
use cs_domain::song::Song;

use crate::data::{BandData, Fields, RecordKey, RepoMeta};
use crate::hash::{Hashed, sha256_hex, sha256_reader};
use crate::layout::{BAND_FILE, LayoutPath, MANIFEST_FILE, PathRejection, classify, classify_dir};
use crate::limits::{MAX_ASSET_BYTES, MAX_ENTRIES, MAX_MANIFEST_BYTES, MAX_RECORD_BYTES};
use crate::manifest::{Manifest, ManifestError, SUPPORTED_READER_VERSION, parse_manifest};
use crate::record::{Record, decode};

/// A verified asset file of the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedAsset {
    pub hash: AssetHash,
    /// Relative path `assets/<hash>.<ext>`; its bytes match the hash.
    pub path: String,
    pub size_bytes: u64,
}

/// One reported problem, located by its relative path (integrity issues: by the record path
/// of [`IntegrityError`], e.g. `songs[<id>].default_arrangement_id`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportIssue {
    pub path: String,
    pub kind: IssueKind,
}

impl fmt::Display for ImportIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.kind)
    }
}

/// The problem an [`ImportIssue`] reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IssueKind {
    // --- Ignored entries (never read; do not block writing: the writer never touches them).
    /// Not a safe relative path (absolute, `..`, backslash, ...); only possible for
    /// [`import_files`] input.
    UnsafePath(&'static str),
    /// Not part of the layout.
    OutsideLayout,
    /// In a layout folder, but not named `<lowercase uuid>.json` / `<sha256>.<ext>`.
    InvalidName,
    /// A symlink (or Windows junction); not followed.
    Symlink,
    /// Neither a regular file nor a directory (device, socket, FIFO).
    SpecialFile,
    /// An asset file without an asset record (kept; never deleted automatically).
    OrphanAssetFile,

    // --- Skipped records / damaged repository (block writing until resolved).
    /// File larger than the limit (bytes); not read.
    TooLarge { limit: u64, actual: u64 },
    /// The file could not be read.
    ReadFailed(String),
    /// Not UTF-8 JSON (or starts with a BOM).
    InvalidJson(String),
    /// Valid JSON, but not a valid record of its folder's type.
    InvalidRecord(String),
    /// The record has a schema version this app does not know (written by a newer app).
    UnsupportedSchema {
        found: String,
        expected: &'static str,
    },
    /// The record's `id` differs from its file name.
    IdMismatch { file: String, record: String },
    /// The record belongs to another band than the manifest.
    WrongBand { expected: BandId, found: BandId },
    /// A nested record is in the wrong folder (page: arrangement, personal content: member).
    FolderMismatch { folder: String, record: String },
    /// The record fails its domain validation.
    Validation(Vec<ValidationError>),
    /// The record was imported, but rewriting it would drop or change data (e.g. an unknown
    /// nested field written by a newer app).
    WouldLoseData,
    /// A cross-record rule fails (reference, duplicate ID, page listing, ...).
    Integrity(IntegrityError),
    /// An asset record without its asset file.
    MissingAssetFile,
    /// The asset file's bytes do not match its name.
    AssetHashMismatch { actual: String },
    /// The asset file's size differs from the asset record.
    AssetSizeMismatch { expected: u64, actual: u64 },
    /// The manifest requires a newer reader: the repository is read-only for this app.
    NewerFormat { min_reader_version: u32 },
}

impl IssueKind {
    /// Whether this issue makes the repository read-only for this app. Writing back a data set
    /// that is missing a skipped record would delete that record's file, so every skipped or
    /// lossy record blocks writing (ADR-0011: "sync stops writing").
    #[must_use]
    pub fn blocks_writing(&self) -> bool {
        !matches!(
            self,
            IssueKind::UnsafePath(_)
                | IssueKind::OutsideLayout
                | IssueKind::InvalidName
                | IssueKind::Symlink
                | IssueKind::SpecialFile
                | IssueKind::OrphanAssetFile
        )
    }
}

impl fmt::Display for IssueKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use IssueKind as K;
        match self {
            K::UnsafePath(why) => write!(f, "unsafe path ({why}); ignored"),
            K::OutsideLayout => write!(f, "not part of the repository layout; ignored"),
            K::InvalidName => write!(f, "invalid file name for this folder; ignored"),
            K::Symlink => write!(f, "symbolic link; not followed"),
            K::SpecialFile => write!(f, "not a regular file; ignored"),
            K::OrphanAssetFile => write!(f, "asset file without asset record; kept"),
            K::TooLarge { limit, actual } => {
                write!(f, "file has {actual} bytes, the limit is {limit}; not read")
            }
            K::ReadFailed(m) => write!(f, "cannot read: {m}"),
            K::InvalidJson(m) => write!(f, "invalid JSON: {m}"),
            K::InvalidRecord(m) => write!(f, "invalid record: {m}"),
            K::UnsupportedSchema { found, expected } => write!(
                f,
                "record schema {found:?} is not supported (this app reads {expected:?})"
            ),
            K::IdMismatch { file, record } => {
                write!(
                    f,
                    "record id {record:?} does not match the file name {file:?}"
                )
            }
            K::WrongBand { expected, found } => {
                write!(
                    f,
                    "record belongs to band {found}, the repository to {expected}"
                )
            }
            K::FolderMismatch { folder, record } => {
                write!(f, "record belongs in folder {record}, found in {folder}")
            }
            K::Validation(errors) => {
                write!(f, "record is invalid: ")?;
                for (i, e) in errors.iter().enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{e}")?;
                }
                Ok(())
            }
            K::WouldLoseData => write!(
                f,
                "record contains data this app cannot keep when rewriting it (newer app?)"
            ),
            K::Integrity(e) => write!(f, "{}", e.kind),
            K::MissingAssetFile => write!(f, "the asset file is missing"),
            K::AssetHashMismatch { actual } => {
                write!(
                    f,
                    "asset bytes have hash {actual}, not the one in the file name"
                )
            }
            K::AssetSizeMismatch { expected, actual } => {
                write!(
                    f,
                    "asset file has {actual} bytes, the record says {expected}"
                )
            }
            K::NewerFormat { min_reader_version } => write!(
                f,
                "the repository requires reader version {min_reader_version}, this app supports {SUPPORTED_READER_VERSION}: read-only, update the app"
            ),
        }
    }
}

/// Fatal import errors: no data set can be produced.
#[derive(Debug)]
pub enum ImportError {
    /// The root is not a directory.
    InvalidRoot(PathBuf),
    /// A directory could not be listed (relative path; `""` = root).
    Io { path: String, source: io::Error },
    /// More directory entries than [`MAX_ENTRIES`].
    TooManyEntries { limit: usize },
    /// No `manifest.json`: not a band repository.
    ManifestMissing,
    /// `manifest.json` is larger than [`MAX_MANIFEST_BYTES`].
    ManifestTooLarge,
    /// `manifest.json` is invalid or names another format.
    Manifest(ManifestError),
    /// The repository belongs to another band than expected.
    BandMismatch { expected: BandId, found: BandId },
    /// No `band.json`.
    BandRecordMissing,
    /// `band.json` is unreadable or invalid.
    BandRecord(IssueKind),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::InvalidRoot(p) => write!(f, "{} is not a directory", p.display()),
            ImportError::Io { path, source } => write!(f, "cannot list {path:?}: {source}"),
            ImportError::TooManyEntries { limit } => {
                write!(f, "the repository has more than {limit} entries")
            }
            ImportError::ManifestMissing => {
                write!(f, "manifest.json is missing: not a band repository")
            }
            ImportError::ManifestTooLarge => {
                write!(f, "manifest.json is larger than {MAX_MANIFEST_BYTES} bytes")
            }
            ImportError::Manifest(e) => write!(f, "{e}"),
            ImportError::BandMismatch { expected, found } => write!(
                f,
                "the repository belongs to band {found}, expected {expected}"
            ),
            ImportError::BandRecordMissing => write!(f, "band.json is missing"),
            ImportError::BandRecord(k) => write!(f, "band.json: {k}"),
        }
    }
}

impl std::error::Error for ImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ImportError::Io { source, .. } => Some(source),
            ImportError::Manifest(e) => Some(e),
            _ => None,
        }
    }
}

/// The result of an import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOutcome {
    /// Everything that could be read (normalized order). Skipped records are missing.
    pub data: BandData,
    /// The manifest as found.
    pub manifest: Manifest,
    /// Verified asset files (sorted by hash).
    pub assets: Vec<ImportedAsset>,
    /// Every reported problem (sorted by path).
    pub issues: Vec<ImportIssue>,
}

impl ImportOutcome {
    /// Whether the app may write this repository: the manifest allows it and no issue blocks
    /// writing. Otherwise the app syncs read-only and shows the blocking issues.
    #[must_use]
    pub fn is_writable(&self) -> bool {
        self.manifest.is_writable() && !self.issues.iter().any(|i| i.kind.blocks_writing())
    }

    /// The issues that make the repository read-only.
    pub fn write_blockers(&self) -> impl Iterator<Item = &ImportIssue> {
        self.issues.iter().filter(|i| i.kind.blocks_writing())
    }
}

enum Body<'a> {
    Mem(&'a [u8]),
    Disk(PathBuf),
}

struct Entry<'a> {
    path: String,
    layout: LayoutPath,
    size: u64,
    body: Body<'a>,
}

#[derive(Default)]
struct Scan<'a> {
    entries: Vec<Entry<'a>>,
    issues: Vec<ImportIssue>,
}

impl Scan<'_> {
    fn issue(&mut self, path: impl Into<String>, kind: IssueKind) {
        self.issues.push(ImportIssue {
            path: path.into(),
            kind,
        });
    }

    fn rejected(&mut self, path: String, rejection: PathRejection) {
        let kind = match rejection {
            PathRejection::Unsafe(why) => IssueKind::UnsafePath(why),
            PathRejection::OutsideLayout => IssueKind::OutsideLayout,
            PathRejection::InvalidName => IssueKind::InvalidName,
        };
        self.issue(path, kind);
    }
}

/// Reads a band repository from a directory (a Git clone's working tree). `.git/` is skipped.
///
/// `expected_band`: if given, a repository of another band is a fatal error.
pub fn import_dir(
    root: &Path,
    expected_band: Option<BandId>,
) -> Result<ImportOutcome, ImportError> {
    match fs::metadata(root) {
        Ok(m) if m.is_dir() => {}
        _ => return Err(ImportError::InvalidRoot(root.to_path_buf())),
    }
    let mut scan = Scan::default();
    let mut count = 0;
    walk(root, "", &mut scan, &mut count)?;
    process(scan, expected_band)
}

/// Reads a band repository from an in-memory file set (relative `/`-separated path → bytes),
/// e.g. the blobs of a Git tree. Paths are checked like directory entries (no `..`, no
/// absolute paths, ...).
pub fn import_files(
    files: &BTreeMap<String, Vec<u8>>,
    expected_band: Option<BandId>,
) -> Result<ImportOutcome, ImportError> {
    if files.len() > MAX_ENTRIES {
        return Err(ImportError::TooManyEntries { limit: MAX_ENTRIES });
    }
    let mut scan = Scan::default();
    for (path, bytes) in files {
        match classify(path) {
            Ok(layout) => scan.entries.push(Entry {
                path: path.clone(),
                layout,
                size: bytes.len() as u64,
                body: Body::Mem(bytes),
            }),
            Err(r) => scan.rejected(path.clone(), r),
        }
    }
    process(scan, expected_band)
}

fn walk(
    root: &Path,
    rel_dir: &str,
    scan: &mut Scan<'_>,
    count: &mut usize,
) -> Result<(), ImportError> {
    let dir = if rel_dir.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel_dir)
    };
    let list_err = |source| ImportError::Io {
        path: rel_dir.to_owned(),
        source,
    };
    let mut children = fs::read_dir(&dir)
        .map_err(list_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(list_err)?;
    children.sort_by_key(fs::DirEntry::file_name);
    for entry in children {
        *count += 1;
        if *count > MAX_ENTRIES {
            return Err(ImportError::TooManyEntries { limit: MAX_ENTRIES });
        }
        let os_name = entry.file_name();
        let Some(name) = os_name.to_str() else {
            let lossy = os_name.to_string_lossy();
            let path = if rel_dir.is_empty() {
                lossy.into_owned()
            } else {
                format!("{rel_dir}/{lossy}")
            };
            scan.issue(path, IssueKind::InvalidName);
            continue;
        };
        if rel_dir.is_empty() && name == ".git" {
            continue;
        }
        let rel = if rel_dir.is_empty() {
            name.to_owned()
        } else {
            format!("{rel_dir}/{name}")
        };
        // `DirEntry::file_type` does not follow symlinks (junctions count as symlinks on
        // Windows).
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(e) => {
                scan.issue(rel, IssueKind::ReadFailed(e.to_string()));
                continue;
            }
        };
        if ft.is_symlink() {
            scan.issue(rel, IssueKind::Symlink);
        } else if ft.is_dir() {
            match classify_dir(&rel) {
                Ok(()) => walk(root, &rel, scan, count)?,
                Err(r) => scan.rejected(rel, r),
            }
        } else if ft.is_file() {
            match classify(&rel) {
                Ok(layout) => match entry.metadata() {
                    Ok(meta) => scan.entries.push(Entry {
                        body: Body::Disk(root.join(&rel)),
                        path: rel,
                        layout,
                        size: meta.len(),
                    }),
                    Err(e) => scan.issue(rel, IssueKind::ReadFailed(e.to_string())),
                },
                Err(r) => scan.rejected(rel, r),
            }
        } else {
            scan.issue(rel, IssueKind::SpecialFile);
        }
    }
    Ok(())
}

/// Reads at most `limit` bytes; `None` if the content is longer.
fn read_bounded(body: &Body<'_>, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let bytes = match body {
        Body::Mem(b) => b.to_vec(),
        Body::Disk(p) => {
            let mut v = Vec::new();
            File::open(p)?
                .take(limit.saturating_add(1))
                .read_to_end(&mut v)?;
            v
        }
    };
    Ok((bytes.len() as u64 <= limit).then_some(bytes))
}

fn read_record(e: &Entry<'_>) -> Result<Vec<u8>, IssueKind> {
    let too_large = |actual| IssueKind::TooLarge {
        limit: MAX_RECORD_BYTES,
        actual,
    };
    if e.size > MAX_RECORD_BYTES {
        return Err(too_large(e.size));
    }
    match read_bounded(&e.body, MAX_RECORD_BYTES) {
        Ok(Some(b)) => Ok(b),
        Ok(None) => Err(too_large(e.size.max(MAX_RECORD_BYTES + 1))),
        Err(err) => Err(IssueKind::ReadFailed(err.to_string())),
    }
}

fn hash_entry(e: &Entry<'_>) -> io::Result<Hashed> {
    match &e.body {
        Body::Mem(b) if b.len() as u64 > MAX_ASSET_BYTES => Ok(Hashed::TooLarge),
        Body::Mem(b) => Ok(Hashed::Done {
            hash: sha256_hex(b),
            size: b.len() as u64,
        }),
        Body::Disk(p) => sha256_reader(File::open(p)?, MAX_ASSET_BYTES),
    }
}

struct Loader {
    band: BandId,
    issues: Vec<ImportIssue>,
    preserved: BTreeMap<RecordKey, Fields>,
}

impl Loader {
    fn load<R: Record>(
        &mut self,
        path: &str,
        bytes: &[u8],
        id: &str,
        parent: Option<&str>,
    ) -> Option<R> {
        match decode::<R>(bytes, id, parent, self.band) {
            Ok(d) => {
                if d.lossy {
                    self.issues.push(ImportIssue {
                        path: path.to_owned(),
                        kind: IssueKind::WouldLoseData,
                    });
                }
                if !d.preserved.is_empty() {
                    self.preserved.insert(d.rec.key(), d.preserved);
                }
                Some(d.rec)
            }
            Err(kind) => {
                self.issues.push(ImportIssue {
                    path: path.to_owned(),
                    kind,
                });
                None
            }
        }
    }
}

fn process(scan: Scan<'_>, expected_band: Option<BandId>) -> Result<ImportOutcome, ImportError> {
    let mut manifest_entry = None;
    let mut band_entry = None;
    let mut records = Vec::new();
    let mut asset_files = Vec::new();
    for e in scan.entries {
        match &e.layout {
            LayoutPath::Manifest => manifest_entry = Some(e),
            LayoutPath::Band => band_entry = Some(e),
            LayoutPath::GitFile => {}
            LayoutPath::Record { .. } => records.push(e),
            LayoutPath::Asset { .. } => asset_files.push(e),
        }
    }

    // Manifest (fatal if missing or invalid).
    let me = manifest_entry.ok_or(ImportError::ManifestMissing)?;
    if me.size > MAX_MANIFEST_BYTES {
        return Err(ImportError::ManifestTooLarge);
    }
    let bytes = read_bounded(&me.body, MAX_MANIFEST_BYTES)
        .map_err(|source| ImportError::Io {
            path: MANIFEST_FILE.into(),
            source,
        })?
        .ok_or(ImportError::ManifestTooLarge)?;
    let manifest = parse_manifest(&bytes).map_err(ImportError::Manifest)?;
    if let Some(expected) = expected_band
        && expected != manifest.band_id
    {
        return Err(ImportError::BandMismatch {
            expected,
            found: manifest.band_id,
        });
    }
    let band_id = manifest.band_id;
    let mut loader = Loader {
        band: band_id,
        issues: scan.issues,
        preserved: BTreeMap::new(),
    };
    if !manifest.is_writable() {
        loader.issues.push(ImportIssue {
            path: MANIFEST_FILE.into(),
            kind: IssueKind::NewerFormat {
                min_reader_version: manifest.min_reader_version,
            },
        });
    }

    // Band record (fatal if missing or invalid: a library needs its band).
    let be = band_entry.ok_or(ImportError::BandRecordMissing)?;
    let band_bytes = read_record(&be).map_err(ImportError::BandRecord)?;
    let decoded = decode::<Band>(&band_bytes, &band_id.to_string(), None, band_id)
        .map_err(ImportError::BandRecord)?;
    if decoded.lossy {
        loader.issues.push(ImportIssue {
            path: BAND_FILE.into(),
            kind: IssueKind::WouldLoseData,
        });
    }
    if !decoded.preserved.is_empty() {
        loader.preserved.insert(RecordKey::Band, decoded.preserved);
    }
    let mut lib = BandLibrary {
        band: decoded.rec,
        members: Vec::new(),
        songs: Vec::new(),
        arrangements: Vec::new(),
        pages: Vec::new(),
        sets: Vec::new(),
        shows: Vec::new(),
        personal_contents: Vec::new(),
        assets: Vec::new(),
    };

    // Records (skip and report).
    for e in &records {
        let LayoutPath::Record { kind, parent, id } = &e.layout else {
            continue;
        };
        let bytes = match read_record(e) {
            Ok(b) => b,
            Err(kind) => {
                loader.issues.push(ImportIssue {
                    path: e.path.clone(),
                    kind,
                });
                continue;
            }
        };
        let (p, parent) = (e.path.as_str(), parent.as_deref());
        match kind {
            RecordKind::Member => lib
                .members
                .extend(loader.load::<BandMember>(p, &bytes, id, parent)),
            RecordKind::Song => lib.songs.extend(loader.load::<Song>(p, &bytes, id, parent)),
            RecordKind::Arrangement => lib
                .arrangements
                .extend(loader.load::<Arrangement>(p, &bytes, id, parent)),
            RecordKind::Page => lib.pages.extend(loader.load::<Page>(p, &bytes, id, parent)),
            RecordKind::Set => lib.sets.extend(loader.load::<Set>(p, &bytes, id, parent)),
            RecordKind::Show => lib.shows.extend(loader.load::<Show>(p, &bytes, id, parent)),
            RecordKind::PersonalContent => lib
                .personal_contents
                .extend(loader.load::<PersonalContent>(p, &bytes, id, parent)),
            RecordKind::Asset => lib
                .assets
                .extend(loader.load::<Asset>(p, &bytes, id, parent)),
            // Not produced by `classify` for record folders.
            RecordKind::Band => {}
        }
    }

    // Asset files: verify every file that has an asset record; report the rest.
    let mut verified = Vec::new();
    let mut matched = vec![false; asset_files.len()];
    for asset in &lib.assets {
        let meta_path = asset.path();
        let found = asset_files.iter().position(|e| {
            matches!(&e.layout, LayoutPath::Asset { hash, mime } if *hash == asset.hash && *mime == asset.mime)
        });
        let Some(i) = found else {
            loader.issues.push(ImportIssue {
                path: meta_path,
                kind: IssueKind::MissingAssetFile,
            });
            continue;
        };
        matched[i] = true;
        let e = &asset_files[i];
        let issue = |kind| ImportIssue {
            path: e.path.clone(),
            kind,
        };
        if e.size > MAX_ASSET_BYTES {
            loader.issues.push(issue(IssueKind::TooLarge {
                limit: MAX_ASSET_BYTES,
                actual: e.size,
            }));
            continue;
        }
        if e.size != asset.size_bytes {
            loader.issues.push(issue(IssueKind::AssetSizeMismatch {
                expected: asset.size_bytes,
                actual: e.size,
            }));
            continue;
        }
        match hash_entry(e) {
            Ok(Hashed::Done { hash, size }) if hash == asset.hash.as_str() => {
                verified.push(ImportedAsset {
                    hash: asset.hash.clone(),
                    path: e.path.clone(),
                    size_bytes: size,
                });
            }
            Ok(Hashed::Done { hash, .. }) => {
                loader
                    .issues
                    .push(issue(IssueKind::AssetHashMismatch { actual: hash }));
            }
            Ok(Hashed::TooLarge) => loader.issues.push(issue(IssueKind::TooLarge {
                limit: MAX_ASSET_BYTES,
                actual: e.size.max(MAX_ASSET_BYTES + 1),
            })),
            Err(err) => loader
                .issues
                .push(issue(IssueKind::ReadFailed(err.to_string()))),
        }
    }
    for (e, used) in asset_files.iter().zip(&matched) {
        if !used {
            loader.issues.push(ImportIssue {
                path: e.path.clone(),
                kind: IssueKind::OrphanAssetFile,
            });
        }
    }
    verified.sort_by(|a, b| a.hash.cmp(&b.hash));

    let mut data = BandData {
        library: lib,
        repo: RepoMeta {
            created_by: manifest.created_by.clone(),
            format_version: manifest.format_version,
            min_reader_version: manifest.min_reader_version,
            preserved: manifest.preserved.clone(),
        },
        preserved: loader.preserved,
    };
    data.normalize();
    if let Err(errors) = data.library.validate_integrity() {
        for err in errors {
            loader.issues.push(ImportIssue {
                path: err.path.clone(),
                kind: IssueKind::Integrity(err),
            });
        }
    }
    let mut issues = loader.issues;
    issues.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ImportOutcome {
        data,
        manifest,
        assets: verified,
        issues,
    })
}
