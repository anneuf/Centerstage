//! Band repository import (`cs-repo v1` → DB + asset store), shared by the stage server
//! (`cs-stage-server import`, M2.7a/M2.9) and the desktop library (M3.1).
//!
//! Two steps, so each caller can check its own preconditions in between (the stage server
//! refuses while a show is loaded; the desktop allows one import at a time):
//!
//! 1. [`prepare`] reads and checks the repository without writing anything: the total size of
//!    the record files must stay within [`MAX_IMPORT_RECORD_BYTES`]; repository write blockers
//!    (unsupported format version, read-only manifest, damaged or skipped records) and records
//!    with unresolved `_conflicts` refuse the import (messages list at most
//!    [`MAX_REPORTED_ISSUES`] entries, then "and N more").
//!    [`PreparedImport::preview`] compares the folder with the local library item by item
//!    (module [`select`]).
//! 2. A commit:
//!    - [`PreparedImport::commit_selected`]: the user's selection with explicit resolutions
//!      for changed items (rules in [`select`]);
//!    - [`PreparedImport::commit`]: every new item, every changed item kept local (nothing
//!      local is overwritten) – the selection "all, resolve nothing";
//!    - [`PreparedImport::commit_replace_all`]: the folder's version of everything (stage
//!      server only: the stage box has no local edits; an explicit choice, never a default).
//!
//!    [`PreparedImport::commit_replace_all`] copies the asset bytes into the given asset store and writes
//!    the library with `cs-store`'s `save_library` in one transaction (validated, integrity
//!    checked; all or nothing). Records are inserted or updated, never deleted.
//!
//! Asset bytes: the repository reader already refuses missing files and hash/size mismatches
//! (write blockers); the copy is hashed again while it is written (the repository may change
//! meanwhile) and must match. Order: all copies are staged as fsynced temp files and verified →
//! renamed into place → library committed. A refusal or failure before the commit removes the
//! staged temps and the files this import added, so a refused import writes nothing. A crash
//! between rename and commit leaves only unreferenced, verified, content-addressed files
//! (harmless; the next import skips them). An already stored file is skipped if it verifies and
//! replaced by the verified copy if it does not (repair). Assets are limited to 50 MiB each
//! ([`assets::MAX_ASSET_BYTES`]). Stored asset files are never deleted.
//!
//! Two imports into the same asset store must not run at the same time (each removes the
//! other's temp files on start); callers serialize them.
//!
//! # Pages that do not fit (ADR-0013 defence in depth, M3.3e)
//!
//! The import runs the page fit gate ([`crate::pages::fit_report`]: structure + fit with the
//! production metrics) on the folder's pages. A page that fails it (e.g. made by an older app
//! version or edited by hand) is **still imported** – an import never discards band data –
//! but **flagged**: [`ImportPreview::unfit_pages`] lists every such page of the folder,
//! [`ImportReport::unfit_pages`] every such page this import wrote. In the library it shows
//! up with `fits: false` ([`crate::pages::PageSummary::fits`]); it can be fixed in the page
//! editor. A show that contains it cannot be loaded on stage until then (the snapshot build
//! refuses it, `cs-snapshot`).

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cs_domain::band::Band;
use cs_domain::id::BandId;
use cs_domain::key::KeyNotation;
use cs_domain::library::BandLibrary;
use cs_domain::page::Page;
use cs_repo_format::layout::ASSETS_FOLDER;
use cs_repo_format::limits::{MAX_ENTRIES, MAX_RECORD_BYTES};
use cs_repo_format::{CONFLICTS_FIELD, ImportError, ImportedAsset, import_dir};
use cs_store::{Store, StoreError};
use serde::{Deserialize, Serialize};

pub mod select;
pub use select::{
    ChangeSummary, ChildChanges, ChildKind, GroupCounts, ImportPreview, ImportSelection, ItemKind,
    ItemStatus, PreviewGroup, PreviewItem, Resolution, SelectedItem, SelectionOutcome,
    SongContents,
};

use crate::assets::{self, AssetFileError, StagedAsset};
use crate::pages::{FitReport, fit_report};

