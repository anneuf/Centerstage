// Typed wrappers of the Tauri commands (src-tauri/src/commands.rs, SECURITY.md). The UI talks
// to the backend only through `DesktopApi`; tests pass fakes.
import { invoke } from "@tauri-apps/api/core";
import type { Line, Page, PageDocument, PersonalBody, PersonalContent, Voice } from "@cs/contracts";
import type { Locale } from "./i18n.js";
import type { TeleprompterOpened, TeleprompterState } from "./teleprompterIpc.js";

export interface AppInfo {
  version: string;
  dataDir: string;
  libraryError: string | null;
  debugBuild: boolean;
}

export interface BandEntry {
  id: string;
  name: string;
  /**
   * The band setting (ADR-0018): the desktop shows keys in it unless the user chose a personal
   * notation; the stage display always uses it.
   */
  keyNotation: KeyNotation;
}

export interface LibrarySummary {
  songs: number;
  arrangements: number;
  pages: number;
  sets: number;
  shows: number;
  assets: number;
}

export interface SongRow {
  id: string;
  title: string;
  artist: string | null;
  key: string | null;
  bpm: string | null;
  arrangements: number;
}

// Import preview and selection (M3.2b). Hand-written mirror of the serde types in
// `crates/cs-app/src/import/select.rs` and `import.rs` (an internal app boundary, not a
// versioned `@cs/contracts` type; NOTES.md). The shape is pinned on the Rust side by
// `src-tauri/tests/ipc.rs` (field names of preview, items, counts, contents, outcome) and here by
// `ipc.test.ts` (the argument shape sent to `import_band_selected`).

export type ItemKind = "band" | "member" | "song" | "set" | "show";

/** Against the local library. `local_only` items are informational: an import never deletes. */
export type ItemStatus = "new" | "unchanged" | "changed" | "local_only";

/** For `changed` items; `keep_local` is the default, `keep_both` only for songs. */
export type Resolution = "take_incoming" | "keep_local" | "keep_both";

export type ChildKind = "arrangement" | "page" | "personal_content" | "set_entry" | "show_set";

export interface ChildChanges {
  kind: ChildKind;
  added: number;
  changed: number;
  localOnly: number;
  reordered: boolean;
}

/** Codes only (field names of the domain records, child kinds); the UI localizes them. */
export interface ChangeSummary {
  fields: string[];
  children: ChildChanges[];
}

export interface SongContents {
  arrangements: number;
  pages: number;
  personalContents: number;
  assets: number;
}

export interface PreviewItem {
  /** `"<kind>:<record id>"`. */
  id: string;
  kind: ItemKind;
  label: string;
  status: ItemStatus;
  changes: ChangeSummary | null;
  /** Item IDs this item needs (folder version). */
  needs: string[];
  /** Item IDs (folder) that need this item. */
  neededBy: string[];
  /** Songs only. */
  contents: SongContents | null;
}

export interface GroupCounts {
  new: number;
  unchanged: number;
  changed: number;
  localOnly: number;
}

export interface PreviewGroup {
  items: PreviewItem[];
  counts: GroupCounts;
}

export interface ImportPreview {
  band: BandEntry;
  /** `false`: the band is new in the library (every item is `new`). */
  bandExistsLocally: boolean;
  /** Sent back in `ImportSelection.revision`; a stale one is refused (`stale_preview`). */
  revision: string;
  bandSettings: PreviewGroup;
  members: PreviewGroup;
  songs: PreviewGroup;
  sets: PreviewGroup;
  shows: PreviewGroup;
  warnings: string[];
  /**
   * Pages of the folder that fail the fit gate (M3.3e, ADR-0013): imported anyway (never
   * discarded), but a show using them cannot be loaded until they are fixed in the page editor.
   */
  unfitPages: UnfitPage[];
}

/** A page that fails the fit gate, with where it is (import preview and result, M3.3e). */
export interface UnfitPage {
  /** Import item of its song (`song:<id>`; for a `keep_both` copy the copy's ID). */
  itemId: string;
  songId: string;
  songTitle: string;
  arrangementId: string;
  arrangementName: string;
  pageId: string;
  /** 1-based position in its arrangement. */
  pageNumber: number;
  /** `fits` is `false`; `problems` says why. */
  fit: FitReport;
}

export interface SelectedItem {
  id: string;
  resolution?: Resolution;
}

export interface ImportSelection {
  revision: string;
  items: SelectedItem[];
  /** Title suffix of `keep_both` copies (localized); required if any item uses `keep_both`. */
  copyTitleSuffix?: string;
}

export interface SelectionOutcome {
  added: number;
  replaced: number;
  keptLocal: number;
  copied: number;
  unchanged: number;
  notSelected: number;
  autoIncluded: string[];
  keptLocalPages: number;
}

export interface ImportReport {
  band: BandEntry;
  /** Records in the folder (what was written: `selection`). */
  counts: LibrarySummary;
  assetFilesCopied: number;
  assetFilesPresent: number;
  assetFilesRepaired: number;
  warnings: string[];
  /** Always set for `import_band_selected`. */
  selection: SelectionOutcome | null;
  /** Pages this import wrote that fail the fit gate (M3.3e). */
  unfitPages: UnfitPage[];
}

export type PreviewResult = { status: "cancelled" } | ({ status: "preview" } & ImportPreview);

// Library editing (M3.2c). Hand-written mirror of the serde types in
// `crates/cs-app/src/edit.rs` (internal app boundary like the import types); pinned by
// `src-tauri/tests/ipc.rs` (field names of details, entries, usage, errors) and `ipc.test.ts`
// (argument shapes).

/**
 * How keys are shown and typed: `english` (B, Bb) or `german` (H = B, B = Bb). Also the band
 * setting `keyNotation` (ADR-0018). Stored keys are always English.
 */
export type KeyNotation = "english" | "german";

/** A new local band (M3.3h); `locale`: the band's default UI language. */
export interface NewBand {
  name: string;
  locale: Locale;
  keyNotation?: KeyNotation;
}

/** Song metadata from the edit form. Blank key/BPM/time signature = unknown. */
export interface SongInput {
  title: string;
  artist?: string | null;
  /** Seconds, 1–7200. */
  durationS?: number | null;
  key?: string | null;
  keyNotation?: KeyNotation;
  /** Decimal point (`92.5`); the UI converts a decimal comma. */
  bpm?: string | null;
  timeSignature?: string | null;
  tags?: string[];
  notes?: string | null;
  /** Update only; `null`/absent keeps the current default arrangement. */
  defaultArrangementId?: string | null;
}

export interface ArrangementInput {
  name: string;
  keyOverride?: string | null;
  keyNotation?: KeyNotation;
  bpmOverride?: string | null;
  notes?: string | null;
}

export interface ArrangementDetail {
  id: string;
  songId: string;
  /** Pass back to update/delete (lost-update check). */
  revision: string;
  name: string;
  pageCount: number;
  keyOverride: string | null;
  bpmOverride: string | null;
  notes: string | null;
  isDefault: boolean;
}

export interface SongDetail {
  id: string;
  /** Pass back to update/delete (lost-update check). */
  revision: string;
  title: string;
  artist: string | null;
  durationS: number | null;
  /** Canonical key text (`F#m`). */
  key: string | null;
  /** Tempo text with a decimal point (`92.5`). */
  bpm: string | null;
  timeSignature: string | null;
  tags: string[];
  notes: string | null;
  /** Metadata from other apps (read-only, kept on update). */
  extra: Record<string, string>;
  defaultArrangementId: string;
  /** Default arrangement first. */
  arrangements: ArrangementDetail[];
}

export type EditAction =
  | "create_song"
  | "update_song"
  | "delete_song"
  | "create_arrangement"
  | "update_arrangement"
  | "duplicate_arrangement"
  | "delete_arrangement"
  | "update_band_settings"
  // A band created in the app (M3.3h); undo removes it while it is still empty.
  | "create_band"
  // Pages (M3.3a/M3.3c): `pageId`/`pageNumber` are set (reorder: no page number).
  | "create_page"
  | "duplicate_page"
  | "delete_page"
  | "reorder_pages"
  | "update_page"
  // Text import (M3.3d): `pageId`/`pageNumber` of the first library page of the import.
  | "import_text"
  // Sets (M3.4a): `setId`/`setName`; entry actions also the entry's song.
  | "create_set"
  | "update_set"
  | "duplicate_set"
  | "delete_set"
  | "add_set_entry"
  | "remove_set_entry"
  | "reorder_set_entries"
  | "update_set_entry"
  // Shows (M3.4a): `showId`/`showName`; slot actions also the slot's set.
  | "create_show"
  | "update_show"
  | "duplicate_show"
  | "delete_show"
  | "add_show_set"
  | "remove_show_set"
  | "reorder_show_sets"
  | "update_show_set"
  // PDFs (M3.5a): `assetHash`/`assetName`; `add_pdf_pages` also the first new page,
  // `replace_pdf` names the PDF that was replaced.
  | "add_pdf"
  | "add_pdf_pages"
  | "replace_pdf"
  // M3.5b part 2: one member's personal content moved; `assetName` names the old PDF.
  | "move_personal_pdf"
  // M3.6a: an image (PNG/JPEG) added to the band's assets; `assetHash`/`assetName`.
  | "add_image"
  // Members (M3.9a): `memberId`/`memberName`.
  | "create_member"
  | "update_member"
  | "delete_member"
  // Personal content (M3.9a): `memberId`/`memberName`, the song/arrangement, `page*` for
  // page-scoped items; `assign_pdf` also `assetHash`/`assetName`.
  | "create_personal_content"
  | "update_personal_content"
  | "delete_personal_content"
  | "retarget_personal_content"
  | "assign_pdf";

/** One undoable edit or one trash item (names as they were at the time of the edit). */
export interface UndoEntry {
  id: number;
  action: EditAction;
  /** Set for song and arrangement actions; `null` for band settings. */
  songId: string | null;
  songTitle: string | null;
  arrangementId: string | null;
  arrangementName: string | null;
  /** Set for band settings actions (M3.2e). */
  bandName: string | null;
  /**
   * Set for page actions (M3.3c): the page and its number (1-based) at the time of the edit;
   * `pageNumber` is `null` for a reorder. Absent in entries of older app versions.
   */
  pageId?: string | null;
  pageNumber?: number | null;
  /** Set for set actions and show actions naming a set (M3.4a); absent in older entries. */
  setId?: string | null;
  setName?: string | null;
  /** Set for show actions (M3.4a). */
  showId?: string | null;
  showName?: string | null;
  /** Set for PDF actions (M3.5a); absent in older entries. */
  assetHash?: string | null;
  assetName?: string | null;
  /** Set for member and personal content actions (M3.9a); absent otherwise. */
  memberId?: string | null;
  memberName?: string | null;
  /** UTC milliseconds. */
  atMs: number;
}

