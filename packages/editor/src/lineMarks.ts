// Per-line problem marks (M3.3f): the app passes marks for flow-line indexes (e.g. lines that do
// not fit, two chords on one letter); they are drawn as node decorations on the `cs-line` and
// follow line inserts/deletes (decoration mapping) until the app sends new marks. Setting marks is
// a selection-free, history-free transaction: document, selection and undo history stay.
import { Extension } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, type EditorState, type Transaction } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

export interface LineMark {
  /** Flow-line index (the same index as `setCaret`). */
  line: number;
  kind: "error";
  /** Shown as tooltip (`title`) and in `data-problem-label`. */
  label?: string | undefined;
}

export const lineMarksKey = new PluginKey<DecorationSet>("csLineMarks");

/** Node decorations for `marks` on the lines of `doc`; out-of-range lines are ignored. */
export function lineMarkDecorations(doc: PMNode, marks: readonly LineMark[]): DecorationSet {
  const starts: number[] = [];
  doc.forEach((_n, pos) => starts.push(pos));
  const decos: Decoration[] = [];
  for (const m of marks) {
    if (!Number.isInteger(m.line)) continue;
    const pos = starts[m.line];
    const node = pos === undefined ? null : doc.nodeAt(pos);
    if (pos === undefined || !node) continue;
    const attrs: Record<string, string> = { class: `cs-line-problem cs-line-${m.kind}` };
    if (m.label !== undefined) {
      attrs["title"] = m.label;
      attrs["data-problem-label"] = m.label;
    }
    decos.push(Decoration.node(pos, pos + node.nodeSize, attrs));
  }
  return DecorationSet.create(doc, decos);
}

export function lineMarksPlugin(): Plugin<DecorationSet> {
  return new Plugin<DecorationSet>({
    key: lineMarksKey,
    state: {
      init: () => DecorationSet.empty,
      apply(tr, set) {
        const marks = tr.getMeta(lineMarksKey) as readonly LineMark[] | undefined;
        if (marks) return lineMarkDecorations(tr.doc, marks);
        return tr.docChanged ? set.map(tr.mapping, tr.doc) : set;
      },
    },
    props: { decorations: (state) => lineMarksKey.getState(state) },
  });
}

/** Transaction replacing the line marks (no document change, not in the undo history). */
export function setLineMarks(state: EditorState, marks: readonly LineMark[]): Transaction {
  return state.tr.setMeta(lineMarksKey, marks).setMeta("addToHistory", false);
}

export const LineMarks = Extension.create({
  name: "csLineMarks",
  addProseMirrorPlugins: () => [lineMarksPlugin()],
});
