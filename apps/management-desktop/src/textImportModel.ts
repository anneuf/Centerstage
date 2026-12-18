// Pure logic of the text / ChordPro import screen (M3.3d, ADR-0013): page breaks (move by one
// text line, add, remove, snap to a block start), the stage preview document of a proposed
// page, the summary, localized notes and the metadata suggestions applied to the song. Tested
// without a DOM. The proposal itself stays in Rust; the UI only sends the token and breaks.
import type { Line, PageDocument } from "@cs/contracts";
import { t, type Locale } from "./i18n.js";
import { displayKey } from "./keyNotation.js";
import type {
  CommandError,
  KeyNotation,
  ImportNote,
  MetadataField,
  MetadataSuggestion,
  ProposedPage,
  SongDetail,
  SongInput,
  TextEncoding,
  TextFormat,
} from "./ipc.js";
import { errorNotice, type Notice } from "./viewModel.js";

// ---------------------------------------------------------------------------------------------
// Lines and pages

/** A line without text and chords (cs-app drops these at page edges). */
export function isBlank(line: Line): boolean {
  return line.chords.length === 0 && line.spans.every((s) => s.text.trim() === "");
}

/** The text of a line (chords omitted). */
export function lineText(line: Line | undefined): string {
  return line === undefined ? "" : line.spans.map((s) => s.text).join("");
}