/// Largest total size of the record files (everything outside `assets/` and `.git/`) of one
/// import: 128 MiB. Every record is held in memory during an import; the per-file limit
/// (`cs-repo-format`, 1 MiB) alone would allow far more. A band library is a few MiB (P3
/// sample: 500 songs, 2000 pages of a few KiB each), so 128 MiB leaves more than an order of
/// magnitude of headroom.
pub const MAX_IMPORT_RECORD_BYTES: u64 = 128 * 1024 * 1024;

/// Largest number of blockers or conflicted records listed in an error message; the rest is
/// summarized as "and N more".
pub const MAX_REPORTED_ISSUES: usize = 20;

/// Why an import did not happen. Nothing was written in either case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportFailure {
    /// Refused by a rule (band mismatch, not a band repository, write blockers, conflicts,
    /// invalid data, too large, a caller's precondition).
    Refused(String),
    /// Refused because the preview the selection was made from is out of date: the library or
    /// the band folder changed since the preview (or during the commit). The caller previews
    /// again (desktop error code `stale_preview`).
    Stale(String),
    /// The file system or the DB failed.
    Failed(String),
}

impl ImportFailure {
    /// The reason without the "import refused/failed" prefix.
    #[must_use]
    pub fn reason(&self) -> &str {
        match self {
            Self::Refused(why) | Self::Stale(why) | Self::Failed(why) => why,
        }
    }
}

impl fmt::Display for ImportFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(why) | Self::Stale(why) => write!(f, "import refused: {why}"),
            Self::Failed(why) => write!(f, "import failed: {why}"),
        }
    }
}

impl std::error::Error for ImportFailure {}

/// A band (band switcher entry; also the band of an import).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BandEntry {
    pub id: String,
    pub name: String,
    /// The band setting `key_notation` (ADR-0018): the desktop shows keys in it unless the user
    /// chose a personal notation. `"english"` / `"german"`.
    #[serde(default)]
    pub key_notation: KeyNotation,
}

impl From<&Band> for BandEntry {
    fn from(band: &Band) -> Self {
        Self {
            id: band.id.to_string(),
            name: band.name.clone(),
            key_notation: band.settings.key_notation,
        }
    }
}

/// Record counts of one band.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySummary {
    pub songs: usize,
    pub arrangements: usize,
    pub pages: usize,
    pub sets: usize,
    pub shows: usize,
    pub assets: usize,
}

/// What an import wrote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub band: BandEntry,
    /// Records in the repository (what was written: [`ImportReport::selection`]).
    pub counts: LibrarySummary,
    /// Asset files copied by this import (new ones).
    pub asset_files_copied: usize,
    /// Asset files already stored intact (skipped).
    pub asset_files_present: usize,
    /// Stored asset files that failed verification and were replaced.
    pub asset_files_repaired: usize,
    /// Harmless repository issues (reported, not blocking).
    pub warnings: Vec<String>,
    /// What happened per item; `None` for [`PreparedImport::commit_replace_all`] (every
    /// record of the folder inserted or replaced).
    pub selection: Option<Box<SelectionOutcome>>,
    /// Pages this import wrote (inserted or replaced, incl. `keep_both` copies) that fail the
    /// fit gate: imported, but they block loading a show that uses them (module docs).
    pub unfit_pages: Vec<UnfitPage>,
}

/// A page that fails the fit gate (see the module docs), with where it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnfitPage {
    /// Import item of its song (`song:<id>`; for a `keep_both` copy the copy's ID).
    pub item_id: String,
    pub song_id: String,
    pub song_title: String,
    pub arrangement_id: String,
    pub arrangement_name: String,
    pub page_id: String,
    /// 1-based position in its arrangement.
    pub page_number: u32,
    /// `fits` is `false`; `problems` says why.
    pub fit: FitReport,
}

impl fmt::Display for UnfitPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "song \"{}\" (arrangement \"{}\"), page {}",
            self.song_title, self.arrangement_name, self.page_number
        )?;
        if let Some(p) = self.fit.problems.first() {
            write!(f, ": {} at {}: {}", p.code, p.path, p.detail)?;
        }
        match self.fit.problems.len() {
            0 | 1 => Ok(()),
            n => write!(f, " (and {} more)", n - 1),
        }
    }
}

