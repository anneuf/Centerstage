//! Schema migrations (`PRAGMA user_version`, ADR-0010) and the v1 schema.
//!
//! Rules:
//! - `MIGRATIONS[i]` brings the schema from version `i` to `i + 1`; each step runs in its own
//!   `BEGIN IMMEDIATE` transaction together with its `user_version` bump, so a crash leaves
//!   either the old or the new version, never a mix.
//! - A database with a newer `user_version` than [`SCHEMA_VERSION`] is refused.
//! - Before migrating an existing (version ≥ 1) database, an online backup
//!   `<file>.backup-v<old>-<unix-ms>` is written next to it.
//! - A file with `user_version = 0` that already contains tables is not ours and is refused.
//! - Migrations never change the past: once released, a step's SQL is frozen; changes are new
//!   steps.
//!
//! See the crate documentation for the table overview.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::db;
use crate::error::{Result, StoreError};

/// Schema v1 (M1.4). All foreign keys are `DEFERRABLE INITIALLY DEFERRED`: records of one
/// write may be saved in any order and are checked together at COMMIT
/// ([`crate::StoreError::ForeignKeyViolation`]).
const V1: &str = r#"
-- ===== Band data (synchronized with the band repository) =====================================
-- Every band-data table has band_id; primary keys are (band_id, id) and every reference is a
-- composite foreign key including band_id, so no record can point into another band.

CREATE TABLE bands (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    settings   TEXT NOT NULL CHECK (json_valid(settings)),     -- BandSettings JSON
    updated_at INTEGER NOT NULL                                -- UTC ms, store-managed
) STRICT;

CREATE TABLE members (
    band_id      TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    id           TEXT NOT NULL,
    display_name TEXT NOT NULL,
    instruments  TEXT NOT NULL CHECK (json_valid(instruments)), -- JSON array of strings
    role         TEXT NOT NULL CHECK (role IN ('admin', 'editor', 'member')),
    active       INTEGER NOT NULL CHECK (active IN (0, 1)),
    updated_at   INTEGER NOT NULL,
    PRIMARY KEY (band_id, id)
) STRICT;