/** At most `max` characters of the line's text, with an ellipsis. */
export function lineExcerpt(line: Line | undefined, max = 40): string {
  const text = lineText(line).trim();
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

/** The stage document of a proposed page (the defaults of a new page: one lyrics block). */
export function proposedDoc(page: ProposedPage): PageDocument {
  return { schema: "cs.page/1", blocks: [{ type: "lyrics", lines: page.lines }] };
}

/** `[start, end)` of every page for `breaks` (raw ranges, blank edges included). */
export function pageRanges(breaks: readonly number[], lineCount: number): [number, number][] {
  const ends = [...breaks, lineCount];
  let start = 0;
  return ends.map((end) => {
    const r: [number, number] = [start, end];
    start = end;
    return r;
  });
}

function hasText(lines: readonly Line[], start: number, end: number): boolean {
  for (let i = start; i < end; i++) {
    const l = lines[i];
    if (l !== undefined && !isBlank(l)) return true;
  }
  return false;
}

/** Breaks that cs-app accepts: increasing, inside the text, no page without text. */
export function validBreaks(lines: readonly Line[], breaks: readonly number[]): boolean {
  let prev = 0;
  for (const b of breaks) {
    if (!Number.isInteger(b) || b <= prev || b >= lines.length) return false;
    prev = b;
  }
  return pageRanges(breaks, lines.length).every(([s, e]) => hasText(lines, s, e));
}

function firstText(lines: readonly Line[], start: number, end: number): number | null {
  for (let i = start; i < end; i++) {
    const l = lines[i];
    if (l !== undefined && !isBlank(l)) return i;
  }
  return null;
}

function lastText(lines: readonly Line[], start: number, end: number): number | null {
  for (let i = end - 1; i >= start; i--) {
    const l = lines[i];
    if (l !== undefined && !isBlank(l)) return i;
  }
  return null;
}

/** The first text line at or after `from` (where a break shows its page starting). */
export function textLineAt(lines: readonly Line[], from: number): number {
  return firstText(lines, from, lines.length) ?? from;
}

function replaced(breaks: readonly number[], k: number, value: number | null): number[] {
  const next = [...breaks];
  if (value === null) next.splice(k, 1);
  else next[k] = value;
  return next;
}

/**
 * Break `k` (the start of page `k + 1`) moved by one text line: `-1` moves the last text line
 * of the page before it onto the next page, `1` the first text line of the page after it onto
 * the page before. `null` if a page would be left without text.
 */
export function movedBreak(
  lines: readonly Line[],
  breaks: readonly number[],
  k: number,
  delta: -1 | 1,
): number[] | null {
  const b = breaks[k];
  if (b === undefined) return null;
  const prev = k === 0 ? 0 : (breaks[k - 1] ?? 0);
  const next = breaks[k + 1] ?? lines.length;
  const target = delta < 0 ? lastText(lines, prev, b) : firstText(lines, b, next);
  if (target === null) return null;
  const moved = replaced(breaks, k, delta < 0 ? target : target + 1);
  return validBreaks(lines, moved) ? moved : null;
}

/** Break `k` removed (its page joins the page before). */
export function removedBreak(breaks: readonly number[], k: number): number[] | null {
  return k < 0 || k >= breaks.length ? null : replaced(breaks, k, null);
}

/** A new break before `line`; `null` if it exists or a page would be left without text. */
export function addedBreak(
  lines: readonly Line[],
  breaks: readonly number[],
  line: number,
): number[] | null {
  if (breaks.includes(line)) return null;
  const next = [...breaks, line].sort((a, b) => a - b);
  return validBreaks(lines, next) ? next : null;
}

/** Lines of page `[start, end)` a new break may go before (text lines but the first). */
export function breakCandidates(
  lines: readonly Line[],
  breaks: readonly number[],
  start: number,
  end: number,
): number[] {
  const out: number[] = [];
  for (let i = start + 1; i < end; i++) {
    const l = lines[i];
    if (l !== undefined && !isBlank(l) && addedBreak(lines, breaks, i) !== null) out.push(i);
  }
  return out;
}

/** Where break `k` can snap to: the nearest block starts before and after it. */
export interface SnapHint {
  /** The break already sits at a block boundary (or where the file asked for one). */
  atBoundary: boolean;
  earlier: number | null;
  later: number | null;
}

export function snapHint(
  lines: readonly Line[],
  breaks: readonly number[],
  blockStarts: readonly number[],
  requested: readonly number[],
  k: number,
): SnapHint | null {
  const b = breaks[k];
  if (b === undefined) return null;
  const prev = k === 0 ? 0 : (breaks[k - 1] ?? 0);
  const next = breaks[k + 1] ?? lines.length;
  const first = firstText(lines, b, next) ?? b;
  const starts = new Set(blockStarts);
  // A break anywhere in the blank lines before a block start sits at that boundary.
  const atBoundary = starts.has(first) || requested.includes(b) || starts.has(b);
  if (atBoundary) return { atBoundary, earlier: null, later: null };
  const ok = (line: number) => addedBreak(lines, replaced(breaks, k, null), line) !== null;
  const before = blockStarts.filter((s) => s > prev && s < first && ok(s));
  const after = blockStarts.filter((s) => s > first && s < next && ok(s));
  return {
    atBoundary,
    earlier: before.length > 0 ? (before[before.length - 1] ?? null) : null,
    later: after[0] ?? null,
  };
}

/** Break `k` moved to `line` (a snap target). */
export function snappedBreak(
  lines: readonly Line[],
  breaks: readonly number[],
  k: number,
  line: number,
): number[] | null {
  if (k < 0 || k >= breaks.length) return null;
  const next = replaced(breaks, k, line).sort((a, b) => a - b);
  return validBreaks(lines, next) ? next : null;
}

/** Line numbers as the user sees them: the line in the file (1-based). */
export function sourceLine(sourceLines: readonly number[], line: number): number {
  return sourceLines[line] ?? line + 1;
}

// ---------------------------------------------------------------------------------------------
// Summary, format, notes

export interface ImportCounts {
  pages: number;
  library: number;
  drafts: number;
}

export function importCounts(pages: readonly { fits: boolean }[]): ImportCounts {
  const library = pages.filter((p) => p.fits).length;
  return { pages: pages.length, library, drafts: pages.length - library };
}

export function summaryText(locale: Locale, c: ImportCounts): string {
  if (c.pages === 1)
    return t(locale, c.drafts === 0 ? "textImport.summaryOne" : "textImport.summaryOneDraft");
  return c.drafts === 0
    ? t(locale, "textImport.summaryAll", { n: c.pages })
    : t(locale, "textImport.summary", { n: c.pages, library: c.library, drafts: c.drafts });
}

export function formatName(locale: Locale, f: TextFormat): string {
  return t(locale, `textImport.format.${f}`);
}

export function encodingName(locale: Locale, e: TextEncoding): string {
  switch (e) {
    case "utf8":
      return "UTF-8";
    case "utf8_bom":
      return t(locale, "textImport.encoding.utf8Bom");
    case "utf16le":
      return "UTF-16 LE";
    case "utf16be":
      return "UTF-16 BE";
    case "windows1252":
      return t(locale, "textImport.encoding.windows1252");
  }
}

const NOTE_CODES = [
  "directive_not_imported",
  "unknown_directive",
  "file_comment",
  "chorus_reference",
  "bracket_kept_as_text",
  "chords_share_position",
  "unclosed_section",
  "control_characters_removed",
  "chord_line_converted",
  "lyric_line_extended",
] as const;

/** A note in the UI locale: "Line 4: “{capo: 2}” is not imported (…)". */
export function noteText(locale: Locale, n: ImportNote): string {
  const known = (NOTE_CODES as readonly string[]).includes(n.code);
  const body = t(
    locale,
    known ? `textImport.note.${n.code as (typeof NOTE_CODES)[number]}` : "textImport.note.other",
    { text: n.text ?? "", count: n.count ?? 0, code: n.code },
  );
  return n.line === null ? body : t(locale, "textImport.noteLine", { line: n.line, text: body });
}

// ---------------------------------------------------------------------------------------------
// Metadata suggestions

export function fieldName(locale: Locale, f: MetadataField): string {
  return t(locale, `textImport.meta.${f}`);
}

/**
 * The song's current value of a suggested field (`null`: none; subtitle: no song field); a key
 * is shown in `notation` (the notation in effect, ADR-0018).
 */
export function currentValue(
  song: SongDetail,
  f: MetadataField,
  notation: KeyNotation = "english",
): string | null {
  switch (f) {
    case "title":
      return song.title;
    case "artist":
      return song.artist;
    case "key":
      return song.key === null ? null : displayKey(song.key, notation);
    case "tempo":
      return song.bpm;
    case "time":
      return song.timeSignature;
    case "subtitle":
      return null;
  }
}

/**
 * A suggested value as shown: a key (written in English in ChordPro files) in `notation`, other
 * fields as in the file.
 */
export function suggestionText(s: MetadataSuggestion, notation: KeyNotation = "english"): string {
  const value = s.value.trim();
  return s.field === "key" ? displayKey(value, notation) : value;
}

/**
 * The song input with the suggestion applied (everything else kept); `null` for a subtitle.
 * Keys travel in `notation` (the one in effect), as the song form sends them.
 */
export function songInputWith(
  song: SongDetail,
  s: MetadataSuggestion,
  notation: KeyNotation = "english",
): SongInput | null {
  const value = s.value.trim();
  const base: SongInput = {
    title: song.title,
    artist: song.artist,
    durationS: song.durationS,
    key: song.key === null ? null : displayKey(song.key, notation),
    keyNotation: notation,
    bpm: song.bpm,
    timeSignature: song.timeSignature,
    tags: song.tags,
    notes: song.notes,
    defaultArrangementId: song.defaultArrangementId,
  };
  switch (s.field) {
    case "title":
      return { ...base, title: value };
    case "artist":
      return { ...base, artist: value };
    case "key":
      return { ...base, key: suggestionText(s, notation) };
    case "tempo":
      return { ...base, bpm: value.replace(",", ".") };
    case "time":
      return { ...base, timeSignature: value };
    case "subtitle":
      return null;
  }
}

/** The suggestion equals the song's value already (nothing to apply). */
export function alreadyApplied(song: SongDetail, s: MetadataSuggestion): boolean {
  const current = currentValue(song, s.field);
  if (current === null) return false;
  const value = s.value.trim();
  return s.field === "tempo"
    ? current === value.replace(",", ".")
    : current.toLowerCase() === value.toLowerCase();
}

// ---------------------------------------------------------------------------------------------
// Errors and the result

/** Errors of the import screen; replaced tokens and a changed page list get their own text. */
export function textImportNotice(locale: Locale, e: CommandError): Notice {
  if (e.code === "stale_preview")
    return { kind: "error", lines: [t(locale, "textImport.error.replaced")] };
  if (e.code === "stale_record")
    return { kind: "error", lines: [t(locale, "textImport.error.listChanged")] };
  return errorNotice(e, locale);
}

/** The notice on the page list after an import. */
export function importedNotice(locale: Locale, file: string, c: ImportCounts): Notice {
  const done =
    c.library === 0
      ? t(locale, "textImport.doneNone", { file })
      : c.library === 1
        ? t(locale, "textImport.doneOne", { file })
        : t(locale, "textImport.done", { file, library: c.library });
  const lines = [done];
  if (c.drafts === 1) lines.push(t(locale, "textImport.doneDraftsOne"));
  else if (c.drafts > 1) lines.push(t(locale, "textImport.doneDrafts", { drafts: c.drafts }));
  return { kind: c.drafts > 0 ? "info" : "success", lines };
}

/** `"end"` or the page the import goes after (1-based). */
export type ImportPosition = "end" | number;

/** The `position` argument (0-based among the library pages; `undefined` = at the end). */
export function positionArg(p: ImportPosition, pageCount: number): number | undefined {
  return p === "end" || p >= pageCount ? undefined : Math.max(0, p);
}