/** The band settings shown in the settings view (M3.2e, ADR-0018). */
export interface BandSettingsDetail {
  bandId: string;
  /** Pass back to `setBandKeyNotation` (lost-update check of the band record). */
  revision: string;
  name: string;
  /** The band's stage locale (`en`, `de`, …); shown only, not edited here. */
  locale: string;
  keyNotation: KeyNotation;
  /**
   * The band's voice palette (text colours of the lyrics editor, M3.3f). Empty: the band has
   * none, the page editor uses the default (legacy) palette.
   */
  voicePalette: Voice[];
}

/** The result of an edit; `undo` is `null` when nothing changed. */
export interface Edited<T> {
  value: T;
  undo: UndoEntry | null;
}

export interface NamedRef {
  id: string;
  name: string;
}

/** What deleting a song or arrangement would affect, and what blocks it. */
export interface Usage {
  /**
   * Sets using it. Does not block (ADR-0017 amendment M3.4a): the delete removes those set
   * entries in the same undoable step.
   */
  sets: NamedRef[];
  /** Informational: shows containing those sets. */
  shows: NamedRef[];
  /** Set entries the delete removes (absent when 0). */
  setEntries?: number;
  /** Blocks. */
  isDefaultArrangement: boolean;
  /** Blocks. */
  pageDrafts: number;
  /** The drafts counted in `pageDrafts` (M3.3a); absent when there are none. */
  drafts?: DraftRef[];
  arrangements: number;
  pages: number;
  personalContents: number;
  /** Members (M3.9a): local personal content drafts of the member (blocks; absent when 0). */
  personalDrafts?: number;
  /** Members (M3.9a): the member is this device's band account (blocks; absent when false). */
  deviceAccount?: boolean;
}

/** A local page draft named in a `Usage` (finish or discard it before deleting). */
export interface DraftRef {
  pageId: string;
  arrangementId: string;
  arrangementName: string | null;
  /** 1-based; `null` if the page is not in the library. */
  pageNumber: number | null;
  savedAtMs: number;
}

// Pages, drafts and the fit gate (M3.3c, ADR-0013). Hand-written mirror of the serde types in
// `crates/cs-app/src/pages.rs`; pinned by `src-tauri/tests/ipc.rs` and `ipc.test.ts`.

export type FitProblemCode =
  | "line_too_wide"
  | "too_tall"
  | "chords_overlap"
  | "chord_past_right_edge"
  | "outside_frame"
  | "invalid"
  // Canvas pages (M3.6a): elements below 8 × 8 px, and asset references checked against the
  // band's assets (`element` names the element; no `excessPx` for the asset codes).
  | "element_too_small"
  | "unknown_asset"
  | "wrong_asset_type"
  | "pdf_page_out_of_range";

/** One reason a page cannot leave the editor (indexes 0-based, parsed from `path`). */
export interface FitProblem {
  code: FitProblemCode;
  /** `page.document.blocks[0].lines[3].chords[1]`. */
  path: string;
  block: number | null;
  line: number | null;
  element: number | null;
  chord: number | null;
  /** `chords_overlap`: the other chord of the same line. */
  otherChord: number | null;
  /** Canvas px too wide/tall/far, rounded up (`null` for overlaps and structure problems). */
  excessPx: number | null;
  /** English detail. */
  detail: string;
}

/** Result of the fit gate for one page. */
export interface FitReport {
  fits: boolean;
  problems: FitProblem[];
  /** Characters without a glyph in the stage font (warning only). */
  missingGlyphs: string[];
}

export interface PageSummary {
  id: string;
  /** 1-based. */
  number: number;
  /** Library revision (for `deletePage`). */
  revision: string;
  layout: "flow" | "canvas";
  /** First non-blank line of the library version. */
  preview: string | null;
  /** The library version passes the fit gate. */
  fits: boolean;
  hasDraft: boolean;
  /** The draft's fit at its last save; `null` without a draft. */
  draftFits: boolean | null;
}

export interface PageList {
  arrangementId: string;
  songId: string;
  /** For `reorderPages`. */
  arrangementRevision: string;
  pages: PageSummary[];
  /** Drafts of this arrangement whose page is not in the library (page IDs). */
  unlistedDrafts: string[];
}

export interface PageCreated {
  pageId: string;
  list: PageList;
}

export interface DraftDetail {
  /** The whole page of the draft (domain record, snake_case fields). */
  page: Page;
  /** Library revision the draft started from (`null`: the page was not in the library). */
  baseRevision: string | null;
  /** The library version changed (or disappeared) since the draft started. */
  stale: boolean;
  /** Last autosave (UTC ms). */
  savedAtMs: number;
  fit: FitReport;
}

/** A page with its local draft, for the editor. */
export interface PageDetail {
  pageId: string;
  arrangementId: string;
  /** `null` if the arrangement is not in the library (only possible for a draft). */
  songId: string | null;
  /** 1-based; `null` if the page is not in the library. */
  number: number | null;
  /** Library revision (for `saveDraft`/`finishPage`); `null` = draft only. */
  revision: string | null;
  /** The library version (domain record); `null` = not in the library. */
  library: Page | null;
  libraryFit: FitReport | null;
  draft: DraftDetail | null;
}

/** Result of `saveDraft` (sent after the draft is durable). */
export interface DraftSaved {
  pageId: string;
  /** `null`: the content equals the library version, no draft is kept. */
  savedAtMs: number | null;
  baseRevision: string | null;
  stale: boolean;
  fit: FitReport;
}

/** One local draft of the band (`pageDrafts`). */
export interface DraftSummary {
  pageId: string;
  arrangementId: string;
  arrangementName: string | null;
  songId: string | null;
  songTitle: string | null;
  pageNumber: number | null;
  inLibrary: boolean;
  stale: boolean;
  /** Fit at the last save. */
  fits: boolean;
  savedAtMs: number;
}

// Text / ChordPro import (M3.3d, ADR-0013). Mirror of `crates/cs-app/src/text_import.rs`; the
// file is chosen and read in Rust, the proposal stays there under `token`.

/** `auto`: from the extension, else from the content. */
export type TextFormat = "auto" | "text" | "chordpro";

export type TextEncoding = "utf8" | "utf8_bom" | "utf16le" | "utf16be" | "windows1252";

/** One page of a proposal (line indexes into `TextProposal.lines`, 0-based). */
export interface ProposedPage {
  firstLine: number;
  /** Exclusive. */
  endLine: number;
  lines: Line[];
  fits: boolean;
  /** Fit problems of the page (`block` 0, `line` relative to the page). */
  problems: FitProblem[];
  missingGlyphs: string[];
}

export type ImportNoteCode =
  | "directive_not_imported"
  | "unknown_directive"
  | "file_comment"
  | "chorus_reference"
  | "bracket_kept_as_text"
  | "chords_share_position"
  | "unclosed_section"
  | "control_characters_removed"
  | "chord_line_converted"
  | "lyric_line_extended";

/** Something the import did not turn into page text, or changed. */
export interface ImportNote {
  /** An `ImportNoteCode`; unknown codes from a newer backend are shown generically. */
  code: string;
  /** Source line (1-based). */
  line: number | null;
  text: string | null;
  count: number | null;
}

export type MetadataField = "title" | "subtitle" | "artist" | "key" | "tempo" | "time";

/** A ChordPro metadata line offered for the song's fields (never applied by the import). */
export interface MetadataSuggestion {
  field: MetadataField;
  value: string;
  /** Source line (1-based). */
  line: number;
}

export interface TextProposal {
  /** Sent back with the breaks; a new file or format replaces it. */
  token: string;
  fileName: string;
  /** The format used (`auto` resolved to `text` or `chordpro`). */
  format: TextFormat;
  encoding: TextEncoding;
  lines: Line[];
  /** Source line (1-based) of each line. */
  sourceLines: number[];
  /** Proposed breaks: indexes of the first line of every page but the first. */
  breaks: number[];
  /** Lines that start a block (preferred break points). */
  blockStarts: number[];
  /** Breaks the file asked for (`{new_page}`, form feed). */
  requestedBreaks: number[];
  pages: ProposedPage[];
  notes: ImportNote[];
  metadataSuggestions: MetadataSuggestion[];
}

export type TextProposalResult = { status: "cancelled" } | ({ status: "proposal" } & TextProposal);

export interface ImportedPage {
  pageId: string;
  /** `false`: a draft-only page (did not fit). */
  inLibrary: boolean;
  /** 1-based number of a library page. */
  number: number | null;
}

export interface TextImported {
  pages: ImportedPage[];
  list: PageList;
}

// ---------------------------------------------------------------------------------------------
// Sets and shows (M3.4b, cs-app `sets`)

/** Known song durations added up (seconds) and the entries whose song has none. */
export interface DurationTotal {
  knownS: number;
  unknownCount: number;
}

export interface SetRow {
  id: string;
  name: string;
  entryCount: number;
  duration: DurationTotal;
  /** Shows using the set. */
  showCount: number;
}

export interface SetEntryDetail {
  id: string;
  songId: string;
  songTitle: string;
  artist: string | null;
  /** The arrangement played (the entry's choice or the song's default). */
  arrangementId: string;
  arrangementName: string;
  /** No arrangement chosen: follows the song's default arrangement. */
  followsDefault: boolean;
  pageCount: number;
  durationS: number | null;
  /** What the stage shows (entry override, else arrangement override, else song); English. */
  key: string | null;
  bpm: string | null;
  keyOverride: string | null;
  bpmOverride: string | null;
  note: string | null;
  fits: boolean;
  /** Page numbers (1-based) that do not fit the stage. */
  unfitPages: number[];
  draftPages: number;
}

export interface SetDetail {
  id: string;
  revision: string;
  name: string;
  entries: SetEntryDetail[];
  duration: DurationTotal;
  fits: boolean;
  shows: NamedRef[];
}

/** A set entry's choices. `arrangementId: null` follows the song's default arrangement. */
export interface SetEntryInput {
  arrangementId?: string | null;
  keyOverride?: string | null;
  keyNotation?: KeyNotation;
  bpmOverride?: string | null;
  note?: string | null;
}

export interface SetUsage {
  shows: NamedRef[];
  slots: number;
}

export interface ShowRow {
  id: string;
  name: string;
  /** `YYYY-MM-DD`. */
  date: string | null;
  venue: string | null;
  setCount: number;
  duration: DurationTotal;
}

