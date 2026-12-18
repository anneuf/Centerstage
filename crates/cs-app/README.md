# cs-app

Application layer shared by the stage server and the management desktop (ADR-0005): asset
store, band repository import (preview + selective commit), library queries, library editing
(M3.2c), pages with local drafts and the fit gate (M3.3a), the text/ChordPro import
(M3.3d), sets and shows (M3.4a), PDFs (M3.5a, M3.5b), canvas pages with images (M3.6a), the
ChordPro export (M3.7a), the desktop teleprompter (M3.7c) and members with personal content
(M3.9a). Plain synchronous Rust; the full API documentation is the rustdoc (`cargo doc -p cs-app
--open`), modules `edit`, `pages`, `text_import`, `sets`, `pdf`, `pdfs`, `personal_pdfs`,
`image`, `images`, `chordpro_export`, `teleprompter`, `members` and `personal`.

## Library editing (M3.2c)

All methods are on `Library`, scoped to one band, one SQLite transaction each.

| Method | Notes |
| --- | --- |
| `song_detail(band, song)` | edit form data incl. `revision` per song and arrangement |
| `create_song(band, SongInput, arrangement_name)` | new song + empty default arrangement (localized name from the UI) |
| `update_song(band, song, revision, SongInput)` | metadata, default arrangement; `extra` kept; no change → `undo: null` |
| `song_usage(band, song)` / `arrangement_usage(band, arrangement)` | for the delete confirmation: sets/shows using it and `setEntries` (removed with it), pages and personal content that go to the trash, blockers |
| `delete_song(band, song, revision)` | song + arrangements + pages + personal content → trash; its set entries are removed in the same step |
| `create_arrangement(band, song, ArrangementInput)` | empty arrangement |
| `update_arrangement(band, arrangement, revision, ArrangementInput)` | rename, key/BPM overrides, notes |
| `duplicate_arrangement(band, arrangement, name)` | copy incl. pages (new IDs); personal content not copied |
| `delete_arrangement(band, arrangement, revision)` | arrangement + pages + personal content → trash; set entries choosing it are removed in the same step |
| `undo_history(band, limit)` / `undo(band, entry)` | newest first; undo refused if the records changed after the step |
| `deleted_items(band)` / `undo(band, entry)` / `purge_deleted(band, entry)` | trash: restore (any order) or remove for good |
| `pending_changes(band)` | outbox rows (records waiting for the Git export, M4) |
| `band_settings(band)` / `set_band_key_notation(band, revision, notation)` | band settings form (M3.2e) incl. `voicePalette` |
| `rename_voice(band, revision, voice, name)` | palette voice name only (M3.3g); trimmed, blank → `invalid_input` field `name`; unknown voice → `not_found`; ID via `library::parse_voice_id` |
| `create_band(NewBand)` / `rename_band(band, revision, name)` | new local band and its name (M3.3h, module `bands`, below) |

Decisions:

- **Deleting a song or arrangement used by sets removes those set entries in the same undoable
  step** (owner decision in ADR-0017, from M3.4a; until then it was refused). `Usage.sets`,
  `Usage.shows` and `Usage.setEntries` name what changes, so the UI confirms it (domain-model
  invariant 3: dependents are surfaced, never removed silently). Restoring the song or
  arrangement from the trash puts the entries back (see "Sets and shows" below). Still
  **refused** (`in_use`): the song's default arrangement and anything with an unsaved page
  draft.
- **Lost updates are refused:** update/delete take the revision the form loaded.
- **Undo** restores the records exactly as before the step, only while they are unchanged
  since; no redo. Non-trash entries: newest 100 per band; trash entries stay until purged.
- **Outbox and undo entry are written in the edit's transaction** (`cs-store` schema v3).
  Imports write the outbox too (ADR-0017 open point 1, decided in ADR-0019 §4.2, from
  M4.4): every record the band-folder import inserts or changes gets an `upsert` row.
  Publishing synchronized data does not (those changes come from the band library); the
  stage server's import has no outbox.

`LibraryError::code()` values for the UI: `invalid_argument`, `unknown_band`, `refused`,
`stale_preview`, `busy`, `failed`, `invalid_input` (field list: `field`, `code` =
`empty`/`too_long`/`out_of_range`/`duplicate`/`unparsable`/`not_allowed`/`invalid`), `not_found`,
`stale_record`, `in_use` (with `Usage`, incl. `drafts`), `undo_not_possible`, `does_not_fit`
(with a `FitReport`, M3.3a), for a refused PDF (M3.5a, `LibraryError::PdfRejected`) the
reason itself: `pdf_empty`, `pdf_too_large`, `not_a_pdf`, `pdf_encrypted`, `pdf_malformed`,
`pdf_unsupported`, and for a refused image (M3.6a, `LibraryError::ImageRejected`):
`image_empty`, `image_too_large`, `not_an_image`, `image_unsupported`, `image_malformed`,
`image_dimensions_too_large`, and `show_not_loadable` (M3.7c, `LibraryError::NotLoadable` with a
`ShowCheck`: the teleprompter cannot open a show the stage would refuse).

Input text: key as typed with `keyNotation` `english` (default) or `german` (`H` = B, `B` = B♭);
BPM with a decimal point (`92.5`, the UI converts a decimal comma); blank key/BPM/time signature
= unknown; other optional texts are stored as given (`null` = unknown).

## Pages, drafts and the fit gate (M3.3a)

Module `pages`; methods on `Library`, scoped to one band.

| Method | Notes |
| --- | --- |
| `page_list(band, arrangement)` | pages in order: `revision`, `preview` (first line), `fits`, `hasDraft`, `draftFits`; `arrangementRevision`; `unlistedDrafts` (drafts of pages not in the library) |
| `create_page(band, arrangement, position)` | empty lyrics page at `position` (0-based, `None` = end) |
| `create_page_with_layout(band, arrangement, position, layout)` | the same with `pages::Layout::Flow` (lyrics) or `Layout::Canvas` (empty canvas page, M3.6a) |
| `duplicate_page(band, page)` | copy of the **library version** (not the draft) right after it |
| `delete_page(band, page, revision)` | page → trash; refused (`in_use`) while it has a draft |
| `reorder_pages(band, arrangement, revision, order)` | every page exactly once; same order → `undo: null` |
| `page_detail(band, page)` | `library` + `libraryFit`, `draft` (`page`, `baseRevision`, `stale`, `savedAtMs`, `fit`), `revision` |
| `save_draft(band, page, base_revision, document)` | autosave (`cs.page` document); returns after the draft is durable |
| `finish_page(band, page, expected_revision)` | fit gate: draft → library version + draft removed, one transaction |
| `discard_draft(band, page)` | drop the draft (UI confirms; not undoable) |
| `page_drafts(band)` | every local draft (unsaved pages after a restart) |
| `pages::fit_report(page)` | the gate's check alone (validation + `check_fit` with `ArimoMetrics`) |

UI input: `library::parse_page_id` (like `parse_song_id`); `pages::PageDocument` and
`pages::PageId` are re-exported so callers need not link `cs-domain`. The palette for colouring
voices comes from `band_settings(band).voicePalette` (`[{ id, name, color: "#RRGGBB" }]`, the
`Voice` contract type, band order).

Decisions:

- **A new page is an empty library page, not a draft.** An empty lyrics page always fits, so it
  enters the library at once (undo, outbox); the page list and page order only name library
  pages, and a crash right after "new page" leaves an ordinary page. Content is then edited
  through a draft. Drafts without a library version (text import, M3.3d, or a page an import
  removed) are supported: `finish_page(…, None)` adds them at their intended position (text
  import, M3.3d) or else at the end of their arrangement.
- **Drafts are device-local** (`cs-store` `page_drafts`): never in the outbox or undo log, never
  in `load_library` (export, snapshot). `save_draft` never refuses work in progress for its
  content (invalid or overflowing documents are saved and reported); it keeps the
  `base_revision` the draft started from; a document equal to the library version removes the
  draft. Layout and style come from the library version (page style editing is not part of
  M3.3a).
- **Fit gate:** `finish_page` runs `Page::validate` + `cs_domain::fit::check_fit` with
  `ArimoMetrics`. Refused → `does_not_fit` with the `FitReport` (`problems[]`: `code` =
  `line_too_wide`/`too_tall`/`chords_overlap`/`chord_past_right_edge`/`outside_frame`/`invalid`,
  for canvas pages also `element_too_small`/`unknown_asset`/`wrong_asset_type`/
  `pdf_page_out_of_range` (M3.6a, below), `path`, `block`/`line`/`element`/`chord`/`otherChord`, `excessPx` rounded up, `detail`;
  `missingGlyphs` warn only). Nothing changes; the UI offers fix now / keep as draft (do
  nothing) / discard (`discard_draft`).