CREATE TABLE songs (
    band_id                TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    id                     TEXT NOT NULL,
    title                  TEXT NOT NULL,
    artist                 TEXT,
    duration_s             INTEGER CHECK (duration_s >= 0),
    musical_key            TEXT,      -- canonical English form: 'C', 'F#m', 'Bb'
    bpm_hundredths         INTEGER,   -- 9250 = 92.5 BPM
    time_signature         TEXT,      -- 'n/m'
    tags                   TEXT NOT NULL CHECK (json_valid(tags)),  -- JSON array, order kept
    notes                  TEXT,
    default_arrangement_id TEXT NOT NULL,
    extra                  TEXT NOT NULL CHECK (json_valid(extra)), -- JSON object
    updated_at             INTEGER NOT NULL,
    PRIMARY KEY (band_id, id),
    -- the default arrangement must belong to this song
    FOREIGN KEY (band_id, id, default_arrangement_id)
        REFERENCES arrangements (band_id, song_id, id) DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE TABLE arrangements (
    band_id                 TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    id                      TEXT NOT NULL,
    song_id                 TEXT NOT NULL,
    name                    TEXT NOT NULL,
    key_override            TEXT,
    bpm_override_hundredths INTEGER,
    notes                   TEXT,
    updated_at              INTEGER NOT NULL,
    PRIMARY KEY (band_id, id),
    UNIQUE (band_id, song_id, id),
    FOREIGN KEY (band_id, song_id) REFERENCES songs (band_id, id) DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- Arrangement.page_ids in order. Together with the foreign key pages -> arrangement_pages this
-- enforces contract invariant 1: every page is listed exactly once, in its own arrangement.
CREATE TABLE arrangement_pages (
    band_id        TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    arrangement_id TEXT NOT NULL,
    position       INTEGER NOT NULL CHECK (position >= 0),
    page_id        TEXT NOT NULL,
    PRIMARY KEY (band_id, arrangement_id, position),
    UNIQUE (band_id, page_id),
    UNIQUE (band_id, arrangement_id, page_id),
    FOREIGN KEY (band_id, arrangement_id)
        REFERENCES arrangements (band_id, id) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (band_id, arrangement_id, page_id)
        REFERENCES pages (band_id, arrangement_id, id) DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE TABLE pages (
    band_id        TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    id             TEXT NOT NULL,
    arrangement_id TEXT NOT NULL,
    layout         TEXT NOT NULL CHECK (layout IN ('flow', 'canvas')),
    design_width   INTEGER NOT NULL CHECK (design_width > 0),
    design_height  INTEGER NOT NULL CHECK (design_height > 0),
    style          TEXT NOT NULL CHECK (json_valid(style)),    -- PageStyle JSON
    document       TEXT NOT NULL CHECK (json_valid(document)), -- PageDocument JSON (cs.page/1)
    updated_at     INTEGER NOT NULL,
    PRIMARY KEY (band_id, id),
    UNIQUE (band_id, arrangement_id, id),
    FOREIGN KEY (band_id, arrangement_id)
        REFERENCES arrangements (band_id, id) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (band_id, arrangement_id, id)
        REFERENCES arrangement_pages (band_id, arrangement_id, page_id) DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE TABLE sets (
    band_id    TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    id         TEXT NOT NULL,
    name       TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (band_id, id)
) STRICT;

CREATE TABLE set_entries (
    band_id                 TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    set_id                  TEXT NOT NULL,
    position                INTEGER NOT NULL CHECK (position >= 0),
    id                      TEXT NOT NULL,
    song_id                 TEXT NOT NULL,
    arrangement_id          TEXT,      -- NULL = the song's default arrangement
    key_override            TEXT,
    bpm_override_hundredths INTEGER,
    note                    TEXT,
    PRIMARY KEY (band_id, set_id, id),
    UNIQUE (band_id, set_id, position),
    FOREIGN KEY (band_id, set_id) REFERENCES sets (band_id, id) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (band_id, song_id) REFERENCES songs (band_id, id) DEFERRABLE INITIALLY DEFERRED,
    -- the chosen arrangement must belong to the entry's song
    FOREIGN KEY (band_id, song_id, arrangement_id)
        REFERENCES arrangements (band_id, song_id, id) DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE INDEX set_entries_by_song ON set_entries (band_id, song_id, arrangement_id);

CREATE TABLE shows (
    band_id    TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    id         TEXT NOT NULL,
    name       TEXT NOT NULL,
    show_date  TEXT,                   -- 'YYYY-MM-DD'
    venue      TEXT,
    notes      TEXT,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (band_id, id)
) STRICT;

CREATE TABLE show_set_entries (
    band_id  TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    show_id  TEXT NOT NULL,
    position INTEGER NOT NULL CHECK (position >= 0),
    id       TEXT NOT NULL,
    set_id   TEXT NOT NULL,
    label    TEXT,
    PRIMARY KEY (band_id, show_id, id),
    UNIQUE (band_id, show_id, position),
    FOREIGN KEY (band_id, show_id) REFERENCES shows (band_id, id) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (band_id, set_id) REFERENCES sets (band_id, id) DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE INDEX show_set_entries_by_set ON show_set_entries (band_id, set_id);

-- target_page_id has no foreign key on purpose: content of a deleted page is kept
-- (unreferenced, ADR-0007).
CREATE TABLE personal_contents (
    band_id        TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    id             TEXT NOT NULL,
    member_id      TEXT NOT NULL,
    arrangement_id TEXT NOT NULL,
    scope          TEXT NOT NULL CHECK (scope IN ('page', 'song')),
    target_page_id TEXT,
    body           TEXT NOT NULL CHECK (json_valid(body)),     -- PersonalBody JSON
    updated_at     INTEGER NOT NULL,
    PRIMARY KEY (band_id, id),
    CHECK ((scope = 'page') = (target_page_id IS NOT NULL)),
    FOREIGN KEY (band_id, member_id) REFERENCES members (band_id, id) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (band_id, arrangement_id)
        REFERENCES arrangements (band_id, id) DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE INDEX personal_contents_by_member ON personal_contents (band_id, member_id);
CREATE INDEX personal_contents_by_arrangement ON personal_contents (band_id, arrangement_id);

-- Metadata only; the bytes live in files (assets/<hash>.<ext>), not in this database.
CREATE TABLE assets (
    band_id        TEXT NOT NULL REFERENCES bands (id) DEFERRABLE INITIALLY DEFERRED,
    hash           TEXT NOT NULL CHECK (length(hash) = 64),
    mime           TEXT NOT NULL
                   CHECK (mime IN ('application/pdf', 'image/png', 'image/jpeg', 'font/woff2')),
    size_bytes     INTEGER NOT NULL CHECK (size_bytes > 0),
    original_name  TEXT NOT NULL,
    pdf_page_count INTEGER CHECK (pdf_page_count >= 0),
    updated_at     INTEGER NOT NULL,
    PRIMARY KEY (band_id, hash)
) STRICT;

-- ===== Device-local data (never synchronized, never in load_library/export) ==================
-- No foreign keys into band data: an account exists before its band's data is fetched, and a
-- draft must survive any library change (never lose edits).

-- One per band membership on this device (ADR-0014).
CREATE TABLE band_accounts (
    band_id        TEXT PRIMARY KEY NOT NULL,
    member_id      TEXT NOT NULL,
    display_name   TEXT NOT NULL,
    data_source    TEXT NOT NULL CHECK (data_source IN ('git_remote', 'stage_server')),
    credential_ref TEXT,               -- name of the OS keystore entry, never the secret
    last_opened    INTEGER,            -- UTC ms
    updated_at     INTEGER NOT NULL
) STRICT;

-- Editor autosave (ADR-0013). Holds the complete page (layout, design, style, document) so a
-- new imported page can exist as a draft before it is in the library.
CREATE TABLE page_drafts (
    band_id        TEXT NOT NULL,
    page_id        TEXT NOT NULL,
    arrangement_id TEXT NOT NULL,
    base_revision  TEXT,               -- library revision the draft started from; NULL = new page
    page           TEXT NOT NULL CHECK (json_valid(page)),     -- Page JSON
    fit_status     TEXT NOT NULL CHECK (fit_status IN ('fits', 'doesnt_fit')),
    updated_at     INTEGER NOT NULL,
    PRIMARY KEY (band_id, page_id)
) STRICT;
CREATE INDEX page_drafts_by_arrangement ON page_drafts (band_id, arrangement_id);
"#;

/// Schema v2 (M2.3): the device-local live session of the stage server (ADR-0006, ADR-0012).
/// One row per band; `state` is the serialized `cs_live::LiveState`, `revision` and
/// `session_id` are copies of its fields for diagnostics. `snapshot_id` names the show
/// snapshot file the state belongs to (NULL while no show is loaded). Never synchronized,
/// never exported; no foreign keys into band data.
const V2: &str = r#"
CREATE TABLE live_session (
    band_id     TEXT PRIMARY KEY NOT NULL,
    session_id  TEXT NOT NULL,
    snapshot_id TEXT CHECK (snapshot_id IS NULL
                            OR (length(snapshot_id) = 64 AND snapshot_id NOT GLOB '*[^0-9a-f]*')),
    revision    INTEGER NOT NULL CHECK (revision >= 0),
    state       TEXT NOT NULL CHECK (json_valid(state)),   -- cs_live::LiveState JSON
    updated_at  INTEGER NOT NULL                           -- UTC ms
) STRICT;
"#;

/// Schema v3 (M3.2c): the device-local edit journal of library editing (`cs-app`).
///
/// - `pending_changes` (outbox): one row per band-data record edited locally and not yet
///   exported to the band repository; `seq` is never reused (AUTOINCREMENT), so an exporter
///   that clears "everything up to the seq it exported" never drops a later edit. Written in
///   the same transaction as the edit, so no crash can separate them.
/// - `undo_log`: one row per undoable edit with the records before and after it (JSON written
///   and read by `cs-app`; the store does not interpret it). `trash = 1` marks deletions,
///   which are kept until purged explicitly; other entries are pruned to the newest N.
///
/// Never synchronized, never exported; no foreign keys into band data.
const V3: &str = r#"
CREATE TABLE pending_changes (
    seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    band_id     TEXT NOT NULL,
    record_type TEXT NOT NULL CHECK (record_type IN ('band', 'member', 'song', 'arrangement',
                                                     'page', 'set', 'show', 'personal_content',
                                                     'asset')),
    record_id   TEXT NOT NULL,
    change      TEXT NOT NULL CHECK (change IN ('upsert', 'delete')),
    changed_at  INTEGER NOT NULL,                          -- UTC ms
    UNIQUE (band_id, record_type, record_id)
) STRICT;
CREATE INDEX pending_changes_by_band ON pending_changes (band_id, seq);

CREATE TABLE undo_log (
    seq        INTEGER PRIMARY KEY AUTOINCREMENT,
    band_id    TEXT NOT NULL,
    action     TEXT NOT NULL CHECK (length(action) > 0),
    subject    TEXT NOT NULL CHECK (json_valid(subject)),  -- display data for the UI
    trash      INTEGER NOT NULL CHECK (trash IN (0, 1)),   -- 1 = deletion, kept until purged
    before     TEXT NOT NULL CHECK (json_valid(before)),   -- records before the edit
    after      TEXT NOT NULL CHECK (json_valid(after)),    -- records after the edit
    created_at INTEGER NOT NULL                            -- UTC ms
) STRICT;
CREATE INDEX undo_log_by_band ON undo_log (band_id, trash, seq);
"#;

/// Schema v4 (M3.3d): where a draft-only page from a text import belongs in its arrangement.
/// `position_hint` is JSON `{"after": page id | null, "before": page id | null}` written and
/// read by the store ([`crate::DraftPosition`]); NULL = no intended position (the page goes to
/// the end when it is finished). Existing drafts keep NULL.
const V4: &str = r#"
ALTER TABLE page_drafts ADD COLUMN position_hint TEXT
    CHECK (position_hint IS NULL OR json_valid(position_hint));
"#;

/// Schema v5 (M3.7c): show snapshots kept on this device for the device's own live session
/// (the desktop teleprompter, ADR-0014 "own teleprompter mode"). `bytes` is the canonical
/// `cs-snapshot v1` file content, verified by the caller (`cs_snapshot::Snapshot::from_bytes`)
/// on every read; the store only checks the ID form. Written in the same transaction as the
/// `live_session` row that names it, so a power cut leaves the session with its snapshot or
/// the previous pair, never a session without its snapshot. Never synchronized, never
/// exported; no foreign keys into band data (a snapshot outlives library edits by design).
const V5: &str = r#"
CREATE TABLE local_snapshots (
    band_id     TEXT NOT NULL,
    snapshot_id TEXT NOT NULL CHECK (length(snapshot_id) = 64
                                     AND snapshot_id NOT GLOB '*[^0-9a-f]*'),
    bytes       BLOB NOT NULL CHECK (length(bytes) > 0),
    stored_at   INTEGER NOT NULL,                          -- UTC ms
    PRIMARY KEY (band_id, snapshot_id)
) STRICT;
"#;

/// Schema v6 (M3.9a, member views; ADR-0007): two device-local tables.
///
/// - `personal_drafts`: editor autosave of a member's personal content (like `page_drafts`
///   for pages, ADR-0013): the complete edited `PersonalContent` record as JSON, the library
///   revision it started from (NULL = an item that is not in the library yet) and the fit
///   status at the last save. Never synchronized, never exported, never in the outbox or the
///   undo log; no foreign keys into band data (a draft survives any library change).
/// - `local_personal_layers`: the member's personal layer (`cs-snapshot` `PersonalLayer`
///   bytes, verified by the caller) of the desktop teleprompter's open snapshot; at most one
///   per band, written in the same transaction as the `live_session` row and the
///   `local_snapshots` row it belongs to. `member_name` is the name at the time it was built
///   (display only).
const V6: &str = r#"
CREATE TABLE personal_drafts (
    band_id             TEXT NOT NULL,
    personal_content_id TEXT NOT NULL,
    member_id           TEXT NOT NULL,
    arrangement_id      TEXT NOT NULL,
    base_revision       TEXT,          -- library revision the draft started from; NULL = new
    record              TEXT NOT NULL CHECK (json_valid(record)),  -- PersonalContent JSON
    fit_status          TEXT NOT NULL CHECK (fit_status IN ('fits', 'doesnt_fit')),
    updated_at          INTEGER NOT NULL,
    PRIMARY KEY (band_id, personal_content_id)
) STRICT;
CREATE INDEX personal_drafts_by_member ON personal_drafts (band_id, member_id);

CREATE TABLE local_personal_layers (
    band_id     TEXT PRIMARY KEY NOT NULL,
    snapshot_id TEXT NOT NULL CHECK (length(snapshot_id) = 64
                                     AND snapshot_id NOT GLOB '*[^0-9a-f]*'),
    layer_id    TEXT NOT NULL CHECK (length(layer_id) = 64
                                     AND layer_id NOT GLOB '*[^0-9a-f]*'),
    member_id   TEXT NOT NULL,
    member_name TEXT NOT NULL,
    bytes       BLOB NOT NULL CHECK (length(bytes) > 0),
    stored_at   INTEGER NOT NULL                           -- UTC ms
) STRICT;
"#;

/// Schema v7 (M4.4, band setup; ADR-0019 §2.3, §3.3, §3.4):
///
/// - `members.host_accounts`: the member's Git host accounts (`cs_domain::band::HostAccount`
///   JSON array; NULL = none). Band data like the other member columns.
/// - `band_setup` (device-local): the resumable "share this band" / "join a band" state
///   machine of `cs-app`, one row per band while it runs (`kind` `share`/`join`, `state` JSON
///   written and read by `cs-app`; the store does not interpret it). Removed in the same
///   transaction that links the band.
/// - `band_remotes` (device-local): where a linked band's library lives (host, repository,
///   host account; JSON written by `cs-app`). Never a token: credentials stay in the OS
///   credential store (`band_accounts.credential_ref`).
///
/// No foreign keys into band data (a join starts before the band exists locally).
const V7: &str = r#"
ALTER TABLE members ADD COLUMN host_accounts TEXT
    CHECK (host_accounts IS NULL OR json_valid(host_accounts));

CREATE TABLE band_setup (
    band_id    TEXT PRIMARY KEY NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('share', 'join')),
    state      TEXT NOT NULL CHECK (json_valid(state)),
    started_at INTEGER NOT NULL,                           -- UTC ms
    updated_at INTEGER NOT NULL                            -- UTC ms
) STRICT;

CREATE TABLE band_remotes (
    band_id    TEXT PRIMARY KEY NOT NULL,
    remote     TEXT NOT NULL CHECK (json_valid(remote)),
    updated_at INTEGER NOT NULL                            -- UTC ms
) STRICT;
"#;

/// Schema v8 (M4.5c, sync status; ADR-0019 §4.1, §4.3): `sync_status` (device-local), one row
/// per linked band: when the last sync attempt started and when the last one succeeded (UTC
/// ms), the error code of the last failed attempt (NULL after a success), the number of
/// failures in a row (drives the retry back-off) and whether local changes were pending when
/// the last attempt ended. Never synchronized, never exported; no foreign keys into band data.
const V8: &str = r#"
CREATE TABLE sync_status (
    band_id              TEXT PRIMARY KEY NOT NULL,
    last_attempt         INTEGER,                      -- UTC ms; NULL = never attempted
    last_success         INTEGER,                      -- UTC ms; NULL = never succeeded
    last_error           TEXT CHECK (last_error IS NULL
                                     OR (length(last_error) BETWEEN 1 AND 64)),
    consecutive_failures INTEGER NOT NULL CHECK (consecutive_failures >= 0),
    pending_changes      INTEGER NOT NULL CHECK (pending_changes IN (0, 1)),
    updated_at           INTEGER NOT NULL              -- UTC ms
) STRICT;
"#;

/// Schema v9 (M4.6, "Review changes"; ADR-0011, ADR-0019 §4.2, §4.3), device-local:
///
/// - `sync_review_items`: one row per "different versions" entry of a band library found by a
///   sync (`item` JSON owned by `cs-app`), with the musician's choice once made.
/// - `sync_deletion_review`: one row per band while a sync is stopped by the mass deletion
///   guard (`review` JSON owned by `cs-app`) and the decision the next sync carries out.
///
/// Never synchronized, never exported; no foreign keys into band data.
const V9: &str = r#"
CREATE TABLE sync_review_items (
    band_id     TEXT NOT NULL,
    item_id     TEXT NOT NULL CHECK (length(item_id) = 64
                                     AND item_id NOT GLOB '*[^0-9a-f]*'),
    item        TEXT NOT NULL CHECK (json_valid(item)),
    resolution  TEXT CHECK (resolution IS NULL OR (length(resolution) BETWEEN 1 AND 32)),
    found_at    INTEGER NOT NULL,                      -- UTC ms
    resolved_at INTEGER,                               -- UTC ms
    PRIMARY KEY (band_id, item_id)
) STRICT;

CREATE TABLE sync_deletion_review (
    band_id    TEXT PRIMARY KEY NOT NULL,
    review_id  TEXT NOT NULL CHECK (length(review_id) BETWEEN 1 AND 64),
    review     TEXT NOT NULL CHECK (json_valid(review)),
    decision   TEXT CHECK (decision IS NULL OR decision IN ('apply', 'keep')),
    stopped_at INTEGER NOT NULL,                       -- UTC ms
    decided_at INTEGER                                 -- UTC ms
) STRICT;
"#;

/// Ordered migrations; index + 1 is the resulting `user_version`.
pub(crate) const MIGRATIONS: &[&str] = &[V1, V2, V3, V4, V5, V6, V7, V8, V9];

/// Schema version this build creates and understands.
#[allow(clippy::cast_possible_wrap)] // a handful of migrations
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

/// Column that names a row of `table` in foreign-key error messages; `None` for unknown tables
/// (the name is then not interpolated into SQL).
pub(crate) fn row_key_column(table: &str) -> Option<&'static str> {
    Some(match table {
        "bands" | "members" | "songs" | "arrangements" | "pages" | "sets" | "set_entries"
        | "shows" | "show_set_entries" | "personal_contents" => "id",
        "arrangement_pages" => "page_id",
        "assets" => "hash",
        _ => return None,
    })
}

/// Brings `conn` (the write connection of `path`) up to the version of `migrations`.
/// Returns the path of the pre-migration backup, if one was made.
pub(crate) fn migrate(
    conn: &Connection,
    path: &Path,
    migrations: &[&str],
) -> Result<Option<PathBuf>> {
    let supported = i64::try_from(migrations.len()).unwrap_or(i64::MAX);
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if current > supported {
        return Err(StoreError::NewerSchema {
            found: current,
            supported,
        });
    }
    if current == 0 {
        let objects: i64 =
            conn.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0))?;
        if objects > 0 {
            return Err(StoreError::NotAStoreDatabase);
        }
    }
    if current == supported {
        return Ok(None);
    }
    let backup = if current > 0 {
        let dest = db::sibling(path, &format!(".backup-v{current}-{}", db::now_ms()));
        db::backup(conn, &dest)?;
        Some(dest)
    } else {
        None
    };
    let start = usize::try_from(current).unwrap_or(usize::MAX);
    for (i, sql) in migrations.iter().enumerate().skip(start) {
        db::begin_immediate(conn)?;
        let step = conn.execute_batch(sql).and_then(|()| {
            conn.pragma_update(
                None,
                "user_version",
                i64::try_from(i + 1).unwrap_or(i64::MAX),
            )
        });
        if let Err(e) = step {
            db::rollback(conn);
            return Err(e.into());
        }
        // A step that moves data must not leave dangling references behind.
        let violations = db::foreign_key_violations(conn)?;
        if !violations.is_empty() {
            db::rollback(conn);
            return Err(StoreError::ForeignKeyViolation(violations));
        }
        db::commit(conn)?;
    }
    Ok(backup)
}