export interface ShowSlotDetail {
  slotId: string;
  setId: string;
  setName: string;
  label: string | null;
  entryCount: number;
  duration: DurationTotal;
  fits: boolean;
}

export interface ShowDetail {
  id: string;
  revision: string;
  name: string;
  date: string | null;
  venue: string | null;
  notes: string | null;
  sets: ShowSlotDetail[];
  duration: DurationTotal;
  fits: boolean;
}

/** `date`: `YYYY-MM-DD`, blank = none. */
export interface ShowInput {
  name: string;
  date?: string | null;
  venue?: string | null;
  notes?: string | null;
}

export interface UnfitShowPage {
  songId: string;
  songTitle: string;
  arrangementId: string;
  arrangementName: string;
  pageId: string;
  pageNumber: number;
  problems: { code: string; path: string; detail: string }[];
  hasDraft: boolean;
}

export type ShowWarningCode = "no_sets" | "empty_set" | "empty_arrangement" | "page_draft";

export interface ShowWarning {
  code: ShowWarningCode;
  slotId: string | null;
  setId: string | null;
  setName: string | null;
  entryId: string | null;
  songTitle: string | null;
  arrangementName: string | null;
  pageId: string | null;
  pageNumber: number | null;
}

/** Whether the stage could load the show (the real snapshot build). */
export interface ShowCheck {
  showId: string;
  loadable: boolean;
  unfitPages: UnfitShowPage[];
  error: { code: string; message: string } | null;
  warnings: ShowWarning[];
}

// ---------------------------------------------------------------------------------------------
// PDFs (M3.5b, ADR-0007; cs-app `pdfs`)

/** Asset metadata. */
export interface AssetSummary {
  /** SHA-256 (64 hex): names the PDF in every PDF command. */
  hash: string;
  mime: "application/pdf" | "image/png" | "image/jpeg" | "font/woff2";
  sizeBytes: number;
  /** File name as added (display only). */
  originalName: string;
  /** PDFs only. */
  pdfPageCount: number | null;
  /**
   * Images only (M3.6a): the pixel size from the stored file's header (`null` for other
   * assets or a missing file; absent in results that do not read files).
   */
  pixelWidth?: number | null;
  pixelHeight?: number | null;
}

export interface PdfAdded {
  asset: AssetSummary;
  /** The band already had this PDF: nothing was added (`undo: null`). */
  alreadyPresent: boolean;
  /** The stored file was missing or damaged and was written again. */
  fileRepaired: boolean;
}

/** `add_pdf`: the dialog was cancelled, or the PDF is in the band's assets. */
export type PdfAddResult =
  { status: "cancelled" } | { status: "added"; value: PdfAdded; undo: UndoEntry | null };

// Images on canvas pages (M3.6c; cs-app `images`).

export interface ImageAdded {
  /** With `pixelWidth`/`pixelHeight` (always set here). */
  asset: AssetSummary;
  /** The band already had this image: nothing was added (`undo: null`). */
  alreadyPresent: boolean;
  /** The stored file was missing or damaged and was written again. */
  fileRepaired: boolean;
}

/** `add_image`: the dialog was cancelled, or the image is in the band's assets. */
export type ImageAddResult =
  { status: "cancelled" } | { status: "added"; value: ImageAdded; undo: UndoEntry | null };

// ChordPro export (M3.7b; cs-app `chordpro_export`).

/** Export warning codes of cs-app (an unknown code is shown with a generic text). */
export type ExportWarningCode =
  | "voice_colours_dropped"
  | "bold_dropped"
  | "chord_skipped"
  | "chord_moved"
  | "control_characters_replaced"
  | "canvas_text_exported"
  | "image_skipped"
  | "pdf_view_skipped"
  | "empty_page"
  | "draft_not_exported"
  | "unlisted_drafts_not_exported";

/** Something the exported file does not carry (or carries differently). */
export interface ExportWarning {
  /** An {@link ExportWarningCode}; newer codes are possible. */
  code: string;
  /** 1-based page number in the arrangement (the first one for counted kinds). */
  page: number | null;
  count: number | null;
  /** `chord_skipped`: the first chord symbol that could not be written. */
  text: string | null;
}

/** A written export: the file's name (never its folder) and the warnings. */
export interface ChordProExported {
  fileName: string;
  warnings: ExportWarning[];
}

/** `export_chordpro`: the save dialog was cancelled, or the file was written. */
export type ChordProExportResult =
  { status: "cancelled" } | ({ status: "exported" } & ChordProExported);

export type PdfFit = "page" | "width";

export interface PdfPagesInput {
  asset: string;
  /** 1-based; default 1. */
  firstPage?: number;
  /** Inclusive; default the last page. */
  lastPage?: number;
  /** Default `page` (the whole sheet visible). */
  fit?: PdfFit;
}

export interface PdfPagesAdded {
  pageIds: string[];
  list: PageList;
}

export interface PdfPageMap {
  oldPage: number;
  /** `null`: no counterpart (views with this page stay on the old PDF). */
  newPage: number | null;
}

export interface PdfReplacement {
  oldAsset: string;
  newAsset: string;
  /** Limits the replacement to one arrangement's pages. */
  arrangementId?: string;
  /** Exceptions to "same page number". */
  mapping?: PdfPageMap[];
}

/** One PDF view of a page: its PDF pages before and after (`null`: stays on the old PDF). */
export interface ViewReplacement {
  block: number | null;
  element: number | null;
  before: number[];
  after: number[] | null;
}

export interface PageReplacement {
  pageId: string;
  songId: string;
  songTitle: string;
  arrangementId: string;
  arrangementName: string;
  /** 1-based. */
  pageNumber: number;
  views: ViewReplacement[];
  /** At least one view switches to the new PDF. */
  changes: boolean;
  hasDraft: boolean;
}

/** A member's personal content showing the old PDF (listed; never changed by the band). */
export interface PersonalReplacement {
  id: string;
  memberId: string;
  memberName: string | null;
  arrangementId: string;
  arrangementName: string | null;
  songTitle: string | null;
  scope: "page" | "song";
  pageId: string | null;
  pageNumber: number | null;
  views: ViewReplacement[];
}

export interface ReplacementPreview {
  /** Pass to `replacePdf`. */
  revision: string;
  oldAsset: AssetSummary;
  newAsset: AssetSummary;
  arrangementId: string | null;
  pages: PageReplacement[];
  personalContents: PersonalReplacement[];
  /** Drafts of pages that would change: they block the replacement. */
  blockingDrafts: DraftRef[];
  changedPages: number;
  /** Views that stay on the old PDF. */
  keptViews: number;
}

/** A move of ONE member's personal content item to another PDF (never a batch). */
export interface PersonalPdfMove {
  personalContentId: string;
  oldAsset: string;
  newAsset: string;
  /** Exceptions to "same page number" (as in `PdfReplacement`). */
  mapping?: PdfPageMap[];
}

export interface PersonalMovePreview {
  /** Pass to `movePersonalPdf`. */
  revision: string;
  oldAsset: AssetSummary;
  newAsset: AssetSummary;
  personalContent: PersonalReplacement;
  /** At least one view switches (`false`: moving changes nothing). */
  changes: boolean;
  /** Views that stay on the old PDF. */
  keptViews: number;
}

/** A personal content item still showing a PDF its arrangement's band pages no longer show. */
export interface PersonalOnReplacedPdf {
  /** `views` are its views on `oldAsset` (`after: null`). */
  personalContent: PersonalReplacement;
  oldAsset: AssetSummary;
  /** The PDFs the arrangement's band pages show now, by file name. */
  suggestedAssets: AssetSummary[];
}

/** An asset with its uses (`asset_list`). */
export interface AssetUse extends AssetSummary {
  pages: number;
  personalContents: number;
  drafts: number;
  /** Undo or trash entries naming it. */
  historyEntries: number;
  /** Used by a page, personal content or draft. */
  referenced: boolean;
  file: "present" | "missing" | "wrong_size";
}

export interface UnreferencedAssets {
  assets: AssetUse[];
  /** Asset files without a record (hashes). */
  orphanFiles: string[];
}

// ---------------------------------------------------------------------------------------------
// Members and personal content (M3.9b, ADR-0007 M3.9a amendment; cs-app `members`, `personal`).
// Hand-written mirror of the serde types; pinned by `src-tauri/tests/ipc.rs` and `ipc.test.ts`.

export type MemberRole = "admin" | "editor" | "member";

/** The member form (unknown fields are refused by the backend). */
export interface MemberInput {
  displayName: string;
  instruments: string[];
  role: MemberRole;
  /** `false` = left the band (kept with their content). */
  active: boolean;
}

export interface MemberSummary {
  id: string;
  revision: string;
  displayName: string;
  instruments: string[];
  role: MemberRole;
  active: boolean;
  /** Personal content items (all arrangements, unreferenced included). */
  personalContents: number;
  /** Of those: page items whose page left the arrangement. */
  unreferenced: number;
  /** Local personal content drafts (unsaved work). */
  drafts: number;
  /** This device's band account (M4; always `false` before). */
  deviceAccount: boolean;
  /** The member's accounts at Git hosts (M4.4; absent when none). Visible to the band. */
  hostAccounts?: HostAccount[];
}

/** A member's account at a host (`member.host_accounts`, ADR-0019 M4.5a amendment). */
export interface HostAccount {
  /** Normalised `https://` address. */
  host: string;
  userId: number;
  login: string;
}

/** What a personal item applies to. */
export type PersonalTarget = { scope: "page"; pageId: string } | { scope: "song" };

export type PersonalKind = "richtext" | "chordpro" | "canvas" | "pdf_view";

export interface PersonalItem {
  id: string;
  /** `null` for a draft-only item. */
  revision: string | null;
  memberId: string;
  memberName: string | null;
  arrangementId: string;
  arrangementName: string | null;
  songId: string | null;
  songTitle: string | null;
  scope: "page" | "song";
  pageId: string | null;
  /** 1-based; `null` for song-wide and unreferenced items. */
  pageNumber: number | null;
  unreferenced: boolean;
  kind: PersonalKind;
  preview: string | null;
  inLibrary: boolean;
  fits: boolean;
  hasDraft: boolean;
  draftFits: boolean | null;
}

export interface PersonalDraftDetail {
  content: PersonalContent;
  /** How the draft is shown (the page the editor edits). */
  page: Page;
  baseRevision: string | null;
  stale: boolean;
  savedAtMs: number;
  fit: FitReport;
}

