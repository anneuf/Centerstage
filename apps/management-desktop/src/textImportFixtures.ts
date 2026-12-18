// Synthetic text import proposals for the tests (M3.3d). No real lyrics.
import type { Line } from "@cs/contracts";
import type { ProposedPage, TextProposal } from "./ipc.js";
import { line, problem } from "./pageFixtures.js";

/** Ten lines in three blocks: lines 0–2, 4–6, 8–9 (3 and 7 blank). */
export const LINES: Line[] = [
  line("Intro 2x"),
  line("First synthetic line", [
    [0, "G"],
    [16, "D"],
  ]),
  line("Second synthetic line"),
  line(""),
  line("Chorus"),
  line("Chorus synthetic line", [[0, "C"]]),
  line("Chorus line two"),
  line(""),
  line("Bridge synthetic one"),
  line("Bridge synthetic two"),
];

export function proposedPage(
  lines: readonly Line[],
  from: number,
  to: number,
  fits = true,
): ProposedPage {
  return {
    firstLine: from,
    endLine: to,
    lines: lines.slice(from, to),
    fits,
    problems: fits ? [] : [problem({ line: 0, path: "page.document.blocks[0].lines[0]" })],
    missingGlyphs: [],
  };
}

export function proposal(over: Partial<TextProposal> = {}): TextProposal {
  return {
    token: "text-1",
    fileName: "synthetic.cho",
    format: "chordpro",
    encoding: "windows1252",
    lines: LINES,
    sourceLines: LINES.map((_, i) => i + 5),
    breaks: [4],
    blockStarts: [0, 4, 8],
    requestedBreaks: [],
    pages: [proposedPage(LINES, 0, 3), proposedPage(LINES, 4, 10, false)],
    notes: [
      { code: "directive_not_imported", line: 4, text: "{capo: 2}", count: null },
      { code: "control_characters_removed", line: null, text: null, count: 3 },
      { code: "x_future_note", line: 9, text: "?", count: null },
    ],
    metadataSuggestions: [
      { field: "title", value: "Synthetic Song", line: 1 },
      { field: "subtitle", value: "Synthetic subtitle", line: 2 },
      { field: "tempo", value: "92,5", line: 3 },
    ],
    ...over,
  };
}
