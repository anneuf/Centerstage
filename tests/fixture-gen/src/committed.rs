//! The committed fixture set under `tests/fixtures/` and its drift check.
//!
//! Managed (generated) paths: everything below `repos/` and `text-import/`. The README,
//! `.gitattributes` and `.prettierrc.json` next to them are hand-written and not managed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::{GenError, Profile, Spec, generate, text_import};

/// Generated fixture sets: (directory below `tests/fixtures/`, profile, seed). Single-band
/// profiles are written directly into the directory, multi-band profiles into
/// `<directory>/<band dir>/`.
pub const REPO_SETS: &[(&str, Profile, u64)] = &[
    ("repos/small", Profile::Small, 1),
    ("repos/medium", Profile::Medium, 1),
    ("repos/two-bands", Profile::TwoBands, 1),
];

/// Generated text-import inputs: (file below `tests/fixtures/`, seed, stanzas).
pub const TEXT_IMPORT_FILES: &[(&str, u64, usize)] = &[("text-import/overlong-1.txt", 1, 12)];

/// Top-level directories below `tests/fixtures/` that are fully generated.
pub const MANAGED_ROOTS: &[&str] = &["repos", "text-import"];

/// `tests/fixtures/` of this source tree.
#[must_use]
pub fn default_fixtures_dir() -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .unwrap_or(manifest_dir)
        .join("fixtures")
}

/// Every managed file (relative `/`-separated path → bytes), generated in memory.
pub fn expected_files() -> Result<BTreeMap<String, Vec<u8>>, GenError> {
    let mut out = BTreeMap::new();
    for &(dir, profile, seed) in REPO_SETS {
        let fixture = generate(&Spec { seed, profile })?;
        let multi = fixture.bands.len() > 1;
        for band in &fixture.bands {
            let base = if multi {
                format!("{dir}/{}", band.dir_name)
            } else {
                dir.to_owned()
            };
            for (path, bytes) in band.file_map()? {
                out.insert(format!("{base}/{path}"), bytes);
            }
        }
    }
    for &(path, seed, stanzas) in TEXT_IMPORT_FILES {
        out.insert(
            path.to_owned(),
            text_import::overlong_text(seed, stanzas).into_bytes(),
        );
    }
    Ok(out)
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> GenError + '_ {
    move |source| GenError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn walk(root: &Path, rel: &str, out: &mut BTreeMap<String, Vec<u8>>) -> Result<(), GenError> {
    let dir = if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    let mut entries: Vec<_> = fs::read_dir(&dir)
        .map_err(io_err(&dir))?
        .collect::<Result<_, _>>()
        .map_err(io_err(&dir))?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let child = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        let path = e.path();
        let ft = e.file_type().map_err(io_err(&path))?;
        if ft.is_dir() {
            walk(root, &child, out)?;
        } else {
            // Symlinks and special files are read like files; any mismatch is reported.
            out.insert(child, fs::read(&path).map_err(io_err(&path))?);
        }
    }
    Ok(())
}

/// The managed files currently on disk below `fixtures_dir`.
pub fn read_managed(fixtures_dir: &Path) -> Result<BTreeMap<String, Vec<u8>>, GenError> {
    let mut out = BTreeMap::new();
    for root in MANAGED_ROOTS {
        let dir = fixtures_dir.join(root);
        if dir.is_dir() {
            walk(fixtures_dir, root, &mut out)?;
        }
    }
    Ok(out)
}

/// One difference between the generated and the committed fixtures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drift {
    /// Generated, but not on disk.
    Missing(String),
    /// On disk, but not generated.
    Unexpected(String),
    /// Different bytes.
    Differs(String),
}

impl std::fmt::Display for Drift {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Drift::Missing(p) => write!(f, "missing:    {p}"),
            Drift::Unexpected(p) => write!(f, "unexpected: {p}"),
            Drift::Differs(p) => write!(f, "differs:    {p}"),
        }
    }
}

/// Compares two file sets.
#[must_use]
pub fn diff(
    expected: &BTreeMap<String, Vec<u8>>,
    actual: &BTreeMap<String, Vec<u8>>,
) -> Vec<Drift> {
    let mut out = Vec::new();
    for (path, bytes) in expected {
        match actual.get(path) {
            None => out.push(Drift::Missing(path.clone())),
            Some(b) if b != bytes => out.push(Drift::Differs(path.clone())),
            Some(_) => {}
        }
    }
    for path in actual.keys() {
        if !expected.contains_key(path) {
            out.push(Drift::Unexpected(path.clone()));
        }
    }
    out.sort_by_key(ToString::to_string);
    out
}

/// Regenerates the fixtures in memory and compares them byte for byte with `fixtures_dir`.
pub fn check(fixtures_dir: &Path) -> Result<Vec<Drift>, GenError> {
    Ok(diff(&expected_files()?, &read_managed(fixtures_dir)?))
}

/// Rewrites the managed directories below `fixtures_dir` (removes them first). Returns the
/// number of files written.
pub fn bless(fixtures_dir: &Path) -> Result<usize, GenError> {
    let files = expected_files()?;
    for root in MANAGED_ROOTS {
        let dir = fixtures_dir.join(root);
        if dir.exists() {
            fs::remove_dir_all(&dir).map_err(io_err(&dir))?;
        }
    }
    for (rel, bytes) in &files {
        let path = fixtures_dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io_err(parent))?;
        }
        fs::write(&path, bytes).map_err(io_err(&path))?;
    }
    Ok(files.len())
}