export interface PersonalDetail {
  item: PersonalItem;
  library: PersonalContent | null;
  /** How the library version is shown (the page the editor edits). */
  libraryPage: Page | null;
  libraryFit: FitReport | null;
  draft: PersonalDraftDetail | null;
}

export interface PersonalDraftSaved {
  personalContentId: string;
  savedAtMs: number | null;
  baseRevision: string | null;
  stale: boolean;
  fit: FitReport;
}

/** Where a member's stage page comes from (ADR-0007 resolution). */
export type PageSource = "own_page" | "own_song" | "shared";

export interface StagePageView {
  pageId: string;
  number: number;
  source: PageSource;
  personalContentId: string | null;
  /** The member's page item for this page (also when a conflict hides it). */
  ownPageItem: string | null;
  /** What the member's device shows on this page. */
  shown: Page;
  fits: boolean;
  hasDraft: boolean;
  sharedRevision: string;
  /** "New page without own version". */
  newWithoutPersonal: boolean;
}

export interface MemberView {
  memberId: string;
  memberName: string;
  memberActive: boolean;
  songId: string;
  songTitle: string;
  arrangementId: string;
  arrangementName: string;
  arrangementRevision: string;
  pages: StagePageView[];
  songItem: PersonalItem | null;
  /** Every item of the member in the arrangement; unreferenced ones last. */
  items: PersonalItem[];
  pagesWithoutPersonal: number;
}

export type AssignMode = "all" | "one_each";

export interface PdfAssignment {
  memberId: string;
  arrangementId: string;
  asset: string;
  pdfPages: number[];
  firstPage: number;
  lastPage: number;
  mode?: AssignMode;
  fit?: PdfFit;
  zoomPercent?: number;
  rotation?: number;
}

export interface AssignmentRow {
  pageId: string;
  pageNumber: number;
  change: "create" | "replace" | "unchanged";
  personalContentId: string | null;
  beforeKind: PersonalKind | null;
  beforePdf: { asset: string; pdfPages: number[] } | null;
  pdfPages: number[];
  hasDraft: boolean;
}

export interface PdfAssignmentPreview {
  revision: string;
  memberId: string;
  memberName: string;
  arrangementId: string;
  arrangementName: string;
  songTitle: string;
  asset: AssetSummary;
  rows: AssignmentRow[];
  creates: number;
  replaces: number;
  blockingDrafts: string[];
}

export type FieldErrorCode =
  "empty" | "too_long" | "out_of_range" | "duplicate" | "unparsable" | "not_allowed" | "invalid";

export interface FieldError {
  /** camelCase input field; list items as `tags[2]`. */
  field: string;
  code: FieldErrorCode;
  /** English detail. */
  problem: string;
}

/**
 * `invalid_input` → `fields`; `in_use` → `usage`; `does_not_fit` → `fitReport`;
 * `show_not_loadable` → `showCheck` (M3.7c: the same check as `check_show`).
 */
export type ErrorDetails =
  | { fields: FieldError[] }
  | { usage: Usage }
  | { fitReport: FitReport }
  | { showCheck: ShowCheck }
  // Band sharing (M4.5b): "who are you" candidates; the host to sign in to.
  | { members: MemberCandidate[] }
  | { host: string }
  // `large_download`: the size (KiB) the host reports for the band library.
  | { sizeKib: number };

export type ErrorCode =
  | "invalid_argument"
  | "unknown_band"
  | "refused"
  | "stale_preview"
  | "busy"
  | "failed"
  | "library_unavailable"
  | "invalid_input"
  | "not_found"
  | "stale_record"
  | "in_use"
  | "undo_not_possible"
  | "does_not_fit"
  // Text import refusals (M3.3d): the file cannot be imported.
  | "too_large"
  | "binary"
  | "invalid_encoding"
  | "empty"
  | "too_many_lines"
  | "too_many_pages"
  // PDF refusals (M3.5b): the chosen file cannot be added.
  | "pdf_empty"
  | "pdf_too_large"
  | "not_a_pdf"
  | "pdf_encrypted"
  | "pdf_malformed"
  | "pdf_unsupported"
  // Image refusals (M3.6c): the chosen file cannot be added.
  | "image_empty"
  | "image_too_large"
  | "not_an_image"
  | "image_unsupported"
  | "image_malformed"
  | "image_dimensions_too_large"
  // ChordPro export (M3.7b): the chosen folder belongs to the app's library.
  | "target_in_library"
  // Teleprompter (M3.7c): the stage would refuse the show (details: the show check).
  | "show_not_loadable"
  // Teleprompter as a member (M3.9b): the member's content breaks a stage rule.
  | "personal_not_loadable"
  // Band sharing (M4.5b, ADR-0019): sign-in, share, join, invites, sync.
  | "invalid_address"
  | "not_a_host"
  | "unsupported_host"
  | "sign_in_required"
  | "host_refused"
  | "not_found_on_host"
  | "name_taken"
  | "offline"
  | "tls"
  | "sign_in_timed_out"
  | "cancelled"
  | "sign_in_denied"
  | "scope_conflict"
  | "not_private"
  | "credential_store"
  | "host_error"
  | "client_id_required"
  | "invalid_token"
  | "browser_failed"
  | "invalid_invite"
  | "invite_too_new"
  // GitHub (M4.9b): no app in this build; the member's invitation ran out.
  | "not_configured"
  | "invitation_expired"
  // Join with a code (M4.5c): no band library / several band libraries with this code.
  | "code_not_found"
  | "code_ambiguous"
  | "not_shared"
  | "who_are_you"
  | "wrong_account"
  | "account_mismatch"
  | "host_mismatch"
  | "setup_conflict"
  | "already_linked"
  | "band_already_local"
  | "no_access"
  | "no_free_name"
  | "repository_replaced"
  | "unknown_host_user"
  | "read_only"
  | "needs_review"
  | "interrupted"
  | "access_removed"
  | "server_limit"
  | "local_storage"
  // Security (M4.8): join refusals and the download size guard.
  | "member_taken"
  | "member_inactive"
  | "large_download"
  | "download_too_large"
  | "sync_error";

// ---------------------------------------------------------------------------------------------
// Band sharing (M4.5b, ADR-0019; src-tauri/src/sharing.rs). Hand-written mirror of the serde
// types; pinned by `src-tauri/tests/sharing.rs` and `ipc.test.ts`. No token ever arrives here.

export type TokenKind = "oauth" | "pat";

/** A signed-in host account on this computer. */
export interface AccountView {
  host: string;
  hostName: string;
  userId: number;
  login: string;
  fullName: string;
  kind: TokenKind;
  /** Bands on this computer that synchronize through this account. */
  bands: string[];
}

export interface PresetView {
  label: string;
  host: string;
  /** Signs in with a code typed on the host's website (GitHub). */
  deviceFlow: boolean;
}

/** `startDeviceSignIn`: what the user needs on the host's website. */
export interface DeviceCodeView {
  host: string;
  hostName: string;
  /** The code to type there (shown in large type). */
  userCode: string;
  /** The page `openDevicePage` opens (shown as text). */
  verificationUri: string;
  /** Seconds until the code expires. */
  expiresInSecs: number;
}

/** An open invitation to the band library (GitHub): not accepted yet, or expired. */
export interface InvitationView {
  login: string;
  userId: number;
  expired: boolean;
}

/** Where tokens are kept: the OS store, memory for this session, or the test host's. */
export type CredentialStoreKind = "os" | "session_only" | "test";

export interface SharingOverview {
  accounts: AccountView[];
  presets: PresetView[];
  credentialStore: CredentialStoreKind;
  signInRunning: boolean;
  /** Debug builds with the test host: its address. */
  testHost: string | null;
  /** Debug builds: the test host signs in with a code like GitHub. */
  testDeviceFlow: boolean;
  /** The GitHub app's installation page is known (the leader can open it). */
  githubInstall: boolean;
}

export interface SignedOut {
  bands: string[];
}

export type HostPage =
  | { page: "applications"; host: string }
  | { page: "installation"; host: string }
  | { page: "library"; bandId: string };

/** Steps of a share (and join) as recorded by the app (`cs_app::sharing::SetupStep`). */
export type SetupStep =
  | "signed_in"
  | "name_chosen"
  | "created"
  | "protected"
  | "member_ready"
  | "uploaded"
  | "downloaded"
  | "linked";

export interface UploadView {
  assetsDone: number;
  assetsTotal: number;
  bytesDone: number;
  bytesTotal: number;
}

export interface OperationView {
  kind: "share" | "join" | "sync";
  bandId: string;
  step: SetupStep | null;
  upload: UploadView | null;
  cancelling: boolean;
}

export type SyncState =
  | "not_shared"
  | "not_yet"
  | "synced"
  | "syncing"
  | "offline"
  | "local_storage"
  | "needs_attention"
  /** Different versions or many removals wait for a decision ("Review changes", M4.6). */
  | "needs_review";

/** Counts per record type (M4.6). */
export interface TypeCounts {
  members: number;
  songs: number;
  arrangements: number;
  pages: number;
  sets: number;
  shows: number;
  personalContents: number;
}

/** What waits for the musician (`SyncStatusView.review`, `review_counts`). */
export interface ReviewCounts {
  /** Records with different versions per type (a record counts once). */
  versions: TypeCounts;
  /** Records with different versions in total (including the band record and files). */
  recordsWithVersions: number;
  /** A sync stopped before removing many records and waits for a decision. */
  removalsWaiting: boolean;
  /** The decision is made; the next sync carries it out. */
  removalsDecided: boolean;
}

export interface SyncStatusView {
  state: SyncState;
  /** Error code behind the state (`sign_in_required`, `needs_review`, …). */
  reason: string | null;
  lastSyncMs: number | null;
  pendingChanges: number;
  hostName: string | null;
  /** What waits for the musician's decision (M4.6). */
  review: ReviewCounts;
}

export interface RemoteView {
  host: string;
  hostName: string;
  /** For Diagnostics only. */
  library: string;
  login: string;
  signedIn: boolean;
}

export interface SetupView {
  kind: "share" | "join";
  step: SetupStep;
  host: string;
  hostName: string;
  login: string;
  userId: number | null;
  library: string | null;
  /** A join stopped by the user (kept: joining again continues, or discard it). */
  stopped: boolean;
}

export interface BandSharing {
  bandId: string;
  remote: RemoteView | null;
  setup: SetupView | null;
  operation: OperationView | null;
  sync: SyncStatusView;
  /** Page drafts that stay on this computer until saved. */
  drafts: number;
}

export type ShareResult =
  | { status: "linked"; hostName: string; library: string; protected: boolean | null }
  | { status: "cancelled"; leftOnHost: string | null; hostName: string };

