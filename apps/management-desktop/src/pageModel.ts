// Pure logic of page editing (M3.3c, ADR-0013): page list rows and marks, reordering, fit
// problems (texts and where they are in the editor), the autosave state and its texts, and
// unfit pages from imports (M3.3e). Tested without a DOM.
import type { Line, PageDocument, Voice } from "@cs/contracts";
import type { LineMark } from "@cs/editor";
import { legacyVoicePalette } from "@cs/renderer";
import { canvasProblemText } from "./canvasModel.js";
import { t, type Locale } from "./i18n.js";
import type {
  CommandError,
  DraftSaved,
  DraftSummary,
  FitProblem,
  FitReport,
  PageList,
  PageSummary,
  UnfitPage,
} from "./ipc.js";

// ---------------------------------------------------------------------------------------------
// Page list

/** One page of the list with the draft state from `pageDrafts` (stale, last save). */
export interface PageRow extends PageSummary {
  /** The draft is out of date (the library version changed after it started). */
  stale: boolean;
  /** Last autosave of the draft (`null` without a draft). */
  draftSavedAtMs: number | null;
}

/** A draft of this arrangement whose page is not in the library (a new page from an import). */
export interface UnlistedDraft {
  pageId: string;
  savedAtMs: number | null;
  fits: boolean | null;
}

export function pageRows(list: PageList, drafts: readonly DraftSummary[]): PageRow[] {
  const byPage = new Map(drafts.map((d) => [d.pageId, d]));
  return list.pages.map((p) => {
    const d = p.hasDraft ? byPage.get(p.id) : undefined;
    return { ...p, stale: d?.stale ?? false, draftSavedAtMs: d?.savedAtMs ?? null };
  });
}

export function unlistedDrafts(list: PageList, drafts: readonly DraftSummary[]): UnlistedDraft[] {
  const byPage = new Map(drafts.map((d) => [d.pageId, d]));
  return list.unlistedDrafts.map((pageId) => {
    const d = byPage.get(pageId);
    return { pageId, savedAtMs: d?.savedAtMs ?? null, fits: d?.fits ?? null };
  });
}

export type MarkKind = "fits" | "doesNotFit" | "draft" | "draftDoesNotFit" | "stale";

export interface PageMark {
  kind: MarkKind;
  text: string;
  /** Longer explanation (shown next to the mark, also for screen readers). */
  hint?: string;
}

/** The marks of a row: fit of the library version, the draft and whether it is stale. */
export function pageMarks(locale: Locale, row: PageRow): PageMark[] {
  const marks: PageMark[] = [];
  if (row.fits) marks.push({ kind: "fits", text: t(locale, "pages.mark.fits") });
  else
    marks.push({
      kind: "doesNotFit",
      text: t(locale, "pages.mark.doesNotFit"),
      hint: t(locale, "pages.mark.doesNotFitHint"),
    });
  if (row.hasDraft) {
    marks.push({ kind: "draft", text: t(locale, "pages.mark.draft") });
    if (row.draftFits === false)
      marks.push({ kind: "draftDoesNotFit", text: t(locale, "pages.mark.draftDoesNotFit") });
    if (row.stale)
      marks.push({
        kind: "stale",
        text: t(locale, "pages.mark.stale"),
        hint: t(locale, "pages.mark.staleHint"),
      });
  }
  return marks;
}

/** The preview text of a row (first line, or a placeholder). */
export function previewText(locale: Locale, row: PageSummary): string {
  if (row.preview !== null && row.preview.trim() !== "") return row.preview;
  return t(locale, row.layout === "canvas" ? "pages.canvasPreview" : "pages.emptyPreview");
}

/** The page IDs with the one at `index` moved by `delta` (−1 up, +1 down); `null` at an end. */
export function movedOrder(ids: readonly string[], index: number, delta: -1 | 1): string[] | null {
  const to = index + delta;
  if (index < 0 || index >= ids.length || to < 0 || to >= ids.length) return null;
  const out = [...ids];
  const [moved] = out.splice(index, 1);
  if (moved === undefined) return null;
  out.splice(to, 0, moved);
  return out;
}

// ---------------------------------------------------------------------------------------------
// Fit problems

type DocLine = Line;

/** The flow lines of each lyrics block, with their block index (canvas blocks: none). */
function lyricsBlocks(doc: PageDocument): { block: number; lines: readonly DocLine[] }[] {
  const out: { block: number; lines: readonly DocLine[] }[] = [];
  doc.blocks.forEach((b, i) => {
    if (b.type === "lyrics") out.push({ block: i, lines: b.lines });
  });
  return out;
}

/** All flow lines in editor order (the editor edits every lyrics block as one flow). */
export function flowLines(doc: PageDocument): readonly DocLine[] {
  return lyricsBlocks(doc).flatMap((b) => b.lines);
}

/**
 * The flow line (0-based, as the editor counts them) of `line` in lyrics block `block` of the
 * document the report was made for; `null` for canvas elements or unknown positions.
 */
