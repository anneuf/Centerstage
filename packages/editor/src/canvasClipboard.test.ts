import { describe, expect, it } from "vitest";
import type { CanvasElement } from "@cs/contracts";
import {
  CANVAS_CLIPBOARD_FORMAT,
  canvasClipJson,
  canvasClipText,
  parseCanvasClip,
  pasteSource,
  type CanvasMemoryClip,
} from "./canvasClipboard.js";

const HASH = "0f".repeat(32);
const text: CanvasElement = {
  x: 10,
  y: 20,
  w: 300,
  h: 100,
  z: 1,
  kind: {
    type: "text_box",
    lines: [
      {
        spans: [
          { text: "Paper ", voice: "voice-2", bold: false },
          { text: "boats", voice: null, bold: true },
        ],
        chords: [{ at: 0, symbol: "Dm" }],
      },
      { spans: [], chords: [] },
      { spans: [{ text: "drift", voice: null, bold: false }], chords: [] },
    ],
  },
};
const image: CanvasElement = {
  x: 0,
  y: 0,
  w: 50,
  h: 40,
  z: -3,
  kind: { type: "image", asset: HASH },
};
const pdf: CanvasElement = {
  x: 5,
  y: 5,
  w: 500,
  h: 700,
  z: 2,
  kind: {
    type: "pdf_view",
    asset: HASH,
    pdf_pages: [1, 2],
    fit: "width",
    rotation: 90,
    zoom_percent: 150,
  },
};

describe("canvas clipboard", () => {
  it("round-trips every element kind through the private JSON", () => {
    const json = canvasClipJson([text, image, pdf]);
    expect(parseCanvasClip(json)).toEqual({
      format: CANVAS_CLIPBOARD_FORMAT,
      elements: [text, image, pdf],
    });
  });

  it("other programs get only the text box text (no chords, no styles, no HTML)", () => {
    expect(canvasClipText([text, image, { ...text, kind: { type: "text_box", lines: [] } }])).toBe(
      "Paper boats\n\ndrift\n\n",
    );
    expect(canvasClipText([image])).toBe("");
  });

  it("rejects anything that is not a well-formed element list", () => {
    const bad = (mutate: (e: Record<string, unknown>) => void, base: CanvasElement = text) => {
      const e = structuredClone(base) as unknown as Record<string, unknown>;
      mutate(e);
      return parseCanvasClip(JSON.stringify({ format: CANVAS_CLIPBOARD_FORMAT, elements: [e] }));
    };
    expect(parseCanvasClip("")).toBeNull();
    expect(parseCanvasClip("<b>html</b>")).toBeNull();
    expect(parseCanvasClip(JSON.stringify({ format: "other", elements: [text] }))).toBeNull();
    expect(
      parseCanvasClip(JSON.stringify({ format: CANVAS_CLIPBOARD_FORMAT, elements: [] })),
    ).toBeNull();
    expect(bad((e) => (e["x"] = -1))).toBeNull();
    expect(bad((e) => (e["w"] = 0))).toBeNull();
    expect(bad((e) => (e["h"] = 1.5))).toBeNull();
    expect(bad((e) => (e["z"] = "1"))).toBeNull();
    expect(bad((e) => (e["kind"] = { type: "html", html: "<b>x</b>" }))).toBeNull();
    expect(bad((e) => (e["kind"] = { type: "image", asset: "../etc/passwd" }), image)).toBeNull();
    expect(
      bad((e) => ((e["kind"] as Record<string, unknown>)["zoom_percent"] = 401), pdf),
    ).toBeNull();
    expect(bad((e) => ((e["kind"] as Record<string, unknown>)["pdf_pages"] = []), pdf)).toBeNull();
    expect(bad((e) => ((e["kind"] as Record<string, unknown>)["rotation"] = 45), pdf)).toBeNull();
    expect(bad((e) => ((e["kind"] as Record<string, unknown>)["fit"] = "cover"), pdf)).toBeNull();
    // text box lines follow the stored-page rules (here: a chord past the line end)
    expect(
      bad((e) => {
        const k = e["kind"] as { lines: { chords: { at: number; symbol: string }[] }[] };
        (k.lines[0] as { chords: { at: number; symbol: string }[] }).chords = [
          { at: 99, symbol: "C" },
        ];
      }),
    ).toBeNull();
    expect(parseCanvasClip(`{"format":"${CANVAS_CLIPBOARD_FORMAT}","elements":[`)).toBeNull();
  });

  it("paste prefers the private type, then the matching in-memory copy, then plain text", () => {
    const json = canvasClipJson([image]);
    const memory: CanvasMemoryClip = { elements: [image], text: "", json, offset: 20 };
    expect(pasteSource(json, "", memory)).toEqual({
      kind: "elements",
      elements: [image],
      fromMemory: true,
    });
    expect(pasteSource(canvasClipJson([pdf]), "", memory)).toEqual({
      kind: "elements",
      elements: [pdf],
      fromMemory: false,
    });
    // private type dropped by the platform: the memory copy if the text is the same
    const m2: CanvasMemoryClip = { ...memory, elements: [text], text: "Paper boats\n\ndrift" };
    expect(pasteSource("", "Paper boats\r\n\r\ndrift", m2)).toMatchObject({
      kind: "elements",
      fromMemory: true,
    });
    // other text: a new text box from plain text
    expect(pasteSource("", "Hello\nworld", m2)).toEqual({ kind: "text", text: "Hello\nworld" });
    // keyboard paste without clipboard data: the memory copy
    expect(pasteSource("", "", memory)).toMatchObject({ kind: "elements", fromMemory: true });
    expect(pasteSource("", "  \n ", null)).toBeNull();
    expect(pasteSource("", "", null)).toBeNull();
  });
});