- **Conflicts:** a draft is `stale` when the library version changed (or disappeared) after it
  started. `finish_page` takes the library revision the editor showed and refuses another one
  (`stale_record`), so the draft only replaces a newer library version after the UI showed both.
- **Drafts block destructive steps:** deleting a page/arrangement/song with a draft is refused
  (`Usage.drafts` lists them); so is an undo that would change or remove a page with a draft.
- **Page trash:** restoring a deleted page puts it back into its arrangement as it is now (old
  position, or the end if there are fewer pages), so later page edits are kept; refused while the
  arrangement is not in the library (restore it first). Personal content of a deleted page is
  kept (ADR-0007) and shows again after the restore.
- Undo entries of page actions carry `pageId`/`pageNumber` (actions `create_page`,
  `duplicate_page`, `delete_page` (trash), `reorder_pages`, `update_page`).

Not yet (ADR-0013 defence in depth): the band repository import and the show snapshot builder do
**not** run the fit check yet; `page_list`/`page_detail` report `fits: false` for such pages.

Tests: `tests/edit.rs` (operations, revisions, usage, trash, undo incl. rollback of a failed
undo, pruning, band isolation), `tests/edit_crash.rs` (child process killed while editing:
records, outbox and undo log stay consistent; process crash, not power loss), `tests/pages.rs`
(page list, trash, drafts, fit gate, stale and orphaned drafts, draft blocking, band isolation),
`tests/pages_crash.rs` (child killed while autosaving/finishing: no acknowledged draft lost, no
half-finished `finish_page`).

## Text and ChordPro import (M3.3d)

Module `text_import` (ADR-0013 "Text import with page breaks"). Three steps; the first two are
pure functions (no DB), so the desktop can run them on its own thread.

| Function / method | Notes |
| --- | --- |
| `text_import::propose(bytes, file_name, format)` | → `ImportProposal`; `format` = `auto` (extension, else content), `text`, `chordpro` |
| `text_import::repaginate(lines, breaks)` | → pages with fit reports for the user's breaks (preview while moving breaks) |
| `import_text_pages(band, arrangement, expected_revision, { lines, breaks }, position)` | creates the pages; `expected_revision` = `PageList.arrangementRevision`; `position` 0-based among library pages (`None` = end) |

`ImportProposal` (JSON, camelCase): `format` (`text`/`chordpro`), `encoding` (`utf8`,
`utf8_bom`, `utf16le`, `utf16be`, `windows1252`), `lines` (`cs.page` lines, canonical span
form), `sourceLines` (1-based source line per line), `breaks` (line indexes where a page
starts), `blockStarts` (good break points), `requestedBreaks` (`{new_page}`, form feed),
`pages[]` (`firstLine`, `endLine` (exclusive), `lines`, `fits`, `problems` (as `FitReport`,
`line` relative to the page), `missingGlyphs`), `notes[]` (`code`, `line`, `text`, `count`),
`metadataSuggestions[]` (`field` = `title`/`subtitle`/`artist`/`key`/`tempo`/`time`, `value`,
`line`). Errors (`TextImportError::code()`): `too_large` (> 1 MiB), `binary`,
`invalid_encoding`, `empty`, `too_many_lines` (> 20 000), `too_many_pages` (> 200),
`invalid_input` (breaks out of order/range, a page without text, a line with a line break);
`import_text_pages` reports them as `invalid_argument`.

Decisions:

- **Encoding:** UTF-8 (BOM removed), UTF-16 with BOM, else Windows-1252; reported in the
  preview. NUL bytes or > 1 % control characters → `binary`. Any line ending; a form feed
  requests a page break. Other control characters are removed (note
  `control_characters_removed` with the count).
- **ChordPro:** `[Am]` → chord on the following character, symbol as typed (no H/B
  conversion). `[*annotation]`, `[]`, `[A m]` and unclosed brackets stay text (note). Two
  chords on one character are both kept (note; the fit check marks them, as in the editor).
  Metadata directives are **suggestions only** (the UI offers them for the song form via
  `update_song`; a subtitle has no song field). **Comments become bold lines** (stage
  instructions). Sections are block boundaries; a section label becomes a bold line; tab/grid
  sections are verbatim. `{chorus}` without a label → note `chorus_reference`. Other known
  directives → note `directive_not_imported`; unknown → `unknown_directive`; `#` lines →
  `file_comment`. Every note has the source line and text.
- **Backslash escapes** (M3.7a, written by the ChordPro export): in ChordPro lyrics lines
  `\[`, `\]`, `\{`, `\}`, `\#`, `\\` are the literal character (`\[` never starts a chord;
  `\{`/`\#` at the line start keep a text line from being a directive or a file comment); a
  backslash before anything else stays a backslash. Not inside chord brackets, not in tab/grid
  sections, not in plain text.
- **Plain text:** lines verbatim (brackets/braces included). With `auto` only (an explicit
  `text` keeps every line verbatim – the user's way out), **chord sheets are converted** (owner,
  ADR-0013 amendment M3.3d): a line whose tokens are all chords (root `A`–`H` with `#`/`b`,
  quality words `m`/`min`/`maj`/`dim`/`aug`/`sus`/`add`/…, digits and signs like `7b5`,
  `/bass`, or `N.C.`) directly above a lyric line becomes chords on that line, anchored by
  column (8-column tab stops; column → character → UTF-16 offset), symbols as typed. A chord
  past the lyric end **extends the line with spaces** to its column (note
  `lyric_line_extended`, `count` = spaces); every converted line gets a note
  `chord_line_converted` (`text` = the chord line). A chord line before a blank line, another
  chord line or a requested break stays text. Not applied inside ChordPro.
- **Breaks:** pages are new-page defaults (flow, 1500×1080, Arimo 42 px) checked with the
  production gate (`pages::fit_report`). Blocks (separated by blank lines, section
  boundaries, requested breaks) are filled greedily; a page breaks before the block that would
  make it too tall. A **block taller than a page is split between lines** (owner): it starts
  a new page, each page takes as many lines as fit, the rest continues on the next page
  (which later blocks may share). Lines are never split; an over-long line stays and its page
  is `fits: false`.
- **Blank lines at page edges are not on any page** (they only separate blocks); every line
  with text or a chord is on exactly one page, in order (property-tested, also with chord
  sheets: every chord and every lyric kept).
- **Fitting pages → library pages, the others → draft-only pages** (owner, ADR-0013 amendment
  M3.3d). One transaction: library pages inserted at `position` in text order, arrangement,
  outbox rows, one undo entry (action `import_text`, `pageId`/`pageNumber` = first library
  page; none if no page fits) and the drafts (`baseRevision: null`) with their **intended
  position** (`cs-store` schema v4, `DraftPosition`: the page before and after it in text
  order, or the pages around the import position at the edges). A draft-only page is listed
  in `unlistedDrafts`, opened with `page_detail` and finished with `finish_page(…, None)`,
  which inserts it right after the page before it if that is still in the arrangement, else
  right before the page after it, else first if it was meant to be first, else at the end.
- **Undo** of an import removes its library pages (refused once one of them has a draft or
  the arrangement changed); draft-only pages are never removed by undo (device-local, may hold
  edits) and stay listed until finished or discarded.
- Stale `expected_revision` → `stale_record`; nothing is written.

Tests: unit tests in `src/text_import*` (decoding, ChordPro parsing, break proposal),
`tests/text_import.rs` (synthetic sample `tests/samples/synthetic-song.cho`, Windows-1252,
binaries, library vs draft-only pages, position, undo, outbox, stale revision, intended
position of finished draft-only pages, the "every text line on exactly one page" property on
random synthetic inputs and random user breaks, also through the DB, and on random chord
sheets), `tests/text_import_crash.rs` (child killed while importing: every import complete or
absent).

## ChordPro export (M3.7a)

Module `chordpro_export` (backlog 3.3). The export is the counterpart of the text import: the
file it writes is read back by `text_import::propose` to the same lines, chords and page
boundaries.

| Function / method | Notes |
| --- | --- |
| `chordpro_export::export_chordpro(song, arrangement, pages)` | pure: the given pages (arrangement order) → `ChordProExport` |
| `export_chordpro(band, arrangement)` | the arrangement's **library** pages → `ChordProExport`, plus warnings for local drafts |
| `export_chordpro_to_file(band, arrangement, path)` | same, written to `path` (chosen on the Rust side) with `write_file_atomically` |
| `chordpro_export::file_name_suggestion(title, arrangement_name)` | the sanitized file name alone |
| `chordpro_export::write_file_atomically(path, bytes)` | temp file in the same folder (`.<name>.cs-tmp-<pid>-<n>`), fsync, rename over `path`, directory fsync on Unix; temp removed on failure |

