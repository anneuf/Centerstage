// Chord editing logic as plain ProseMirror state functions (unit-testable without a DOM).
//
// Caret rule (owner, 2026-12-07: "a chord moves with its letter"): a chord node sits *before* the
// character it is anchored to. Two caret positions exist at the same UTF-16 offset (before /
// after the chord node) and look identical because the chord is zero-width. The editor normalises
// a collapsed caret to the position *before* chords, so typing at a chord's offset pushes the
// chord right (it stays on its character), except right after a chord was typed ChordPro-style
// (`[Am]`), where the caret stays after it so the next typed character gets the chord
// (`keepAfter`).
import type { Mark, Node as PMNode, ResolvedPos } from "@tiptap/pm/model";
import {
  NodeSelection,
  PluginKey,
  TextSelection,
  type EditorState,
  type Selection,
  type Transaction,
} from "@tiptap/pm/state";
import { floorBoundary, isBoundary, nextBoundary, prevBoundary } from "./graphemes.js";
import { isValidChordSymbol } from "./validate.js";
import { nodeType } from "./types.js";

export const chordKey = new PluginKey<ChordPluginState>("csChords");

export interface ChordPluginState {
  /** Collapsed caret position that may stay directly after a chord (ChordPro-style typing). */
  keepAfter: number | null;
}

export const isChord = (n: PMNode | null | undefined): boolean => n?.type.name === "chord";

/** Line text (UTF-16) of a `line` node; chords contribute nothing. */
export function textOfLine(line: PMNode): string {
  let t = "";
  line.forEach((c) => {
    if (c.isText) t += c.text ?? "";
  });
  return t;
}

/** UTF-16 offset of a position inside a line (`start` = position of the line's content). */
export function offsetAt(line: PMNode, start: number, pos: number): number {
  let off = 0;
  let p = start;
  for (let i = 0; i < line.childCount; i++) {
    const c = line.child(i);
    if (pos <= p) break;
    if (c.isText) {
      if (pos < p + c.nodeSize) return off + (pos - p);
      off += c.nodeSize;
    }
    p += c.nodeSize;
  }
  return off;
}

/**
 * Position of UTF-16 `offset` in a line. `before`: in front of any chord nodes at that offset;
 * otherwise behind them.
 */
export function posAt(line: PMNode, start: number, offset: number, before = true): number {
  let off = 0;
  let p = start;
  for (let i = 0; i < line.childCount; i++) {
    const c = line.child(i);
    if (off === offset) {
      if (before || !isChord(c)) return p;
    } else if (c.isText && offset < off + c.nodeSize) {
      return p + (offset - off);
    }
    if (c.isText) off += c.nodeSize;
    p += c.nodeSize;
  }
  return p;
}

/** Position of (line index, UTF-16 offset) in a document of lines. */
export function docPos(doc: PMNode, line: number, offset: number, before = true): number {
  let p = 0;
  for (let i = 0; i < line; i++) p += doc.child(i).nodeSize;
  return posAt(doc.child(line), p + 1, offset, before);
}

/** Collapsed caret before the chord nodes directly preceding it. */
export function normalizedCaret($pos: ResolvedPos): number {
  let pos = $pos.pos;
  let $p = $pos;
  while (isChord($p.nodeBefore)) {
    pos -= 1;
    $p = $p.doc.resolve(pos);
  }
  return pos;
}

export interface ChordRef {
  pos: number;
  node: PMNode;
}

/** The chord the caret "is on": a selected chord, or the chord(s) right after the caret. */
export function chordAtCaret(state: EditorState): ChordRef | null {
  const sel = state.selection;
  if (sel instanceof NodeSelection && isChord(sel.node)) return { pos: sel.from, node: sel.node };
  if (!sel.empty) return null;
  const $p = sel.$from;
  const after = $p.nodeAfter;
  if (after && isChord(after)) return { pos: $p.pos, node: after };
  const before = $p.nodeBefore;
  if (before && isChord(before)) return { pos: $p.pos - 1, node: before };
  return null;
}

