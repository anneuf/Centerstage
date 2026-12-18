// Quick structural checks of lyrics lines for the editor UI: the rules of cs-domain
// `validate_line` (document.rs) plus the editor's stricter grapheme rule. The authoritative checks
// (structure and fit) stay in cs-domain; this only lets the editor mark problems while typing.
import type { Line } from "@cs/contracts";
import { isBoundary } from "./graphemes.js";
import { lineText } from "./model.js";
import { editorText } from "./i18n.js";

export type LineProblemKind =
  | "line_break"
  | "empty_symbol"
  | "whitespace_symbol"
  | "anchor_out_of_range"
  | "anchor_splits_character"
  | "chords_not_sorted"
  | "duplicate_chord";

export interface LineProblem {
  kind: LineProblemKind;
  /** Line index (0-based). */
  line: number;
  /** Chord index in the line, for chord problems. */
  chord?: number;
  /** Span index, for span problems. */
  span?: number;
}

export function lineProblems(lines: readonly Line[]): LineProblem[] {
  const out: LineProblem[] = [];
  lines.forEach((line, li) => {
    line.spans.forEach((s, k) => {
      if (/[\n\r]/.test(s.text)) out.push({ kind: "line_break", line: li, span: k });
    });
    const text = lineText(line);
    let prev: number | null = null;
    line.chords.forEach((c, k) => {
      if (c.symbol === "") out.push({ kind: "empty_symbol", line: li, chord: k });
      else if (/\s/u.test(c.symbol)) out.push({ kind: "whitespace_symbol", line: li, chord: k });
      if (c.at > text.length) out.push({ kind: "anchor_out_of_range", line: li, chord: k });
      else if (!isBoundary(text, c.at))
        out.push({ kind: "anchor_splits_character", line: li, chord: k });
      if (prev !== null && c.at < prev) out.push({ kind: "chords_not_sorted", line: li, chord: k });
      if (prev !== null && c.at === prev) out.push({ kind: "duplicate_chord", line: li, chord: k });
      prev = c.at;
    });
  });
  return out;
}

/** Chord symbol rule (cs-domain): non-empty, no whitespace. */
export function isValidChordSymbol(symbol: string): boolean {
  return /^\S+$/u.test(symbol);
}

/** Localized description of a problem (1-based line number). */
export function problemText(locale: string | undefined, p: LineProblem): string {
  return editorText(locale, `problem.${p.kind}`, { line: p.line + 1 });
}