export function flowLineIndex(
  doc: PageDocument,
  block: number | null,
  line: number | null,
): number | null {
  if (block === null || line === null) return null;
  let before = 0;
  for (const b of lyricsBlocks(doc)) {
    if (b.block === block) return line < b.lines.length ? before + line : null;
    before += b.lines.length;
  }
  return null;
}

function lineLength(l: DocLine): number {
  return l.spans.reduce((n, s) => n + s.text.length, 0);
}

/** Where the editor's caret goes for a problem: the line and a UTF-16 offset in it. */
export interface CaretTarget {
  line: number;
  offset: number;
}

export function problemTarget(doc: PageDocument, p: FitProblem): CaretTarget | null {
  const lines = flowLines(doc);
  if (p.code === "too_tall") {
    // Nothing to point at but the end of the page: the last line.
    const last = lines.length - 1;
    const l = lines[last];
    return l === undefined ? null : { line: last, offset: lineLength(l) };
  }
  const flow = flowLineIndex(doc, p.block, p.line);
  if (flow === null) return null;
  const l = lines[flow];
  if (l === undefined) return null;
  if (p.chord !== null) {
    const chord = l.chords[p.chord];
    if (chord !== undefined) return { line: flow, offset: chord.at };
  }
  // A line that is too wide: its end shows where it overflows.
  return { line: flow, offset: p.code === "line_too_wide" ? lineLength(l) : 0 };
}

/**
 * A localized, user-facing text for a problem (line numbers 1-based, as in the editor). A
 * problem of a canvas element names the element (M3.6c, `canvasProblemText`).
 */
export function problemText(locale: Locale, doc: PageDocument, p: FitProblem): string {
  const canvas = canvasProblemText(locale, doc, p);
  if (canvas !== null) return canvas;
  const flow = flowLineIndex(doc, p.block, p.line);
  const line = flow === null ? (p.line === null ? "?" : p.line + 1) : flow + 1;
  const px = p.excessPx ?? 0;
  switch (p.code) {
    case "line_too_wide":
      return t(locale, "problem.line_too_wide", { line, px });
    case "too_tall":
      return t(locale, "problem.too_tall", { px });
    case "chords_overlap": {
      const l = flow === null ? undefined : flowLines(doc)[flow];
      const sym = (i: number | null) => (i === null ? "?" : (chordSymbol(l, i) ?? String(i + 1)));
      return t(locale, "problem.chords_overlap", { line, a: sym(p.otherChord), b: sym(p.chord) });
    }
    case "chord_past_right_edge":
      return t(locale, "problem.chord_past_right_edge", { line, px });
    case "outside_frame":
      return t(locale, "problem.outside_frame", { px });
    default:
      return p.line === null
        ? t(locale, "problem.invalidPage", { detail: p.detail })
        : t(locale, "problem.invalid", { line, detail: p.detail });
  }
}

function chordSymbol(l: DocLine | undefined, i: number): string | null {
  return l?.chords[i]?.symbol ?? null;
}

/** The problem lines of a report (without a document: line numbers as reported). */
export function fitProblemTexts(locale: Locale, report: FitReport, doc: PageDocument): string[] {
  return report.problems.map((p) => problemText(locale, doc, p));
}

/** The first problem the caret can go to (for "fix now"). */
export function firstTarget(report: FitReport | null, doc: PageDocument): CaretTarget | null {
  if (report === null) return null;
  for (const p of report.problems) {
    const target = problemTarget(doc, p);
    if (target !== null) return target;
  }
  return null;
}

// ---------------------------------------------------------------------------------------------
// Autosave state

export type SaveStatus = "idle" | "pending" | "saving" | "saved" | "failed";

export interface SaveState {
  status: SaveStatus;
  /** Last durable save of a draft (UTC ms); `null` when no draft is stored. */
  savedAtMs: number | null;
  /** A draft is stored for the page (after the last successful save, or from the start). */
  hasDraft: boolean;
  /** Why the last save failed (`failed` only). */
  error: CommandError | null;
  /** Failed attempts in a row (backoff). */
  failures: number;
}

export function initialSaveState(draftSavedAtMs: number | null): SaveState {
  return {
    status: draftSavedAtMs === null ? "idle" : "saved",
    savedAtMs: draftSavedAtMs,
    hasDraft: draftSavedAtMs !== null,
    error: null,
    failures: 0,
  };
}

/** Text was typed and is not saved yet (a failure stays visible until a save succeeds). */
export function saveEdited(s: SaveState): SaveState {
  return s.status === "failed" ? s : { ...s, status: "pending" };
}

export function saveStarted(s: SaveState): SaveState {
  return s.status === "failed" ? s : { ...s, status: "saving" };
}

/** A save is durable; `more` = newer text is still waiting. */
export function saveSucceeded(s: SaveState, result: DraftSaved, more: boolean): SaveState {
  return {
    status: more ? "pending" : "saved",
    savedAtMs: result.savedAtMs,
    hasDraft: result.savedAtMs !== null,
    error: null,
    failures: 0,
  };
}

export function saveFailed(s: SaveState, error: CommandError): SaveState {
  return { ...s, status: "failed", error, failures: s.failures + 1 };
}

