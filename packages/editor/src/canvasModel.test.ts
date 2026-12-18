import { describe, expect, it } from "vitest";
import type { CanvasElement, PageDocument } from "@cs/contracts";
import {
  canvasElements,
  cleanSelection,
  duplicateElements,
  insertElements,
  moveElements,
  newImage,
  newPdfView,
  newTextBox,
  removeElements,
  textBoxFromText,
  textBoxSummary,
  withCanvasElements,
  withTextBoxLines,
} from "./canvasModel.js";

const canvas = { width: 1500, height: 1080 };
const HASH = "ab".repeat(32);
const box = (x: number, y: number, z = 0, text = ""): CanvasElement => ({
  x,
  y,
  w: 100,
  h: 50,
  z,
  kind: {
    type: "text_box",
    lines: text ? [{ spans: [{ text, voice: null, bold: false }], chords: [] }] : [],
  },
});
const img = (x: number, y: number, z = 0): CanvasElement => ({
  x,
  y,
  w: 200,
  h: 100,
  z,
  kind: { type: "image", asset: HASH },
});

describe("document <-> elements", () => {
  it("reads all canvas blocks and writes one canvas block at the first one's position", () => {
    const doc: PageDocument = {
      schema: "cs.page/1",
      blocks: [
        { type: "canvas", elements: [box(0, 0)] },
        { type: "lyrics", lines: [] },
        { type: "canvas", elements: [img(5, 5)] },
      ],
    };
    expect(canvasElements(doc)).toEqual([box(0, 0), img(5, 5)]);
    expect(withCanvasElements(doc, [img(1, 1)])).toEqual({
      schema: "cs.page/1",
      blocks: [
        { type: "canvas", elements: [img(1, 1)] },
        { type: "lyrics", lines: [] },
      ],
    });
  });

  it("appends a canvas block to a page without one", () => {
    const doc: PageDocument = { schema: "cs.page/1", blocks: [] };
    expect(canvasElements(doc)).toEqual([]);
    expect(withCanvasElements(doc, [box(0, 0)]).blocks).toEqual([
      { type: "canvas", elements: [box(0, 0)] },
    ]);
  });
});

describe("element operations", () => {
  it("cleanSelection drops invalid indexes, sorts and dedups", () => {
    expect(cleanSelection([3, 1, 1, -1, 9, 0.5], 4)).toEqual([1, 3]);
  });

  it("moves the selection only, as a group inside the canvas", () => {
    const els = [box(0, 0), box(1350, 0), box(500, 500)];
    const out = moveElements(els, [0, 1], 200, 10, canvas);
    expect(out.map((e) => [e.x, e.y])).toEqual([
      [50, 10],
      [1400, 10],
      [500, 500],
    ]);
    expect(out[2]).toBe(els[2]);
  });

  it("removes the selection", () => {
    const els = [box(0, 0), img(1, 1), box(2, 2)];
    expect(removeElements(els, [0, 2])).toEqual([img(1, 1)]);
  });

  it("inserts in front of everything, keeping the relative order, clamped", () => {
    const els = [box(0, 0, 5), img(0, 0, -2)];
    const r = insertElements(els, [img(1450, 10, 3), box(10, 10, 1)], canvas);
    expect(r.selection).toEqual([2, 3]);
    expect(r.elements[2]).toMatchObject({ x: 1300, y: 10, z: 7 });
    expect(r.elements[3]).toMatchObject({ x: 10, y: 10, z: 6 });
  });

  it("duplicates with an offset, deep copies, on top", () => {
    const els = [box(100, 100, 0, "hi"), img(0, 0, 1)];
    const r = duplicateElements(els, [0], 20, canvas);
    expect(r.selection).toEqual([2]);
    const copy = r.elements[2] as CanvasElement;
    expect(copy).toMatchObject({ x: 120, y: 120, z: 2 });
    expect(copy.kind).toEqual(els[0]?.kind);
    expect(copy.kind).not.toBe(els[0]?.kind);
    // at the border the copy is clamped inside
    const edge = duplicateElements([box(1400, 1030)], [0], 20, canvas);
    expect(edge.elements[1]).toMatchObject({ x: 1400, y: 1030 });
  });

  it("replaces a text box's lines only", () => {
    const els = [box(0, 0), img(0, 0)];
    const lines = [{ spans: [{ text: "x", voice: null, bold: true }], chords: [] }];
    const out = withTextBoxLines(els, 0, lines);
    expect(out[0]?.kind).toEqual({ type: "text_box", lines });
    expect(withTextBoxLines(els, 1, lines)[1]).toBe(els[1]);
  });
});

describe("new elements", () => {
  it("text box: empty, centred", () => {
    expect(newTextBox({ width: 600, height: 173 }, canvas)).toEqual({
      x: 450,
      y: 454,
      w: 600,
      h: 173,
      z: 0,
      kind: { type: "text_box", lines: [] },
    });
  });

  it("text box from plain text keeps blank lines", () => {
    const el = textBoxFromText("one\r\n\r\ntwo", { width: 600, height: 100 }, canvas);
    expect(el.kind).toEqual({
      type: "text_box",
      lines: [
        { spans: [{ text: "one", voice: null, bold: false }], chords: [] },
        { spans: [], chords: [] },
        { spans: [{ text: "two", voice: null, bold: false }], chords: [] },
      ],
    });
  });

  it("image: natural pixel size, centred, never scaled up", () => {
    expect(newImage(HASH, { width: 400, height: 200 }, canvas)).toEqual({
      x: 550,
      y: 440,
      w: 400,
      h: 200,
      z: 0,
      kind: { type: "image", asset: HASH },
    });
  });

  it("image: larger than the canvas, scaled down at its aspect ratio (wide and tall)", () => {
    expect(newImage(HASH, { width: 3000, height: 1200 }, canvas)).toMatchObject({
      x: 0,
      y: 240,
      w: 1500,
      h: 600,
    });
    expect(newImage(HASH, { width: 800, height: 2160 }, canvas)).toMatchObject({
      x: 550,
      y: 0,
      w: 400,
      h: 1080,
    });
  });

  it("image: a tiny image gets the minimum size at its aspect ratio", () => {
    expect(newImage(HASH, { width: 2, height: 1 }, canvas)).toMatchObject({
      x: 742,
      y: 536,
      w: 16,
      h: 8,
    });
  });

  it("PDF view: one page, whole page, default A4 aspect", () => {
    expect(newPdfView({ asset: HASH, page: 3 }, canvas)).toEqual({
      x: 369,
      y: 0,
      w: 763,
      h: 1080,
      z: 0,
      kind: {
        type: "pdf_view",
        asset: HASH,
        pdf_pages: [3],
        fit: "page",
        rotation: 0,
        zoom_percent: 100,
      },
    });
    const landscape = newPdfView(
      { asset: HASH, page: 0, pageSize: { width: 842, height: 595 } },
      canvas,
    );
    expect(landscape).toMatchObject({ x: 0, w: 1500, h: 1060 });
    expect(landscape.kind).toMatchObject({ pdf_pages: [1] });
  });

  it("summary: first non-empty line, shortened without splitting characters", () => {
    expect(textBoxSummary(box(0, 0, 0, "  hello  "))).toBe("hello");
    expect(textBoxSummary(img(0, 0))).toBe("");
    const long = `${"\u{1F319}".repeat(50)}`;
    expect(Array.from(textBoxSummary(box(0, 0, 0, long), 5))).toEqual([
      "\u{1F319}",
      "\u{1F319}",
      "\u{1F319}",
      "\u{1F319}",
      "…",
    ]);
  });
});
