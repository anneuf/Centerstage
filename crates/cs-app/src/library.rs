//! The desktop library (M3.1; in `cs-app` since M3.2a): the device-local library DB, its
//! queries and the one write path (band repository import, [`crate::import`]). Plain Rust
//! without Tauri types; the desktop's Tauri commands only parse arguments and map results.
//!
//! - **Editing** (M3.2c): songs and arrangements are created, changed, deleted and undone
//!   through the methods in [`crate::edit`] (also on [`Library`]).
//! - **Device-local library DB** (ADR-0005, ADR-0014): `<data_dir>/library.sqlite3`, opened
//!   with `cs-store` (ADR-0010 settings, one writer thread). Every query is scoped by band ID.
//! - **Asset bytes** per band: `<data_dir>/bands/<band_id>/assets/<sha256>`
//!   ([`crate::assets::band_dir`]).
//! - **Single writer** (ADR-0010): `cs-store` serializes writes; in addition only one import
//!   runs at a time ([`Library::import_repository`] returns [`LibraryError::Busy`] otherwise),
//!   because an import also stages asset files.
//! - Counts are computed in SQL (`cs-store` `count_records`, `arrangement_counts`); the song
//!   list loads the band's songs only.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cs_domain::band::VoiceId;
use cs_domain::id::{
    ArrangementId, BandId, MemberId, PageId, PersonalContentId, SetEntryId, SetId, ShowId,
    ShowSetEntryId, SongId,
};
use cs_store::{Store, StoreError};
use serde::Serialize;

use crate::assets;
pub use crate::edit::{FieldError, Usage};
pub use crate::image::ImageProblem;
use crate::import::{self, ImportFailure};
pub use crate::import::{
    BandEntry, ImportPreview, ImportReport, ImportSelection, LibrarySummary, UnfitPage,
};
pub use crate::pages::FitReport;
pub use crate::pdf::PdfProblem;
pub use crate::sets::ShowCheck;

/// File name of the library DB in the data dir.
pub const LIBRARY_FILE: &str = "library.sqlite3";

/// Longest accepted search query (characters).
pub const MAX_QUERY_CHARS: usize = 200;

/// Why a library call failed. Messages are shown to the user (English; the UI adds a
/// translated headline per [`LibraryError::code`]). Nothing was written in any case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryError {
    /// An argument from the UI is malformed.
    InvalidArgument(String),
    /// The band is not in the library.
    UnknownBand(BandId),
    /// Import refused by a rule.
    Refused(String),
    /// Import refused because the preview is out of date: the library or the band folder
    /// changed since the preview (or during the import). Preview again.
    StalePreview(String),
    /// Another import is running.
    Busy,
    /// The library DB or the file system failed.
    Failed(String),
    /// Edit input failed parsing or validation, field by field ([`crate::edit`]).
    Invalid(Vec<FieldError>),
    /// The song, arrangement or undo entry is not in this band.
    NotFound(String),
    /// The record changed since the UI loaded it (its revision differs); reload and edit
    /// again. Nothing is overwritten.
    StaleRecord(String),
    /// Delete refused: the record is in use ([`Usage`] names the sets, shows and drafts).
    InUse { message: String, usage: Box<Usage> },
    /// The undo entry cannot be applied (the records changed after the edit, or restoring
    /// them would break a reference).
    UndoNotPossible(String),
    /// Undo of `create_band` refused because the band is shared or sharing started (M4.4,
    /// ADR-0019 §4.2). Code `undo_not_possible`, [`LibraryError::reason`] `shared`.
    UndoShared(String),
    /// The show cannot be opened in the teleprompter (M3.7c): the stage's snapshot build
    /// refuses it (unfit pages, broken references). The [`ShowCheck`] says what to fix, like
    /// [`Library::check_show`]. Code `show_not_loadable`.
    NotLoadable(Box<ShowCheck>),
    /// A page draft cannot leave the editor (ADR-0013 fit gate, [`crate::pages`]): it does
    /// not fit the stage frame or is structurally invalid. The draft is kept; the report says
    /// what to fix.
    DoesNotFit {
        message: String,
        report: Box<FitReport>,
    },
    /// A file offered as a PDF was refused (M3.5a, [`crate::pdfs`]): not a PDF, empty, too
    /// large, encrypted, damaged or not readable. [`LibraryError::code`] is the reason
    /// ([`PdfProblem::code`]).
    PdfRejected(PdfProblem),
    /// The member's personal layer cannot be built for the show (M3.9a, teleprompter "as
    /// member"): their personal content breaks a stage rule (an unknown asset or voice, an
    /// invalid body). Code `personal_not_loadable`; the message says which item.
    PersonalNotLoadable(String),
    /// A file offered as an image was refused (M3.6a, [`crate::images`]): not PNG/JPEG,
    /// empty, too large, damaged or an unsupported variant. [`LibraryError::code`] is the
    /// reason ([`ImageProblem::code`]).
    ImageRejected(ImageProblem),
}