export type CancelResult =
  | { status: "stopping" }
  | {
      status: "cancelled";
      kind: "share" | "join";
      leftOnHost: string | null;
      hostName: string;
      /** A join: what was downloaded is kept; joining again with the invitation continues. */
      resumable: boolean;
    }
  | { status: "none" };

export interface InviteLink {
  kind: "link";
  bandId: string;
  bandName: string;
  from: string;
  host: string;
  hostName: string;
  login: string;
  issued: string | null;
  ageDays: number | null;
  old: boolean;
  knownHost: boolean;
  clientId: string | null;
  accounts: AccountView[];
  alreadyHere: "linked" | "local" | null;
  resumable: boolean;
  /** Already in the library here (a stopped join's download finished): discard keeps it. */
  bandLocal: boolean;
  code: string;
}

export type InviteView = InviteLink | { kind: "code"; code: string };

/**
 * `find_invite_by_code` (M4.5c): the band library found for a short code. `text` is the
 * invitation link for `joinBand` – a data format, never shown as a label.
 */
export interface FoundInvite {
  text: string;
  invite: InviteLink;
}

export type JoinAccess = "visible" | "invitation_pending" | "invitation_expired" | "not_visible";

/** `preview_join` (M4.9d): what the host says about an invitation's band library. */
export interface JoinPreview {
  host: string;
  ownerLogin: string | null;
  repoName: string;
  private: boolean | null;
  inviterLogin: string | null;
  access: JoinAccess;
  ownerIsKnownLeader: boolean | null;
  /** From the link (unverified). */
  bandName: string;
  from: string;
}

export type JoinResult =
  | { status: "joined"; bandId: string; bandName: string; memberId: string }
  | { status: "cancelled"; bandId: string; resumable: boolean };

/** `remove_band_member` (M4.5c): the member as now recorded, and whether it reached the band. */
export interface MemberRemoved {
  member: MemberSummary;
  synced: boolean;
}

// ----------------------------------------------------------------------------------------
// Review changes (M4.6, ADR-0019 §4.2/§4.3)

export type VersionChoice = "keep_mine" | "keep_theirs" | "keep_both";
export type RemovalChoice = "accept" | "restore";
export type Difference = "changed" | "removed_and_changed" | "moved";

/** One version of an item; `value` is the band library JSON of the field (`null`: removed). */
export interface ReviewVersion {
  value: unknown;
  /** Who made it (display name) and when (UTC ms), if known. */
  by: string | null;
  atMs: number | null;
  /** The version in use on this computer now. */
  active: boolean;
}

/** One record with different versions. */
export interface VersionItem {
  id: string;
  /** `song`, `arrangement`, `page`, `set`, `show`, `member`, `band`, `personal_content`, `asset`. */
  recordType: string;
  recordId: string;
  name: string;
  songTitle: string | null;
  arrangementName: string | null;
  pageNumber: number | null;
  /** Field path in the record (`bpm`, `key/tonic`; empty: the whole item). */
  field: string;
  difference: Difference;
  mine: ReviewVersion;
  theirs: ReviewVersion;
  /** "Mine" was made by this computer's member (else it is just the version in use). */
  mineIsOwn: boolean;
  canKeepBoth: boolean;
}

export interface NamedRecord {
  recordType: string;
  recordId: string;
  name: string;
}

/** A sync stopped before removing many records. */
export interface RemovalReview {
  id: string;
  removedBy: string;
  removedAtMs: number;
  removed: TypeCounts;
  before: TypeCounts;
  records: NamedRecord[];
  /** The decision, once made (the next sync carries it out). */
  decision: RemovalChoice | null;
}

export interface ReviewList {
  versions: VersionItem[];
  removals: RemovalReview | null;
}

export interface VersionResolution {
  /** Resolved before (or gone): nothing changed. */
  alreadyResolved: boolean;
  copy: NamedRecord | null;
  undo: UndoEntry | null;
}

/** `auto_sync` (M4.5c): the bands synchronized; `"busy"` when something else was running. */
export interface AutoSyncResult {
  synced: string[];
  skipped: "busy" | null;
}

export interface MemberCandidate {
  id: string;
  displayName: string;
}

export interface FoundUser {
  found: boolean;
  login: string;
  fullName: string;
}

export interface InviteMade {
  memberId: string;
  login: string;
  link: string;
  code: string;
  issued: string;
  accessEffective: boolean;
  hostName: string;
  bandName: string;
  synced: boolean;
}

export interface BandDiagnostics {
  bandName: string;
  host: string | null;
  library: string | null;
  login: string | null;
  setupStep: SetupStep | null;
  lastSyncMs: number | null;
  lastAttemptMs: number | null;
  lastErrorCode: string | null;
  /** Failed attempts in a row (0 after a success). */
  consecutiveFailures: number;
  pendingChanges: number;
}

export interface Diagnostics {
  appVersion: string;
  libraryFormat: string;
  inviteFormat: string;
  credentialStore: CredentialStoreKind;
  accounts: { host: string; login: string; kind: TokenKind; serverVersion: string | null }[];
  bands: BandDiagnostics[];
}

export interface CommandError {
  code: ErrorCode;
  message: string;
  details?: ErrorDetails;
}