/** Inserts a chord at the caret (rounded down to a grapheme boundary) or renames the chord there. */
export function setChordAtCaret(state: EditorState, symbol: string): Transaction | null {
  if (!isValidChordSymbol(symbol)) return null;
  const existing = chordAtCaret(state);
  const tr = state.tr;
  if (existing) {
    tr.setNodeMarkup(existing.pos, undefined, { symbol });
    return tr;
  }
  const $p = state.selection.$from;
  const line = $p.parent;
  if (line.type.name !== "line") return null;
  const start = $p.start();
  const off = floorBoundary(textOfLine(line), offsetAt(line, start, $p.pos));
  const pos = posAt(line, start, off, true);
  tr.insert(pos, nodeType(state.schema, "chord").create({ symbol }));
  tr.setSelection(TextSelection.create(tr.doc, pos));
  return tr;
}

export function deleteChordAtCaret(state: EditorState): Transaction | null {
  const c = chordAtCaret(state);
  if (!c) return null;
  const tr = state.tr.delete(c.pos, c.pos + 1);
  tr.setSelection(TextSelection.create(tr.doc, c.pos));
  return tr;
}

/** Moves the chord at the caret by one grapheme (skipping offsets that already hold a chord). */
export function moveChordAtCaret(state: EditorState, dir: 1 | -1): Transaction | null {
  const c = chordAtCaret(state);
  if (!c) return null;
  const $c = state.doc.resolve(c.pos);
  const line = $c.parent;
  const start = $c.start();
  const text = textOfLine(line);
  const from = offsetAt(line, start, c.pos);
  const taken = new Set<number>();
  line.forEach((n, o) => {
    if (isChord(n) && start + o !== c.pos) taken.add(offsetAt(line, start, start + o));
  });
  let target: number | null = from;
  do {
    target = dir > 0 ? nextBoundary(text, target) : prevBoundary(text, target);
  } while (target !== null && taken.has(target));
  if (target === null) return null;
  const tr = state.tr.delete(c.pos, c.pos + 1);
  const line2 = tr.doc.resolve(start).parent;
  const pos = posAt(line2, start, target, true);
  tr.insert(pos, c.node);
  tr.setSelection(TextSelection.create(tr.doc, pos));
  return tr;
}

/** Forward delete that leaves chords in place and removes the next grapheme instead. */
export function deleteForwardKeepingChords(state: EditorState): Transaction | null {
  const sel = state.selection;
  if (!sel.empty || !isChord(sel.$from.nodeAfter)) return null;
  let p = sel.from;
  while (isChord(state.doc.resolve(p).nodeAfter)) p += 1;
  const $p = state.doc.resolve(p);
  if (!$p.nodeAfter) return null; // end of line: caller joins lines
  const line = $p.parent;
  const start = $p.start();
  const text = textOfLine(line);
  const off = offsetAt(line, start, p);
  const next = nextBoundary(text, off);
  if (next === null) return null;
  const tr = state.tr.delete(p, p + (next - off));
  tr.setSelection(TextSelection.create(tr.doc, sel.from));
  return tr;
}

/**
 * Backspace with a collapsed caret after text: deletes the whole previous grapheme cluster, the
 * same in every engine (Chromium deletes only a trailing combining mark, WebKit the cluster;
 * spike finding). Chords stay: a chord on the deleted character keeps its offset (it then sits on
 * the next character, or meets the next chord and is flagged, never dropped). Returns null where
 * the default applies (selection, line start, chord directly before the caret).
 */
