// Pure layout math of a PDF view element (ADR-0007 `pdf_view`: fit, rotation, zoom). All
// lengths are canvas px (CSS px of the unscaled design canvas) unless named "device".
//
// Placement rule (M2.9b; zoom anchor of fit width: owner decision 2026-12-01, M2.9c):
// - fit "page": the whole page fits the box; centred horizontally and vertically.
// - fit "width": the page width fills the box; top-aligned (a tall page is cut at the bottom,
//   like a PDF reader at "fit width" scrolled to the top).
// - zoom scales the fitted size around an anchor; whatever leaves the box is clipped:
//   - fit "page", any zoom: around the centre (a zoomed page is cut on all sides).
//   - fit "width", zoom <= 100 %: top centre (the narrower page is centred horizontally).
//   - fit "width", zoom > 100 %: **top left** – the page's left edge stays at the box's left edge,
//     so line starts are visible; the overflow is cut on the right and at the bottom.
//   Rotation does not change this: the anchor applies to the rotated page.
// The content origin is rounded to whole canvas px, so at stage scale 1 / DPR 1 the page bitmap
// sits on the device pixel grid (crisp, deterministic).
//
// Only the visible part of the page is rasterized: the canvas covers `visible` (content ∩ box) at
// the real output resolution (`outputScale` = stage scale × devicePixelRatio), so a 400 % zoom
// never allocates a huge canvas. `offsetX/offsetY` shift the pdf.js viewport (device px) so the
// visible part lands at the canvas origin.
import type { PdfFit, Rotation } from "@cs/contracts";

export const MIN_ZOOM_PERCENT = 25;
export const MAX_ZOOM_PERCENT = 400;
/**
 * Upper bound of the canvas backing store (device px). Above it the output scale is reduced
 * (slightly softer, never a failed allocation). 1500×1080 at DPR 2 is 6.5 M px.
 */
export const MAX_CANVAS_PIXELS = 16_777_216;

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface PdfLayoutInput {
  /** Page size in PDF units at scale 1 without any rotation (pdf.js `getViewport({scale: 1, rotation: 0})`). */
  pageWidth: number;
  pageHeight: number;
  /** Effective clockwise rotation: the page's own /Rotate plus the view's rotation, mod 360. */
  rotation: Rotation;
  fit: PdfFit;
  zoomPercent: number;
  /** Element box (canvas px). */
  boxWidth: number;
  boxHeight: number;
  /** Device px per canvas px (stage scale × devicePixelRatio). */
  outputScale: number;
}

export interface PdfLayout {
  rotation: Rotation;
  /** Canvas px per PDF unit. */
  scale: number;
  /** The whole (rotated, scaled) page relative to the box (canvas px; may exceed the box). */
  content: Rect;
  /** The part of `content` inside the box, whole canvas px; `null` = nothing visible. */
  visible: Rect | null;
  /** Device px per canvas px actually used (≤ the requested output scale, MAX_CANVAS_PIXELS). */
  outputScale: number;
  /** Canvas backing store (device px); 0 when nothing is visible. */
  canvasWidth: number;
  canvasHeight: number;
  /** pdf.js viewport parameters: scale (device px per PDF unit) and offset (device px). */
  viewportScale: number;
  offsetX: number;
  offsetY: number;
}

/** Clamps a zoom value to the domain range (25–400 %); non-finite values count as 100 %. */
export function clampZoom(percent: number): number {
  if (!Number.isFinite(percent)) return 100;
  return Math.min(MAX_ZOOM_PERCENT, Math.max(MIN_ZOOM_PERCENT, percent));
}

/** Normalizes any multiple of 90° (also negative) to 0/90/180/270; other values → 0. */
export function normalizeRotation(deg: number): Rotation {
  const r = (((Math.round(deg / 90) * 90) % 360) + 360) % 360;
  return r === 90 || r === 180 || r === 270 ? r : 0;
}

export function pdfLayout(i: PdfLayoutInput): PdfLayout {
  const rotation = normalizeRotation(i.rotation);
  const quarter = rotation === 90 || rotation === 270;
  const pw = quarter ? i.pageHeight : i.pageWidth;
  const ph = quarter ? i.pageWidth : i.pageHeight;
  const empty = (scale: number, content: Rect): PdfLayout => ({
    rotation,
    scale,
    content,
    visible: null,
    outputScale: 0,
    canvasWidth: 0,
    canvasHeight: 0,
    viewportScale: 0,
    offsetX: 0,
    offsetY: 0,
  });
  if (!(pw > 0 && ph > 0 && i.boxWidth > 0 && i.boxHeight > 0)) {
    return empty(0, { x: 0, y: 0, w: 0, h: 0 });
  }

  const fitScale =
    i.fit === "width" ? i.boxWidth / pw : Math.min(i.boxWidth / pw, i.boxHeight / ph);
  const zoom = clampZoom(i.zoomPercent);
  const scale = (fitScale * zoom) / 100;
  const w = pw * scale;
  const h = ph * scale;
  const zoomedWidth = i.fit === "width" && zoom > 100;
  const x = zoomedWidth ? 0 : Math.round((i.boxWidth - w) / 2);
  const y = i.fit === "page" ? Math.round((i.boxHeight - h) / 2) : 0;
  const content = { x, y, w, h };

  const x0 = Math.max(0, x);
  const y0 = Math.max(0, y);
  const x1 = Math.min(i.boxWidth, Math.ceil(x + w));
  const y1 = Math.min(i.boxHeight, Math.ceil(y + h));
  if (x1 <= x0 || y1 <= y0) return empty(scale, content);
  const visible = { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };

  let os = i.outputScale > 0 && Number.isFinite(i.outputScale) ? i.outputScale : 1;
  const area = visible.w * visible.h * os * os;
  if (area > MAX_CANVAS_PIXELS) os *= Math.sqrt(MAX_CANVAS_PIXELS / area);
  return {
    rotation,
    scale,
    content,
    visible,
    outputScale: os,
    canvasWidth: Math.max(1, Math.round(visible.w * os)),
    canvasHeight: Math.max(1, Math.round(visible.h * os)),
    viewportScale: scale * os,
    offsetX: (x - x0) * os,
    offsetY: (y - y0) * os,
  };
}