`ChordProExport` (JSON, camelCase): `fileNameSuggestion`, `text`, `warnings[]` (`code`,
`page` (1-based), `count`, `text`). Errors: `not_found` / `unknown_band`, `failed` (a page of
the arrangement missing in the DB, or the file could not be written – the target is then
unchanged).

Warning codes: `voice_colours_dropped` (`count` lines, `page` = first), `bold_dropped`
(`count` lines with bold that is not a whole-line comment), `chord_skipped` (`count`; symbol
with `]`, starting with `*`, empty or with whitespace; `text` = first symbol), `chord_moved`
(`count` chords with an invalid anchor, written at the nearest character start),
`control_characters_replaced` (`count`, written as spaces), `canvas_text_exported` (`page`,
`count` text boxes), `image_skipped` / `pdf_view_skipped` (`page`, `count`), `empty_page`
(`page`), `draft_not_exported` (`page` has local unfinished changes),
`unlisted_drafts_not_exported` (`count` draft-only pages of the arrangement).

Decisions:

- **Format:** UTF-8 without BOM, LF, trailing newline. Header `{title}`, `{subtitle}` (the
  arrangement name, owner 2026-12-11), `{artist}`, `{key}`, `{tempo}`, `{time}`, `{duration}`
  (`m:ss`, `h:mm:ss` from an hour) when set; key and tempo = arrangement override, else the
  song's. The import reads `{subtitle}` back as a metadata suggestion only (shown, no song
  field, never applied, never a lyric line), so the pages still round-trip exactly.
- **Keys in English notation** (storage form, ADR-0018) whatever the band's key notation:
  ChordPro tools expect English and the import reads it back unchanged. **Chord symbols as
  stored** (as typed, no H/B conversion, ADR-0013 amendment 2026-12-08).
- **Pages** in arrangement order, separated by `{new_page}` (the import's requested break).
  Every line is one file line, empty lines included; chords inline `[Am]` before the
  character at their UTF-16 anchor, a chord at the line end after the text; chords on one
  anchor keep their order.
- **Bold:** a line that is entirely bold (non-empty, no chords, no leading/trailing
  whitespace) is written `{comment: text}` – standard ChordPro, and the import turns comments
  into bold lines, so it round-trips. Other bold and all voice colours are dropped with one
  warning per kind; no non-standard extension is written.
- **Escapes, minimal:** a text `[` → `\[`; `{` or `#` as the first non-whitespace character
  of a line → `\{` / `\#`; a backslash → `\\` only when the next written character is one of
  `\ [ ] { } #`. Everything else is written as is (ordinary lyrics stay readable elsewhere;
  other tools may show the backslash of an escape).
- **Canvas pages:** text boxes as plain lines in reading order (top, then left, then z),
  separated by an empty line (warning with the page); images and PDF views skipped (warning
  with the page and count).
- **Library versions only:** local drafts are not exported (warning per page;
  draft-only pages counted).
- **File name:** `"<title> - <arrangement>.cho"`; `< > : " / \ | ? *` and control characters
  → `_`, leading/trailing dots and spaces removed, Windows device names (`CON`, `NUL`,
  `COM1`–`9`, `LPT1`–`9`, also `¹²³`, before the first dot) get a leading `_`, stem cut to 120
  bytes at a character boundary, empty → `song`.
- **Not restored by a re-import:** blank lines at a page's top or bottom (the import drops
  them), a page without text, an extra break when a page is taller than a default page (other
  font size/style), and everything with a warning.

Tests: unit tests in `src/chordpro_export.rs` (header and format, the arrangement name as
`{subtitle}` incl. braces/brackets/backslash/blank names and its re-import as a suggestion
only, exact round trip of lyrics
pages through `propose` incl. combining characters, emoji, CJK, tabs, brackets, braces, `#`,
backslashes and `{new_page}` as text, minimal escapes, bold/voice warnings and comment lines,
canvas pages, unexpressible chords and characters, file names, 400 random pages
export → import identical); `src/text_import/parse.rs` (backslash escapes);
`tests/chordpro_export.rs` (export → import into another arrangement through the library
gives identical pages, draft warnings, unknown arrangement/band, atomic write: new file,
replace, failed rename leaves no temp file, missing folder).

## Desktop teleprompter (M3.7c)

Module `teleprompter` (ADR-0014 "own teleprompter mode", ADR-0015): the desktop shows a show
of its library in a teleprompter window without any stage server, with the stage's navigation
rules, and restores its position after a crash or power cut. Methods on `Library`, per band.

| Method | Notes |
| --- | --- |
| `build_show_snapshot(band, show)` | the stage's build (`cs_snapshot::build_snapshot` on the band's library records): same `cs-snapshot v1` bytes and `snapshot_id` as the stage server; refusals below |
| `teleprompter_state(band)` | → `TeleprompterState`; restores the stored session on first use after a start |
| `teleprompter_open(band, show)` | → `TeleprompterOpened`; builds and stores the snapshot with the session (one transaction), `prepared` on the first page; replaces an open show in any phase |
| `teleprompter_apply(band, Action, expected_revision)` | → `TeleprompterStep { outcome, state }`; `cs_live::Action` JSON (`{"action":"next_page"}`, `{"action":"goto","args":{…}}`); `expected_revision: None` for pedal/keys |
| `teleprompter_snapshot(band, snapshot_id)` | → the open snapshot's canonical bytes (for the renderer) |
| `teleprompter_asset_bytes(band, hash)` | → verified bytes of an asset the open snapshot uses |
| `teleprompter_check(band)` | → `TeleprompterCheck`: the open version vs. what the library builds now, asset files |
| `teleprompter_reload(band, expected_snapshot_id)` | → `TeleprompterOpened`; switches to the library's current version, position kept where possible |
| `teleprompter_close(band)` | → `TeleprompterState` (`idle`); the stored snapshot is removed |

JSON (camelCase at the top level; `position`, `view` and `outcome` keep the snake_case wire
form of `cs-live`, as in the loopback API, so the stage view's adapter takes `view` as is):

- `TeleprompterState`: `{ bandId, sessionId, phase (idle/prepared/live/paused/ended), blackout,
  revision, position, snapshotId, show: { id, name, date, venue } | null, view (cs_live::View) |
  null, recovery: { code, snapshotId, message } | null, positionAdjusted }`.
- `TeleprompterStep`: `{ outcome: { status: "accepted", revision, changed } | { status:
  "rejected", reason: "boundary"|"invalid"|"stale"|"session_mismatch", revision }, state }`.
- `TeleprompterOpened`: `{ state, changed, positionMoved, assetProblems: [{ hash, code:
  "missing"|"damaged"|"unreadable" }] }` (`changed`/`positionMoved`: reload only).
- `TeleprompterCheck`: `{ snapshotId, library: "none"|"current"|"changed"|"not_loadable"|
  "show_deleted", check: ShowCheck | null (not_loadable), assetProblems }`.

Errors: `unknown_band`, `not_found` (no such show in the band; no show open; an asset the open
snapshot does not use), `show_not_loadable` (new `LibraryError::NotLoadable` with the same
`ShowCheck` as `check_show`: unfit pages, broken references – the stage would refuse it too),
`stale_record` (`snapshot_id` / `expected_snapshot_id` is not the open one), `failed` (the
position could not be saved – nothing changed, the step is not acknowledged; an asset file is
missing or damaged – message without paths).

Decisions:

- **Persistence in the library DB, not in files** (`cs-store` schema v5): the band's
  `live_session` row (schema v2, the device's live session – the same table and `LiveSession`
  type as the stage server) and the snapshot bytes (new device-local table `local_snapshots`)
  are written in **one SQLite transaction** (WAL + `synchronous=FULL`, ADR-0010; migration with
  the usual online backup). A power cut leaves the old pair or the new pair: no temp files, no
  ordering between a file and a row, no orphan cleanup, and no reliance on rename durability on
  Windows/macOS (not proven, ADR-0010), where the desktop runs. Opening a show stores its
  snapshot and removes the band's other stored snapshots in the same transaction; closing
  removes it. Neither table is in `load_library`, the band repository export, the outbox or the
  undo journal.
- **`cs-live` runs natively behind the API** (not as wasm in the webview): one engine instance
  per band in the library (restored on first use), the same code path as the stage server
  (`apply` on a copy, commit, then swap; a failed commit leaves the engine as it was). The
  webview only recognizes gestures (the stage view's shared recognizer: short = page, long =
  song, debounce) and renders `view` + the snapshot – exactly what the stage view does with the
  stage server's state. The stage view runs no engine itself, so the wasm path would be a second
  integration of the rules; this way the position is validated where it is stored.
- **Position validation:** on restore `LiveEngine::restore` checks the stored position against
  its own snapshot's plan (never advances; an invalid one is clamped and reported as
  `positionAdjusted`); every save checks that the position is one the plan can show; the
  stored snapshot is verified (`Snapshot::from_bytes`: hash, structure) and must belong to the
  band and carry the stored ID.
