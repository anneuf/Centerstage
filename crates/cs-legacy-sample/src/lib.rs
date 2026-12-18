//! Dev-only tool (`cs-legacy-sample`, backlog 1.9): builds a **local sample database** from a
//! **copy** of a legacy MK1.5 SQLite database (ADR-0003: sample data for development and demos,
//! not a product migration; lossy on purpose).
//!
//! # Safety rules
//!
//! - The source file is only byte-copied (`std::fs::copy`) into `<out>/.source-copy.sqlite3`;
//!   SQLite opens **only the copy**, with `file:…?mode=ro&immutable=1` and `query_only`. The
//!   copy is deleted at the end (also on error) unless `keep_copy`.
//! - **SQL exception:** besides `cs-store`, this is the only crate that issues SQL, and only
//!   fixed read-only `SELECT`s against that copy ([`legacy`]). Output goes through `cs-store`.
//! - `out` must lie strictly inside `<repo>/legacy/` (git-ignored; canonical paths) unless
//!   `allow_out_anywhere`. An existing non-empty `out` is refused unless `force`; then only this
//!   tool's own outputs are replaced. The source must not lie inside `out`.
//! - Privacy: the [`Report`] and every error message contain counts, kinds and paths only,
//!   never titles, artists or page text.
//!
//! # Output
//!
//! `<out>/library.sqlite3` (cs-store, one band), optionally `<out>/repo/` (cs-repo v1 tree) and
//! `<out>/report.json` (the [`Report`]). Mapping rules: [`map`].

pub mod html;
pub mod legacy;
pub mod map;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use cs_domain::asset::AssetHash;
use cs_repo_format::{BandData, export, write_to_dir};
use serde::Serialize;

/// Name of the source copy inside the output directory.
pub const SOURCE_COPY: &str = ".source-copy.sqlite3";
/// Output database file name.
pub const LIBRARY_DB: &str = "library.sqlite3";
/// Output report file name.
pub const REPORT_JSON: &str = "report.json";
/// Output repository folder name.
pub const REPO_DIR: &str = "repo";
/// Default band name.
pub const DEFAULT_BAND_NAME: &str = "Sample Band";

/// Files this tool owns in the output directory (replaced with `force`).
const OWN_FILES: [&str; 6] = [
    SOURCE_COPY,
    LIBRARY_DB,
    "library.sqlite3-wal",
    "library.sqlite3-shm",
    "library.sqlite3-journal",
    REPORT_JSON,
];

/// Run options (CLI flags).
#[derive(Debug, Clone)]
pub struct Options {
    pub source: PathBuf,
    pub out: PathBuf,
    pub band_name: String,
    /// Also write `<out>/repo/`.
    pub repo: bool,
    pub force: bool,
    pub keep_copy: bool,
    pub allow_out_anywhere: bool,
    /// Repository root; `out` must be inside `<repo_root>/legacy/`.
    pub repo_root: PathBuf,
}