/// The pages of `lib` listed by an arrangement that fail the fit gate, restricted to those
/// `include` accepts; ordered by song title (case-insensitive), song ID, arrangement name,
/// arrangement ID, page number.
pub(crate) fn unfit_pages(lib: &BandLibrary, include: impl Fn(&Page) -> bool) -> Vec<UnfitPage> {
    use std::collections::BTreeMap;
    let pages: BTreeMap<_, &Page> = lib.pages.iter().map(|p| (p.id, p)).collect();
    let mut songs: Vec<_> = lib.songs.iter().collect();
    songs.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then(a.id.cmp(&b.id))
    });
    let mut out = Vec::new();
    for song in songs {
        let mut arrangements: Vec<_> = lib
            .arrangements
            .iter()
            .filter(|a| a.song_id == song.id)
            .collect();
        arrangements.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        for arr in arrangements {
            for (i, pid) in arr.page_ids.iter().enumerate() {
                let Some(page) = pages.get(pid).filter(|p| include(p)) else {
                    continue;
                };
                let fit = fit_report(page);
                if !fit.fits {
                    out.push(UnfitPage {
                        item_id: format!("song:{}", song.id),
                        song_id: song.id.to_string(),
                        song_title: song.title.clone(),
                        arrangement_id: arr.id.to_string(),
                        arrangement_name: arr.name.clone(),
                        page_id: pid.to_string(),
                        page_number: u32::try_from(i + 1).unwrap_or(u32::MAX),
                        fit,
                    });
                }
            }
        }
    }
    out
}

/// Maps a failed library write to an [`ImportFailure`].
fn store_failure(e: StoreError, db_label: &str) -> ImportFailure {
    match e {
        StoreError::Validation(_)
        | StoreError::Integrity(_)
        | StoreError::BandMismatch { .. }
        | StoreError::ForeignKeyViolation(_) => {
            ImportFailure::Refused(format!("invalid band data: {e}"))
        }
        other => ImportFailure::Failed(format!("cannot write the {db_label}: {other}")),
    }
}

/// A checked repository, ready to be committed (nothing written yet).
#[derive(Debug)]
pub struct PreparedImport {
    repo: PathBuf,
    library: BandLibrary,
    assets: Vec<ImportedAsset>,
    warnings: Vec<String>,
}

/// Appends `items` to `out`, each preceded by `sep`, at most [`MAX_REPORTED_ISSUES`] of them;
/// the rest as "`sep`and N more".
fn push_capped(out: &mut String, sep: &str, items: impl ExactSizeIterator<Item = String>) {
    let total = items.len();
    for (i, item) in items.enumerate() {
        if i == MAX_REPORTED_ISSUES {
            out.push_str(sep);
            out.push_str(&format!("and {} more", total - MAX_REPORTED_ISSUES));
            break;
        }
        out.push_str(sep);
        out.push_str(&item);
    }
}