- **Stale snapshots: trust on restore** (ADR-0013 M3.3e amendment, like the stage): the stored
  snapshot is used as it is, even when the library changed since; nothing jumps.
  `teleprompter_check` reports `changed` / `not_loadable` / `show_deleted`;
  `teleprompter_reload` switches only on request, with the snapshot ID the window showed. The
  reload keeps the phase and the position where possible (same set occurrence, the song by
  entry ID, the page clamped; `positionMoved` otherwise) and always increases the revision.
- **Recovery:** a session whose snapshot is missing (`snapshot_missing`), fails verification
  (`snapshot_invalid`) or whose state cannot be read or restored (`state_invalid`) starts
  `idle` with `recovery` set; the stored row is not touched until the user opens a show again
  (re-opening the same show repairs a damaged snapshot row).
- **Input:** pedal/keyboard steps pass `expected_revision: None` – each press is applied to
  the current state once, like the stage's own foot switch; clicks on something shown (GO TO
  in a setlist) pass the revision and are refused as `stale` if the state moved. Rejected or
  unchanged steps write nothing. All ADR-0006 actions are available (pause, blackout, end
  show, start set, go to).
- **Opening** is allowed in every phase and replaces an open show (also the same show: back
  to its first page); the window confirms while a show is `live`/`paused` (the stage requires
  "end show" first; here the user is the operator).
- **Assets:** read from the band's own asset folder, only for assets the open snapshot uses,
  verified against the snapshot's size and the hash (`assets::read_verified`). Asset files are
  never deleted automatically, so they stay available after the library stops using them.
  Missing/damaged files are listed (`assetProblems`) at open, reload and check; nothing is
  refused for them (the page shows a placeholder).
- **Device-local and per band:** sessions, snapshots, engines and asset reads are keyed by
  band; nothing is sent to a stage or written to band data, the outbox or the undo journal.
- **As a member** (M3.9a): `teleprompter_open_as(band, show, Some(member))` also builds the
  member's `cs_snapshot::PersonalLayer` (same read as the snapshot) and stores it with the
  session and snapshot in **one transaction** (`cs-store` v6 `local_personal_layers`, one row
  per band); `teleprompter_open` = no member (the layer row is removed). Details in "Members
  and personal content" below.