export function deleteBackwardGrapheme(state: EditorState): Transaction | null {
  const sel = state.selection;
  if (!(sel instanceof TextSelection) || !sel.empty) return null;
  const $p = sel.$from;
  const line = $p.parent;
  if (line.type.name !== "line" || !$p.nodeBefore?.isText) return null;
  const start = $p.start();
  const text = textOfLine(line);
  const off = offsetAt(line, start, $p.pos);
  const prev = prevBoundary(text, off);
  if (prev === null) return null;
  const from = posAt(line, start, prev, false); // behind chords anchored at `prev`
  const tr = state.tr.delete(from, $p.pos);
  tr.setSelection(TextSelection.create(tr.doc, from));
  return tr;
}

/**
 * Marks for text typed at a caret next to a chord (spike problem 3). The chord node carries no
 * marks, so ProseMirror would type unstyled text after it, or at a line start in front of it.
 * Rule: take the marks of the nearest text before the caret (skipping chords), else of the
 * nearest text after it. Null when no chord is adjacent or the line has no text.
 */
export function marksAcrossChords(sel: Selection): readonly Mark[] | null {
  if (!(sel instanceof TextSelection) || !sel.empty) return null;
  const $p = sel.$from;
  const line = $p.parent;
  if (line.type.name !== "line") return null;
  if (!isChord($p.nodeBefore) && !isChord($p.nodeAfter)) return null;
  const idx = $p.index();
  for (let i = idx - 1; i >= 0; i--) {
    const c = line.child(i);
    if (c.isText) return c.marks;
  }
  for (let i = idx; i < line.childCount; i++) {
    const c = line.child(i);
    if (c.isText) return c.marks;
  }
  return null;
}

/** Ranges (in the final document) touched by a list of transactions. */
export function changedRanges(trs: readonly Transaction[]): { from: number; to: number }[] {
  let ranges: { from: number; to: number }[] = [];
  for (const tr of trs) {
    ranges = ranges.map((r) => ({ from: tr.mapping.map(r.from, -1), to: tr.mapping.map(r.to, 1) }));
    tr.steps.forEach((step, i) => {
      const rest = tr.mapping.slice(i + 1);
      step.getMap().forEach((_os, _oe, ns, ne) => {
        ranges.push({ from: rest.map(ns, -1), to: rest.map(ne, 1) });
      });
    });
  }
  return ranges;
}

/**
 * Moves chords that ended up inside a grapheme cluster (e.g. text typed in front of a chord
 * combines with the character after it) to the start of that cluster. Only lines touched by the
 * transactions are checked, so loaded documents are never altered by merely opening them.
 */
export function fixGraphemeAnchors(
  trs: readonly Transaction[],
  state: EditorState,
): Transaction | null {
  const ranges = changedRanges(trs);
  if (ranges.length === 0) return null;
  const lines = new Set<number>();
  const size = state.doc.content.size;
  for (const r of ranges) {
    state.doc.nodesBetween(
      Math.max(0, Math.min(r.from, size)),
      Math.max(0, Math.min(r.to, size)),
      (n, pos) => {
        if (n.type.name === "line") lines.add(pos);
        return n.type.name === "doc";
      },
    );
  }
  let tr: Transaction | null = null;
  for (const linePos of [...lines].sort((a, b) => b - a)) {
    const doc = tr ? tr.doc : state.doc;
    const line = doc.nodeAt(linePos);
    if (!line) continue;
    const start = linePos + 1;
    const text = textOfLine(line);
    const moves: { pos: number; node: PMNode; to: number }[] = [];
    line.forEach((n, o) => {
      if (!isChord(n)) return;
      const off = offsetAt(line, start, start + o);
      if (!isBoundary(text, off))
        moves.push({ pos: start + o, node: n, to: floorBoundary(text, off) });
    });
    for (const m of moves.reverse()) {
      tr ??= state.tr;
      tr.delete(m.pos, m.pos + 1);
      const l2 = tr.doc.nodeAt(linePos);
      if (!l2) break;
      tr.insert(posAt(l2, start, m.to, true), m.node);
    }
  }
  return tr;
}