/// Sums the sizes of the record files in `repo` (regular files outside `.git/` and `assets/`,
/// symlinks not followed; each counted up to the per-file limit, which the reader enforces).
/// Refuses as soon as the sum exceeds `budget`.
fn check_record_bytes(repo: &Path, budget: u64) -> Result<(), ImportFailure> {
    let io_err = |path: &Path, e: io::Error| {
        ImportFailure::Failed(format!("cannot read {}: {e}", path.display()))
    };
    let mut total: u64 = 0;
    let mut entries: usize = 0;
    let mut stack = vec![(repo.to_path_buf(), true)];
    while let Some((dir, top)) = stack.pop() {
        let list = match fs::read_dir(&dir) {
            Ok(l) => l,
            // Not a directory or unreadable: the repository reader reports it precisely.
            Err(_) if top => return Ok(()),
            Err(e) => return Err(io_err(&dir, e)),
        };
        for entry in list {
            let entry = entry.map_err(|e| io_err(&dir, e))?;
            entries += 1;
            if entries > MAX_ENTRIES {
                // The repository reader refuses this with its own error.
                return Ok(());
            }
            let name = entry.file_name();
            if top && (name == ".git" || name == ASSETS_FOLDER) {
                continue;
            }
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                stack.push((entry.path(), false));
            } else if ft.is_file() {
                let size = entry
                    .metadata()
                    .map_err(|e| io_err(&entry.path(), e))?
                    .len();
                total = total.saturating_add(size.min(MAX_RECORD_BYTES.saturating_add(1)));
                if total > budget {
                    return Err(ImportFailure::Refused(format!(
                        "the record files of the band repository are larger than \
                         {budget} bytes in total"
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Reads and checks the band repository in `repo` (see the module docs). `expected_band`: a
/// repository of another band is refused.
pub fn prepare(
    repo: &Path,
    expected_band: Option<BandId>,
) -> Result<PreparedImport, ImportFailure> {
    prepare_with_budget(repo, expected_band, MAX_IMPORT_RECORD_BYTES)
}

/// [`prepare`] with another record-bytes budget (tests).
#[doc(hidden)]
pub fn prepare_with_budget(
    repo: &Path,
    expected_band: Option<BandId>,
    record_budget: u64,
) -> Result<PreparedImport, ImportFailure> {
    check_record_bytes(repo, record_budget)?;
    let outcome = import_dir(repo, expected_band).map_err(|e| match e {
        ImportError::Io { .. } => ImportFailure::Failed(e.to_string()),
        other => ImportFailure::Refused(other.to_string()),
    })?;
    if !outcome.is_writable() {
        let mut why = String::from("the band repository cannot be used");
        if !outcome.manifest.is_writable() {
            why.push_str("; its manifest is read-only for this app (newer format?)");
        }
        let blockers: Vec<String> = outcome.write_blockers().map(ToString::to_string).collect();
        push_capped(&mut why, "; ", blockers.into_iter());
        return Err(ImportFailure::Refused(why));
    }
    let conflicted: Vec<String> = outcome
        .data
        .preserved
        .iter()
        .filter(|(_, fields)| fields.contains_key(CONFLICTS_FIELD))
        .map(|(key, _)| format!("{key:?}"))
        .collect();
    if !conflicted.is_empty() {
        let mut why = format!(
            "unresolved sync conflicts in {} record(s): ",
            conflicted.len()
        );
        let mut list = String::new();
        push_capped(&mut list, ", ", conflicted.into_iter());
        why.push_str(list.trim_start_matches(", "));
        return Err(ImportFailure::Refused(why));
    }
    Ok(PreparedImport {
        repo: repo.to_path_buf(),
        warnings: outcome.issues.iter().map(ToString::to_string).collect(),
        assets: outcome.assets,
        library: outcome.data.library,
    })
}

impl PreparedImport {
    /// The repository's band.
    #[must_use]
    pub fn band(&self) -> &Band {
        &self.library.band
    }

    /// Imports every new item and keeps every changed item local (the selection "all, resolve
    /// nothing", see [`select`]); never overwrites a local record. `db_label` names the DB in
    /// error messages ("stage DB", "library database").
    pub fn commit(
        self,
        store: &Store,
        asset_dir: &Path,
        db_label: &str,
    ) -> Result<ImportReport, ImportFailure> {
        self.commit_with(store, asset_dir, db_label, select::Choice::NewOnly)
    }

    /// Copies all asset bytes into `asset_dir` and writes every record of the folder into
    /// `store`, **replacing** local versions (take incoming for everything). For the stage
    /// server, whose box has no local edits; other callers use [`Self::commit`] or
    /// [`Self::commit_selected`].
    pub fn commit_replace_all(
        self,
        store: &Store,
        asset_dir: &Path,
        db_label: &str,
    ) -> Result<ImportReport, ImportFailure> {
        let lib = self.library;
        let unfit = unfit_pages(&lib, |_| true);
        let staged = stage_assets(asset_dir, &self.repo, &self.assets)?;
        let report = ImportReport {
            band: BandEntry::from(&lib.band),
            counts: LibrarySummary {
                songs: lib.songs.len(),
                arrangements: lib.arrangements.len(),
                pages: lib.pages.len(),
                sets: lib.sets.len(),
                shows: lib.shows.len(),
                assets: lib.assets.len(),
            },
            asset_files_copied: staged.copies.len() - staged.repaired,
            asset_files_present: staged.present,
            asset_files_repaired: staged.repaired,
            warnings: self.warnings,
            selection: None,
            unfit_pages: unfit,
        };
        let added = staged.commit()?;
        store
            .write(move |w| w.save_library(&lib))
            .inspect_err(|_| {
                // Nothing references the files this import added: take them back.
                for path in &added {
                    let _ = fs::remove_file(path);
                }
            })
            .map_err(|e| store_failure(e, db_label))?;
        Ok(report)
    }
}

/// Verified copies waiting for their rename.
struct StagedAssets {
    /// Copies with "was the target missing before?" (`false` = repair of a damaged file).
    copies: Vec<(StagedAsset, bool)>,
    present: usize,
    repaired: usize,
}

impl StagedAssets {
    /// Renames every copy into place; returns the paths of files that did not exist before.
    /// On failure the files added so far are removed again (the rest are dropped as temps).
    fn commit(self) -> Result<Vec<PathBuf>, ImportFailure> {
        let mut added = Vec::new();
        for (copy, new) in self.copies {
            let target = copy.path().to_path_buf();
            if let Err(e) = copy.commit() {
                for path in &added {
                    let _ = fs::remove_file(path);
                }
                return Err(ImportFailure::Failed(format!(
                    "cannot store asset file {}: {e}",
                    target.display()
                )));
            }
            if new {
                added.push(target);
            }
        }
        Ok(added)
    }
}

/// Stages a verified copy of every repository asset that is not stored intact yet.
fn stage_assets(
    dir: &Path,
    repo: &Path,
    files: &[ImportedAsset],
) -> Result<StagedAssets, ImportFailure> {
    fs::create_dir_all(dir).map_err(|e| {
        ImportFailure::Failed(format!(
            "cannot create the asset folder {}: {e}",
            dir.display()
        ))
    })?;
    assets::remove_stale_temps(dir);
    let mut staged = StagedAssets {
        copies: Vec::new(),
        present: 0,
        repaired: 0,
    };
    for file in files {
        let target = assets::path_for(dir, &file.hash);
        let existed = match fs::symlink_metadata(&target) {
            Ok(_) => true,
            Err(e) if e.kind() == io::ErrorKind::NotFound => false,
            Err(e) => {
                return Err(ImportFailure::Failed(format!(
                    "asset file {}: {e}",
                    target.display()
                )));
            }
        };
        if existed {
            let intact = assets::is_intact(dir, &file.hash, file.size_bytes).map_err(|e| {
                ImportFailure::Failed(format!("asset file {}: {e}", target.display()))
            })?;
            if intact {
                staged.present += 1;
                continue;
            }
        }
        let src = repo.join(&file.path);
        let copy =
            assets::stage_copy(dir, &file.hash, file.size_bytes, &src).map_err(|e| match e {
                AssetFileError::Mismatch { .. } | AssetFileError::Missing(_) => {
                    ImportFailure::Refused(format!(
                        "repository asset {} changed during the import: {e}",
                        file.path
                    ))
                }
                AssetFileError::Io { .. } => ImportFailure::Failed(e.to_string()),
            })?;
        if existed {
            staged.repaired += 1;
        }
        staged.copies.push((copy, !existed));
    }
    Ok(staged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capped_lists_name_the_rest() {
        let mut s = String::from("x");
        push_capped(&mut s, "; ", (0..3).map(|i| i.to_string()));
        assert_eq!(s, "x; 0; 1; 2");
        let mut s = String::new();
        push_capped(&mut s, "; ", (0..25).map(|i| i.to_string()));
        assert_eq!(s.matches("; ").count(), MAX_REPORTED_ISSUES + 1);
        assert!(s.ends_with("; 19; and 5 more"), "{s}");
    }

    #[test]
    fn record_bytes_budget_ignores_git_and_assets() {
        let tmp = tempfile::tempdir().expect("tmp");
        let root = tmp.path();
        fs::create_dir_all(root.join("songs")).expect("songs");
        fs::create_dir_all(root.join(".git")).expect("git");
        fs::create_dir_all(root.join(ASSETS_FOLDER)).expect("assets");
        fs::write(root.join("songs/a.json"), vec![b' '; 600]).expect("a");
        fs::write(root.join("band.json"), vec![b' '; 300]).expect("band");
        fs::write(root.join(".git/pack"), vec![0; 5000]).expect("pack");
        fs::write(root.join("assets/x.pdf"), vec![0; 5000]).expect("pdf");
        assert_eq!(check_record_bytes(root, 900), Ok(()));
        assert!(matches!(
            check_record_bytes(root, 899),
            Err(ImportFailure::Refused(_))
        ));
    }
}
