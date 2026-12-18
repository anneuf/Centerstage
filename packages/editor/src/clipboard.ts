// Clipboard (owner decision 2026-12-07): copying to other programs gives the text only (no chords,
// no colours); copy/paste inside the editor keeps chords and styles.
//
// Copy writes two formats: `text/plain` (lines joined with "\n", chords dropped) and a private
// type with the copied cs.page lines. No `text/html` is written, so other programs only ever see
// the plain text. Paste prefers the private type; if a platform drops it, the plain text of the
// last copy from an editor of this page (same text) restores it from memory; anything else is
// pasted as plain text, one line per line break (blank lines kept, spike problem 5).
import type { Line } from "@cs/contracts";
import { Fragment, Slice, type Mark, type Schema } from "@tiptap/pm/model";
import { docToLines, lineText, linesToDoc } from "./model.js";
import { lineProblems } from "./validate.js";
import { nodeType } from "./types.js";

/** Private clipboard type of the editor (cs.page lines, never seen by other programs). */
export const CLIPBOARD_MIME = "application/x-centerstage-lines+json";
export const CLIPBOARD_FORMAT = "cs.lines/1";

/**
 * Copied lines. `openStart`/`openEnd` = 1 when the first/last line is a part of a line (pasting
 * merges it into the line at the caret), 0 when whole lines were copied.
 */
export interface ClipLines {
  format: typeof CLIPBOARD_FORMAT;
  lines: Line[];
  openStart: 0 | 1;
  openEnd: 0 | 1;
}

const open = (n: number): 0 | 1 => (n > 0 ? 1 : 0);

/** cs.page lines of a slice of an editor document (a fragment of `line` nodes). */
export function sliceToClip(slice: Slice): ClipLines {
  const lines = docToLines(slice.content);
  return {
    format: CLIPBOARD_FORMAT,
    lines,
    openStart: open(slice.openStart),
    openEnd: open(slice.openEnd),
  };
}

/** Text for other programs: the line texts joined with "\n" (chords and styles dropped). */
export function clipText(clip: ClipLines): string {
  return clip.lines.map(lineText).join("\n");
}

export function clipToSlice(schema: Schema, clip: ClipLines): Slice {
  const content = clip.lines.length === 0 ? Fragment.empty : linesToDoc(schema, clip.lines).content;
  return new Slice(
    content,
    clip.lines.length === 0 ? 0 : clip.openStart,
    clip.lines.length === 0 ? 0 : clip.openEnd,
  );
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;

/**
 * Parses the private clipboard type. Returns null for anything that is not well-formed cs.page
 * lines (then the plain text is pasted instead); the clipboard is never trusted further than that.
 */
export function parseClip(json: string): ClipLines | null {
  if (!json) return null;
  let v: unknown;
  try {
    v = JSON.parse(json);
  } catch {
    return null;
  }
  if (!isObj(v) || v["format"] !== CLIPBOARD_FORMAT || !Array.isArray(v["lines"])) return null;
  const os = v["openStart"];
  const oe = v["openEnd"];
  if ((os !== 0 && os !== 1) || (oe !== 0 && oe !== 1)) return null;
  const lines = parseLinesValue(v["lines"]);
  if (!lines) return null;
  return { format: CLIPBOARD_FORMAT, lines, openStart: os, openEnd: oe };
}

/**
 * Parses untrusted cs.page lines (clipboard data). Null unless every line is well-formed and
 * passes the structural rules of a stored page, except that two chords on one offset are kept
 * (they can be copied from a flagged line).
 */
export function parseLinesValue(value: unknown): Line[] | null {
  if (!Array.isArray(value)) return null;
  const lines: Line[] = [];
  for (const l of value as unknown[]) {
    if (!isObj(l) || !Array.isArray(l["spans"]) || !Array.isArray(l["chords"])) return null;
    const spans = [];
    for (const s of l["spans"] as unknown[]) {
      if (!isObj(s) || typeof s["text"] !== "string" || typeof s["bold"] !== "boolean") return null;
      const voice = s["voice"] ?? null;
      if (voice !== null && (typeof voice !== "string" || !/^[a-z0-9-]{1,32}$/.test(voice)))
        return null;
      spans.push({ text: s["text"], voice, bold: s["bold"] });
    }
    const chords = [];
    for (const c of l["chords"] as unknown[]) {
      if (!isObj(c) || typeof c["symbol"] !== "string" || !Number.isInteger(c["at"])) return null;
      chords.push({ at: c["at"] as number, symbol: c["symbol"] });
    }
    lines.push({ spans, chords });
  }
  if (lineProblems(lines).some((p) => p.kind !== "duplicate_chord")) return null;
  return lines;
}

/** Plain text as lines: every line break starts a new line; blank lines are kept. */
export function plainTextSlice(schema: Schema, text: string, marks: readonly Mark[] = []): Slice {
  const lineType = nodeType(schema, "line");
  const lines = text
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((t) => lineType.create(null, t ? schema.text(t, marks) : null));
  return new Slice(Fragment.from(lines), 1, 1);
}

const normalizeBreaks = (t: string) => t.replace(/\r\n?/g, "\n");

/** Last copy from an editor in this page (fallback when the private type does not survive). */
let lastCopy: { text: string; clip: ClipLines } | null = null;

export function rememberCopy(clip: ClipLines): string {
  const text = clipText(clip);
  lastCopy = { text: normalizeBreaks(text), clip };
  return text;
}

/** The lines to paste for a clipboard with this private data and plain text, if any. */
export function clipFromClipboard(privateData: string, plainText: string): ClipLines | null {
  const parsed = parseClip(privateData);
  if (parsed) return parsed;
  if (lastCopy && plainText !== "" && normalizeBreaks(plainText) === lastCopy.text)
    return lastCopy.clip;
  return null;
}

/** Test hook: forget the remembered copy. */
export function forgetCopy(): void {
  lastCopy = null;
}