export interface DesktopApi {
  appInfo(): Promise<AppInfo>;
  listBands(): Promise<BandEntry[]>;
  librarySummary(bandId: string): Promise<LibrarySummary>;
  listSongs(bandId: string, query?: string): Promise<SongRow[]>;
  /**
   * Opens the native folder dialog on the Rust side and previews the chosen band data folder
   * (nothing written). The UI never passes a path; Rust keeps the folder for the import.
   */
  previewBandImport(locale: Locale): Promise<PreviewResult>;
  /** Previews the last chosen folder again (after `stale_preview`), without a dialog. */
  refreshBandImport(): Promise<ImportPreview>;
  /** Imports the selection made from the last preview. */
  importBandSelected(selection: ImportSelection): Promise<ImportReport>;
  // Library editing (M3.2c)
  songDetail(bandId: string, songId: string): Promise<SongDetail>;
  /** New song with one empty default arrangement called `arrangementName` (localized). */
  createSong(bandId: string, song: SongInput, arrangementName: string): Promise<Edited<SongDetail>>;
  updateSong(
    bandId: string,
    songId: string,
    revision: string,
    song: SongInput,
  ): Promise<Edited<SongDetail>>;
  songUsage(bandId: string, songId: string): Promise<Usage>;
  deleteSong(bandId: string, songId: string, revision: string): Promise<UndoEntry>;
  createArrangement(
    bandId: string,
    songId: string,
    arrangement: ArrangementInput,
  ): Promise<Edited<ArrangementDetail>>;
  updateArrangement(
    bandId: string,
    arrangementId: string,
    revision: string,
    arrangement: ArrangementInput,
  ): Promise<Edited<ArrangementDetail>>;
  duplicateArrangement(
    bandId: string,
    arrangementId: string,
    name: string,
  ): Promise<Edited<ArrangementDetail>>;
  arrangementUsage(bandId: string, arrangementId: string): Promise<Usage>;
  deleteArrangement(bandId: string, arrangementId: string, revision: string): Promise<UndoEntry>;
  /** Newest first, trash included; `limit` 1–100 (default 20). */
  undoHistory(bandId: string, limit?: number): Promise<UndoEntry[]>;
  /** Undoes an edit or restores a trash item. */
  undoEdit(bandId: string, entryId: number): Promise<UndoEntry>;
  listTrash(bandId: string): Promise<UndoEntry[]>;
  purgeTrashItem(bandId: string, entryId: number): Promise<void>;
  // Band settings (M3.2e, ADR-0018)
  bandSettings(bandId: string): Promise<BandSettingsDetail>;
  /** The band's key notation; an edit with undo; `stale_record` if the band changed since. */
  setBandKeyNotation(
    bandId: string,
    revision: string,
    keyNotation: KeyNotation,
  ): Promise<Edited<BandSettingsDetail>>;
  /**
   * Renames one voice of the band's palette (the name only, M3.3g); an edit with undo.
   * `stale_record`, `not_found` (no such voice), `invalid_input` (field `name`).
   */
  renameVoice(
    bandId: string,
    revision: string,
    voiceId: string,
    name: string,
  ): Promise<Edited<BandSettingsDetail>>;
  // Bands (M3.3h)
  /** A new empty band; `invalid_input` (field `name`) for a blank name. Undo: `create_band`. */
  createBand(band: NewBand): Promise<Edited<BandSettingsDetail>>;
  /** The band name; `stale_record`, `invalid_input` (field `name`). */
  renameBand(bandId: string, revision: string, name: string): Promise<Edited<BandSettingsDetail>>;
  // Pages, drafts and the fit gate (M3.3c, ADR-0013)
  pageList(bandId: string, arrangementId: string): Promise<PageList>;
  /** A new empty library page at `position` (0-based; absent = at the end). */
  createPage(
    bandId: string,
    arrangementId: string,
    position?: number,
  ): Promise<Edited<PageCreated>>;
  /** A new empty canvas page (M3.6c) at `position` (0-based; absent = at the end). */
  createCanvasPage(
    bandId: string,
    arrangementId: string,
    position?: number,
  ): Promise<Edited<PageCreated>>;
  /** A copy of the page's library version (not its draft) right after it. */
  duplicatePage(bandId: string, pageId: string): Promise<Edited<PageCreated>>;
  /** Page → trash; `in_use` while it has a draft. */
  deletePage(bandId: string, pageId: string, revision: string): Promise<UndoEntry>;
  reorderPages(
    bandId: string,
    arrangementId: string,
    revision: string,
    order: string[],
  ): Promise<Edited<PageList>>;
  pageDetail(bandId: string, pageId: string): Promise<PageDetail>;
  /** Autosave: the document becomes the local draft (never refused for its content). */
  saveDraft(
    bandId: string,
    pageId: string,
    baseRevision: string | null,
    document: PageDocument,
  ): Promise<DraftSaved>;
  /** The fit gate: `does_not_fit` (with `details.fitReport`) or `stale_record` keep the draft. */
  finishPage(
    bandId: string,
    pageId: string,
    expectedRevision: string | null,
  ): Promise<Edited<PageDetail>>;
  /** Drops the local draft (cannot be undone); `true` if there was one. */
  discardDraft(bandId: string, pageId: string): Promise<boolean>;
  pageDrafts(bandId: string): Promise<DraftSummary[]>;
  // Text / ChordPro import (M3.3d)
  /** Opens the file dialog (title in `locale`) and proposes pages; writes nothing. */
  proposeTextImport(locale: Locale, format: TextFormat): Promise<TextProposalResult>;
  /** The same file read again as `format`; a new token. */
  reproposeTextImport(token: string, format: TextFormat): Promise<TextProposal>;
  /** The pages for the user's breaks (preview). */
  repaginateTextImport(token: string, breaks: number[]): Promise<ProposedPage[]>;
  /**
   * Creates the pages: those that fit as library pages at `position` (0-based; absent = at
   * the end), the others as draft-only pages. `stale_record` if the page list changed since
   * `expectedRevision` (`PageList.arrangementRevision`); `stale_preview` for a replaced token.
   */
  importTextPages(
    bandId: string,
    arrangementId: string,
    expectedRevision: string,
    token: string,
    breaks: number[],
    position?: number,
  ): Promise<Edited<TextImported>>;
  /** Sets and shows (M3.4b). `position` 0-based, absent = end. */
  setList(bandId: string): Promise<SetRow[]>;
  setDetail(bandId: string, setId: string): Promise<SetDetail>;
  createSet(bandId: string, name: string): Promise<Edited<SetDetail>>;
  renameSet(
    bandId: string,
    setId: string,
    revision: string,
    name: string,
  ): Promise<Edited<SetDetail>>;
  duplicateSet(bandId: string, setId: string, name: string): Promise<Edited<SetDetail>>;
  setUsage(bandId: string, setId: string): Promise<SetUsage>;
  deleteSet(bandId: string, setId: string, revision: string): Promise<UndoEntry>;
  addSetEntry(
    bandId: string,
    setId: string,
    revision: string,
    songId: string,
    entry: SetEntryInput,
    position?: number,
  ): Promise<Edited<SetDetail>>;
  updateSetEntry(
    bandId: string,
    setId: string,
    revision: string,
    entryId: string,
    entry: SetEntryInput,
  ): Promise<Edited<SetDetail>>;
  removeSetEntry(
    bandId: string,
    setId: string,
    revision: string,
    entryId: string,
  ): Promise<Edited<SetDetail>>;
  reorderSetEntries(
    bandId: string,
    setId: string,
    revision: string,
    order: string[],
  ): Promise<Edited<SetDetail>>;
  showList(bandId: string): Promise<ShowRow[]>;
  showDetail(bandId: string, showId: string): Promise<ShowDetail>;
  createShow(bandId: string, show: ShowInput): Promise<Edited<ShowDetail>>;
  updateShow(
    bandId: string,
    showId: string,
    revision: string,
    show: ShowInput,
  ): Promise<Edited<ShowDetail>>;
  duplicateShow(bandId: string, showId: string, name: string): Promise<Edited<ShowDetail>>;
  deleteShow(bandId: string, showId: string, revision: string): Promise<UndoEntry>;
  addShowSet(
    bandId: string,
    showId: string,
    revision: string,
    setId: string,
    label?: string,
    position?: number,
  ): Promise<Edited<ShowDetail>>;
  updateShowSet(
    bandId: string,
    showId: string,
    revision: string,
    slotId: string,
    label: string | null,
  ): Promise<Edited<ShowDetail>>;
  removeShowSet(
    bandId: string,
    showId: string,
    revision: string,
    slotId: string,
  ): Promise<Edited<ShowDetail>>;
  reorderShowSets(
    bandId: string,
    showId: string,
    revision: string,
    order: string[],
  ): Promise<Edited<ShowDetail>>;
  checkShow(bandId: string, showId: string): Promise<ShowCheck>;
  // PDFs (M3.5b): the file dialog opens on the Rust side (texts in `locale`).
  addPdf(bandId: string, locale: Locale): Promise<PdfAddResult>;
  addPdfPages(
    bandId: string,
    arrangementId: string,
    expectedRevision: string,
    input: PdfPagesInput,
    position: number | null,
  ): Promise<Edited<PdfPagesAdded>>;
  previewPdfReplacement(bandId: string, request: PdfReplacement): Promise<ReplacementPreview>;
  replacePdf(
    bandId: string,
    request: PdfReplacement,
    expectedRevision: string,
  ): Promise<Edited<ReplacementPreview>>;
  assetList(bandId: string): Promise<AssetUse[]>;
  unreferencedAssets(bandId: string): Promise<UnreferencedAssets>;
  /** The verified bytes of one of the band's assets (PDF and image previews). */
  assetBytes(bandId: string, hash: string): Promise<ArrayBuffer>;
  /** Images (M3.6c): the file dialog opens on the Rust side (texts in `locale`). */
  addImage(bandId: string, locale: Locale): Promise<ImageAddResult>;
  /**
   * ChordPro export (M3.7b): the save dialog opens on the Rust side (texts in `locale`); the
   * arrangement's library pages are written there. Changes nothing in the library.
   */
  exportChordPro(
    bandId: string,
    arrangementId: string,
    locale: Locale,
  ): Promise<ChordProExportResult>;
  // Teleprompter (M3.7c): the main window opens a show and shows the teleprompter window; the
  // window itself uses `TeleprompterApi` (teleprompterIpc.ts, its own capability).
  teleprompterState(bandId: string): Promise<TeleprompterState>;
  /** Opens the show on its first page, replacing an open one (confirm first while live). */
  teleprompterOpen(bandId: string, showId: string): Promise<TeleprompterOpened>;
  /** Shows the teleprompter window for the band (creates it or brings it to the front). */
  openTeleprompterWindow(bandId: string, locale: Locale): Promise<void>;
  // Members' personal content on a new PDF (M3.5b part 2): one item per call.
  personalOnReplacedPdfs(bandId: string): Promise<PersonalOnReplacedPdf[]>;
  previewPersonalPdfMove(bandId: string, request: PersonalPdfMove): Promise<PersonalMovePreview>;
  movePersonalPdf(
    bandId: string,
    request: PersonalPdfMove,
    expectedRevision: string,
  ): Promise<Edited<PersonalMovePreview>>;
  // Members and personal content (M3.9b).
  memberList(bandId: string): Promise<MemberSummary[]>;
  createMember(bandId: string, member: MemberInput): Promise<Edited<MemberSummary>>;
  updateMember(
    bandId: string,
    memberId: string,
    revision: string,
    member: MemberInput,
  ): Promise<Edited<MemberSummary>>;
  memberUsage(bandId: string, memberId: string): Promise<Usage>;
  /** The member and all their personal content → trash (one undoable step). */
  deleteMember(bandId: string, memberId: string, revision: string): Promise<UndoEntry>;
  memberView(bandId: string, memberId: string, arrangementId: string): Promise<MemberView>;
  personalItems(bandId: string, memberId: string): Promise<PersonalItem[]>;
  personalDetail(bandId: string, personalContentId: string): Promise<PersonalDetail>;
  createPersonal(
    bandId: string,
    memberId: string,
    arrangementId: string,
    target: PersonalTarget,
    body: PersonalBody,
  ): Promise<Edited<PersonalDetail>>;
  /** "Make my own version" of a band page. */
  makeOwnVersion(bandId: string, memberId: string, pageId: string): Promise<Edited<PersonalDetail>>;
  savePersonalDraft(
    bandId: string,
    personalContentId: string,
    baseRevision: string | null,
    body: PersonalBody,
  ): Promise<PersonalDraftSaved>;
  finishPersonal(
    bandId: string,
    personalContentId: string,
    expectedRevision: string | null,
  ): Promise<Edited<PersonalDetail>>;
  discardPersonalDraft(bandId: string, personalContentId: string): Promise<boolean>;
  personalDrafts(bandId: string): Promise<PersonalItem[]>;
  /** "Back to the band version" / removing content without a page: item → trash. */
  deletePersonal(bandId: string, personalContentId: string, revision: string): Promise<UndoEntry>;
  retargetPersonal(
    bandId: string,
    personalContentId: string,
    revision: string,
    target: PersonalTarget,
  ): Promise<Edited<PersonalDetail>>;
  unreferencedPersonal(bandId: string, memberId: string | null): Promise<PersonalItem[]>;
  previewPdfAssignment(bandId: string, request: PdfAssignment): Promise<PdfAssignmentPreview>;
  assignPdf(
    bandId: string,
    request: PdfAssignment,
    expectedRevision: string,
  ): Promise<Edited<PdfAssignmentPreview>>;
  /** Opens a show in the teleprompter "as" a member (`null`: shared content only). */
  teleprompterOpenAs(
    bandId: string,
    showId: string,
    memberId: string | null,
  ): Promise<TeleprompterOpened>;
  // Band sharing (M4.5b).
  sharingOverview(): Promise<SharingOverview>;
  /** Browser sign-in; resolves when the browser comes back (or the limit / cancel). */
  signIn(host: string, clientId: string | null, locale: Locale): Promise<AccountView>;
  cancelSignIn(): Promise<void>;
  /** The authorize URL of the waiting browser sign-in (to copy into another browser), or null. */
  signInLink(): Promise<string | null>;
  /** GitHub (M4.9b): asks for a code; `not_configured` while this build has no GitHub app. */
  startDeviceSignIn(host: string): Promise<DeviceCodeView>;
  /** Opens the running device sign-in's page in the browser (Rust builds the URL). */
  openDevicePage(): Promise<void>;
  /** Resolves when the user approved on the host's page; `cancelSignIn` stops it. */
  waitDeviceSignIn(): Promise<AccountView>;
  /** Open invitations to the band library (GitHub: not accepted yet / expired). */
  memberInvitations(bandId: string): Promise<InvitationView[]>;
  /** The token goes to Rust (OS credential store) and never comes back. */
  signInWithToken(host: string, clientId: string | null, token: string): Promise<AccountView>;
  signOut(host: string, userId: number): Promise<SignedOut>;
  openHostPage(target: HostPage): Promise<void>;
  bandSharing(bandId: string): Promise<BandSharing>;
  shareBand(bandId: string, host: string, userId: number): Promise<ShareResult>;
  cancelBandSetup(bandId: string): Promise<CancelResult>;
  /** Removes a stopped share/join for good (this computer only). */
  discardBandSetup(bandId: string): Promise<CancelResult>;
  readInvite(text: string): Promise<InviteView>;
  /** "Join with a code": searches the band libraries of the signed-in account. */
  findInviteByCode(text: string, host: string, userId: number): Promise<FoundInvite>;
  /** What the host says about the library before joining (read only). `host`: short code only. */
  previewJoin(text: string, userId: number, host?: string | null): Promise<JoinPreview>;
  /** `host`: only for a short code (the account's server to search). */
  joinBand(
    text: string,
    userId: number,
    member: string | null,
    host?: string | null,
    /** Answers `large_download`: the size (KiB) the user agreed to. */
    confirmedSizeKib?: number | null,
  ): Promise<JoinResult>;
  findHostUser(bandId: string, login: string): Promise<FoundUser>;
  inviteMember(
    bandId: string,
    displayName: string,
    login: string,
    memberId: string | null,
  ): Promise<InviteMade>;
  inviteAgain(bandId: string, memberId: string): Promise<InviteMade>;
  syncNow(bandId: string): Promise<SyncStatusView>;
  /** The automatic sync: every shared band that is due (called every 60 s, on start and focus). */
  autoSync(): Promise<AutoSyncResult>;
  /** Removes the member's access at the band's server; they stay listed as no longer in the band. */
  removeBandMember(bandId: string, memberId: string, revision: string): Promise<MemberRemoved>;
  /** "Review changes" (M4.6): different versions and a sync stopped by many removals. */
  reviewItems(bandId: string): Promise<ReviewList>;
  reviewCounts(bandId: string): Promise<ReviewCounts>;
  /** Keeps mine, theirs or both (`copyName` names the copy); the next sync shares the decision. */
  resolveVersions(
    bandId: string,
    itemId: string,
    choice: VersionChoice,
    copyName?: string | null,
  ): Promise<VersionResolution>;
  /** `false`: the stop is gone (carried out or replaced) – list again. */
  resolveRemovals(bandId: string, reviewId: string, choice: RemovalChoice): Promise<boolean>;
  diagnostics(): Promise<Diagnostics>;
}