/// Fatal errors (no source text in any message).
#[derive(Debug)]
pub enum Error {
    /// The source file is missing or not a regular file.
    Source(PathBuf, io::Error),
    /// `out` is not strictly inside `<repo>/legacy/`.
    OutNotInLegacy { out: PathBuf, legacy: PathBuf },
    /// `out` contains `..` below its existing part, or cannot be resolved.
    OutUnresolvable(PathBuf),
    /// `out` exists and is not empty (without `force`), or `out/repo` is not ours.
    OutNotEmpty(PathBuf),
    /// The source lies inside `out`.
    SourceInsideOut,
    /// I/O on the output directory.
    Io(String, io::Error),
    /// Reading the legacy copy failed (unexpected schema or damaged file).
    Legacy(rusqlite::Error),
    /// The band name is invalid.
    BandName,
    /// The mapped library broke a cross-record rule (bug); paths only.
    Integrity(Vec<String>),
    /// Writing `library.sqlite3` failed (details reduced to kinds/paths).
    Store(String),
    /// Exporting/writing `repo/` failed (details reduced to kinds/paths).
    Repo(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Source(p, e) => write!(f, "source {}: {e}", p.display()),
            Error::OutNotInLegacy { out, legacy } => write!(
                f,
                "--out {} is not inside {} (use --allow-out-anywhere to override)",
                out.display(),
                legacy.display()
            ),
            Error::OutUnresolvable(p) => write!(f, "--out {} cannot be resolved", p.display()),
            Error::OutNotEmpty(p) => write!(
                f,
                "{} is not empty (use --force to replace this tool's outputs)",
                p.display()
            ),
            Error::SourceInsideOut => f.write_str("the source must not lie inside --out"),
            Error::Io(what, e) => write!(f, "{what}: {e}"),
            Error::Legacy(e) => write!(f, "reading the legacy copy: {e}"),
            Error::BandName => f.write_str("invalid --band-name"),
            Error::Integrity(paths) => write!(f, "integrity errors at {}", paths.join(", ")),
            Error::Store(s) => write!(f, "writing {LIBRARY_DB}: {s}"),
            Error::Repo(s) => write!(f, "writing {REPO_DIR}/: {s}"),
        }
    }
}

impl std::error::Error for Error {}

/// Counts-only run report (`report.json`).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Report {
    /// Always `cs-legacy-sample`.
    pub tool: String,
    /// Report format version.
    pub report_version: u32,
    /// Rows per legacy table found in the copy.
    pub source_rows: BTreeMap<String, u64>,
    /// Legacy tables not present in the copy.
    pub missing_tables: Vec<String>,
    /// Records written.
    pub output: BTreeMap<String, u64>,
    /// Skipped, repaired, approximated or ignored items by kind.
    pub issues: BTreeMap<String, u64>,
    /// Whether `repo/` was written.
    pub repo_written: bool,
}

impl Report {
    /// Human-readable counts summary for the console.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut s = String::from("source rows:\n");
        for (k, v) in &self.source_rows {
            s.push_str(&format!("  {k}: {v}\n"));
        }
        for t in &self.missing_tables {
            s.push_str(&format!("  {t}: (missing)\n"));
        }
        s.push_str("output:\n");
        for (k, v) in &self.output {
            s.push_str(&format!("  {k}: {v}\n"));
        }
        s.push_str("issues:\n");
        for (k, v) in &self.issues {
            s.push_str(&format!("  {k}: {v}\n"));
        }
        s.push_str(&format!("repo written: {}\n", self.repo_written));
        s
    }
}

/// Removes the source copy on drop unless kept.
struct CopyGuard {
    path: PathBuf,
    keep: bool,
}