impl LibraryError {
    /// A finer reason for some codes: `shared` for [`LibraryError::UndoShared`] (M4.4).
    #[must_use]
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::UndoShared(_) => Some("shared"),
            _ => None,
        }
    }

    /// Stable machine-readable code for the UI.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidArgument(_) => "invalid_argument",
            Self::UnknownBand(_) => "unknown_band",
            Self::Refused(_) => "refused",
            Self::StalePreview(_) => "stale_preview",
            Self::Busy => "busy",
            Self::Failed(_) => "failed",
            Self::Invalid(_) => "invalid_input",
            Self::NotFound(_) => "not_found",
            Self::StaleRecord(_) => "stale_record",
            Self::InUse { .. } => "in_use",
            Self::UndoNotPossible(_) | Self::UndoShared(_) => "undo_not_possible",
            Self::NotLoadable(_) => "show_not_loadable",
            Self::PersonalNotLoadable(_) => "personal_not_loadable",
            Self::DoesNotFit { .. } => "does_not_fit",
            Self::PdfRejected(problem) => problem.code(),
            Self::ImageRejected(problem) => problem.code(),
        }
    }
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidArgument(why) => write!(f, "invalid argument: {why}"),
            Self::UnknownBand(band) => write!(f, "band {band} is not in the library"),
            Self::Refused(why) | Self::StalePreview(why) => write!(f, "import refused: {why}"),
            Self::Busy => f.write_str("another import is still running"),
            Self::Failed(why)
            | Self::NotFound(why)
            | Self::StaleRecord(why)
            | Self::UndoNotPossible(why)
            | Self::UndoShared(why)
            | Self::PersonalNotLoadable(why)
            | Self::InUse { message: why, .. }
            | Self::DoesNotFit { message: why, .. } => f.write_str(why),
            Self::PdfRejected(problem) => problem.fmt(f),
            Self::ImageRejected(problem) => problem.fmt(f),
            Self::NotLoadable(check) => {
                let pages = check.unfit_pages.len();
                match &check.error {
                    Some(e) => write!(f, "the show cannot be opened: {}", e.message),
                    None => write!(
                        f,
                        "the show cannot be opened: {pages} page(s) do not fit the stage"
                    ),
                }
            }
            Self::Invalid(fields) => {
                f.write_str("invalid input: ")?;
                for (i, e) in fields.iter().enumerate() {
                    if i > 0 {
                        f.write_str("; ")?;
                    }
                    write!(f, "{}: {}", e.field, e.problem)?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for LibraryError {}

impl From<ImportFailure> for LibraryError {
    fn from(e: ImportFailure) -> Self {
        match e {
            ImportFailure::Refused(why) => Self::Refused(why),
            ImportFailure::Stale(why) => Self::StalePreview(why),
            ImportFailure::Failed(why) => Self::Failed(why),
        }
    }
}

impl From<StoreError> for LibraryError {
    fn from(e: StoreError) -> Self {
        Self::Failed(format!("library database: {e}"))
    }
}

/// One row of the song list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongRow {
    pub id: String,
    pub title: String,
    pub artist: Option<String>,
    /// Canonical key text (`F#m`), `None` when unknown.
    pub key: Option<String>,
    /// Tempo as text (`92.5`), `None` when unknown.
    pub bpm: Option<String>,
    /// Number of arrangements of the song.
    pub arrangements: usize,
}

/// The library of this device: data dir + open library DB.
pub struct Library {
    data_dir: PathBuf,
    pub(crate) store: Store,
    /// Held by imports and by adding a PDF (both stage files in the band's asset store and
    /// remove stale temp files there).
    pub(crate) import_lock: Mutex<()>,
    /// The teleprompter engines per band (M3.7c, [`crate::teleprompter`]); restored from the
    /// DB on first use.
    pub(crate) teleprompter: crate::teleprompter::Runtimes,
}

impl Library {
    /// Opens (or creates) the library DB in `data_dir` (created if missing). A damaged or
    /// zero-length DB is refused by `cs-store` and never replaced automatically.
    pub fn open(data_dir: &Path) -> Result<Self, LibraryError> {
        std::fs::create_dir_all(data_dir).map_err(|e| {
            LibraryError::Failed(format!(
                "cannot create the data folder {}: {e}",
                data_dir.display()
            ))
        })?;
        let store = Store::open(data_dir.join(LIBRARY_FILE))?;
        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            store,
            import_lock: Mutex::new(()),
            teleprompter: crate::teleprompter::Runtimes::default(),
        })
    }

    /// The data dir.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// Checkpoints and closes the DB (also done on drop, ignoring errors).
    pub fn close(self) -> Result<(), LibraryError> {
        self.store.close().map_err(LibraryError::from)
    }

    /// All bands, ordered by name (case-insensitive), then ID.
    pub fn list_bands(&self) -> Result<Vec<BandEntry>, LibraryError> {
        let mut bands: Vec<BandEntry> = self
            .store
            .read(|r| r.list_bands())?
            .into_iter()
            .map(|b| BandEntry::from(&b))
            .collect();
        bands.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(bands)
    }

    /// Record counts of `band` (one statement, counted in SQL).
    pub fn summary(&self, band: BandId) -> Result<LibrarySummary, LibraryError> {
        let counts = self.store.read(|r| r.count_records(band))?;
        counts
            .map(|c| LibrarySummary {
                songs: c.songs,
                arrangements: c.arrangements,
                pages: c.pages,
                sets: c.sets,
                shows: c.shows,
                assets: c.assets,
            })
            .ok_or(LibraryError::UnknownBand(band))
    }

    /// Songs of `band`, ordered by title (case-insensitive), then ID. `query`: every
    /// whitespace-separated term must occur (case-insensitive) in the title or the artist.
    pub fn list_songs(
        &self,
        band: BandId,
        query: Option<&str>,
    ) -> Result<Vec<SongRow>, LibraryError> {
        let terms = query_terms(query)?;
        let rows = self.store.read(|r| {
            if r.get_band(band)?.is_none() {
                return Ok(None);
            }
            let songs = r.list_songs(band)?;
            let arrangements: std::collections::HashMap<_, _> =
                r.arrangement_counts(band)?.into_iter().collect();
            let mut rows: Vec<SongRow> = songs
                .into_iter()
                .filter(|s| matches_terms(&terms, &s.title, s.artist.as_deref()))
                .map(|s| SongRow {
                    arrangements: arrangements.get(&s.id).copied().unwrap_or(0),
                    id: s.id.to_string(),
                    title: s.title,
                    artist: s.artist,
                    key: s.key.map(|k| k.to_string()),
                    bpm: s.bpm.map(|b| b.to_string()),
                })
                .collect();
            rows.sort_by(|a, b| {
                a.title
                    .to_lowercase()
                    .cmp(&b.title.to_lowercase())
                    .then_with(|| a.id.cmp(&b.id))
            });
            Ok(Some(rows))
        })?;
        rows.ok_or(LibraryError::UnknownBand(band))
    }

    /// Imports the band repository in `repo` (`cs-repo v1`) into the library (see
    /// [`import_repository`]). Only one import runs at a time.
    pub fn import_repository(&self, repo: &Path) -> Result<ImportReport, LibraryError> {
        let _guard = match self.import_lock.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::WouldBlock) => return Err(LibraryError::Busy),
            // A panicked import left nothing half-committed (all or nothing): continue.
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        };
        import_repository(&self.store, &self.data_dir, repo)
    }

    /// What importing the band repository in `repo` would do, item by item (see
    /// [`crate::import::select`]). Writes nothing.
    pub fn preview_import(&self, repo: &Path) -> Result<ImportPreview, LibraryError> {
        let prepared = import::prepare(repo, None)?;
        Ok(prepared.preview(&self.store)?)
    }

    /// Imports the items of `selection` (made from [`Self::preview_import`] of the same
    /// folder; refused if the folder or the library changed since). Only one import runs at a
    /// time.
    pub fn import_selected(
        &self,
        repo: &Path,
        selection: &ImportSelection,
    ) -> Result<ImportReport, LibraryError> {
        let _guard = match self.import_lock.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::WouldBlock) => return Err(LibraryError::Busy),
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        };
        let prepared = import::prepare(repo, None)?;
        let dir = assets::band_dir(&self.data_dir, prepared.band().id);
        Ok(prepared.commit_selected(&self.store, &dir, "library database", selection)?)
    }
}