Tests: `tests/teleprompter.rs` (snapshot bytes and ID equal to the stage build; every action
compared step by step with a reference `cs-live` engine on the same plan incl. start, both
boundaries, blackout, pause, stale clicks; no outbox/undo/band-data change; refusals: unknown
show/band, an unfit page with the same `ShowCheck` as `check_show`, nothing changed; restart
restores exactly; close; switching shows stores only the new snapshot; a renamed show keeps
the old snapshot until reload, reload keeps the song and page, a removed current song moves
the position, a deleted show; recovery for a missing/damaged snapshot and an unreadable
state, the stored row untouched, re-open repairs; a failed save (SQLite trigger) changes
nothing and is not acknowledged; assets only from the open snapshot, damaged/missing files;
two bands with the same IDs and the same PDF), `tests/teleprompter_crash.rs` (child killed
while turning pages and switching shows, 12 rounds 0–1200 ms after its first acknowledged step: no acknowledged step lost, at most the one
unacknowledged step applied, exactly the session's snapshot stored, no recovery).

## Sets and shows (M3.4a)

Module `sets`; methods on `Library`, scoped to one band, through the same journal (one
transaction with outbox rows and an undo entry; `stale_record` on a revision mismatch; no
change → `undo: null`). The set builder UI follows separately.

| Method | Notes |
| --- | --- |
| `set_list(band)` | `[{ id, name, entryCount, duration, showCount }]`, by name |
| `set_detail(band, set)` | `SetDetail` (below) |
| `create_set(band, name)` / `rename_set(band, set, revision, name)` | name trimmed, blank → `invalid_input` field `name` code `empty` |
| `duplicate_set(band, set, name)` | same entries with new entry IDs; shows unchanged |
| `set_usage(band, set)` | `{ shows: [{id, name}], slots }` for the delete confirmation |
| `delete_set(band, set, revision)` | set → trash; its slots are removed from every show in the same step |
| `add_set_entry(band, set, revision, song, SetEntryInput, position)` | `position` 0-based, `None` = end, past the end → `invalid_argument`; the same song may be added any number of times |
| `update_set_entry(band, set, revision, entry, SetEntryInput)` | arrangement choice, key/BPM overrides, note (the song stays) |
| `remove_set_entry(band, set, revision, entry)` / `reorder_set_entries(band, set, revision, order)` | `order`: every entry ID exactly once, else `invalid_argument` |
| `show_list(band)` | `[{ id, name, date, venue, setCount, duration }]`: by date, undated last, then name |
| `show_detail(band, show)` | `ShowDetail` (below) |
| `create_show(band, ShowInput)` / `update_show(band, show, revision, ShowInput)` | `ShowInput` JSON `{ name, date?, venue?, notes? }` (unknown fields refused); `date` `YYYY-MM-DD`, blank = none, else `unparsable` |
| `duplicate_show(band, show, name)` | date, venue, notes, same (shared) sets in new slots with their labels |
| `delete_show(band, show, revision)` | show → trash (nothing references a show) |
| `add_show_set(band, show, revision, set, label, position)` / `update_show_set(band, show, revision, slot, label)` | label trimmed, blank = none (the stage shows the set name) |
| `remove_show_set(band, show, revision, slot)` / `reorder_show_sets(band, show, revision, order)` | like the set entry calls |
| `check_show(band, show)` | `ShowCheck` (below): what blocks loading on stage, plus warnings |

UI input: `library::parse_set_id`, `parse_set_entry_id`, `parse_show_id`, `parse_show_slot_id`.

JSON (camelCase):

- `SetEntryInput`: `{ arrangementId?, keyOverride?, keyNotation?, bpmOverride?, note? }`;
  `arrangementId: null` = follow the song's default arrangement (must otherwise be one of the
  song's arrangements, else `invalid_input` field `arrangementId` code `invalid`); key/BPM as
  in the song form (`keyOverride`/`bpmOverride` `unparsable`); note stored as given.
- `DurationTotal`: `{ knownS, unknownCount }` – the known song durations added up (seconds)
  and the number of entries whose song has none. Unknown durations are never guessed. Only
  songs carry a duration (arrangements and entries have none in the domain model). A show
  counts a set as often as it appears.
- `SetDetail`: `{ id, revision, name, entries[], duration, fits, shows: [{id, name}] }`; entry
  `{ id, songId, songTitle, artist, arrangementId, arrangementName, followsDefault, pageCount,
  durationS, key, bpm, keyOverride, bpmOverride, note, fits, unfitPages: [number],
  draftPages }`. `arrangementId`/`arrangementName` are the arrangement played (the entry's
  choice or the song's default); `key`/`bpm` are what the stage shows (entry override, else
  arrangement override, else song – as the snapshot resolves them).
- `ShowDetail`: `{ id, revision, name, date, venue, notes, sets[], duration, fits }`; slot
  `{ slotId, setId, setName, label, entryCount, duration, fits }`.
- `ShowCheck`: `{ showId, loadable, unfitPages[], error, warnings[] }`. `unfitPages`: `{
  songId, songTitle, arrangementId, arrangementName, pageId, pageNumber, problems: [{ code,
  path, detail }], hasDraft }` (show order, each page once). `error`: `{ code, message }` with
  `code` = `missing_record` / `invalid_record` / `invalid_asset_reference` / `unknown_voice` /
  `other`. `warnings`: `{ code, slotId, setId, setName, entryId, songTitle, arrangementName,
  pageId, pageNumber }` (fields `null` where they do not apply), `code` = `no_sets`,
  `empty_set`, `empty_arrangement`, `page_draft`.
- `UndoEntry` gains `setId`, `setName`, `showId`, `showName` (names at the time of the edit;
  `null` for other actions). New actions: `create_set`, `update_set`, `duplicate_set`,
  `delete_set` (trash), `add_set_entry`, `remove_set_entry`, `reorder_set_entries`,
  `update_set_entry`, `create_show`, `update_show`, `duplicate_show`, `delete_show` (trash),
  `add_show_set`, `remove_show_set`, `reorder_show_sets`, `update_show_set`. Entry actions
  carry the entry's song (`songId`, `songTitle`), slot actions the slot's set.
- `Usage` gains `setEntries` (number of set entries a song/arrangement delete removes;
  omitted when 0, like `drafts`).

Decisions:

- **Model:** sets are band-level records shared by shows (a show lists set *slots* with an
  optional label; a set may be in several shows and several times in one). Entries have their
  own IDs; `arrangementId: null` follows the song's default arrangement.
- **Fit flags** use the stage compliance check of `cs-snapshot` (`page_problems`: structure +
  fit with the production metrics, ADR-0013); an arrangement without pages fits (ADR-0006:
  one empty page). Drafts are not stage content; `draftPages` counts them.
- **Show readiness** builds the snapshot exactly as the stage server does
  (`cs_snapshot::build_snapshot` on the band's library records). Blocking: unfit pages and any
  other build error. Not blocking (ADR-0006 amendment, warnings only): a show without sets,
  empty sets, empty arrangements, pages with a local draft (the stage shows the library
  version). The builder stops at the first non-page error, so `unfitPages` may be incomplete
  while `error` is set.
- **Deleting a set removes its slots from shows in the same undoable step** (the owner rule
  for songs in sets applied to sets in shows; main-session/owner may revisit). `set_usage`
  lists the shows for the confirmation.
- **Trash restore with references:** restoring a song, arrangement or set puts the removed set
  entries / show slots back into the sets / shows **as they are now** (later edits kept), each
  right after the entry that preceded it before the delete, or first if none of its
  predecessors is still there; a set or show deleted meanwhile is skipped (a set comes back as
  it was deleted). Restoring a set whose songs/arrangements, or a show whose sets, are not in
  the library is refused (`undo_not_possible`: restore those first). Other set/show steps undo
  like every edit: only while the set/show is unchanged since.
- Undo of `create_set` is refused while a show uses the set.

Tests: `tests/sets.rs` (create/rename/duplicate with outbox and revisions, every entry and slot
step undone back to the previous state, validation, durations with unknown songs and repeated
sets, show list order, delete/restore of sets with slots in a show that changed meanwhile,
restores refused until what they use is back, a song restored after its set was deleted, a
song twice in a set, readiness warnings and drafts, an unfit library page blocking a show and
marking its entries, isolation from a twin band with the same IDs), `tests/sets_crash.rs`
(child killed while adding songs to a set, deleting and restoring them: a song and its set
entries are always all present or all absent), `tests/edit.rs` (song/arrangement delete with
set entries and their restore, also after the set was edited).

## Creating a band (M3.3h)

Module `bands`; local only – sharing, invites, members and band accounts are M4 (backlog 4.0).

| Method | Notes |
| --- | --- |
| `create_band(NewBand)` | → `Edited<BandSettingsDetail>`; input JSON `{ name, locale, keyNotation? }` (`locale` required: `en`/`de`/`fr`/`it`/`es`; `keyNotation` `english` (default) / `german`; unknown fields refused) |
| `rename_band(band, revision, name)` | → `Edited<BandSettingsDetail>`; `revision` from `band_settings`/`create_band`; undo action `update_band_settings` |

Decisions:

- **Defaults:** new `BandId` (UUID v7), voice palette = `cs_domain::band::default_voice_palette()`
  (legacy MK1.5 colours, names `Voice 1` …; the palette of `BandSettings::default` and the
  fixtures), key notation `english` unless given.
- **Validation** by `Band::validate`: the name is trimmed; blank → `invalid_input`, field
  `name`, code `empty`. The domain sets no maximum length for band names.
- **No member is created:** the domain has no "at least one member" invariant (a band without
  members loads, validates and exports); members, roles and the device's band account come with
  sharing (M4, ADR-0014).
- **Names need not be unique:** bands are identified by ID; an imported band with the same name
  is a separate band (nothing is merged by name).
- **Journal:** band record + outbox row (`band`/`upsert`) + undo entry `create_band` in one
  transaction.
- **Undo of `create_band`** deletes the band only while it is empty and untouched: band record
  unchanged, no songs/arrangements/pages/sets/shows/assets/members/personal content/page drafts,
  no other undo or trash entry, no band account or live session on this device; otherwise
  `undo_not_possible`. The band's undo and outbox rows go with it. **Refused once sharing
  started** (M4.4, ADR-0017 open point 3): a setup row or a linked band library →
  `LibraryError::UndoShared` (code `undo_not_possible`, `reason()` `shared`).
- Deleting a band is not offered.

Tests: `tests/bands.rs` (defaults, JSON input, validation, outbox, undo incl. refusals for data,
trash, later steps, rename and drafts, rename, isolation from an imported band with the same
name, reopening, export → import round trip of a created band).

## PDFs (M3.5a)

Modules `pdf` (checking bytes, pure) and `pdfs` (methods on `Library`, scoped to one band;
ADR-0007, ADR-0013). The UI follows separately.

| Method | Notes |
| --- | --- |
| `add_pdf_file(band, path)` | path chosen on the Rust side (file dialog); refused from the file size before reading if > 50 MiB; display name = file name |
| `add_pdf_bytes(band, bytes, file_name)` | → `Edited<PdfAdded>`: `{ asset, alreadyPresent, fileRepaired }`; `file_name` cut to its last path part, control characters removed, ≤ 255 characters, blank → `invalid_argument` |
| `add_pdf_pages(band, arrangement, expected_revision, PdfPagesInput, position)` | → `Edited<PdfPagesAdded>`: `{ pageIds, list }`; one page per PDF page; `expected_revision` = `PageList.arrangementRevision`; `position` 0-based, `None` = end |
| `preview_pdf_replacement(band, PdfReplacement)` | → `ReplacementPreview`; writes nothing |
| `replace_pdf(band, PdfReplacement, expected_revision)` | → `Edited<ReplacementPreview>` (what was done); `expected_revision` = the preview's `revision` |
| `asset_list(band)` | → `[AssetUse]`, by file name |
| `unreferenced_assets(band)` | → `{ assets: [AssetUse], orphanFiles: [hash] }`; reports only |
| `pdf::inspect(bytes)` | → `PdfInfo { version, page_count }` or `PdfProblem` (the check alone) |

UI input: `pdfs::parse_asset_hash`; `pdfs::PdfFit` re-exported.

JSON (camelCase):

- `AssetSummary`: `{ hash, mime ("application/pdf", "image/png", "image/jpeg", …), sizeBytes,
  originalName, pdfPageCount, pixelWidth, pixelHeight }` (`pixel*` images only, M3.6a; read
  from the stored file in `asset_list`/`asset`/`add_image_*`, `null` elsewhere and when the
  file is missing).
- `PdfPagesInput`: `{ asset, firstPage?, lastPage?, fit? }` (unknown fields refused); default
  all pages, `fit` `page` (default) or `width`. Out of range / last before first / more than
  500 pages at once → `invalid_input` fields `firstPage`/`lastPage` code `out_of_range`.
- `PdfReplacement`: `{ oldAsset, newAsset, arrangementId?, mapping?: [{ oldPage, newPage }] }`
  (unknown fields refused); `arrangementId` limits it to one arrangement's pages; `mapping`
  lists exceptions to "same page number", `newPage: null` = no counterpart. Errors:
  `invalid_input` fields `mapping[i].oldPage` (`out_of_range`, `duplicate`) /
  `mapping[i].newPage` (`out_of_range`); same PDF twice → `invalid_argument`; unknown PDF or
  arrangement → `not_found`.
- `ReplacementPreview`: `{ revision, oldAsset, newAsset, arrangementId, pages[], personalContents[],
  blockingDrafts: [DraftRef], changedPages, keptViews }`; page `{ pageId, songId, songTitle,
  arrangementId, arrangementName, pageNumber, views[], changes, hasDraft }` (by song title,
  arrangement name, page number); view `{ block, element, before: [n], after: [n] | null }`
  (`null` = stays on the old PDF); personal content `{ id, memberId, memberName, arrangementId,
  arrangementName, songTitle, scope ("page"/"song"), pageId, pageNumber, views[] }`
  (`pageNumber: null` for song-wide or unreferenced content; views have `block`/`element`
  `null` for a `pdf_view` body).
- `AssetUse`: `AssetSummary` fields plus `{ pages, personalContents, drafts, historyEntries,
  referenced, file }`; `file` = `present` / `missing` / `wrong_size` (size only, no hash).
- `UndoEntry` gains `assetHash`, `assetName` (`null` for other actions). New actions:
  `add_pdf` (asset), `add_pdf_pages` (page fields = the first new page, plus the asset),
  `replace_pdf` (the old asset).

Decisions:

- **Page count from the file:** nothing parsed PDFs before (repository and stage take
  `pdf_page_count` from the asset record, until now written only by the fixture generator). The
  check is a small tolerant parser in `pdf`: signature `%PDF-x.y` in the first 1024 bytes,
  `%%EOF` in the last 1024, no `/Encrypt`, catalog → page tree; the leaves of the tree must equal
  its `/Count` (≥ 1, ≤ 100 000; loops and depth > 64 refused). Objects are found by scanning,
  so a broken cross-reference table does not matter; later definitions win (incremental
  updates). Compressed object streams (PDF 1.5+) are inflated with `miniz_oxide`
  (`FlateDecode` only; 64 MiB per stream, 256 MiB in total); other filters or predictors on
  object streams → `pdf_unsupported`. Page contents, fonts and images are not looked at
  (pdf.js's job in the renderer).
- **Limit** 50 MiB = the band repository / stage import asset limit (`assets::MAX_ASSET_BYTES`,
  ADR-0007's 50 MB).
- **Deduplication by hash** within the band (the first file name stays); another band gets its
  own record and file (band folders, ADR-0014).
- **Crash-safe order:** file first (temp, fsync, rename, `assets::stage_bytes`), then record +
  outbox row (`asset`/`upsert`) + undo entry in one transaction. A crash in between leaves a
  file without a record (listed in `orphanFiles`, reused by the next add); never a record
  without its file. A missing or damaged file of a recorded PDF is written again when the same
  PDF is added (`fileRepaired` when one existed). Adding holds the import lock (`busy` while an
  import runs; both clean temp files in the same folder).
- **PDF pages** (compliant by construction, checked before writing: fit gate, stage
  compliance `cs_snapshot::page_problems`, view against the asset): canvas layout, default
  1500×1080 design and style, one PDF view element at `0,0` `1500×1080`, `z 0`, `fit: page`,
  zoom 100 %, rotation 0, one PDF page per stage page – the stage-filling form of the fixtures
  (ADR-0007 example) that the renderer draws whole and centred.
- **Replacement** (ADR-0007 explicit mapping): a view switches to the new PDF only if every
  one of its pages has a counterpart, else it **stays on the old PDF** (nothing dropped); the
  preview shows before/after per view. The `revision` is a hash of the preview (and the
  mapping), so any change to the affected pages, the PDFs or the mapping makes `replace_pdf`
  refuse (`stale_record`). A local draft of a page that would change blocks it (`in_use`, with
  `Usage.drafts`). Undo: like every page edit (only while the pages are unchanged and without
  drafts).
- **Personal content is not changed** by `replace_pdf` (M3.5b: members' mapping UI); the
  preview lists it with the mapping it would get.
- **Undo of `add_pdf`** removes the asset record (outbox `asset`/`delete`) but **never the
  file**; refused while a page, personal content, draft or another undo/trash entry uses the
  PDF (a trash restore or undo could bring a use back).
- **Asset files are never deleted automatically**: `unreferenced_assets` lists unused records
  (`historyEntries` tells whether the undo history still names them) and files without a
  record; removing them for good is a later explicit action.

Tests: unit tests in `src/pdf.rs` (synthetic PDFs from `cs-fixture-gen`, hand-built page trees
with strings/comments, nested trees, compressed object streams + cross-reference streams,
incremental updates, wrong `/Length`, encrypted, cut off, loops, missing kids, `/Count`
mismatch, deep nesting, inflate limits, unsupported filters) and `src/assets.rs`
(`stage_bytes`); `tests/pdfs.rs` (add with journal and JSON, dedupe, path input, refusals
leave nothing behind incl. > 50 MiB, unknown band, file repair, PDF pages incl. a show that
passes the stage readiness check, ranges and `fit`, validation, undo, undo of `add_pdf`
refused while used and by trash entries, orphan files and temp cleanup, replacement with the
default and explicit mappings, stale previews, blocking drafts, arrangement scope, personal
content listed but unchanged, band isolation); `tests/pdfs_crash.rs` (child killed while
adding PDFs: every record has an intact file, no acknowledged add lost, outbox rows, temp
files cleaned by the next add). Synthetic PDFs only.

## Personal content on a new PDF (M3.5b)

Module `personal_pdfs` (ADR-0007 amendment 2026-12-09: each member decides for their own
personal content; nobody changes another member's content). The desktop has no "current
member" before M4, so the move is an explicit action **per personal content item**, labelled
with the member's name; one call changes exactly one item.

| Method | Notes |
| --- | --- |
| `preview_personal_pdf_move(band, PersonalPdfMove)` | → `PersonalMovePreview`; writes nothing |
| `move_personal_pdf(band, PersonalPdfMove, expected_revision)` | → `Edited<PersonalMovePreview>`; same request as the preview + its `revision` |
| `personal_on_replaced_pdfs(band)` | → `[PersonalOnReplacedPdf]` |
| `asset(band, hash)` | → `Option<AssetSummary>` (single record, band-scoped; security review I5); unknown band → `unknown_band` |

JSON (camelCase):

- `PersonalPdfMove`: `{ personalContentId, oldAsset, newAsset, mapping?: [{ oldPage, newPage }] }`
  (unknown fields refused; mapping as in `PdfReplacement`).
- `PersonalMovePreview`: `{ revision, oldAsset, newAsset, personalContent, changes, keptViews }`;
  `personalContent` is the `PersonalReplacement` row of the band preview (`id, memberId,
  memberName, arrangementId, arrangementName, songTitle, scope, pageId, pageNumber, views[]`).
- `PersonalOnReplacedPdf`: `{ personalContent (views on the old PDF, after: null), oldAsset,
  suggestedAssets: [AssetSummary] }` (likely replacement first, see below).
- New undo action `move_personal_pdf` (song/arrangement of the item, `assetName` = old PDF).

Decisions:

- **Same mapping rules as `replace_pdf`**: default same page number, explicit exceptions; a
  view switches only if all its pages have a counterpart, else it stays on the old PDF; views
  on other PDFs and other elements are untouched. No view switches → `changes: false`, the move
  writes nothing (`undo: null`).
- **Revision** = hash of the preview, the mapping and the item's current record; another one
  → `stale_record`. Errors as in the band replacement, plus: unknown item → `not_found`, item
  not showing the old PDF → `invalid_argument`.
- **Journal:** the item's `personal_content` outbox row and the undo entry in one transaction;
  undo like every edit (only while the item is unchanged).
- **"Still on a replaced PDF"** rule (no history needed, works after a sync): an item is listed
  for PDF X when one of its views shows X, no band page of its arrangement shows X, and at
  least one band page of that arrangement shows another PDF (`suggestedAssets`). Items in
  arrangements whose band pages show no PDF are the member's own sheets and are not listed.
- **Order of `suggestedAssets`** (M3.6a, owner-approved fix; the likely replacement first),
  deterministic, using this device's edit journal where it helps: (1) PDFs that **replaced the
  old PDF** on this device (`replace_pdf` undo entries for it whose pages show the PDF
  afterwards and not before), the most recent replacement first; (2) then PDFs **added on this
  device**, the most recently added first (`add_pdf` entries); (3) then the rest by file name
  (case-insensitive), then hash. Journal order = entry sequence (not the clock). Asset records
  carry no add time and no replacement history, so after a replacement on another device (M4)
  or once the entries are pruned/undone the order is by file name (step 3).

Tests: `tests/personal_pdfs.rs` (move of one item with outbox and undo while the same member's
other item, another member's item and the band pages stay; default/explicit/`null` mapping,
kept views, no-op moves, stale revisions, a preview that no longer applies; validation; the
list after a band replacement and after one member moves; single asset lookup; band isolation;
the suggestion order: the replacing PDF before an unrelated one that sorts first by name, a later
add after it, and the fallbacks without replacement entries and without any entries).

## Canvas pages and images (M3.6a)

Modules `pages` (canvas pages through the existing page lifecycle), `image` (checking bytes,
pure) and `images` (methods on `Library`). Owner defaults: no conversion between lyrics and
canvas layouts; duplicate/clipboard/undo inside one editing session are the editor's job,
page-level undo is the journal.

| Method | Notes |
| --- | --- |
| `create_page_with_layout(band, arrangement, position, Layout::Canvas)` | empty canvas page (default 1500×1080, default style, one empty canvas block) – undo action `create_page` |
| `save_draft` / `finish_page` / `page_detail` / `page_list` / `duplicate_page` / `delete_page` | unchanged API; the gate covers canvas pages (below) |
| `add_image_file(band, path)` | path chosen on the Rust side; refused from the file size before reading if > 20 MiB |
| `add_image_bytes(band, bytes, file_name)` | → `Edited<ImageAdded>`: `{ asset (with pixelWidth/pixelHeight), alreadyPresent, fileRepaired }`; undo action `add_image` |
| `image::inspect(bytes)` | → `ImageInfo { mime, width, height }` or `ImageProblem` (the check alone) |
| `images::stored_image_size(dir, hash, size)` | pixel size from a stored file's header |

Decisions:

- **Fit gate for canvas pages** (`fit_report` + the library methods): every element entirely
  inside the design canvas (`outside_frame`, `excessPx` = how far past the right/bottom edge);
  every element at least **8 × 8 px** (`cs_domain::fit::MIN_ELEMENT_SIZE_PX`,
  `element_too_small`, `excessPx` = how much too narrow/low). The minimum is a **fit rule, not
  structural validation**, so older repositories and stage snapshots stay readable; such pages
  are listed as not fitting and blocked by the stage check (`cs-snapshot` reports the same
  code). Text boxes: lines measured with the same `ArimoMetrics` and page font as lyrics, no
  inset, top-aligned; wider than the box → `line_too_wide`, all lines (plus chord rows) taller
  than the box → `too_tall` on the element, chord labels like lyrics; amounts in canvas px.
- **Asset references** are checked against the band's assets by `save_draft`, `finish_page`,
  `page_list` and `page_detail` (DB lookup; `pages::fit_report` alone stays pure):
  `unknown_asset` (not in this band – another band's asset counts as unknown),
  `wrong_asset_type` (image element on a non-image, PDF view on a non-PDF),
  `pdf_page_out_of_range` (path `…kind.pdf_pages[i]`). No `excessPx`. The stage snapshot build
  refuses the same references (`invalid_asset_reference`).
- **Canonical span form** for text box lines: drafts and finished pages are canonicalized like
  lyrics (same function).
- **A page keeps its layout:** a lyrics block on a canvas page, or a canvas block on a lyrics
  page, is `invalid` (the draft is kept, the gate refuses).
- **Images:** PNG or JPEG only, ≤ 20 MiB, header parsed by hand (no new dependency, nothing
  decoded): PNG signature, `IHDR` with CRC, valid header values, file ends with `IEND`; JPEG
  segments walked by length to the first frame header, baseline/extended/progressive only
  (lossless, hierarchical, arithmetic-coded refused as unsupported – webviews do not draw
  them); at most 16 384 px per side and 50 megapixels. GIF, WebP, HEIC/AVIF, BMP, SVG are
  recognized and refused as `image_unsupported`.
- **Pixel size is not stored** in the asset record (no contract, schema or repository format
  change): it is read from the stored file's header (first 64 KiB, the whole file only when
  needed) when `asset_list`/`asset` build a summary, so imported images have it too; the hash
  is not re-verified for this hint.
- **Storage like PDFs:** deduplicated by hash per band, file first (atomic) then record +
  outbox row + undo entry in one transaction, import lock held; undo of `add_image` removes
  only the record and only while no page, draft, personal content or other undo/trash entry
  uses it; files are never deleted automatically.

Tests: unit tests in `src/image.rs` (PNG/JPEG headers, CRC, cut-off files, unsupported JPEG
frames and other image types, pixel limits, size lookup from a prefix); `tests/canvas.rs`
(empty canvas page at a position with undo and outbox, text box/image/PDF view through draft,
gate, journal, duplicate and undo, a show with it passes the stage check, canvas fit problems
with amounts and the same codes as `cs-snapshot`, asset references incl. another band's image,
no layout conversion, an unfit canvas page written by "another app" blocks the show, adding
PNG/JPEG with pixel sizes from the bytes, the asset list and a missing file, refusals that
leave nothing behind, undo of `add_image` refused while a draft uses it); `cs-domain` unit
tests for the minimum element size.

## Members and personal content (M3.9a)

Modules `members` and `personal` (ADR-0007, ADR-0017). Until band accounts exist on the device
(M4) the desktop user picks the member they edit for ("Edit for: <member>"); every call names
the member, or an item (which belongs to one). The rustdoc of both modules has the full rules.

| Method | Notes |
| --- | --- |
| `member_list(band)` | → `[MemberSummary]` sorted by name (case-insensitive), then ID; inactive members included |
| `create_member(band, MemberInput)` | → `Edited<MemberSummary>`; undo action `create_member` |
| `update_member(band, member, revision, MemberInput)` | rename, instruments, role, `active`; undo action `update_member`; no change → `undo: null` |
| `member_usage(band, member)` | → `Usage` for the delete confirmation (`personalContents`, blockers) |
| `delete_member(band, member, revision)` | → `UndoEntry` `delete_member` (trash): the member and **all** their personal content in one step |
| `member_view(band, member, arrangement)` | → `MemberView`: per stage page the source (`own_page`/`own_song`/`shared`) and the page to render |
| `personal_items(band, member)` | → `[PersonalItem]` (all arrangements, draft-only items included) |
| `personal_detail(band, id)` | → `PersonalDetail`: library version, draft, the page each is shown as, fit reports |
| `create_personal(band, member, arrangement, PersonalTarget, &PersonalBody)` | → `Edited<PersonalDetail>`; undo action `create_personal_content` |
| `make_own_version(band, member, page)` | copy of the shared page's library document as a page item, shown in that page's frame (so it fits whenever the shared page fits); only a copy of an unfit shared page becomes a draft-only item (`inLibrary: false`, `undo: null`) |
| `save_personal_draft(band, id, base_revision, &PersonalBody)` | → `PersonalDraftSaved`; device-local autosave, never refused for fit |
| `finish_personal(band, id, expected_revision)` | fit gate; the draft becomes the library version (`update_personal_content`, or `create_personal_content` for a draft-only item) |
| `discard_personal_draft(band, id)` | → `bool` (whether a draft existed) |
| `personal_drafts(band)` | → `[PersonalItem]` with a local draft (unsaved work after a restart) |
| `delete_personal(band, id, revision)` | → `UndoEntry` `delete_personal_content` (trash) |
| `retarget_personal(band, id, revision, PersonalTarget)` | another page or the whole song of the same arrangement; fit gate in the new target's frame (`does_not_fit`, M3.9a-2); undo action `retarget_personal_content` |
| `unreferenced_personal(band, member?)` | → `[PersonalItem]` page items whose page left the arrangement |
| `preview_pdf_assignment(band, PdfAssignment)` | → `PdfAssignmentPreview`; writes nothing |
| `assign_pdf(band, PdfAssignment, revision)` | → `Edited<PdfAssignmentPreview>`; one undo step `assign_pdf` |
| `teleprompter_open_as(band, show, member?)` | → `TeleprompterOpened`; `None` = shared content only |
| `teleprompter_personal_layer(band, layer_id)` | → canonical bytes of the open `PersonalLayer` (`not_found` while none is open, `stale_record` for another layer ID) |

JSON (camelCase):

- `MemberInput`: `{ displayName, instruments?: [], role?: "admin"|"editor"|"member" (default
  member), active?: true }` (unknown fields refused). `MemberSummary`: `{ id, revision,
  displayName, instruments, role, active, personalContents, unreferenced, drafts,
  deviceAccount }`.
- `PersonalTarget`: `{ scope: "page", pageId }` | `{ scope: "song" }`. `PersonalBody` is the
  domain type (`rich_text` / `chord_pro` / `canvas` / `pdf_view`, as in `@cs/contracts`).
- `PersonalItem`: `{ id, revision?, memberId, memberName?, arrangementId, arrangementName?,
  songId?, songTitle?, scope, pageId?, pageNumber?, unreferenced, kind, preview?, inLibrary,
  fits, hasDraft, draftFits? }`. `PersonalDetail`: `{ item, library?, libraryPage?, libraryFit?,
  draft?: { content, page, baseRevision, stale, savedAtMs, fit } }` (`*Page` = the `Page` the
  body is shown as, for the normal renderer; `fit` = `FitReport` with the page codes).
- `MemberView`: `{ memberId, memberName, memberActive, songId, songTitle, arrangementId,
  arrangementName, arrangementRevision, pages: [StagePageView], songItem?, items,
  pagesWithoutPersonal }`; `StagePageView`: `{ pageId, number, source, personalContentId?,
  ownPageItem?, shown (Page), fits, hasDraft, sharedRevision, newWithoutPersonal }`.
- `PdfAssignment`: `{ memberId, arrangementId, asset, pdfPages: [n], firstPage, lastPage, mode:
  "all" (default: every stage page shows all `pdfPages`) | "one_each" (stage page i shows
  `pdfPages[i]`, lengths must match), fit?, zoomPercent?, rotation? }` (unknown fields refused;
  at most `MAX_ASSIGN_PAGES` = 500). `PdfAssignmentPreview`: `{ revision, memberId,
  memberName, arrangementId, arrangementName, songTitle, asset, rows: [{ pageId, pageNumber,
  change: "create"|"replace"|"unchanged", personalContentId?, beforeKind?, beforePdf?: { asset,
  pdfPages }, pdfPages, hasDraft }], creates, replaces, blockingDrafts }`.
- `Usage` gains `personalDrafts` and `deviceAccount` (omitted when 0/false); both block a delete.
- `UndoEntry` gains `memberId` / `memberName` (omitted when not set).
- Teleprompter: `TeleprompterState.member: { id, name, layerId } | null`,
  `TeleprompterState.memberRecovery: { code: "personal_layer_invalid"|"member_deleted",
  snapshotId, message } | null`; `TeleprompterCheck.personal: "none"|"current"|"changed"|
  "member_deleted"|"not_loadable"|"unknown"`.

Errors: the usual (`unknown_band`, `not_found`, `stale_record`, `in_use`, `invalid_input` with
fields `displayName`, `instruments[i]`, `target` (`invalid`: page not in the arrangement;
`duplicate`: the member already has an item there), `pdfPages`, `pdfPages[i]`, `firstPage`,
`lastPage`, `zoomPercent`, `rotation`; `does_not_fit` with the `FitReport`), and the new
`personal_not_loadable` (`LibraryError::PersonalNotLoadable`: the member's layer cannot be
built for the show, e.g. a broken reference; the show itself is fine).

Decisions:

- **Resolution as on stage:** page item → song-wide item → shared page; several on one level
  (a kept sync conflict) → the lowest ID. The preview renders `shown`
  (`personal::personal_page_on`): rich text → lyrics, canvas → canvas, PDF view → canvas with
  one full-frame PDF view, ChordPro → the lines the ChordPro import reads.
- **Frame of the band page (M3.9a-2, owner 2026-12-15):** a personal item is shown with the
  design size and style of the **stage page it is shown on** – a page item in its target
  page's frame, a song-wide item in the frame of each page (so `shown` differs per page when
  the band's pages differ). Derived when shown, nothing stored (no contract change); the
  default frame (1500×1080, default style) only without a band page (unreferenced item,
  arrangement without pages). The editor (`libraryPage`, `draft.page`) shows a song-wide item
  in the frame of the arrangement's first page. The stage renders a resolved item the same
  way: body + the current snapshot page's `design` and `style`.
- **Fit gate as stage pages:** body validation, then the shown page through `fit_report` plus
  asset checks – a song-wide item in every distinct frame of its arrangement (report of the
  first that fails). Every library write passes it, also a retarget; drafts never refuse work
  in progress. A later style change of a band page can make an item unfit: reported
  (`fits: false`), never removed, never blocks a show.
- **Drafts like pages** (`cs-store` v6 `personal_drafts`, device-local, never exported, not in
  the outbox or undo log): drafts block deleting the item, its member, song, arrangement or a
  PDF it uses, and an undo that would change or remove the item; the draft survives the item's
  deletion elsewhere (sync) and can be finished as a new item.
- **Nothing is lost:** deleting a member or an item goes to the trash (undoable); unreferenced
  content is never deleted or re-attached automatically; restoring an item needs its member
  and arrangement (restore the member first).
- **One item per target and member;** the PDF assignment replaces the body of an existing page
  item (shown as `replace` in the preview) and creates the others, in one undo step; any draft
  in the range blocks it (`in_use`).
- **Personal content never blocks a show:** the teleprompter as a member falls back to shared
  content when the member is deleted at reload (`memberRecovery` `member_deleted`); a stored
  layer that fails verification at restart → shared content, `personal_layer_invalid`.

Tests: `tests/members.rs` (member journal and validation, delete with content to the trash,
restore and purge, refusals for drafts and the device account; the resolution view incl.
song-wide fallback, conflicts and "new page without personal content"; the fit gate for every
body kind incl. ChordPro, PDF page ranges and unknown assets; drafts, stale finish, retarget,
the band page's frame (own version of a restyled page, song-wide item per page, retarget
into another frame, PDF view over a wide design) and the draft-only "own version" of an unfit
page; unreferenced content reassigned and deleted; PDF assignment in both
modes with preview, stale, blocking drafts, undo and validation; band isolation and JSON
shape), `tests/teleprompter_member.rs` (open as a member and restart restores the layer, check
and reload, member deleted, damaged layer row, `personal_not_loadable`); `cs-store`
`tests/member_views.rs` (v6 tables).

## Sharing a band (M4.4)

Modules `sharing` and `invite` (ADR-0019 §2–§4). The host API comes from `cs-host`
(`GitHost`, `Account`); transfers from `cs-sync`. A `HostSession` bundles host, signed-in
account, Git transport (`sharing::git_transport` adds the account's token as Git credentials)
and remote policy. The rustdoc of `sharing` has the full rules.

| Method | Notes |
| --- | --- |
| `share_band(band, session, ShareOptions)` | "Share this band": resumable state machine until the band is linked → `Linked` |
| `join_band(invite, session, JoinOptions)` | "Join a band" from a `cs-invite v1` link; resumable; `WhoAreYou` → call again with `MemberChoice` |
| `setup_status(band)` / `cancel_setup(band)` | running setup; cancel keeps the band local, never deletes at the host (`leftOnHost`) |
| `band_remote(band)` / `band_library_dir(band)` | linked library (`BandRemote`, no token) and its working copy `bands/<id>/library` |
| `find_host_user(session, login)` | lookup for "Yes, that is them" (`None` is not proof: Gitea private visibility) |
| `invite_member(band, session, InviteRequest)` | write access at the host, member record with `host_accounts`, invite link + code |
| `invite_for(band, member, client_id)` | the invite again for a mapped member |
| `remove_member(band, member, revision, session)` | collaborator removed at the host, member `active: false` (content stays) |
| `sync_linked_band(band, session, SyncOptions)` / `device_identity(band)` | one sync of a linked band; the commit identity of this device |

Decisions:

- **Setup state** in `cs-store` v7 `band_setup` (device-local), recorded before each next step:
  signed in → name chosen (`centerstage-<slug>`, `-2`, … when taken) → created (private
  confirmed) → protected (best effort) → leader member ready (role `admin`, host account) →
  uploaded (one `cs_sync` sync, batched push) → linked (`BandAccount` `git_remote` with the
  credential entry name, `band_remotes` row, setup row removed: one transaction). Every step
  checks the host first; an existing repository is adopted only if a fetch into a throw-away
  working copy accepts it (empty, or this band).
- **Join** is refused when the band is linked on this device (`already_linked`) or already in
  the library without a running join (`band_already_local`: linking an existing local band is
  a later step); the signed-in login must be the invited one (`wrong_account`).
- **Members ↔ host accounts:** `member.host_accounts` (`cs-repo v1` additive field, omitted when
  empty); member form edits keep it; `MemberSummary.hostAccounts`.
- **Trash:** never purged automatically (ADR-0017 open point 2); deletions arriving by sync go
  to the trash (M4.2b).

`SetupError::code()`: `sign_in_required`, `not_private`, `offline`, `host_error`,
`access_removed`, `server_limit`, `sync_error`, `account_mismatch`, `wrong_account`,
`host_mismatch`, `setup_conflict`, `already_linked`, `band_already_local`, `not_shared`,
`no_access`, `no_free_name`, `repository_replaced`, `unknown_host_user`, `who_are_you`,
`read_only`, `needs_review`, `refused`, `interrupted`, or a `LibraryError` code.

Tests: `tests/sharing.rs` (fake `GitHost` with local bare repositories: share + invite + join
+ both sync, interruption after every setup step and inside host calls and the upload, taken
names, public repository, missing protection, another account, undo refusal, join refusals
and resume, "who are you", invite twice, remove member, imports write the outbox),
`tests/invite.rs` (link round trip, validation per field, short code), `tests/dev_gitea.rs`
(opt-in `CS_HOST_DEV_GITEA=1`: leader shares, member joins by invite, both sync; tokens and
`centerstage-cs-m4-*` repositories deleted afterwards).