impl Drop for CopyGuard {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Runs the tool: copy → read copy → map → `library.sqlite3` (+ `repo/`) → `report.json`.
pub fn run(opts: &Options) -> Result<Report, Error> {
    let source = fs::canonicalize(&opts.source)
        .and_then(|p| {
            if fs::metadata(&p)?.is_file() {
                Ok(p)
            } else {
                Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"))
            }
        })
        .map_err(|e| Error::Source(opts.source.clone(), e))?;
    let out = resolve(&opts.out)?;
    if !opts.allow_out_anywhere {
        let legacy = resolve(&opts.repo_root.join("legacy"))?;
        if out == legacy || !out.starts_with(&legacy) {
            return Err(Error::OutNotInLegacy { out, legacy });
        }
    }
    if source.starts_with(&out) {
        return Err(Error::SourceInsideOut);
    }
    prepare_out(&out, opts.force)?;
    let out = fs::canonicalize(&out).map_err(|e| Error::Io("resolving --out".into(), e))?;

    let copy = out.join(SOURCE_COPY);
    let _guard = CopyGuard {
        path: copy.clone(),
        keep: opts.keep_copy,
    };
    fs::copy(&source, &copy).map_err(|e| Error::Io("copying the source".into(), e))?;
    let data = legacy::read(&copy).map_err(Error::Legacy)?;

    let mapped = map::build(&data, &opts.band_name).map_err(|_| Error::BandName)?;
    let lib = mapped.library;
    if let Err(errors) = lib.validate_integrity() {
        return Err(Error::Integrity(
            errors.iter().map(|e| e.path.clone()).collect(),
        ));
    }

    let mut issues = mapped.counts;
    let lines = issues.remove("lines").unwrap_or(0);
    let h = &mapped.html;
    for (k, v) in [
        ("html_active_content_removed", h.active_content_removed),
        ("html_comments_removed", h.comments_removed),
        ("html_other_tags_stripped", h.other_tags_stripped),
        ("html_unknown_entities_kept_literal", h.unknown_entities),
        ("color_mapped_exact", h.colors_exact),
        ("color_mapped_nearest", h.colors_nearest),
        ("color_unparsable_dropped", h.colors_dropped),
    ] {
        if v > 0 {
            issues.insert(k.to_owned(), v);
        }
    }
    for t in ["running_show", "pointer", "current_show"] {
        if let Some(&n) = data.row_counts.get(t) {
            issues.insert(format!("ignored_rows:{t}"), n);
        }
    }
    for side in ["-wal", "-journal"] {
        let mut p = source.clone().into_os_string();
        p.push(side);
        if Path::new(&p).exists() {
            issues.insert(format!("source_sidecar_not_copied:{side}"), 1);
        }
    }

    write_store(&out.join(LIBRARY_DB), &lib)?;
    if opts.repo {
        write_repo(&out.join(REPO_DIR), &lib)?;
    }

    let count = |n: usize| n as u64;
    let output = BTreeMap::from(
        [
            ("songs", count(lib.songs.len())),
            ("arrangements", count(lib.arrangements.len())),
            ("pages", count(lib.pages.len())),
            ("lines", lines),
            ("sets", count(lib.sets.len())),
            (
                "set_entries",
                count(lib.sets.iter().map(|s| s.entries.len()).sum()),
            ),
            ("shows", count(lib.shows.len())),
            (
                "show_set_slots",
                count(lib.shows.iter().map(|s| s.sets.len()).sum()),
            ),
        ]
        .map(|(k, v)| (k.to_owned(), v)),
    );
    let report = Report {
        tool: "cs-legacy-sample".into(),
        report_version: 1,
        source_rows: data.row_counts,
        missing_tables: data.missing_tables,
        output,
        issues,
        repo_written: opts.repo,
    };
    let mut json = serde_json::to_string_pretty(&report)
        .map_err(|e| Error::Io("serializing the report".into(), io::Error::other(e)))?;
    json.push('\n');
    fs::write(out.join(REPORT_JSON), json)
        .map_err(|e| Error::Io("writing the report".into(), e))?;
    Ok(report)
}

/// Absolute, canonical form of `p` even if its tail does not exist yet (the existing ancestor
/// is canonicalized, the rest appended; `..` in the rest is refused).
fn resolve(p: &Path) -> Result<PathBuf, Error> {
    let abs = std::path::absolute(p).map_err(|_| Error::OutUnresolvable(p.to_owned()))?;
    let mut existing = abs.as_path();
    let mut rest = Vec::new();
    while !existing.exists() {
        rest.push(
            existing
                .file_name()
                .ok_or_else(|| Error::OutUnresolvable(p.to_owned()))?
                .to_owned(),
        );
        existing = existing
            .parent()
            .ok_or_else(|| Error::OutUnresolvable(p.to_owned()))?;
    }
    let mut out = fs::canonicalize(existing).map_err(|_| Error::OutUnresolvable(p.to_owned()))?;
    for part in rest.iter().rev() {
        if matches!(
            Path::new(part).components().next(),
            Some(Component::ParentDir | Component::CurDir)
        ) {
            return Err(Error::OutUnresolvable(p.to_owned()));
        }
        out.push(part);
    }
    Ok(out)
}

/// Creates `out`, or checks that it is empty, or (with `force`) removes this tool's outputs.
fn prepare_out(out: &Path, force: bool) -> Result<(), Error> {
    let io_err = |what: &str| {
        let what = what.to_owned();
        move |e| Error::Io(what, e)
    };
    if !out.exists() {
        return fs::create_dir_all(out).map_err(io_err("creating --out"));
    }
    if !fs::metadata(out).map_err(io_err("reading --out"))?.is_dir() {
        return Err(Error::OutNotEmpty(out.to_owned()));
    }
    let entries: BTreeSet<String> = fs::read_dir(out)
        .map_err(io_err("listing --out"))?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    if entries.is_empty() {
        return Ok(());
    }
    if !force {
        return Err(Error::OutNotEmpty(out.to_owned()));
    }
    let repo = out.join(REPO_DIR);
    if entries.contains(REPO_DIR) {
        let ours = repo.join("manifest.json").is_file()
            || fs::read_dir(&repo).is_ok_and(|mut d| d.next().is_none());
        if !ours || fs::symlink_metadata(&repo).is_ok_and(|m| !m.is_dir()) {
            return Err(Error::OutNotEmpty(repo));
        }
        fs::remove_dir_all(&repo).map_err(io_err("removing the old repo/"))?;
    }
    for f in OWN_FILES {
        let path = out.join(f);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            fs::remove_file(&path).map_err(io_err("removing an old output file"))?;
        }
    }
    Ok(())
}