/// Lower-cased search terms; `[]` for no query.
fn query_terms(query: Option<&str>) -> Result<Vec<String>, LibraryError> {
    let Some(q) = query else {
        return Ok(Vec::new());
    };
    if q.chars().count() > MAX_QUERY_CHARS {
        return Err(LibraryError::InvalidArgument(format!(
            "the search text is longer than {MAX_QUERY_CHARS} characters"
        )));
    }
    Ok(q.split_whitespace().map(str::to_lowercase).collect())
}

fn matches_terms(terms: &[String], title: &str, artist: Option<&str>) -> bool {
    if terms.is_empty() {
        return true;
    }
    let title = title.to_lowercase();
    let artist = artist.map(str::to_lowercase).unwrap_or_default();
    terms
        .iter()
        .all(|t| title.contains(t.as_str()) || artist.contains(t.as_str()))
}

/// Parses a band ID from the UI.
pub fn parse_band_id(s: &str) -> Result<BandId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not a band ID".into()))
}

/// Parses a song ID from the UI.
pub fn parse_song_id(s: &str) -> Result<SongId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not a song ID".into()))
}

/// Parses an arrangement ID from the UI.
pub fn parse_arrangement_id(s: &str) -> Result<ArrangementId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not an arrangement ID".into()))
}

