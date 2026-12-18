//! Centerstage application layer (`cs-app`, M3.2a, ADR-0005): the logic shared by the stage
//! server and the management desktop, without any UI or server framework (no Tauri, no
//! axum/tokio; plain synchronous Rust on the caller's thread).
//!
//! - [`assets`]: content-addressed asset byte store (atomic writes, verified reads, streaming
//!   with a second hash); stage layout [`assets::stage_dir`], desktop layout
//!   [`assets::band_dir`].
//! - [`image`]: checks uploaded bytes as a PNG or JPEG and reads the pixel size from the
//!   header (M3.6a; no decoding).
//! - [`images`]: images in the library (M3.6a) – adding a PNG/JPEG to the band's assets for
//!   image elements on canvas pages.
//! - [`import`]: band repository import (`cs-repo v1` → DB + asset store) in two steps
//!   ([`import::prepare`], then a commit) so callers check their own preconditions in between
//!   (stage: no show loaded); preview and selective commit in [`import::select`] (M3.2b).
//! - [`library`]: the desktop library (library DB, band list, counts, song list, import with
//!   a one-at-a-time guard).
//! - [`bands`]: creating and renaming a band in the app (M3.3h; local only, sharing is M4).
//! - [`chordpro_export`]: ChordPro export of an arrangement (M3.7a) – the library pages as a
//!   `.cho` file that the text import reads back to the same lines, chords and page breaks;
//!   warnings for what ChordPro cannot hold; atomic write to a path.
//! - [`edit`]: library editing (M3.2c) – songs and arrangements: create, change, delete with
//!   a trash, undo, revision checks against lost updates, and the pending-change outbox for
//!   the later Git export.
//! - [`pages`]: pages of an arrangement (M3.3a) – create (lyrics or canvas, M3.6a),
//!   duplicate, delete, reorder through the same journal; device-local drafts (autosave) and
//!   the fit gate that lets a draft become the library version (ADR-0013).
//! - [`pdf`]: checks uploaded bytes as a PDF and counts its pages (M3.5a; signature, size,
//!   encryption, page tree – no rendering).
//! - [`pdfs`]: PDFs in the library (M3.5a) – adding a PDF to the band's assets, pages showing
//!   PDF pages, replacing a PDF in existing pages with a preview, unreferenced assets.
//! - [`members`]: band members (M3.9a) – list, create, change, delete to the trash with their
//!   personal content, through the journal.
//! - [`personal`]: members' personal content (M3.9a, ADR-0007) – per page or per song, local
//!   drafts and the stage fit gate, "make my own version", PDF pages assigned to a range of
//!   stage pages, the member's resolved view of an arrangement, unreferenced content.
//! - [`personal_pdfs`]: moving one member's personal content to a new PDF (M3.5b; each
//!   member decides, one item per call), items still on a replaced PDF, single asset lookup.
//! - [`sets`]: sets and shows (M3.4a) – set entries, set slots in shows, duration totals and
//!   the show readiness check (the stage's snapshot build), through the same journal.
//! - [`sharing`]: sharing a band through a Git host (M4.4, ADR-0019): the resumable "share
//!   this band" setup, joining from an invite, inviting and removing members at the host.
//! - [`invite`]: the `cs-invite v1` link and short code (ADR-0019 §3.2).
//! - [`dev_tls`]: development-build certificate pins for a self-signed development Git
//!   server, one configuration for the host API and the Git transport (M4.5c).
//!
//! `sharing`, `invite` and `dev_tls` need the feature `host` (default; the Git host client `cs-host`
//! with its HTTP client and OS credential store). The stage server builds without it.
//! - [`sync`]: band library sync (M4.2b) – the library DB and asset store as the local side
//!   of `cs_sync::sync_once` (snapshot, guarded publish without outbox rows, incoming
//!   deletions to the trash, outbox clearing).
//! - [`review`]: "Review changes" (M4.6) – different versions (keep mine / theirs / both)
//!   and syncs stopped by many removals (accept / restore).
//! - [`sync_status`]: the persisted sync status per band and the automatic sync policy
//!   ([`sync_status::sync_due`], M4.5c).
//! - [`teleprompter`]: the desktop's own teleprompter (M3.7c, ADR-0014): a show snapshot
//!   built like the stage's, the same `cs-live` engine behind the API, the position persisted
//!   per band with the snapshot in one transaction and restored after a crash.
//! - [`text_import`]: text and ChordPro import into an arrangement (M3.3d) – decoding,
//!   parsing, proposed page breaks with the production fit metrics, and creating the pages
//!   (fitting ones in the library, the others as draft-only pages).

pub mod assets;
pub mod bands;
pub mod chordpro_export;
#[cfg(feature = "host")]
pub mod dev_tls;
pub mod edit;
pub mod image;
pub mod images;
pub mod import;
#[cfg(feature = "host")]
pub mod invite;
pub mod library;
pub mod members;
pub mod pages;
pub mod pdf;
pub mod pdfs;
pub mod personal;
pub mod personal_pdfs;
pub mod review;
pub mod sets;
#[cfg(feature = "host")]
pub mod sharing;
pub mod sync;
pub mod sync_status;
pub mod teleprompter;
pub mod text_import;