fn store_err(e: cs_store::StoreError) -> Error {
    use cs_store::StoreError as E;
    let msg = match e {
        E::Validation(v) => format!(
            "validation failed at {}",
            v.iter()
                .map(|e| e.path.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        E::Integrity(v) => format!(
            "integrity failed at {}",
            v.iter()
                .map(|e| e.path.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        E::ForeignKeyViolation(v) => format!("{} foreign key violations", v.len()),
        E::Sqlite(e) => format!("sqlite: {e}"),
        E::Io(e) => format!("io: {e}"),
        _ => "store error".to_owned(),
    };
    Error::Store(msg)
}

fn write_store(path: &Path, lib: &cs_domain::library::BandLibrary) -> Result<(), Error> {
    let store = cs_store::Store::open(path).map_err(store_err)?;
    let to_save = lib.clone();
    store
        .write(move |w| w.save_library(&to_save))
        .map_err(store_err)?;
    let band = lib.band.id;
    let loaded = store.read(|r| r.load_library(band)).map_err(store_err)?;
    let same = loaded.songs.len() == lib.songs.len()
        && loaded.pages.len() == lib.pages.len()
        && loaded.sets.len() == lib.sets.len()
        && loaded.shows.len() == lib.shows.len();
    if !same {
        return Err(Error::Store("read-back counts differ".into()));
    }
    store.close().map_err(store_err)
}

fn write_repo(dir: &Path, lib: &cs_domain::library::BandLibrary) -> Result<(), Error> {
    let files = export(&BandData::new(lib.clone())).map_err(|e| {
        Error::Repo(match e {
            cs_repo_format::ExportError::Validation(v) => {
                format!("{} records fail validation", v.len())
            }
            cs_repo_format::ExportError::Integrity(v) => format!("{} integrity errors", v.len()),
            _ => "export failed".to_owned(),
        })
    })?;
    fs::create_dir_all(dir).map_err(|e| Error::Io("creating repo/".into(), e))?;
    let no_assets: BTreeMap<AssetHash, Vec<u8>> = BTreeMap::new();
    write_to_dir(dir, &files, &no_assets).map_err(|e| Error::Repo(e.to_string()))?;
    Ok(())
}