/// Parses a voice ID (palette slug) from the UI.
pub fn parse_voice_id(s: &str) -> Result<VoiceId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not a voice ID".into()))
}

/// Parses a page ID from the UI.
pub fn parse_page_id(s: &str) -> Result<PageId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not a page ID".into()))
}

/// Parses a set ID from the UI.
pub fn parse_set_id(s: &str) -> Result<SetId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not a set ID".into()))
}

/// Parses a set entry ID from the UI.
pub fn parse_set_entry_id(s: &str) -> Result<SetEntryId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not a set entry ID".into()))
}

/// Parses a show ID from the UI.
pub fn parse_show_id(s: &str) -> Result<ShowId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not a show ID".into()))
}

/// Parses a show set slot ID from the UI.
pub fn parse_show_slot_id(s: &str) -> Result<ShowSetEntryId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not a set slot ID".into()))
}

/// Parses a member ID from the UI.
pub fn parse_member_id(s: &str) -> Result<MemberId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not a member ID".into()))
}

/// Parses a personal content ID from the UI.
pub fn parse_personal_content_id(s: &str) -> Result<PersonalContentId, LibraryError> {
    s.parse()
        .map_err(|_| LibraryError::InvalidArgument("not a personal content ID".into()))
}

/// Imports a band repository into the library DB `store` with data dir `data_dir`: the rules
/// of [`crate::import`] ([`import::PreparedImport::commit`]: new items are added, changed
/// ones stay local – nothing local is overwritten); asset bytes go to the band's folder ([`assets::band_dir`]).
pub fn import_repository(
    store: &Store,
    data_dir: &Path,
    repo: &Path,
) -> Result<ImportReport, LibraryError> {
    let prepared = import::prepare(repo, None)?;
    let dir = assets::band_dir(data_dir, prepared.band().id);
    Ok(prepared.commit(store, &dir, "library database")?)
}
