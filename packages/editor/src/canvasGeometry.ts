// Pure geometry of canvas elements (ADR-0013 `canvas` blocks). All values are integer canvas px
// (cs-domain `CanvasElement` x/y/w/h are u32); every function here returns rounded rectangles
// that lie inside the canvas and are at least `min` px wide and high.

/** An element's box on the canvas, in canvas px. */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Canvas size in canvas px (same shape as `CanvasSize` of `@cs/contracts`). */
export interface Size {
  width: number;
  height: number;
}

/** Smallest element width and height the editor produces (canvas px). */
export const MIN_ELEMENT_PX = 8;

/** Resize handles: four corners and four edges. */
export type Handle = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";
export const HANDLES: readonly Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

const clamp = (v: number, lo: number, hi: number): number => Math.min(Math.max(v, lo), hi);

/**
 * `r` rounded to whole px, at least `min` × `min` (or the canvas size if that is smaller), at
 * most the canvas size, and moved (not shrunk) into the canvas when it sticks out.
 */
export function clampRect(r: Rect, canvas: Size, min = MIN_ELEMENT_PX): Rect {
  const w = clamp(Math.round(r.w), Math.min(min, canvas.width), canvas.width);
  const h = clamp(Math.round(r.h), Math.min(min, canvas.height), canvas.height);
  return {
    x: clamp(Math.round(r.x), 0, canvas.width - w),
    y: clamp(Math.round(r.y), 0, canvas.height - h),
    w,
    h,
  };
}

/** Bounding box of rectangles; null for none. */
export function boundsOf(rects: readonly Rect[]): Rect | null {
  if (rects.length === 0) return null;
  let left = Infinity;
  let top = Infinity;
  let right = -Infinity;
  let bottom = -Infinity;
  for (const r of rects) {
    left = Math.min(left, r.x);
    top = Math.min(top, r.y);
    right = Math.max(right, r.x + r.w);
    bottom = Math.max(bottom, r.y + r.h);
  }
  return { x: left, y: top, w: right - left, h: bottom - top };
}

/**
 * The move (dx, dy), rounded, limited so that `box` stays inside the canvas. A box that already
 * sticks out is pulled back in; a box larger than the canvas keeps its left/top edge at 0.
 */
export function clampDelta(
  box: Rect,
  dx: number,
  dy: number,
  canvas: Size,
): { dx: number; dy: number } {
  const limit = (d: number, pos: number, size: number, total: number) => {
    const lo = -pos;
    const hi = Math.max(lo, total - (pos + size));
    return clamp(Math.round(d), lo, hi);
  };
  return {
    dx: limit(dx, box.x, box.w, canvas.width),
    dy: limit(dy, box.y, box.h, canvas.height),
  };
}

/** Moves rectangles together by (dx, dy); the group stays inside the canvas (see clampDelta). */
export function moveRects(rects: readonly Rect[], dx: number, dy: number, canvas: Size): Rect[] {
  const box = boundsOf(rects);
  if (!box) return [];
  const d = clampDelta(box, dx, dy, canvas);
  return rects.map((r) => clampRect({ ...r, x: r.x + d.dx, y: r.y + d.dy }, canvas));
}

export interface ResizeOptions {
  canvas: Size;
  /** Keep the width/height ratio of `start`. */
  keepAspect?: boolean | undefined;
  min?: number | undefined;
}

const isWest = (h: Handle) => h === "w" || h === "nw" || h === "sw";
const isEast = (h: Handle) => h === "e" || h === "ne" || h === "se";
const isNorth = (h: Handle) => h === "n" || h === "ne" || h === "nw";
const isSouth = (h: Handle) => h === "s" || h === "se" || h === "sw";

/** The edges a handle moves: `x` is "left" | "right" | null, `y` is "top" | "bottom" | null. */
export function movingEdges(handle: Handle): {
  x: "left" | "right" | null;
  y: "top" | "bottom" | null;
} {
  return {
    x: isWest(handle) ? "left" : isEast(handle) ? "right" : null,
    y: isNorth(handle) ? "top" : isSouth(handle) ? "bottom" : null,
  };
}

