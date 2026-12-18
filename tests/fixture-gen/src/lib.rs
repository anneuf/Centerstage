//! Synthetic fixture generator for Centerstage Mk4 tests (`cs-fixture-gen`, backlog 1.6).
//!
//! Builds complete, valid band libraries – band, members, songs, arrangements, pages, sets,
//! shows, personal content, PDF and PNG assets – from a [`Spec`] (`seed` + [`Profile`]).
//! **Synthetic only:** every text comes from the built-in nonsense vocabulary in [`words`]
//! (never real titles, lyrics, artists or band names).
//!
//! # Usage (from another crate's tests)
//!
//! ```no_run
//! use cs_fixture_gen::{Profile, Spec, generate};
//!
//! let fixture = generate(&Spec { seed: 7, profile: Profile::Medium }).expect("generate");
//! let band = &fixture.bands[0];
//! let library = &band.data.library;         // cs_domain::library::BandLibrary
//! let pdf_bytes = &band.assets;             // asset hash → bytes
//! let tricky_song = band.landmarks.many_pages_song;
//! # let _ = (library, pdf_bytes, tricky_song);
//! ```
//!
//! # Guarantees
//!
//! - **Deterministic:** the same spec gives byte-identical data on every OS. IDs come from a
//!   seeded SplitMix64 stream ([`rng`]), not from the clock; no `HashMap`, no system
//!   randomness; page geometry is exact integer arithmetic ([`metrics::Units`]).
//! - **Valid:** every record passes its `validate()`, the library passes
//!   `validate_integrity()`, every library page passes `check_fit` with
//!   [`metrics::FixtureMetrics`] (and with [`metrics::DomainTestMetrics`]), every PDF view's
//!   pages exist in its asset. [`verify`] checks all of this.
//! - Overflowing text exists only as plain-text import input ([`text_import`]); drafts are
//!   device-local and never part of a library.
//!
//! # Profiles
//!
//! - [`Profile::Small`]: golden-sized; every record type and every edge case at least once.
//! - [`Profile::Medium`]: a realistic band (40 songs, 5 members, 3 sets, 2 shows) plus the
//!   edge-case songs.
//! - [`Profile::TwoBands`]: two bands that share record IDs, titles, member names and a PDF
//!   asset, and whose names differ only in case (isolation tests).
//! - [`Profile::Stress`]: 400 songs, 60-entry sets, a 60-page song, 40-page PDF (generated on
//!   demand, never committed).

mod builder;
pub mod committed;
pub mod metrics;
pub mod pdf;
pub mod png;
pub mod rng;
pub mod text_import;
pub mod words;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use cs_domain::asset::{AssetHash, DEFAULT_PDF_LIMIT_BYTES};
use cs_domain::document::{Block, ElementKind};
use cs_domain::fit::{TextMetrics, check_fit};
use cs_domain::id::{ArrangementId, PageId, PersonalContentId, SetId, SongId};
use cs_domain::personal::{PersonalBody, validate_pdf_view};
use cs_repo_format::{BandData, ExportError, WriteError, WriteReport, export, write_to_dir};
use cs_store::{Store, StoreError};

pub use builder::CREATED_BY;

/// Fixture profile (see the crate documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Profile {
    Small,
    Medium,
    TwoBands,
    Stress,
}

impl Profile {
    /// All profiles.
    pub const ALL: [Profile; 4] = [
        Profile::Small,
        Profile::Medium,
        Profile::TwoBands,
        Profile::Stress,
    ];

    /// Command-line name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Profile::Small => "small",
            Profile::Medium => "medium",
            Profile::TwoBands => "two-bands",
            Profile::Stress => "stress",
        }
    }
}

impl fmt::Display for Profile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Profile {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        Profile::ALL
            .into_iter()
            .find(|p| p.name() == s)
            .ok_or_else(|| format!("unknown profile {s:?} (small, medium, two-bands, stress)"))
    }
}

/// What to generate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Spec {
    pub seed: u64,
    pub profile: Profile,
}

impl Default for Spec {
    /// Seed 1, small profile (the committed `repos/small` set).
    fn default() -> Self {
        Self {
            seed: 1,
            profile: Profile::Small,
        }
    }
}