/** Wait before the next automatic retry: 1 s, 2 s, 4 s … at most 30 s. */
export function retryDelayMs(failures: number): number {
  return Math.min(30_000, 1_000 * 2 ** Math.max(0, failures - 1));
}

/** "14:05" in the UI locale. */
export function formatTime(locale: Locale, atMs: number): string {
  return new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" }).format(
    new Date(atMs),
  );
}

/** The autosave status line ("Saving…", "Saved 14:05", "Not saved – retrying"). */
export function saveStatusText(locale: Locale, s: SaveState): string {
  switch (s.status) {
    case "pending":
      return t(locale, "save.pending");
    case "saving":
      return t(locale, "save.saving");
    case "failed":
      return t(locale, "save.failed");
    case "saved":
      return s.savedAtMs === null
        ? t(locale, "save.savedNoDraft")
        : t(locale, "save.saved", { time: formatTime(locale, s.savedAtMs) });
    default:
      return s.savedAtMs === null
        ? t(locale, "save.idle")
        : t(locale, "save.saved", { time: formatTime(locale, s.savedAtMs) });
  }
}

/** Typed text that is not durable yet (pending, being saved or failed). */
export function hasUnsavedText(s: SaveState): boolean {
  return s.status === "pending" || s.status === "saving" || s.status === "failed";
}

// ---------------------------------------------------------------------------------------------
// Unfit pages from imports (M3.3e)

/** Most unfit pages listed by name (the rest is counted). */
export const MAX_UNFIT_LISTED = 10;

/** A short reason for an unfit page (first problem; line numbers as in its block). */
export function unfitReason(locale: Locale, fit: FitReport): string {
  const p = fit.problems[0];
  if (p === undefined) return t(locale, "pages.mark.doesNotFit");
  const empty: PageDocument = { schema: "cs.page/1", blocks: [] };
  return problemText(locale, empty, p);
}

/** "“Song” – “Arrangement”, page 2: Line 3 is 25 px too wide." (+ "… and N more."). */
export function unfitLines(
  locale: Locale,
  pages: readonly UnfitPage[],
  max = MAX_UNFIT_LISTED,
): string[] {
  const lines = pages.slice(0, max).map((u) =>
    t(locale, "unfit.item", {
      song: u.songTitle,
      arrangement: u.arrangementName,
      page: u.pageNumber,
      problem: unfitReason(locale, u.fit),
    }),
  );
  if (pages.length > max) lines.push(t(locale, "unfit.more", { n: pages.length - max }));
  return lines;
}

// ---------------------------------------------------------------------------------------------
// Voice palette (M3.3f)

/** The editor's colours: the band's palette, or the legacy palette if the band has none. */
export function editorPalette(settings: {
  voicePalette?: readonly Voice[] | null;
}): readonly Voice[] {
  const own = settings.voicePalette ?? [];
  return own.length > 0 ? own : legacyVoicePalette;
}

// ---------------------------------------------------------------------------------------------
// Canvas size and clipping (M3.3f)

export const MIN_EDITOR_SCALE = 0.2;
export const MAX_EDITOR_SCALE = 0.75;

/**
 * Display scale of the design canvas: as wide as `width` and, when known, as tall as `height`
 * allows (small windows keep the whole page visible), within 0.2–0.75.
 */
export function editorScale(
  width: number,
  height: number | null,
  design: { width: number; height: number },
): number {
  if (!(width > 0) || !(design.width > 0)) return 0.5;
  let s = width / design.width;
  if (height !== null && height > 0 && design.height > 0) s = Math.min(s, height / design.height);
  return Math.max(MIN_EDITOR_SCALE, Math.min(MAX_EDITOR_SCALE, Math.floor(s * 1000) / 1000));
}

/**
 * Which edges cut off flow lines (the editor clips at the frame like the stage). Problems of
 * canvas elements (text boxes) do not count: the canvas editor keeps elements inside the frame.
 */
export function clippedEdges(fit: FitReport | null): { right: boolean; bottom: boolean } {
  const codes = new Set(
    (fit?.problems ?? []).filter((p) => (p.element ?? null) === null).map((p) => p.code),
  );
  return {
    right: codes.has("line_too_wide") || codes.has("chord_past_right_edge"),
    bottom: codes.has("too_tall"),
  };
}

// ---------------------------------------------------------------------------------------------
// Line marks in the editor (M3.3f)

/**
 * The fit problems of `doc` as editor line marks: one mark per flow line (problems on the same
 * line share it, their texts joined), in line order; none when the page fits or nothing is
 * known. Problems without a line (canvas elements) are only in the problem list.
 */
export function problemLineMarks(
  locale: Locale,
  report: FitReport | null,
  doc: PageDocument | null,
): LineMark[] {
  if (report === null || doc === null || report.fits) return [];
  const labels = new Map<number, string[]>();
  for (const p of report.problems) {
    const target = problemTarget(doc, p);
    if (target === null) continue;
    const list = labels.get(target.line) ?? [];
    list.push(problemText(locale, doc, p));
    labels.set(target.line, list);
  }
  return [...labels.entries()]
    .sort(([a], [b]) => a - b)
    .map(([line, texts]) => ({ line, kind: "error" as const, label: texts.join(" ") }));
}