/**
 * `start` resized by dragging `handle` by (dx, dy) canvas px. The opposite edge (or corner) stays
 * put; the result is at least `min` px, inside the canvas and rounded. With `keepAspect` the
 * ratio of `start` is kept: corners follow the dimension that changed more, edge handles keep the
 * box centred on the other axis.
 */
export function resizeRect(
  start: Rect,
  handle: Handle,
  dx: number,
  dy: number,
  { canvas, keepAspect = false, min = MIN_ELEMENT_PX }: ResizeOptions,
): Rect {
  const cw = canvas.width;
  const ch = canvas.height;
  let left = start.x;
  let right = start.x + start.w;
  let top = start.y;
  let bottom = start.y + start.h;
  const west = isWest(handle);
  const east = isEast(handle);
  const north = isNorth(handle);
  const south = isSouth(handle);
  if (west) left = clamp(left + dx, 0, right - min);
  if (east) right = clamp(right + dx, left + min, cw);
  if (north) top = clamp(top + dy, 0, bottom - min);
  if (south) bottom = clamp(bottom + dy, top + min, ch);
  if (!keepAspect || start.w <= 0 || start.h <= 0) {
    return clampRect({ x: left, y: top, w: right - left, h: bottom - top }, canvas, min);
  }

  const ratio = start.w / start.h;
  let w = right - left;
  let h = bottom - top;
  const horizontal = west || east;
  const vertical = north || south;
  if (horizontal && !vertical) h = w / ratio;
  else if (vertical && !horizontal) w = h * ratio;
  else if (Math.abs(w - start.w) / start.w >= Math.abs(h - start.h) / start.h) h = w / ratio;
  else w = h * ratio;

  // Room from the fixed edge to the canvas border (the whole canvas on a centred axis).
  const anchorX = west ? start.x + start.w : start.x;
  const anchorY = north ? start.y + start.h : start.y;
  const roomW = horizontal ? (west ? anchorX : cw - anchorX) : cw;
  const roomH = vertical ? (north ? anchorY : ch - anchorY) : ch;
  const shrink = Math.min(1, roomW / w, roomH / h);
  w *= shrink;
  h *= shrink;
  const grow = Math.max(1, min / w, min / h);
  w = Math.round(w * grow);
  h = Math.round(h * grow);

  const x = horizontal ? (west ? anchorX - w : anchorX) : start.x + start.w / 2 - w / 2;
  const y = vertical ? (north ? anchorY - h : anchorY) : start.y + start.h / 2 - h / 2;
  return clampRect({ x, y, w, h }, canvas, min);
}

/** A `width`×`height` box centred on the canvas (clamped). */
export function centredRect(width: number, height: number, canvas: Size): Rect {
  return clampRect(
    {
      x: Math.round((canvas.width - Math.round(width)) / 2),
      y: Math.round((canvas.height - Math.round(height)) / 2),
      w: width,
      h: height,
    },
    canvas,
  );
}

/**
 * The largest box with the aspect ratio `content.width : content.height` that fits the canvas,
 * centred (used for new PDF views). Degenerate sizes give the whole canvas.
 */
export function fitCentred(content: Size, canvas: Size): Rect {
  if (!(content.width > 0) || !(content.height > 0))
    return centredRect(canvas.width, canvas.height, canvas);
  const s = Math.min(canvas.width / content.width, canvas.height / content.height);
  return centredRect(content.width * s, content.height * s, canvas);
}

/**
 * `content` at its natural size (1 content px = 1 canvas px), centred (used for new images, owner
 * 2026-12-11). Larger than the canvas: scaled down to fit at its aspect ratio; never scaled up,
 * except that a side below `min` grows to `min` at the aspect ratio (extreme ratios whose long
 * side would then exceed the canvas are clamped and lose the ratio). Degenerate sizes give the
 * whole canvas, as `fitCentred`.
 */
export function naturalCentred(content: Size, canvas: Size, min = MIN_ELEMENT_PX): Rect {
  if (!(content.width > 0) || !(content.height > 0))
    return centredRect(canvas.width, canvas.height, canvas);
  let s = Math.min(1, canvas.width / content.width, canvas.height / content.height);
  if (Math.min(content.width, content.height) * s < min)
    s = min / Math.min(content.width, content.height);
  return centredRect(content.width * s, content.height * s, canvas);
}

export const sameRect = (a: Rect, b: Rect): boolean =>
  a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;