/// IDs of records that represent specific edge cases, so tests can find them without
/// searching. Empty / `None` where the profile does not contain the case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Landmarks {
    /// Song with the most pages (small: 12, medium: 16, stress: 60).
    pub many_pages_song: Option<SongId>,
    /// Song with exactly one page; appears in several sets and twice in the first set.
    pub one_page_song: Option<SongId>,
    /// Pages exactly at a fit limit (height 1080 px plain, height with chord rows, width
    /// 1497 px = usable flow width with a chord touching the right edge, 21 lines at natural line
    /// height).
    pub fit_limit_pages: Vec<PageId>,
    /// No blocks / only empty lines / a single line.
    pub sparse_pages: Vec<PageId>,
    /// Song with emoji, umlauts, ß and RTL text in title, notes and lines.
    pub unicode_song: Option<SongId>,
    /// Pages with densely packed chords and chords at line start and end.
    pub dense_chord_pages: Vec<PageId>,
    /// Canvas pages with PDF views (ADR-0007 mapping on shared pages).
    pub pdf_pages: Vec<PageId>,
    /// Canvas pages with an image element.
    pub image_pages: Vec<PageId>,
    /// Page IDs that no longer exist but are still targeted by personal content.
    pub removed_pages: Vec<PageId>,
    /// Personal content whose page was removed (ADR-0007 "unreferenced").
    pub unreferenced_contents: Vec<PersonalContentId>,
    /// Arrangements without pages.
    pub empty_arrangements: Vec<ArrangementId>,
    /// Song that appears in several sets ([`Landmarks::one_page_song`]).
    pub repeated_song: Option<SongId>,
    /// Song that is the last of set 1 and the first of set 2 (ADR-0006 boundary).
    pub boundary_song: Option<SongId>,
    /// A set without entries (in no show).
    pub empty_set: Option<SetId>,
}

/// One generated band.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedBand {
    /// Directory name in multi-band layouts (`small`, `medium`, `band-a`, `band-b`, `stress`).
    pub dir_name: String,
    /// The data set (library in canonical order, fixed manifest values).
    pub data: BandData,
    /// Asset bytes by hash (PDFs, PNG).
    pub assets: BTreeMap<AssetHash, Vec<u8>>,
    pub landmarks: Landmarks,
}

impl GeneratedBand {
    /// The complete band repository file set (relative path → bytes, assets included).
    pub fn file_map(&self) -> Result<BTreeMap<String, Vec<u8>>, GenError> {
        let files = export(&self.data).map_err(GenError::Export)?;
        files.to_file_map(&self.assets).map_err(GenError::Write)
    }

    /// Writes the band repository into `dir` (created if missing) with `cs-repo-format`'s
    /// writer.
    pub fn write_repo(&self, dir: &Path) -> Result<WriteReport, GenError> {
        std::fs::create_dir_all(dir).map_err(|source| GenError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        let files = export(&self.data).map_err(GenError::Export)?;
        write_to_dir(dir, &files, &self.assets).map_err(GenError::Write)
    }
}

/// The output of [`generate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixture {
    pub spec: Spec,
    /// One band, or two for [`Profile::TwoBands`].
    pub bands: Vec<GeneratedBand>,
}

/// Generates the fixture for `spec`.
pub fn generate(spec: &Spec) -> Result<Fixture, GenError> {
    Ok(Fixture {
        spec: *spec,
        bands: builder::generate(spec)?,
    })
}

/// Creates a new `cs-store` database at `path` holding every band of `fixture`. Refuses to
/// touch an existing file.
pub fn write_db(path: &Path, fixture: &Fixture) -> Result<(), GenError> {
    if path.exists() {
        return Err(GenError::Exists(path.to_path_buf()));
    }
    let store = Store::open(path).map_err(GenError::Store)?;
    for band in &fixture.bands {
        let lib = band.data.library.clone();
        store
            .write(move |w| w.save_library(&lib))
            .map_err(GenError::Store)?;
    }
    store.close().map_err(GenError::Store)
}

