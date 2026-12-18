// cs.page lines <-> ProseMirror document. The editor never stores ProseMirror JSON; cs.page is the
// only persistent form (ADR-0013).
//
// Mapping:
//   Line            -> node `line` (content: inline*)
//   Span            -> text node with marks `bold` and `voice{id}`
//   Chord {at, sym} -> inline atom node `chord{symbol}` placed in the text at UTF-16 offset `at`
//                      (zero UTF-16 width: it contributes nothing to the line text)
//
// Canonical span form (ADR-0013 amendment "M3.3b spike", defined in cs-domain `Line::canonicalize`):
// no empty spans, no two adjacent spans with the same style (voice, bold); an empty line has zero
// spans. ProseMirror produces exactly this form, so `docToLines` output is always canonical.
import type { Block, Chord, Line, PageDocument, Span } from "@cs/contracts";
import type { Node as PMNode, Schema } from "@tiptap/pm/model";
import { markType, nodeType } from "./types.js";

const sameStyle = (a: Span, b: Span): boolean =>
  a.bold === b.bold && (a.voice ?? null) === (b.voice ?? null);

/** Canonical form of one line (pure, idempotent; text, character styles and chords unchanged). */
export function canonicalLine(line: Line): Line {
  const spans: Span[] = [];
  for (const s of line.spans) {
    if (s.text === "") continue;
    const last = spans[spans.length - 1];
    if (last && sameStyle(last, s)) last.text += s.text;
    else spans.push({ text: s.text, voice: s.voice ?? null, bold: s.bold });
  }
  return { spans, chords: line.chords.map((c) => ({ at: c.at, symbol: c.symbol })) };
}

export function canonicalLines(lines: readonly Line[]): Line[] {
  return lines.map(canonicalLine);
}

/** Every line of the document (lyrics blocks and text boxes) in canonical form. */
export function canonicalPage(doc: PageDocument): PageDocument {
  return {
    schema: doc.schema,
    blocks: doc.blocks.map((b): Block => {
      if (b.type === "lyrics") return { type: "lyrics", lines: canonicalLines(b.lines) };
      return {
        type: "canvas",
        elements: b.elements.map((el) =>
          el.kind.type === "text_box"
            ? { ...el, kind: { type: "text_box", lines: canonicalLines(el.kind.lines) } }
            : el,
        ),
      };
    }),
  };
}

export function lineText(line: Line): string {
  return line.spans.map((s) => s.text).join("");
}

/**
 * The flow lines of a page: all lyrics blocks in document order, exactly as `@cs/renderer`
 * `StagePage` stacks them.
 */
export function pageLyrics(doc: PageDocument): Line[] {
  return doc.blocks.flatMap((b) => (b.type === "lyrics" ? b.lines : []));
}

/**
 * `doc` with its flow lines replaced by `lines`: one lyrics block at the position of the first
 * lyrics block (appended if there was none); canvas blocks are kept unchanged.
 */
export function withPageLyrics(doc: PageDocument, lines: Line[]): PageDocument {
  const blocks: Block[] = [];
  let placed = false;
  for (const b of doc.blocks) {
    if (b.type !== "lyrics") blocks.push(b);
    else if (!placed) {
      blocks.push({ type: "lyrics", lines });
      placed = true;
    }
  }
  if (!placed) blocks.push({ type: "lyrics", lines });
  return { schema: doc.schema, blocks };
}

/**
 * Lines to emit for an editor document. An editor always holds at least one line. When the page
 * had no flow lines (`lines: []`, a new page in cs-app) and the editor still holds only one empty
 * line (no text, no chords), the output has no lines either: canonicalization never adds or
 * removes lines, and clearing a new page again produces no change.
 */
export function emittedLines(lines: Line[], inputHadNoLines: boolean): Line[] {
  const only = lines.length === 1 ? lines[0] : undefined;
  return inputHadNoLines && only && only.spans.length === 0 && only.chords.length === 0
    ? []
    : lines;
}

/** Builds the ProseMirror document for lyrics lines. Chords keep their exact offsets. */
export function linesToDoc(schema: Schema, lines: readonly Line[]): PMNode {
  const lineType = nodeType(schema, "line");
  const chordType = nodeType(schema, "chord");
  const boldMark = markType(schema, "bold");
  const voiceMark = markType(schema, "voice");
  const source: readonly Line[] = lines.length === 0 ? [{ spans: [], chords: [] }] : lines;
  const out = source.map((line) => {
    // Stable sort: chords on the same offset keep their order.
    const chords = [...line.chords].sort((a, b) => a.at - b.at);
    const content: PMNode[] = [];
    let ci = 0;
    let pos = 0;
    const pushChordsUpTo = (limit: number) => {
      for (let c = chords[ci]; c !== undefined && c.at <= limit; c = chords[++ci]) {
        content.push(chordType.create({ symbol: c.symbol }));
      }
    };
    for (const span of line.spans) {
      const marks = [
        ...(span.bold ? [boldMark.create()] : []),
        ...(span.voice != null ? [voiceMark.create({ id: span.voice })] : []),
      ];
      const end = pos + span.text.length;
      let cursor = pos;
      for (let c = chords[ci]; c !== undefined && c.at < end; c = chords[ci]) {
        if (c.at > cursor)
          content.push(schema.text(span.text.slice(cursor - pos, c.at - pos), marks));
        cursor = Math.max(cursor, c.at);
        pushChordsUpTo(c.at);
      }
      if (end > cursor) content.push(schema.text(span.text.slice(cursor - pos), marks));
      pos = end;
    }
    // Chords at the line end (and, defensively, anchors past it: validation rejects those).
    pushChordsUpTo(Number.POSITIVE_INFINITY);
    return lineType.create(null, content);
  });
  return nodeType(schema, "doc").create(null, out);
}

/** Reads one `line` node back into a canonical cs.page line. */
export function nodeToLine(node: PMNode): Line {
  const spans: Span[] = [];
  const chords: Chord[] = [];
  let at = 0;
  node.forEach((child) => {
    if (child.type.name === "chord") {
      chords.push({ at, symbol: String(child.attrs["symbol"]) });
      return;
    }
    if (!child.isText || !child.text) return;
    const bold = child.marks.some((m) => m.type.name === "bold");
    const voiceMark = child.marks.find((m) => m.type.name === "voice");
    const voice = voiceMark ? String(voiceMark.attrs["id"]) : null;
    const last = spans[spans.length - 1];
    if (last && last.bold === bold && last.voice === voice) last.text += child.text;
    else spans.push({ text: child.text, voice, bold });
    at += child.text.length; // JS strings are UTF-16: length = code units
  });
  return { spans, chords };
}

/** All lines of an editor document (or of a fragment of `line` nodes). */
export function docToLines(doc: { forEach(f: (node: PMNode) => void): void }): Line[] {
  const lines: Line[] = [];
  doc.forEach((n) => {
    if (n.type.name === "line") lines.push(nodeToLine(n));
  });
  return lines;
}

/** JSON with sorted object keys, for order-independent comparisons. */
export function stableJson(v: unknown): string {
  return JSON.stringify(v, (_k, val: unknown) =>
    val && typeof val === "object" && !Array.isArray(val)
      ? Object.fromEntries(Object.entries(val).sort(([a], [b]) => (a < b ? -1 : 1)))
      : val,
  );
}