const CODES: readonly ErrorCode[] = [
  "invalid_argument",
  "unknown_band",
  "refused",
  "stale_preview",
  "busy",
  "failed",
  "library_unavailable",
  "invalid_input",
  "not_found",
  "stale_record",
  "in_use",
  "undo_not_possible",
  "does_not_fit",
  "too_large",
  "binary",
  "invalid_encoding",
  "empty",
  "too_many_lines",
  "too_many_pages",
  "pdf_empty",
  "pdf_too_large",
  "not_a_pdf",
  "pdf_encrypted",
  "pdf_malformed",
  "pdf_unsupported",
  "image_empty",
  "image_too_large",
  "not_an_image",
  "image_unsupported",
  "image_malformed",
  "image_dimensions_too_large",
  "target_in_library",
  "show_not_loadable",
  "personal_not_loadable",
  "invalid_address",
  "not_a_host",
  "unsupported_host",
  "sign_in_required",
  "host_refused",
  "not_found_on_host",
  "name_taken",
  "offline",
  "tls",
  "sign_in_timed_out",
  "cancelled",
  "sign_in_denied",
  "scope_conflict",
  "not_private",
  "credential_store",
  "host_error",
  "client_id_required",
  "invalid_token",
  "browser_failed",
  "invalid_invite",
  "invite_too_new",
  "not_configured",
  "invitation_expired",
  "code_not_found",
  "code_ambiguous",
  "not_shared",
  "who_are_you",
  "wrong_account",
  "account_mismatch",
  "host_mismatch",
  "setup_conflict",
  "already_linked",
  "band_already_local",
  "no_access",
  "no_free_name",
  "repository_replaced",
  "unknown_host_user",
  "read_only",
  "needs_review",
  "interrupted",
  "access_removed",
  "server_limit",
  "local_storage",
  "member_taken",
  "member_inactive",
  "large_download",
  "download_too_large",
  "sync_error",
];

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

/** The `details` of an error if they have one of the two known shapes, else `undefined`. */
function toDetails(v: unknown): ErrorDetails | undefined {
  if (!isRecord(v)) return undefined;
  if (Array.isArray(v.fields)) {
    const fields = v.fields.filter(
      (f): f is FieldError =>
        isRecord(f) && typeof f.field === "string" && typeof f.code === "string",
    );
    return {
      fields: fields.map((f) => ({
        field: f.field,
        code: f.code,
        problem: String(f.problem ?? ""),
      })),
    };
  }
  if (isRecord(v.usage) && Array.isArray(v.usage.sets) && Array.isArray(v.usage.shows)) {
    return { usage: v.usage as unknown as Usage };
  }
  if (
    isRecord(v.showCheck) &&
    Array.isArray(v.showCheck.unfitPages) &&
    Array.isArray(v.showCheck.warnings)
  ) {
    return { showCheck: v.showCheck as unknown as ShowCheck };
  }
  if (isRecord(v.fitReport) && Array.isArray(v.fitReport.problems)) {
    const r = v.fitReport;
    return {
      fitReport: {
        fits: r.fits === true,
        problems: r.problems as FitProblem[],
        missingGlyphs: Array.isArray(r.missingGlyphs) ? (r.missingGlyphs as string[]) : [],
      },
    };
  }
  return undefined;
}

/** Sharing details (M4.5b): candidates of `who_are_you`, host of `sign_in_required`. */
function toSharingDetails(v: Record<string, unknown>): ErrorDetails | undefined {
  if (Array.isArray(v.members)) {
    return {
      members: v.members
        .filter((m): m is Record<string, unknown> => isRecord(m) && typeof m.id === "string")
        .map((m) => ({ id: String(m.id), displayName: String(m.displayName ?? "") })),
    };
  }
  if (typeof v.host === "string") return { host: v.host };
  if (typeof v.sizeKib === "number" && Number.isSafeInteger(v.sizeKib) && v.sizeKib > 0) {
    return { sizeKib: v.sizeKib };
  }
  return undefined;
}

/** Normalizes a rejected `invoke` (a `CommandError` object or a plain string) to `CommandError`. */
export function toCommandError(e: unknown): CommandError {
  if (typeof e === "object" && e !== null && "code" in e && "message" in e) {
    const { code, message, details } = e as { code: unknown; message: unknown; details?: unknown };
    if (typeof code === "string" && (CODES as readonly string[]).includes(code)) {
      const parsed =
        toDetails(details) ?? (isRecord(details) ? toSharingDetails(details) : undefined);
      return parsed === undefined
        ? { code: code as ErrorCode, message: String(message) }
        : { code: code as ErrorCode, message: String(message), details: parsed };
    }
  }
  return { code: "failed", message: e instanceof Error ? e.message : String(e) };
}

/** Field errors of an `invalid_input` error (empty otherwise). */
export function fieldErrorsOf(e: CommandError): FieldError[] {
  return e.details !== undefined && "fields" in e.details ? e.details.fields : [];
}

/** The usage of an `in_use` error (`null` otherwise). */
export function usageOf(e: CommandError): Usage | null {
  return e.details !== undefined && "usage" in e.details ? e.details.usage : null;
}

/** The show check of a `show_not_loadable` error (`null` otherwise). */
export function showCheckOf(e: CommandError): ShowCheck | null {
  return e.details !== undefined && "showCheck" in e.details ? e.details.showCheck : null;
}

/** The member choices of a `who_are_you` error (empty otherwise). */
export function candidatesOf(e: CommandError): MemberCandidate[] {
  return e.details !== undefined && "members" in e.details ? e.details.members : [];
}

/** The host of a `sign_in_required` error (`null` otherwise). */
export function hostOf(e: CommandError): string | null {
  return e.details !== undefined && "host" in e.details ? e.details.host : null;
}

/** The size (KiB) of a `large_download` error (`null` otherwise). */
export function sizeKibOf(e: CommandError): number | null {
  return e.details !== undefined && "sizeKib" in e.details ? e.details.sizeKib : null;
}

/** The fit report of a `does_not_fit` error (`null` otherwise). */
export function fitReportOf(e: CommandError): FitReport | null {
  return e.details !== undefined && "fitReport" in e.details ? e.details.fitReport : null;
}

/** Invokes a backend command; a rejection becomes a `CommandError`. */
export async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toCommandError(e);
  }
}