/// Checks a generated band: record validation, integrity, fit with `metrics` for every page,
/// PDF views against their assets, asset sizes against the bytes. Returns every problem.
pub fn verify_with(band: &GeneratedBand, metrics: &dyn TextMetrics) -> Result<(), Vec<String>> {
    let lib = &band.data.library;
    let mut errors: Vec<String> = Vec::new();
    let mut push = |what: String, errs: Vec<cs_domain::ValidationError>| {
        errors.extend(errs.into_iter().map(|e| format!("{what}: {e}")));
    };
    if let Err(e) = lib.band.validate() {
        push("band".into(), e);
    }
    for r in &lib.members {
        if let Err(e) = r.validate() {
            push(format!("member {}", r.id), e);
        }
    }
    for r in &lib.songs {
        if let Err(e) = r.validate() {
            push(format!("song {}", r.id), e);
        }
    }
    for r in &lib.arrangements {
        if let Err(e) = r.validate() {
            push(format!("arrangement {}", r.id), e);
        }
    }
    for r in &lib.pages {
        if let Err(e) = r.validate() {
            push(format!("page {}", r.id), e);
        }
    }
    for r in &lib.sets {
        if let Err(e) = r.validate() {
            push(format!("set {}", r.id), e);
        }
    }
    for r in &lib.shows {
        if let Err(e) = r.validate() {
            push(format!("show {}", r.id), e);
        }
    }
    for r in &lib.personal_contents {
        if let Err(e) = r.validate() {
            push(format!("personal content {}", r.id), e);
        }
    }
    for r in &lib.assets {
        if let Err(e) = r.validate(DEFAULT_PDF_LIMIT_BYTES) {
            push(format!("asset {}", r.hash), e);
        }
    }
    if let Err(e) = lib.validate_integrity() {
        errors.extend(e.into_iter().map(|e| format!("integrity: {e}")));
    }
    for page in &lib.pages {
        for v in check_fit(page, metrics) {
            errors.push(format!("fit: page {}: {} {:?}", page.id, v.path, v.kind));
        }
    }
    // PDF views (pages and personal content) against their assets.
    let mut views = Vec::new();
    for page in &lib.pages {
        for block in &page.document.blocks {
            if let Block::Canvas { elements } = block {
                for el in elements {
                    if let ElementKind::PdfView(v) = &el.kind {
                        views.push((format!("page {}", page.id), v));
                    }
                }
            }
        }
    }
    for pc in &lib.personal_contents {
        if let PersonalBody::PdfView(v) = &pc.body {
            views.push((format!("personal content {}", pc.id), v));
        }
    }
    for (what, view) in views {
        match lib.assets.iter().find(|a| a.hash == view.asset) {
            Some(asset) => {
                if let Err(e) = validate_pdf_view(view, asset) {
                    errors.extend(e.into_iter().map(|e| format!("{what}: {e}")));
                }
            }
            None => errors.push(format!("{what}: asset {} missing", view.asset)),
        }
    }
    for asset in &lib.assets {
        match band.assets.get(&asset.hash) {
            Some(bytes) if bytes.len() as u64 == asset.size_bytes => {}
            Some(_) => errors.push(format!("asset {}: size differs from bytes", asset.hash)),
            None => errors.push(format!("asset {}: no bytes", asset.hash)),
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// [`verify_with`] using [`metrics::FixtureMetrics`].
pub fn verify(band: &GeneratedBand) -> Result<(), Vec<String>> {
    verify_with(band, &metrics::FixtureMetrics)
}

/// Generator errors.
#[derive(Debug)]
pub enum GenError {
    /// A generator invariant failed (a bug in this crate).
    Invariant(String),
    /// `cs-repo-format` refused the data set.
    Export(ExportError),
    /// Writing (or reading asset bytes) failed.
    Write(WriteError),
    /// `cs-store` failed.
    Store(StoreError),
    /// File system error.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The target file already exists.
    Exists(PathBuf),
}

impl fmt::Display for GenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GenError::Invariant(m) => write!(f, "generator invariant failed: {m}"),
            GenError::Export(e) => write!(f, "export refused: {e}"),
            GenError::Write(e) => write!(f, "write failed: {e}"),
            GenError::Store(e) => write!(f, "store failed: {e}"),
            GenError::Io { path, source } => write!(f, "{}: {source}", path.display()),
            GenError::Exists(p) => write!(f, "{} already exists", p.display()),
        }
    }
}

impl std::error::Error for GenError {}
