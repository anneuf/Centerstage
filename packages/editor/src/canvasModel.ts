// Canvas page document helpers (pure): reading/writing the elements of a `cs.page/1` canvas page
// and the element operations of <CanvasEditor> (add, duplicate, delete, move, paste). Element
// indexes are positions in `canvasElements(doc)`; operations keep the array order of existing
// elements, so indexes stay stable except for deletions.
import type { AssetHash, Block, CanvasElement, Line, PageDocument, PdfFit } from "@cs/contracts";
import {
  clampRect,
  centredRect,
  fitCentred,
  naturalCentred,
  moveRects,
  type Rect,
  type Size,
} from "./canvasGeometry.js";
import { stackOrder, topZ } from "./canvasLayers.js";
import { lineText } from "./model.js";

/** All canvas elements of a page, in document order (all canvas blocks, as StagePage draws them). */
export function canvasElements(doc: PageDocument): CanvasElement[] {
  return doc.blocks.flatMap((b) => (b.type === "canvas" ? b.elements : []));
}

/**
 * `doc` with its canvas elements replaced by `elements`: one canvas block at the position of the
 * first canvas block (appended if there was none); other blocks are kept unchanged.
 */
export function withCanvasElements(doc: PageDocument, elements: CanvasElement[]): PageDocument {
  const blocks: Block[] = [];
  let placed = false;
  for (const b of doc.blocks) {
    if (b.type !== "canvas") blocks.push(b);
    else if (!placed) {
      blocks.push({ type: "canvas", elements });
      placed = true;
    }
  }
  if (!placed) blocks.push({ type: "canvas", elements });
  return { schema: doc.schema, blocks };
}

export const rectOf = (el: CanvasElement): Rect => ({ x: el.x, y: el.y, w: el.w, h: el.h });

export const withRect = (el: CanvasElement, r: Rect): CanvasElement => ({
  ...el,
  x: r.x,
  y: r.y,
  w: r.w,
  h: r.h,
});

/** Valid, sorted, unique indexes into `elements`. */
export function cleanSelection(selection: readonly number[], count: number): number[] {
  return [...new Set(selection)]
    .filter((i) => Number.isInteger(i) && i >= 0 && i < count)
    .sort((a, b) => a - b);
}

/** Moves the selected elements together by (dx, dy), kept inside the canvas. */
export function moveElements(
  elements: readonly CanvasElement[],
  selection: readonly number[],
  dx: number,
  dy: number,
  canvas: Size,
): CanvasElement[] {
  const sel = cleanSelection(selection, elements.length);
  const moved = moveRects(
    sel.map((i) => rectOf(elements[i] as CanvasElement)),
    dx,
    dy,
    canvas,
  );
  const out = [...elements];
  sel.forEach((i, k) => (out[i] = withRect(elements[i] as CanvasElement, moved[k] as Rect)));
  return out;
}

/** Elements without the selected ones. */
export function removeElements(
  elements: readonly CanvasElement[],
  selection: readonly number[],
): CanvasElement[] {
  const sel = new Set(cleanSelection(selection, elements.length));
  return elements.filter((_, i) => !sel.has(i));
}

/**
 * Appends `added` in front of all existing elements (their relative stacking order kept),
 * clamped into the canvas. Returns the new elements and the indexes of the added ones.
 */
export function insertElements(
  elements: readonly CanvasElement[],
  added: readonly CanvasElement[],
  canvas: Size,
): { elements: CanvasElement[]; selection: number[] } {
  const base = topZ(elements);
  const order = stackOrder(added);
  const z = new Array<number>(added.length);
  order.forEach((i, k) => (z[i] = base + k));
  const placed = added.map((el, i) => ({
    ...withRect(el, clampRect(rectOf(el), canvas)),
    z: z[i] as number,
  }));
  return {
    elements: [...elements, ...placed],
    selection: placed.map((_, k) => elements.length + k),
  };
}

/** Copies of the selected elements, offset by (offset, offset), placed in front. */
export function duplicateElements(
  elements: readonly CanvasElement[],
  selection: readonly number[],
  offset: number,
  canvas: Size,
): { elements: CanvasElement[]; selection: number[] } {
  const sel = cleanSelection(selection, elements.length);
  const copies = sel.map((i) => offsetElement(elements[i] as CanvasElement, offset));
  return insertElements(elements, copies, canvas);
}

/** A deep copy of `el` moved by (offset, offset) (not clamped). */
export function offsetElement(el: CanvasElement, offset: number): CanvasElement {
  const copy = structuredClone(el);
  return { ...copy, x: el.x + offset, y: el.y + offset };
}

/** Replaces the lines of the text box at `index` (other elements unchanged). */
export function withTextBoxLines(
  elements: readonly CanvasElement[],
  index: number,
  lines: Line[],
): CanvasElement[] {
  return elements.map((el, i) =>
    i === index && el.kind.type === "text_box" ? { ...el, kind: { type: "text_box", lines } } : el,
  );
}

/** A new empty text box of `size`, centred, in front of `elements`. */
export function newTextBox(size: Size, canvas: Size): CanvasElement {
  const r = centredRect(size.width, size.height, canvas);
  return { ...r, z: 0, kind: { type: "text_box", lines: [] } };
}

/** A text box holding `text` (one line per line break, blank lines kept), centred. */
export function textBoxFromText(text: string, size: Size, canvas: Size): CanvasElement {
  const lines: Line[] = text
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((t) => ({ spans: t ? [{ text: t, voice: null, bold: false }] : [], chords: [] }));
  return { ...newTextBox(size, canvas), kind: { type: "text_box", lines } };
}

/**
 * A new image element at its natural pixel size (1 image px = 1 canvas px), centred; scaled
 * down at its aspect ratio only when larger than the canvas, never up (owner, 2026-12-11).
 */
export function newImage(asset: AssetHash, pixelSize: Size, canvas: Size): CanvasElement {
  return { ...naturalCentred(pixelSize, canvas), z: 0, kind: { type: "image", asset } };
}

/** Size of an A4 portrait page in PDF points (default aspect for a new PDF view). */
export const A4_POINTS: Size = { width: 595, height: 842 };

export interface NewPdfView {
  asset: AssetHash;
  /** 1-based PDF page number. */
  page: number;
  /** Page size in any unit (points, px), for the aspect ratio; default A4 portrait. */
  pageSize?: Size | undefined;
  /** Default "page" (whole page visible). */
  fit?: PdfFit | undefined;
}

/** A new PDF view of one page, fitted into the canvas at the page's aspect ratio, centred. */
export function newPdfView(v: NewPdfView, canvas: Size): CanvasElement {
  return {
    ...fitCentred(v.pageSize ?? A4_POINTS, canvas),
    z: 0,
    kind: {
      type: "pdf_view",
      asset: v.asset,
      pdf_pages: [Math.max(1, Math.trunc(v.page))],
      fit: v.fit ?? "page",
      rotation: 0,
      zoom_percent: 100,
    },
  };
}

/** First non-empty line of a text box (for labels), trimmed and shortened to `max` characters. */
export function textBoxSummary(el: CanvasElement, max = 40): string {
  if (el.kind.type !== "text_box") return "";
  const first = el.kind.lines.map(lineText).find((t) => t.trim() !== "") ?? "";
  const chars = Array.from(first.trim()); // code points: never split a surrogate pair
  return chars.length > max ? `${chars.slice(0, max - 1).join("")}…` : chars.join("");
}
