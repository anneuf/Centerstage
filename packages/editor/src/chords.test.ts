import { describe, expect, it } from "vitest";
import type { Line } from "@cs/contracts";
import { EditorState, NodeSelection, TextSelection } from "@tiptap/pm/state";
import { chordPlugin, csSchema } from "./extensions.js";
import { docToLines, linesToDoc } from "./model.js";
import { lineProblems } from "./validate.js";
import {
  deleteBackwardGrapheme,
  deleteChordAtCaret,
  deleteForwardKeepingChords,
  docPos,
  moveChordAtCaret,
  setChordAtCaret,
} from "./chords.js";

const schema = csSchema();
const plugin = chordPlugin({ onRequestChord: () => {}, conflictTitle: () => "" }, schema);

function state(lines: Line[], caretLine = 0, caretOffset = 0, before = true): EditorState {
  const doc = linesToDoc(schema, lines);
  const s = EditorState.create({
    doc,
    selection: TextSelection.create(doc, docPos(doc, caretLine, caretOffset, before)),
    plugins: [plugin],
  });
  return s.apply(s.tr); // run appendTransaction (caret normalisation, stored marks)
}
const line = (
  text: string,
  chords: [number, string][] = [],
  voice: string | null = null,
): Line => ({
  spans: text ? [{ text, voice, bold: false }] : [],
  chords: chords.map(([at, symbol]) => ({ at, symbol })),
});
const out = (s: EditorState) => docToLines(s.doc);
const typeText = (s: EditorState, text: string) => s.apply(s.tr.insertText(text));
const must = <T>(v: T | null): T => {
  if (v === null) throw new Error("expected a transaction");
  return v;
};

describe("chord anchoring while typing (a chord moves with its letter)", () => {
  it("typing at a chord's offset pushes the chord", () => {
    // caret placed *after* the chord node is normalised to before it by the plugin
    const s = typeText(state([line("Hello", [[0, "C"]])], 0, 0, false), "Oh ");
    expect(out(s)).toEqual([line("Oh Hello", [[3, "C"]])]);
  });

  it("typing after a chord elsewhere keeps the chord", () => {
    expect(out(typeText(state([line("ab", [[1, "C"]])], 0, 2), "cd"))).toEqual([
      line("abcd", [[1, "C"]]),
    ]);
  });

  it("a chord at the line end stays at the end when text is appended", () => {
    expect(out(typeText(state([line("ab", [[2, "G"]])], 0, 2), "c"))).toEqual([
      line("abc", [[3, "G"]]),
    ]);
  });

  it("Enter before a chord moves the chord to the new line", () => {
    let s = state([line("ab cd", [[3, "F"]])], 0, 3);
    s = s.apply(s.tr.split(s.selection.from));
    expect(out(s)).toEqual([line("ab "), line("cd", [[0, "F"]])]);
  });

  it("deleting the text between two chords keeps both and reports the conflict", () => {
    const s = state(
      [
        line("abc", [
          [1, "C"],
          [2, "D"],
        ]),
      ],
      0,
      1,
    );
    const s2 = s.apply(must(deleteForwardKeepingChords(s)));
    expect(out(s2)).toEqual([
      line("ac", [
        [1, "C"],
        [1, "D"],
      ]),
    ]);
    expect(lineProblems(out(s2)).map((p) => p.kind)).toEqual(["duplicate_chord"]);
  });

  it("text typed in front of a chord that forms a cluster with the next char moves the chord", () => {
    // chord on a lone combining mark; typing "e" in front makes "é" one grapheme
    expect(out(typeText(state([line("́b", [[0, "C"]])], 0, 0), "e"))).toEqual([
      line("éb", [[0, "C"]]),
    ]);
  });
});

describe("marks across chords (text typed next to a chord keeps the surrounding style)", () => {
  it("at a line start in front of a chord: style of the text after it", () => {
    const s = typeText(state([line("Hello", [[0, "C"]], "voice-2")], 0, 0), "Oh ");
    expect(out(s)).toEqual([line("Oh Hello", [[3, "C"]], "voice-2")]);
  });

  it("after a chord at the line end: style of the text before it", () => {
    // keepAfter is not set, so the caret is normalised before the chord; text before it is styled
    const s = typeText(state([line("Hey", [[3, "G"]], "voice-5")], 0, 3, false), "!");
    expect(out(s)).toEqual([line("Hey!", [[4, "G"]], "voice-5")]);
  });

  it("an explicit mark toggle by the user wins", () => {
    let s = state([line("Hello", [[0, "C"]], "voice-2")], 0, 0);
    s = s.apply(s.tr.setStoredMarks([]));
    s = typeText(s, "x");
    expect(out(s)[0]?.spans).toEqual([
      { text: "x", voice: null, bold: false },
      { text: "Hello", voice: "voice-2", bold: false },
    ]);
  });
});

