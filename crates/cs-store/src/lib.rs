//! Centerstage SQLite persistence (`cs-store`, M1.4).
//!
//! The only crate that issues SQL (ADR-0005). It persists the `cs-domain` records band by band
//! and the device-local data (band accounts, page drafts), following ADR-0010 (durability),
//! ADR-0013 (drafts) and ADR-0014 (band accounts).
//!
//! # Usage
//!
//! ```no_run
//! # fn demo(song: cs_domain::song::Song) -> cs_store::Result<()> {
//! let store = cs_store::Store::open("library.sqlite3")?;
//! let band = song.band_id;
//! store.write(move |w| w.upsert_song(band, &song))?; // returns after COMMIT
//! let songs = store.read(|r| r.list_songs(band))?;
//! # Ok(()) }
//! ```
//!
//! # Threading and durability (ADR-0010)
//!
//! - Every connection: `journal_mode=WAL` (verified), `synchronous=FULL`, `foreign_keys=ON`,
//!   `busy_timeout` 5 s, `journal_size_limit` 64 MiB; all tables `STRICT`.
//! - One writer thread owns the read-write connection. [`Store::write`] sends a closure, which
//!   runs inside `BEGIN IMMEDIATE`; the call returns only after `COMMIT` returned. An error or
//!   panic in the closure rolls the transaction back. Writes are serialized; no async runtime.
//! - Reads ([`Store::read`]) run on the caller's thread on read-only connections from a small
//!   pool, each closure inside one read transaction (consistent snapshot).
//! - [`Store::close`] / drop: `PRAGMA wal_checkpoint(TRUNCATE)`, then close.
//!
//! # Schema ([`SCHEMA_VERSION`]: v1 band data + device-local, v2 live session, v3 edit journal,
//! v4 draft position, v5 local snapshots, v6 personal drafts and personal layers, v7 member host
//! accounts, band setup and band remotes, v8 sync status)
//!
//! Band data (synchronized; every table has `band_id`, primary key `(band_id, id)`, every
//! reference is a composite foreign key that includes `band_id`, so a record can never point
//! into another band; all foreign keys are deferred and checked at commit):
//!
//! | Table | Content |
//! | --- | --- |
//! | `bands` | name, `settings` JSON (voice palette, locale, key notation) |
//! | `members` | display name, `instruments` JSON, role, active |
//! | `songs` | metadata (key as canonical text `F#m`, BPM as hundredths, time signature `n/m`), `tags` JSON array, `extra` JSON object; FK `(band_id, id, default_arrangement_id)` → `arrangements(band_id, song_id, id)` (the default arrangement belongs to the song) |
//! | `arrangements` | song, name, overrides, notes |
//! | `arrangement_pages` | `page_ids` order: `(arrangement_id, position, page_id)`, `page_id` unique per band |
//! | `pages` | layout, design size, `style` JSON, `document` JSON (`cs.page/1`); FK to its listing in `arrangement_pages`, so every page is listed exactly once, in its own arrangement |
//! | `sets` + `set_entries` | ordered entries `(set_id, position, id, song_id, arrangement_id?, overrides, note)`; an entry's arrangement must belong to its song |
//! | `shows` + `show_set_entries` | date, venue, notes; ordered set slots with labels |
//! | `personal_contents` | member, arrangement, scope (`page` + `target_page_id` / `song`), `body` JSON; no FK on the target page (ADR-0007) |
//! | `assets` | metadata only (`hash`, MIME, size, name, PDF page count); bytes stay in files |
//!
//! Store-managed `updated_at` (UTC ms) columns exist on every record table; they are not part
//! of the domain records.
//!
//! Device-local (never synchronized, never returned by [`Reader::load_library`], no foreign
//! keys into band data so library changes can neither block nor discard them):
//!
//! | Table | Content |
//! | --- | --- |
//! | `band_accounts` | one per band: member, display name, data source, `credential_ref` (keystore entry name only), `last_opened` |
//! | `page_drafts` | `(band_id, page_id)`: the complete edited `Page` JSON, `arrangement_id`, `base_revision` (NULL = new page), `fit_status`, `updated_at`; since v4 `position_hint` (JSON [`DraftPosition`], intended place of a draft-only page; [`Writer::set_page_draft_position`]) |
//!
//! Device-local since schema v2 (M2.3, stage server; same rules as above):
//!
//! | Table | Content |
//! | --- | --- |
//! | `live_session` | one per band (stage server: the stage position; desktop library since M3.7c: the teleprompter position): `session_id`, `snapshot_id` (NULL = no show loaded), `revision`, `state` (`cs_live::LiveState` JSON); [`Writer::save_live_state`] / [`Reader::load_live_state`] |
//!
//! Device-local since schema v5 (M3.7c, desktop teleprompter; same rules as above):
//!
//! | Table | Content |
//! | --- | --- |
//! | `local_snapshots` | `(band_id, snapshot_id)`: the canonical `cs-snapshot v1` bytes a `live_session` row names (written in the same transaction); [`Writer::save_local_snapshot`] / [`Reader::load_local_snapshot`] / [`Reader::list_local_snapshot_ids`] / [`Writer::retain_local_snapshots`] |
//!
//! Device-local since schema v6 (M3.9a, member views; same rules as above):
//!
//! | Table | Content |
//! | --- | --- |
//! | `personal_drafts` | `(band_id, personal_content_id)`: the complete edited `PersonalContent` JSON, `member_id`, `arrangement_id`, `base_revision` (NULL = not in the library), `fit_status`, `updated_at`; [`Writer::save_personal_draft`] / [`Reader::get_personal_draft`] / [`Reader::list_personal_drafts`] / [`Writer::delete_personal_draft`] |
//! | `local_personal_layers` | one per band: the member's `cs-snapshot` personal layer for the teleprompter's open snapshot (`snapshot_id`, `layer_id`, `member_id`, `member_name`, bytes), written with the `live_session` row; [`Writer::set_local_personal_layer`] / [`Reader::load_local_personal_layer`] |
//!
//! Since schema v7 (M4.4, band setup; ADR-0019): `members.host_accounts` (JSON array of
//! `HostAccount`, NULL = none; band data) and two device-local tables (same rules as above):
//!
//! | Table | Content |
//! | --- | --- |
//! | `band_setup` | one per band while "share this band" / "join a band" runs: `kind` ([`SetupKind`]), `state` JSON owned by `cs-app`; [`Writer::put_band_setup`] / [`Reader::get_band_setup`] / [`Reader::list_band_setups`] / [`Writer::delete_band_setup`] |
//! | `band_remotes` | one per linked band: host, repository and host account as JSON owned by `cs-app` (never a token); [`Writer::put_band_remote`] / [`Reader::get_band_remote`] / [`Writer::delete_band_remote`] |
//!
//! Device-local since schema v8 (M4.5c, sync status; ADR-0019 §4; same rules as above):
//!
//! | Table | Content |
//! | --- | --- |
//! | `sync_status` | one per linked band: last attempt, last success (UTC ms), last error code, failures in a row, pending changes at the end of the last attempt; [`Writer::record_sync_attempt`] / [`Writer::record_sync_result`] / [`Reader::get_sync_status`] / [`Writer::delete_sync_status`] |
//!
//! Device-local since schema v9 (M4.6, "Review changes"; ADR-0011, ADR-0019 §4.2; same rules
//! as above):
//!
//! | Table | Content |
//! | --- | --- |
//! | `sync_review_items` | `(band_id, item_id)`: one "different versions" entry found by a sync (`item` JSON owned by `cs-app`), the musician's choice once made; [`Writer::replace_review_items`] / [`Reader::list_review_items`] / [`Reader::get_review_item`] / [`Writer::resolve_review_item`] |
//! | `sync_deletion_review` | one per band while a sync is stopped by the mass deletion guard (`review` JSON owned by `cs-app`) and the decision ([`DeletionDecision`]); [`Writer::put_deletion_review`] / [`Reader::get_deletion_review`] / [`Writer::decide_deletion_review`] / [`Writer::delete_deletion_review`] |
//!
//! Device-local since schema v3 (M3.2c, library editing in `cs-app`; same rules as above;
//! written in the same transaction as the edit they describe):
//!
//! | Table | Content |
//! | --- | --- |
//! | `pending_changes` | outbox: one row per locally changed band-data record (`record_type`, `record_id`, `upsert`/`delete`), `seq` never reused; [`Writer::record_pending_change`] / [`Reader::list_pending_changes`] / [`Writer::clear_pending_changes`] |
//! | `undo_log` | undoable edits: `action`, `subject` JSON, `trash` (deletions, kept until removed), records `before` / `after` as JSON; [`Writer::push_undo`] / [`Reader::list_undo`] / [`Writer::prune_undo`] |
//!
//! # Repository rules
//!
//! Every band-data call takes the [`BandId`](cs_domain::id::BandId) it is scoped to and
//! filters on it; a record whose own `band_id` differs is refused
//! ([`StoreError::BandMismatch`]). Upserts validate with the record's `validate()` first
//! ([`StoreError::Validation`]). `get_*` returns `Ok(None)` when absent; `list_*` is ordered
//! by ID (assets by hash). Deletes never cascade to referenced data:
//! [`StoreError::StillReferenced`] names the dependents. Owned children (page order, set
//! entries, show slots, the empty arrangements of a deleted song) go with their record. A page
//! deletion keeps the page's personal content (unreferenced, ADR-0007) and its local draft.
//! Records that reference each other (song ↔ default arrangement, arrangement ↔ new page) are
//! saved in the same [`Store::write`]; dangling references fail the commit with
//! [`StoreError::ForeignKeyViolation`].
//!
//! # Not in this crate (yet)
//!
//! - Automatic recovery: [`Store::open`] refuses a damaged file
//!   ([`StoreError::IntegrityCheckFailed`]); moving it aside and restoring the newest good
//!   backup, backup rotation (keep N) and backups at show end are left to the caller (`cs-app`
//!   / `stage-server`); the building blocks are [`Store::quick_check`] and
//!   [`Store::backup_to`].
//! - Show snapshot files (the stage server keeps them as files; the desktop keeps its
//!   teleprompter snapshot in `local_snapshots`), device profiles (later steps).
//! - Asset bytes, sync base revisions and the export itself (`cs-sync`; the outbox table it
//!   reads is here since v3).

mod db;
pub mod error;
mod journal;
mod live;
mod local;
mod personal_local;
mod repo;
mod review_local;
mod schema;
mod setup_local;
mod store;
mod sync_local;

pub use db::{BUSY_TIMEOUT, ConnectionSettings, JOURNAL_SIZE_LIMIT_BYTES};
pub use error::{FkViolation, RecordRef, RecordType, Result, StoreError};
pub use journal::{PendingChange, PendingChangeRow, StoredUndo, UndoRecord};
pub use live::{LiveSession, is_snapshot_id};
pub use local::{BandAccount, DataSource, DraftPosition, FitStatus, PageDraft, StoredPageDraft};
pub use personal_local::{LocalPersonalLayer, PersonalDraft, StoredPersonalDraft};
pub use repo::library::RecordCounts;
pub use review_local::{DeletionDecision, DeletionReviewRow, ReviewItemRow};
pub use schema::SCHEMA_VERSION;
pub use setup_local::{BandSetupRow, SetupKind};
pub use store::{Reader, Store, Writer};
pub use sync_local::SyncStatusRow;

#[cfg(test)]
mod tests;
