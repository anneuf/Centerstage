// Clipboard of <CanvasEditor> (pure parts). Copy writes the elements as JSON under a private
// type (never `text/html`) and, for other programs, only the text of the copied text boxes
// (owner decision 2026-12-07: other programs get plain text). An in-memory copy is kept as well,
// because platforms may drop private types or not fire clipboard events on non-editable content.
// Paste prefers the private type, then the in-memory copy if the plain text still matches it;
// other plain text becomes a new text box (never HTML, never formatting from other programs).
import type { CanvasElement, ElementKind, PdfFit, Rotation } from "@cs/contracts";
import { parseLinesValue } from "./clipboard.js";
import { lineText } from "./model.js";

/** Private clipboard type of canvas elements. */
export const CANVAS_CLIPBOARD_MIME = "application/x-centerstage-canvas+json";
export const CANVAS_CLIPBOARD_FORMAT = "cs.canvas-elements/1";
/** Pasted JSON larger than this is ignored (same as the desktop's 1 MiB document limit). */
export const CANVAS_CLIPBOARD_MAX_CHARS = 1024 * 1024;

export interface CanvasClip {
  format: typeof CANVAS_CLIPBOARD_FORMAT;
  elements: CanvasElement[];
}

export function canvasClipJson(elements: readonly CanvasElement[]): string {
  const clip: CanvasClip = {
    format: CANVAS_CLIPBOARD_FORMAT,
    elements: structuredClone([...elements]),
  };
  return JSON.stringify(clip);
}

/** Text for other programs: the lines of the text boxes; boxes separated by a blank line. */
export function canvasClipText(elements: readonly CanvasElement[]): string {
  return elements
    .flatMap((el) => (el.kind.type === "text_box" ? [el.kind.lines.map(lineText).join("\n")] : []))
    .join("\n\n");
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;
const isUint = (v: unknown): v is number =>
  typeof v === "number" && Number.isInteger(v) && v >= 0 && v <= 0xffff_ffff;
const ASSET_HASH = /^[0-9a-f]{64}$/;
const ROTATIONS: readonly number[] = [0, 90, 180, 270];

function parseKind(v: unknown): ElementKind | null {
  if (!isObj(v)) return null;
  switch (v["type"]) {
    case "text_box": {
      const lines = parseLinesValue(v["lines"]);
      return lines ? { type: "text_box", lines } : null;
    }
    case "image": {
      const asset = v["asset"];
      return typeof asset === "string" && ASSET_HASH.test(asset) ? { type: "image", asset } : null;
    }
    case "pdf_view": {
      const { asset, fit, pdf_pages: pages, rotation, zoom_percent: zoom } = v;
      if (typeof asset !== "string" || !ASSET_HASH.test(asset)) return null;
      if (fit !== "width" && fit !== "page") return null;
      if (!Array.isArray(pages) || pages.length === 0) return null;
      if (!pages.every((p) => isUint(p) && p >= 1)) return null;
      if (typeof rotation !== "number" || !ROTATIONS.includes(rotation)) return null;
      if (!isUint(zoom) || zoom < 25 || zoom > 400) return null;
      return {
        type: "pdf_view",
        asset,
        fit: fit satisfies PdfFit,
        pdf_pages: [...(pages as number[])],
        rotation: rotation as Rotation,
        zoom_percent: zoom,
      };
    }
    default:
      return null;
  }
}

/**
 * Parses the private clipboard type. Null for anything that is not a well-formed element list
 * (structure as cs-domain `CanvasElement`: u32 geometry, size > 0, i32 z, known kinds, valid
 * lines, asset hashes and PDF view fields). The clipboard is never trusted further than that.
 */
export function parseCanvasClip(json: string): CanvasClip | null {
  if (!json || json.length > CANVAS_CLIPBOARD_MAX_CHARS) return null;
  let v: unknown;
  try {
    v = JSON.parse(json);
  } catch {
    return null;
  }
  if (!isObj(v) || v["format"] !== CANVAS_CLIPBOARD_FORMAT || !Array.isArray(v["elements"]))
    return null;
  const elements: CanvasElement[] = [];
  for (const e of v["elements"] as unknown[]) {
    if (!isObj(e)) return null;
    const { x, y, w, h, z } = e;
    if (!isUint(x) || !isUint(y) || !isUint(w) || !isUint(h) || w === 0 || h === 0) return null;
    if (typeof z !== "number" || !Number.isInteger(z) || Math.abs(z) > 0x7fff_ffff) return null;
    const kind = parseKind(e["kind"]);
    if (!kind) return null;
    elements.push({ x, y, w, h, z, kind });
  }
  return elements.length > 0 ? { format: CANVAS_CLIPBOARD_FORMAT, elements } : null;
}

/** The in-memory copy: elements, the plain text written with them and the next paste offset. */
export interface CanvasMemoryClip {
  elements: CanvasElement[];
  text: string;
  json: string;
  /** Offset (canvas px, both axes) of the next paste; grows by one grid step per paste. */
  offset: number;
}

const normalizeBreaks = (t: string) => t.replace(/\r\n?/g, "\n");

export type PasteSource =
  | { kind: "elements"; elements: CanvasElement[]; fromMemory: boolean }
  | { kind: "text"; text: string };

/**
 * What to paste for clipboard data (`privateData` = the private type, `plainText` =
 * `text/plain`; both "" when missing) and the in-memory copy. Null = nothing to paste.
 */
export function pasteSource(
  privateData: string,
  plainText: string,
  memory: CanvasMemoryClip | null,
): PasteSource | null {
  const parsed = parseCanvasClip(privateData);
  if (parsed) {
    const same = memory !== null && memory.json === privateData;
    return { kind: "elements", elements: parsed.elements, fromMemory: same };
  }
  const text = normalizeBreaks(plainText);
  if (memory && (text === "" || text === normalizeBreaks(memory.text)))
    return { kind: "elements", elements: structuredClone(memory.elements), fromMemory: true };
  if (text.trim() !== "") return { kind: "text", text };
  return null;
}
