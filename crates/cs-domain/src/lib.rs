//! Centerstage domain model (`cs-domain`).
//!
//! Pure domain types and validation with no I/O (ADR-0005): no filesystem, network, clock or
//! database access. The only non-deterministic functions are the `new_v7()` ID constructors in
//! [`id`]. The contract this crate implements is `docs/architecture/contracts/domain-model.md`.
//!
//! Conventions:
//! - Value types (IDs, [`key::MusicalKey`], [`song::Bpm`], [`band::Rgb`], [`show::ShowDate`],
//!   ...) validate when they are parsed or constructed, so invalid values cannot exist.
//! - Records (song, page, set, ...) have plain public fields and a `validate()` that returns
//!   every violated rule (`Result<(), Vec<ValidationError>>`).
//! - Cross-record rules (references, band isolation, page ownership) live in
//!   [`library::BandLibrary::validate_integrity`].
//! - The "fit" rule for pages (ADR-0013) is [`fit::check_fit`] with caller-supplied font metrics;
//!   [`metrics::ArimoMetrics`] (the bundled stage font) is the production implementation.
//! - Serde derives use the contract's snake_case field names; deterministic file formatting
//!   belongs to `cs-repo-format`.
//! - Feature `json-schema`: `schemars::JsonSchema` for every serialized type (derived where
//!   serde is derived, hand-written in [`schema`] where serde is hand-written). Used by
//!   `cs-schema-export` to generate the contract schemas (M1.3, ADR-0004).

pub mod arrangement;
pub mod asset;
pub mod band;
pub mod document;
pub mod error;
pub mod fit;
pub mod id;
pub mod key;
pub mod library;
pub mod metrics;
pub mod page;
pub mod personal;
#[cfg(feature = "json-schema")]
pub mod schema;
pub mod set;
pub mod show;
pub mod song;

pub use error::{ParseError, ValidationError, ValidationErrorKind};

/// Deterministic IDs for unit tests.
#[cfg(test)]
pub(crate) mod test_ids {
    /// An ID of any typed kind built from a small number (`0193c3f0-0000-7000-8000-<n>`).
    pub(crate) fn id<T: From<uuid::Uuid>>(n: u128) -> T {
        let base: u128 = 0x0193_c3f0_0000_7000_8000_0000_0000_0000;
        T::from(uuid::Uuid::from_u128(base | n))
    }
}
