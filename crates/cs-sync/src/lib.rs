//! Centerstage band library sync (`cs-sync`; transport M4.2a, record merge and publishing
//! M4.2b; ADR-0011, ADR-0019).
//!
//! One Git repository per band (`cs-repo v1`, `cs-repo-format`). Git is used as an object
//! store, a compare-and-swap ref database and a transport – **never** for checkout, index,
//! merge or reset: the app writes the working files itself, and the record merge (M4.2b)
//! happens in the app.
//!
//! # Pieces
//!
//! - [`LibraryRepo`]: the working copy (`init`, `open`), local commits of an export
//!   ([`LibraryRepo::commit_export`], [`LibraryRepo::commit_assets`]), refs, ancestry, the
//!   fetch barriers ([`LibraryRepo::inspect`]) and the sync state file ([`SyncState`]).
//! - [`Transport`] / [`Git2Transport`]: remote head lookup, fetch into a quarantine ref,
//!   fast-forward-only push.
//! - [`fetch`], [`push`], [`push_with_retry`], [`clone_library`]: the steps with remote-rewrite
//!   detection and bounded retry.
//! - [`push_batched`] ([`upload`]): asset files in batches under a byte budget before the
//!   records (ADR-0019 §2.2), with resume, smaller batches after HTTP 413 and progress.
//! - [`RemoteUrl`] / [`CredentialSource`]: addresses without credentials; tokens only through
//!   the callback.
//! - [`merge`]: three-way record merge by JSON field with ID-keyed lists and `_conflicts`;
//!   [`dataset`]: merging whole libraries and the staging validation before publishing.
//! - [`review`]: "Review changes" (M4.6) – the open "different versions" with their authors,
//!   applying the other version of one entry, and leaving resolved entries out of the next
//!   export.
//! - [`sync_once`] ([`engine`]): one complete sync (export → commit → fetch → merge → validate
//!   → deletion guard → publish → push → clear the outbox) against a [`LocalLibrary`] (the
//!   app's database), with crash recovery and the per-band [`SyncLock`].
//!
//! # Guarantees
//!
//! - **Nothing local is lost**: no operation deletes or rewrites a local commit, the working
//!   files or the state file; a failed step leaves them as before.
//! - **No force push, no history rewrite**: pushes are fast-forward only; a remote whose
//!   branch no longer descends from the last seen head is refused
//!   ([`SyncError::RemoteRewritten`]) on fetch and on push.
//! - **Repeatable**: an interrupted fetch or push can simply run again.
//! - **Barriers**: fetched content is untrusted input; see [`inspect`].
//! - **Deterministic commits**: commits depend only on the export, the parent(s) and
//!   [`CommitMeta`] (UTC, member identity `<member-id>@members.centerstage.invalid`).

mod asset_cache;
pub mod commit;
pub mod dataset;
pub mod engine;
mod error;
pub mod inspect;
mod lock;
pub mod merge;
pub mod remote;
mod repo;
pub mod review;
pub mod state;
mod sync;
pub mod transport;
pub mod upload;

pub use commit::{CommitId, CommitIdentity, CommitMeta, MEMBER_EMAIL_DOMAIN};
pub use dataset::NewConflict;
pub use engine::{
    DeletionGuard, DeletionReview, LocalError, LocalLibrary, LocalSnapshot, PublishInfo,
    RecordCounts, ReviewDecision, Step, SyncOptions, SyncOutcome, SyncReport, removals,
    removed_keys, sync_once,
};
pub use error::{SyncError, redact};
pub use inspect::Inspection;
pub use lock::{LOCK_FILE, SyncLock};
pub use remote::{
    CredentialSource, HttpsCredentials, RemoteKind, RemotePolicy, RemoteUrl, SecretToken,
};
pub use repo::{BRANCH, CommitOutcome, LibraryRepo};
pub use review::{
    ConflictKind, OpenConflict, ReviewError, VersionAuthor, conflict_id, open_conflicts,
    with_other_version,
};
pub use state::SyncState;
pub use sync::{
    FetchOutcome, PushOutcome, clone_library, fetch, fetch_limited, push, push_with_retry,
};
pub use transport::{
    DEFAULT_CONNECT_TIMEOUT, DEFAULT_MAX_FETCH_BYTES, DEFAULT_SERVER_TIMEOUT, Git2Transport,
    MAX_HANGING_WORKERS, TransferProgress, Transport, hanging_workers, network_timeouts,
    set_network_timeouts,
};
pub use upload::{DEFAULT_UPLOAD_BUDGET, UploadOptions, UploadProgress, push_batched};
