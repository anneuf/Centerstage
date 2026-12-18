//! Show snapshot `cs-snapshot v1` (M2.2, ADR-0015; contract
//! `docs/architecture/contracts/show-snapshot.md`).
//!
//! A snapshot is the immutable, self-contained document of one show that every client renders
//! from: band render settings, show metadata, the set occurrences in show order with resolved
//! entries, every used page (`cs.page/1` documents) and the metadata of every used asset. Asset
//! bytes travel separately by hash. Its `snapshot_id` is the SHA-256 of the canonical JSON of
//! everything else, so identical data gives identical IDs on every platform.
//!
//! Personal content is per member and lives in a separate [`PersonalLayer`] bound to a
//! `snapshot_id`, with its own content hash.
//!
//! Every page a snapshot includes must pass the stage compliance check ([`compliance`]:
//! structure and fit with the production font metrics, ADR-0013); [`build_snapshot`] refuses
//! the show otherwise ([`SnapshotError::PagesNotCompliant`]).
//!
//! Pure: no I/O, no clock, no randomness; builds for `wasm32-unknown-unknown`.
//!
//! ```no_run
//! # fn demo(lib: &cs_domain::library::BandLibrary, show: cs_domain::id::ShowId, member: cs_domain::id::MemberId) -> Result<(), cs_snapshot::SnapshotError> {
//! use cs_snapshot::{BuildOptions, Snapshot, PersonalLayer, build_personal_layer, build_snapshot};
//!
//! let snap = build_snapshot(lib, show, &BuildOptions::default())?;
//! let bytes = snap.to_bytes();                       // store / transfer
//! let loaded = Snapshot::from_bytes(&bytes)?;          // verifies hash + structure
//! let plan = loaded.navigation_plan();                // for cs_live::LiveEngine
//! let layer = build_personal_layer(lib, &loaded, member)?;
//! let layer = PersonalLayer::from_bytes(&layer.to_bytes(), &loaded)?;
//! # let _ = (plan, layer); Ok(()) }
//! ```

mod check;
pub mod compliance;
mod error;
mod model;
mod personal;
mod snapshot;

pub use compliance::{NonCompliantPage, PageProblem, page_problems};
pub use error::SnapshotError;
pub use model::{
    FORMAT, FORMAT_VERSION, PERSONAL_FORMAT, PersonalLayerBody, SnapshotAsset, SnapshotBand,
    SnapshotBody, SnapshotEntry, SnapshotSet, SnapshotShow,
};
pub use personal::{LAYER_ID_KEY, PersonalLayer, PersonalResolved, build_personal_layer};
pub use snapshot::{BuildOptions, DEFAULT_CREATED_BY, SNAPSHOT_ID_KEY, Snapshot, build_snapshot};