export const tauriApi: DesktopApi = {
  appInfo: () => call("app_info"),
  listBands: () => call("list_bands"),
  librarySummary: (bandId) => call("library_summary", { bandId }),
  listSongs: (bandId, query) =>
    call("list_songs", query === undefined ? { bandId } : { bandId, query }),
  previewBandImport: (locale) => call("preview_band_import", { locale }),
  refreshBandImport: () => call("refresh_band_import"),
  importBandSelected: (selection) => call("import_band_selected", { selection }),
  songDetail: (bandId, songId) => call("song_detail", { bandId, songId }),
  createSong: (bandId, song, arrangementName) =>
    call("create_song", { bandId, song, arrangementName }),
  updateSong: (bandId, songId, revision, song) =>
    call("update_song", { bandId, songId, revision, song }),
  songUsage: (bandId, songId) => call("song_usage", { bandId, songId }),
  deleteSong: (bandId, songId, revision) => call("delete_song", { bandId, songId, revision }),
  createArrangement: (bandId, songId, arrangement) =>
    call("create_arrangement", { bandId, songId, arrangement }),
  updateArrangement: (bandId, arrangementId, revision, arrangement) =>
    call("update_arrangement", { bandId, arrangementId, revision, arrangement }),
  duplicateArrangement: (bandId, arrangementId, name) =>
    call("duplicate_arrangement", { bandId, arrangementId, name }),
  arrangementUsage: (bandId, arrangementId) => call("arrangement_usage", { bandId, arrangementId }),
  deleteArrangement: (bandId, arrangementId, revision) =>
    call("delete_arrangement", { bandId, arrangementId, revision }),
  undoHistory: (bandId, limit) =>
    call("undo_history", limit === undefined ? { bandId } : { bandId, limit }),
  undoEdit: (bandId, entryId) => call("undo_edit", { bandId, entryId }),
  listTrash: (bandId) => call("list_trash", { bandId }),
  purgeTrashItem: (bandId, entryId) => call("purge_trash_item", { bandId, entryId }),
  bandSettings: (bandId) => call("band_settings", { bandId }),
  setBandKeyNotation: (bandId, revision, keyNotation) =>
    call("set_band_key_notation", { bandId, revision, keyNotation }),
  renameVoice: (bandId, revision, voiceId, name) =>
    call("rename_voice", { bandId, revision, voiceId, name }),
  createBand: (band) => call("create_band", { band }),
  renameBand: (bandId, revision, name) => call("rename_band", { bandId, revision, name }),
  pageList: (bandId, arrangementId) => call("page_list", { bandId, arrangementId }),
  createPage: (bandId, arrangementId, position) =>
    call(
      "create_page",
      position === undefined ? { bandId, arrangementId } : { bandId, arrangementId, position },
    ),
  createCanvasPage: (bandId, arrangementId, position) =>
    call(
      "create_canvas_page",
      position === undefined ? { bandId, arrangementId } : { bandId, arrangementId, position },
    ),
  duplicatePage: (bandId, pageId) => call("duplicate_page", { bandId, pageId }),
  deletePage: (bandId, pageId, revision) => call("delete_page", { bandId, pageId, revision }),
  reorderPages: (bandId, arrangementId, revision, order) =>
    call("reorder_pages", { bandId, arrangementId, revision, order }),
  pageDetail: (bandId, pageId) => call("page_detail", { bandId, pageId }),
  // The document travels as JSON text (bounded on the Rust side before it is parsed).
  saveDraft: (bandId, pageId, baseRevision, document) =>
    call("save_draft", { bandId, pageId, baseRevision, document: JSON.stringify(document) }),
  finishPage: (bandId, pageId, expectedRevision) =>
    call("finish_page", { bandId, pageId, expectedRevision }),
  discardDraft: (bandId, pageId) => call("discard_draft", { bandId, pageId }),
  pageDrafts: (bandId) => call("page_drafts", { bandId }),
  proposeTextImport: (locale, format) => call("propose_text_import", { locale, format }),
  reproposeTextImport: (token, format) => call("repropose_text_import", { token, format }),
  repaginateTextImport: (token, breaks) => call("repaginate_text_import", { token, breaks }),
  importTextPages: (bandId, arrangementId, expectedRevision, token, breaks, position) =>
    call("import_text_pages", {
      bandId,
      arrangementId,
      expectedRevision,
      token,
      breaks,
      ...(position === undefined ? {} : { position }),
    }),
  setList: (bandId) => call("set_list", { bandId }),
  setDetail: (bandId, setId) => call("set_detail", { bandId, setId }),
  createSet: (bandId, name) => call("create_set", { bandId, name }),
  renameSet: (bandId, setId, revision, name) =>
    call("rename_set", { bandId, setId, revision, name }),
  duplicateSet: (bandId, setId, name) => call("duplicate_set", { bandId, setId, name }),
  setUsage: (bandId, setId) => call("set_usage", { bandId, setId }),
  deleteSet: (bandId, setId, revision) => call("delete_set", { bandId, setId, revision }),
  addSetEntry: (bandId, setId, revision, songId, entry, position) =>
    call("add_set_entry", {
      bandId,
      setId,
      revision,
      songId,
      entry,
      ...(position === undefined ? {} : { position }),
    }),
  updateSetEntry: (bandId, setId, revision, entryId, entry) =>
    call("update_set_entry", { bandId, setId, revision, entryId, entry }),
  removeSetEntry: (bandId, setId, revision, entryId) =>
    call("remove_set_entry", { bandId, setId, revision, entryId }),
  reorderSetEntries: (bandId, setId, revision, order) =>
    call("reorder_set_entries", { bandId, setId, revision, order }),
  showList: (bandId) => call("show_list", { bandId }),
  showDetail: (bandId, showId) => call("show_detail", { bandId, showId }),
  createShow: (bandId, show) => call("create_show", { bandId, show }),
  updateShow: (bandId, showId, revision, show) =>
    call("update_show", { bandId, showId, revision, show }),
  duplicateShow: (bandId, showId, name) => call("duplicate_show", { bandId, showId, name }),
  deleteShow: (bandId, showId, revision) => call("delete_show", { bandId, showId, revision }),
  addShowSet: (bandId, showId, revision, setId, label, position) =>
    call("add_show_set", {
      bandId,
      showId,
      revision,
      setId,
      ...(label === undefined ? {} : { label }),
      ...(position === undefined ? {} : { position }),
    }),
  updateShowSet: (bandId, showId, revision, slotId, label) =>
    call("update_show_set", { bandId, showId, revision, slotId, label }),
  removeShowSet: (bandId, showId, revision, slotId) =>
    call("remove_show_set", { bandId, showId, revision, slotId }),
  reorderShowSets: (bandId, showId, revision, order) =>
    call("reorder_show_sets", { bandId, showId, revision, order }),
  checkShow: (bandId, showId) => call("check_show", { bandId, showId }),
  addPdf: (bandId, locale) => call("add_pdf", { bandId, locale }),
  addPdfPages: (bandId, arrangementId, expectedRevision, input, position) =>
    call("add_pdf_pages", {
      bandId,
      arrangementId,
      expectedRevision,
      input,
      ...(position === null ? {} : { position }),
    }),
  previewPdfReplacement: (bandId, request) => call("preview_pdf_replacement", { bandId, request }),
  replacePdf: (bandId, request, expectedRevision) =>
    call("replace_pdf", { bandId, request, expectedRevision }),
  assetList: (bandId) => call("asset_list", { bandId }),
  unreferencedAssets: (bandId) => call("unreferenced_assets", { bandId }),
  assetBytes: (bandId, hash) => call("asset_bytes", { bandId, hash }),
  addImage: (bandId, locale) => call("add_image", { bandId, locale }),
  exportChordPro: (bandId, arrangementId, locale) =>
    call("export_chordpro", { bandId, arrangementId, locale }),
  teleprompterState: (bandId) => call("teleprompter_state", { bandId }),
  teleprompterOpen: (bandId, showId) => call("teleprompter_open", { bandId, showId }),
  openTeleprompterWindow: (bandId, locale) => call("open_teleprompter_window", { bandId, locale }),
  personalOnReplacedPdfs: (bandId) => call("personal_on_replaced_pdfs", { bandId }),
  previewPersonalPdfMove: (bandId, request) =>
    call("preview_personal_pdf_move", { bandId, request }),
  movePersonalPdf: (bandId, request, expectedRevision) =>
    call("move_personal_pdf", { bandId, request, expectedRevision }),
  memberList: (bandId) => call("member_list", { bandId }),
  createMember: (bandId, member) => call("create_member", { bandId, member }),
  updateMember: (bandId, memberId, revision, member) =>
    call("update_member", { bandId, memberId, revision, member }),
  memberUsage: (bandId, memberId) => call("member_usage", { bandId, memberId }),
  deleteMember: (bandId, memberId, revision) =>
    call("delete_member", { bandId, memberId, revision }),
  memberView: (bandId, memberId, arrangementId) =>
    call("member_view", { bandId, memberId, arrangementId }),
  personalItems: (bandId, memberId) => call("personal_items", { bandId, memberId }),
  personalDetail: (bandId, personalContentId) =>
    call("personal_detail", { bandId, personalContentId }),
  createPersonal: (bandId, memberId, arrangementId, target, body) =>
    call("create_personal", {
      bandId,
      memberId,
      arrangementId,
      target,
      body: JSON.stringify(body),
    }),
  makeOwnVersion: (bandId, memberId, pageId) =>
    call("make_own_version", { bandId, memberId, pageId }),
  savePersonalDraft: (bandId, personalContentId, baseRevision, body) =>
    call("save_personal_draft", {
      bandId,
      personalContentId,
      baseRevision,
      body: JSON.stringify(body),
    }),
  finishPersonal: (bandId, personalContentId, expectedRevision) =>
    call("finish_personal", { bandId, personalContentId, expectedRevision }),
  discardPersonalDraft: (bandId, personalContentId) =>
    call("discard_personal_draft", { bandId, personalContentId }),
  personalDrafts: (bandId) => call("personal_drafts", { bandId }),
  deletePersonal: (bandId, personalContentId, revision) =>
    call("delete_personal", { bandId, personalContentId, revision }),
  retargetPersonal: (bandId, personalContentId, revision, target) =>
    call("retarget_personal", { bandId, personalContentId, revision, target }),
  unreferencedPersonal: (bandId, memberId) =>
    call("unreferenced_personal", memberId === null ? { bandId } : { bandId, memberId }),
  previewPdfAssignment: (bandId, request) => call("preview_pdf_assignment", { bandId, request }),
  assignPdf: (bandId, request, expectedRevision) =>
    call("assign_pdf", { bandId, request, expectedRevision }),
  teleprompterOpenAs: (bandId, showId, memberId) =>
    call("teleprompter_open_as", { bandId, showId, memberId }),
  sharingOverview: () => call("sharing_overview"),
  signIn: (host, clientId, locale) => call("sign_in", { host, clientId, locale }),
  cancelSignIn: () => call("cancel_sign_in"),
  signInLink: () => call("sign_in_link"),
  startDeviceSignIn: (host) => call("start_device_sign_in", { host }),
  openDevicePage: () => call("open_device_page"),
  waitDeviceSignIn: () => call("wait_device_sign_in"),
  memberInvitations: (bandId) => call("member_invitations", { bandId }),
  signInWithToken: (host, clientId, token) => call("sign_in_with_token", { host, clientId, token }),
  signOut: (host, userId) => call("sign_out", { host, userId }),
  openHostPage: (target) => call("open_host_page", { target }),
  bandSharing: (bandId) => call("band_sharing", { bandId }),
  shareBand: (bandId, host, userId) => call("share_band", { bandId, host, userId }),
  cancelBandSetup: (bandId) => call("cancel_band_setup", { bandId }),
  discardBandSetup: (bandId) => call("discard_band_setup", { bandId }),
  readInvite: (text) => call("read_invite", { text }),
  findInviteByCode: (text, host, userId) => call("find_invite_by_code", { text, host, userId }),
  previewJoin: (text, userId, host) =>
    call("preview_join", {
      text,
      userId,
      ...(host === undefined || host === null ? {} : { host }),
    }),
  joinBand: (text, userId, member, host, confirmedSizeKib) =>
    call("join_band", {
      text,
      userId,
      member,
      ...(host === undefined || host === null ? {} : { host }),
      ...(confirmedSizeKib === undefined || confirmedSizeKib === null ? {} : { confirmedSizeKib }),
    }),
  findHostUser: (bandId, login) => call("find_host_user", { bandId, login }),
  inviteMember: (bandId, displayName, login, memberId) =>
    call("invite_member", { bandId, displayName, login, memberId }),
  inviteAgain: (bandId, memberId) => call("invite_again", { bandId, memberId }),
  syncNow: (bandId) => call("sync_now", { bandId }),
  autoSync: () => call("auto_sync"),
  removeBandMember: (bandId, memberId, revision) =>
    call("remove_band_member", { bandId, memberId, revision }),
  reviewItems: (bandId) => call("review_items", { bandId }),
  reviewCounts: (bandId) => call("review_counts", { bandId }),
  resolveVersions: (bandId, itemId, choice, copyName) =>
    call(
      "resolve_versions",
      copyName === undefined || copyName === null
        ? { bandId, itemId, choice }
        : { bandId, itemId, choice, copyName },
    ),
  resolveRemovals: (bandId, reviewId, choice) =>
    call("resolve_removals", { bandId, reviewId, choice }),
  diagnostics: () => call("diagnostics"),
};
