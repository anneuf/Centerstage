//! Centerstage band repository format `cs-repo v1` (`cs-repo-format`, M1.5).
//!
//! Deterministic export of a band's synchronized data into the band repository file layout and
//! import back (contract `docs/architecture/contracts/band-repository-format.md`, ADR-0011).
//! Pure file format: no SQL, no Git, no network. `cs-sync` (M4) builds on it.
//!
//! # API
//!
//! ```no_run
//! # fn demo(lib: cs_domain::library::BandLibrary, assets: std::collections::BTreeMap<cs_domain::asset::AssetHash, Vec<u8>>) -> Result<(), Box<dyn std::error::Error>> {
//! use std::path::Path;
//! use cs_repo_format::{BandData, export, import_dir, write_to_dir};
//!
//! let files = export(&BandData::new(lib))?;                    // pure: data set → file set
//! let report = write_to_dir(Path::new("clone"), &files, &assets)?; // atomic, minimal writes
//! let outcome = import_dir(Path::new("clone"), None)?;          // files → data set + issues
//! if !outcome.is_writable() { /* read-only: show outcome.write_blockers() */ }
//! # Ok(()) }
//! ```
//!
//! - [`export`] → [`ExportFiles`] (every text file's exact bytes + asset references).
//! - [`write_to_dir`] → [`WriteReport`] (written / unchanged / removed), with an
//!   [`AssetSource`] for asset bytes that are not in the directory yet.
//! - [`import_dir`] / [`import_files`] → [`ImportOutcome`] (data set, manifest, verified
//!   assets, issues) or a fatal [`ImportError`].
//!
//! # Layout (see [`layout`])
//!
//! The contract layout plus two files the contract does not list yet (proposed contract
//! change, see `NOTES.md`): `band.json` (record `band/1`: name, voice palette, locale, key
//! notation – needed
//! to rebuild a library) and `asset-meta/<sha256>.json` (record `asset/1`: MIME type, size,
//! original name, PDF page count – not derivable from the bytes without parsing PDFs). Asset
//! bytes stay in `assets/<sha256>.<ext>`, which stays an immutable, never-deleted folder.
//!
//! # Record files
//!
//! Canonical JSON ([`canonical`]): UTF-8, LF, no BOM, 2-space indent, keys sorted by bytes at
//! every level, one trailing newline. Every record carries `schema` (`"song/1"`, ...), `id`
//! (= file stem; the hash for assets) and `band_id` (= manifest band; the band's own ID in
//! `band.json`).
//!
//! **Unknown top-level fields are preserved** ([`BandData::preserved`]): read verbatim,
//! written back unchanged. This keeps `_conflicts` (ADR-0011) intact and lets an older app
//! rewrite a record that a newer app extended with an additive top-level field without losing
//! it. Unknown *nested* fields cannot be preserved through the typed domain model; a record
//! that would lose data on rewrite is still imported but reported as
//! [`IssueKind::WouldLoseData`], which makes the repository read-only.
//!
//! # Import: fatal vs. reported
//!
//! Fatal ([`ImportError`], no data set): root not a directory, unlistable directory, more than
//! [`limits::MAX_ENTRIES`] entries, `manifest.json` missing / too large / invalid / not
//! `cs-repo` / other band than expected, `band.json` missing or invalid.
//!
//! Reported ([`ImportIssue`]), the rest of the repository is still read:
//! - ignored, does not block writing (the writer never touches these): unsafe paths, paths
//!   outside the layout, invalid names, symlinks, special files, orphan asset files;
//! - skipped or damaged, **blocks writing** ([`IssueKind::blocks_writing`]): oversized files,
//!   unreadable files, invalid JSON, invalid records, unsupported schema versions, ID / band /
//!   folder mismatches, failed domain validation, lossy records, integrity errors, missing
//!   asset files, asset hash or size mismatches, and a manifest that requires a newer reader.
//!   Writing back a data set without a skipped record would delete that record's file, so the
//!   app must sync read-only until the problem is resolved (ADR-0011).
//!
//! Limits ([`limits`]): record files 1 MiB, manifest 64 KiB, assets 50 MiB (the domain PDF
//! limit, applied to every asset type).
//!
//! Not checked here: the page fit rule (`cs_domain::fit::check_fit`) needs the renderer's font
//! metrics; the caller runs it after import (ADR-0013 defence in depth).
//!
//! # Device-local data
//!
//! [`BandData`] holds a `cs_domain` [`BandLibrary`](cs_domain::library::BandLibrary) and JSON
//! read from repository files. Band accounts, page drafts and live state are `cs-store` /
//! `cs-live` types this crate does not depend on, so they cannot be passed to [`export`].

pub mod canonical;
mod data;
mod export;
mod hash;
mod import;
pub mod layout;
pub mod limits;
mod manifest;
mod record;
mod write;

pub use data::{BandData, CONFLICTS_FIELD, Fields, RecordKey, RepoMeta, default_created_by};
pub use export::{AssetFile, ExportError, ExportFiles, RecordErrors, export};
pub use hash::sha256_hex;
pub use import::{
    ImportError, ImportIssue, ImportOutcome, ImportedAsset, IssueKind, import_dir, import_files,
};
pub use manifest::{
    FORMAT, FORMAT_VERSION, MIN_READER_VERSION, Manifest, ManifestError, SUPPORTED_READER_VERSION,
    parse_manifest,
};
pub use write::{AssetSource, DirAssetSource, WriteError, WriteReport, write_to_dir};