describe("Backspace deletes a whole grapheme in every engine", () => {
  it("removes a combining sequence; the chord on it meets the next chord and is kept", () => {
    const s = state(
      [
        line("Café x", [
          [3, "F"],
          [5, "Bb"],
        ]),
      ],
      0,
      5,
    );
    const s2 = s.apply(must(deleteBackwardGrapheme(s)));
    expect(out(s2)).toEqual([
      line("Caf x", [
        [3, "F"],
        [3, "Bb"],
      ]),
    ]);
    expect(lineProblems(out(s2)).map((p) => p.kind)).toEqual(["duplicate_chord"]);
  });

  it("removes a surrogate pair as one character", () => {
    const s = state([line("a\u{1F319}b", [[3, "C"]])], 0, 3);
    expect(out(s.apply(must(deleteBackwardGrapheme(s))))).toEqual([line("ab", [[1, "C"]])]);
  });

  it("leaves line starts and chords before the caret to the default handling", () => {
    expect(deleteBackwardGrapheme(state([line("ab")], 0, 0))).toBeNull();
    const doc = linesToDoc(schema, [line("ab", [[1, "C"]])]);
    const s = EditorState.create({
      doc,
      selection: TextSelection.create(doc, docPos(doc, 0, 1, false)),
    });
    expect(deleteBackwardGrapheme(s)).toBeNull();
  });
});

describe("chord commands", () => {
  it("insert at caret rounds down to the grapheme start (never splits a cluster)", () => {
    const s = state([line("Café!")], 0, 4);
    expect(out(s.apply(must(setChordAtCaret(s, "Am"))))).toEqual([line("Café!", [[3, "Am"]])]);
  });

  it("insert on an existing chord renames it; whitespace symbols are rejected", () => {
    const s = state([line("ab", [[1, "C"]])], 0, 1);
    expect(out(s.apply(must(setChordAtCaret(s, "Cmaj7"))))).toEqual([line("ab", [[1, "Cmaj7"]])]);
    expect(setChordAtCaret(s, "C maj")).toBeNull();
    expect(setChordAtCaret(s, "")).toBeNull();
  });

  it("a selected chord node is renamed and deleted", () => {
    const doc = linesToDoc(schema, [line("ab", [[1, "C"]])]);
    const s = EditorState.create({ doc, selection: NodeSelection.create(doc, 2) });
    expect(out(s.apply(must(setChordAtCaret(s, "D"))))).toEqual([line("ab", [[1, "D"]])]);
    expect(out(s.apply(must(deleteChordAtCaret(s))))).toEqual([line("ab")]);
  });

  it("move steps over surrogate pairs and skips occupied offsets", () => {
    let s = state(
      [
        line("a\u{1F319}bc", [
          [0, "C"],
          [3, "D"],
        ]),
      ],
      0,
      0,
    );
    s = s.apply(must(moveChordAtCaret(s, 1))); // 0 -> 1 (before the emoji)
    expect(out(s)[0]?.chords).toEqual([
      { at: 1, symbol: "C" },
      { at: 3, symbol: "D" },
    ]);
    s = s.apply(must(moveChordAtCaret(s, 1))); // 1 -> 3 is taken by D -> 4
    expect(out(s)[0]?.chords).toEqual([
      { at: 3, symbol: "D" },
      { at: 4, symbol: "C" },
    ]);
    s = s.apply(must(moveChordAtCaret(s, 1))); // 4 -> 5 (line end)
    expect(moveChordAtCaret(s, 1)).toBeNull(); // cannot leave the line
    s = s.apply(must(moveChordAtCaret(s, -1)));
    expect(out(s)[0]?.chords).toEqual([
      { at: 3, symbol: "D" },
      { at: 4, symbol: "C" },
    ]);
  });

  it("delete chord at caret; forward delete keeps chords and removes a whole grapheme", () => {
    const s = state([line("éx", [[0, "C"]])], 0, 0);
    expect(out(s.apply(must(deleteChordAtCaret(s))))).toEqual([line("éx")]);
    expect(out(s.apply(must(deleteForwardKeepingChords(s))))).toEqual([line("x", [[0, "C"]])]);
  });
});
