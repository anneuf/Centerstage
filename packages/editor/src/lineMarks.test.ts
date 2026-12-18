import { describe, expect, it } from "vitest";
import type { Line } from "@cs/contracts";
import { EditorState, TextSelection } from "@tiptap/pm/state";
import { history, undo, undoDepth } from "@tiptap/pm/history";
import type { DecorationSet } from "@tiptap/pm/view";
import { csSchema } from "./extensions.js";
import { docToLines, linesToDoc } from "./model.js";
import { docPos } from "./chords.js";
import { lineMarksKey, lineMarksPlugin, setLineMarks } from "./lineMarks.js";

const schema = csSchema();
const line = (text: string): Line => ({
  spans: text ? [{ text, voice: null, bold: false }] : [],
  chords: [],
});

function state(): EditorState {
  const doc = linesToDoc(schema, [line("one"), line("two"), line("three")]);
  return EditorState.create({
    doc,
    selection: TextSelection.create(doc, docPos(doc, 1, 1)),
    plugins: [history(), lineMarksPlugin()],
  });
}
/** Marked lines as [line index, attrs] (decorations covering whole line nodes). */
function marked(s: EditorState): [number, Record<string, string>][] {
  const set = lineMarksKey.getState(s) as DecorationSet;
  const out: [number, Record<string, string>][] = [];
  s.doc.forEach((n, pos, i) => {
    for (const d of set.find(pos, pos + n.nodeSize))
      if (d.from === pos && d.to === pos + n.nodeSize)
        out.push([i, (d as unknown as { type: { attrs: Record<string, string> } }).type.attrs]);
  });
  return out;
}

describe("line marks", () => {
  it("decorates the given lines with class, title and label; ignores out-of-range lines", () => {
    const s = state().apply(
      setLineMarks(state(), [
        { line: 2, kind: "error", label: "does not fit" },
        { line: 0, kind: "error" },
        { line: 7, kind: "error" },
        { line: -1, kind: "error" },
      ]),
    );
    expect(marked(s)).toEqual([
      [0, { class: "cs-line-problem cs-line-error" }],
      [
        2,
        {
          class: "cs-line-problem cs-line-error",
          title: "does not fit",
          "data-problem-label": "does not fit",
        },
      ],
    ]);
  });

  it("changing marks keeps document, selection and undo history", () => {
    let s = state();
    s = s.apply(s.tr.insertText("X"));
    const depth = undoDepth(s);
    const sel = s.selection.from;
    const doc = s.doc;
    s = s.apply(setLineMarks(s, [{ line: 1, kind: "error" }]));
    s = s.apply(setLineMarks(s, [{ line: 0, kind: "error" }]));
    expect(s.doc.eq(doc)).toBe(true);
    expect(s.selection.from).toBe(sel);
    expect(undoDepth(s)).toBe(depth);
    let undone: EditorState | null = null;
    undo(s, (tr) => (undone = s.apply(tr)));
    expect(undone && docToLines((undone as EditorState).doc)[1]).toEqual(line("two"));
    expect(marked(s).map(([i]) => i)).toEqual([0]);
  });

  it("marks follow inserted and deleted lines until the next update", () => {
    let s = state();
    s = s.apply(setLineMarks(s, [{ line: 2, kind: "error" }]));
    s = s.apply(s.tr.split(docPos(s.doc, 0, 1))); // "o" | "ne": line 2 becomes line 3
    expect(marked(s).map(([i]) => i)).toEqual([3]);
    const start = docPos(s.doc, 1, 0) - 1;
    s = s.apply(s.tr.delete(start, start + s.doc.child(1).nodeSize)); // delete line 1
    expect(marked(s).map(([i]) => i)).toEqual([2]);
    expect(docToLines(s.doc)[2]).toEqual(line("three"));
  });
});
