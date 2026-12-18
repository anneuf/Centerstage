//! `cs-stage-server import <config.json> <repo-dir>`: imports a band repository (`cs-repo v1`)
//! into the stage DB (interim until the stage box's Git sync, M4; contract `loopback-api.md`).
//!
//! Rules: the repository's band must be the configured `band_id`; refused while the persisted
//! live session is `prepared`, `live` or `paused`; everything else (record budget, write
//! blockers, conflicts, asset staging/rollback/repair, one-transaction library write) is the
//! shared import of `cs-app` ([`cs_app::import`]), with the asset store
//! `<data_dir>/assets/<sha256>` ([`cs_app::assets::stage_dir`]).
//!
//! Pages that fail the stage fit check (ADR-0013 defence in depth) are imported anyway and
//! listed in [`ImportSummary::unfit_pages`] (the CLI prints one `WARN` line per page and exits
//! 0): the import never discards band data; the refusal happens when a show using such a page
//! is loaded (`load_show`).
//!
//! Limits of this interim tool: records are inserted or updated, never deleted (a show removed
//! from the repository stays in the stage DB); stored asset files are never deleted. The
//! persisted phase is read from the stage DB; a server running at the same time is not locked
//! out (SQLite serializes the writes), so stop it or keep it idle. Two imports must not run at
//! the same time (each removes the other's temp files on start).

use std::fmt;
use std::path::Path;

use cs_app::import::{self as app_import, ImportReport};
use cs_live::Phase;
use cs_store::Store;

use crate::config::Config;

/// Exit code: imported.
pub const EXIT_OK: u8 = 0;
/// Exit code: the stage DB could not be opened or written.
pub const EXIT_FAILED: u8 = 1;
/// Exit code: usage or config error.
pub const EXIT_USAGE: u8 = 2;
/// Exit code: refused (band mismatch, not a band repository, write blockers, invalid data,
/// show loaded). Nothing was written.
pub const EXIT_REFUSED: u8 = 3;

/// What was imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSummary {
    pub songs: usize,
    pub arrangements: usize,
    pub pages: usize,
    pub sets: usize,
    pub shows: usize,
    pub assets: usize,
    /// Asset files copied into the byte store by this import (new ones).
    pub asset_files_copied: usize,
    /// Asset files already stored intact (skipped).
    pub asset_files_present: usize,
    /// Stored asset files that failed verification and were replaced by the verified copy.
    pub asset_files_repaired: usize,
    /// Harmless repository issues (reported, not blocking).
    pub warnings: Vec<String>,
    /// Imported pages that fail the stage fit check (ADR-0013), one line each ("song …
    /// (arrangement …), page N: problem"). Imported anyway (band data is never discarded);
    /// a show that uses one is refused by `load_show` until the page is fixed.
    pub unfit_pages: Vec<String>,
}

impl fmt::Display for ImportSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "imported {} songs, {} arrangements, {} pages, {} sets, {} shows, {} asset records; \
             asset files: {} copied, {} already present, {} repaired",
            self.songs,
            self.arrangements,
            self.pages,
            self.sets,
            self.shows,
            self.assets,
            self.asset_files_copied,
            self.asset_files_present,
            self.asset_files_repaired
        )?;
        if !self.unfit_pages.is_empty() {
            write!(
                f,
                "; {} page(s) do not fit the stage (see the warnings)",
                self.unfit_pages.len()
            )?;
        }
        Ok(())
    }
}

/// Why the import did not happen.
#[derive(Debug)]
pub enum ImportFailure {
    /// Refused by a rule; nothing was written.
    Refused(String),
    /// The stage DB failed.
    Failed(String),
}

impl ImportFailure {
    /// The process exit code.
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Refused(_) => EXIT_REFUSED,
            Self::Failed(_) => EXIT_FAILED,
        }
    }
}

impl fmt::Display for ImportFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(why) => write!(f, "import refused: {why}"),
            Self::Failed(why) => write!(f, "import failed: {why}"),
        }
    }
}

impl std::error::Error for ImportFailure {}

impl From<app_import::ImportFailure> for ImportFailure {
    fn from(e: app_import::ImportFailure) -> Self {
        match e {
            // The stage server never commits a preview selection; a stale library is a
            // refusal like any other here.
            app_import::ImportFailure::Refused(why) | app_import::ImportFailure::Stale(why) => {
                Self::Refused(why)
            }
            app_import::ImportFailure::Failed(why) => Self::Failed(why),
        }
    }
}

impl From<ImportReport> for ImportSummary {
    fn from(r: ImportReport) -> Self {
        Self {
            songs: r.counts.songs,
            arrangements: r.counts.arrangements,
            pages: r.counts.pages,
            sets: r.counts.sets,
            shows: r.counts.shows,
            assets: r.counts.assets,
            asset_files_copied: r.asset_files_copied,
            asset_files_present: r.asset_files_present,
            asset_files_repaired: r.asset_files_repaired,
            warnings: r.warnings,
            unfit_pages: r.unfit_pages.iter().map(ToString::to_string).collect(),
        }
    }
}

/// Imports `repo` into the stage DB of `config` (see the module docs).
pub fn import_repository(config: &Config, repo: &Path) -> Result<ImportSummary, ImportFailure> {
    let band = config.band_id;
    let prepared = app_import::prepare(repo, Some(band))?;
    std::fs::create_dir_all(&config.data_dir).map_err(|e| {
        ImportFailure::Failed(format!(
            "cannot create the data dir {}: {e}",
            config.data_dir.display()
        ))
    })?;
    let store = Store::open(config.db_path())
        .map_err(|e| ImportFailure::Failed(format!("cannot open the stage DB: {e}")))?;
    let result = (|| {
        let live = store
            .read(|r| r.load_live_state(band))
            .map_err(|e| ImportFailure::Failed(format!("cannot read the live session: {e}")))?;
        if let Some(phase) = live
            .map(|s| s.state.phase)
            .filter(|p| matches!(p, Phase::Prepared | Phase::Live | Phase::Paused))
        {
            return Err(ImportFailure::Refused(format!(
                "a show is loaded (phase {phase:?}); end the show first"
            )));
        }
        let report = prepared.commit_replace_all(&store, &config.asset_dir(), "stage DB")?;
        Ok(ImportSummary::from(report))
    })();
    let closed = store.close();
    let summary = result?;
    closed.map_err(|e| ImportFailure::Failed(format!("closing the stage DB: {e}")))?;
    Ok(summary)
}
