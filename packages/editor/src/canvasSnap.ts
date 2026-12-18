// Snapping of moved and resized canvas elements (pure). Targets: the canvas edges and centre,
// the edges and centres of the other elements (these show a guide line), and the grid (no guide;
// the grid itself can be shown). Element/canvas targets win over the grid when both are within
// the threshold, so alignment with other elements is never "stolen" by a nearby grid line.
import type { Rect, Size } from "./canvasGeometry.js";

/** Default grid step in canvas px. */
export const DEFAULT_GRID_PX = 20;
/** Snap distance in screen (CSS) px; divide by the display scale for canvas px. */
export const SNAP_SCREEN_PX = 6;

/** A guide line through the whole canvas: vertical (`x`) or horizontal (`y`) at `pos`. */
export interface Guide {
  axis: "x" | "y";
  pos: number;
}

/** Candidate positions per axis (canvas px). */
export interface SnapLines {
  x: number[];
  y: number[];
}

export interface SnapOptions {
  lines: SnapLines;
  /** Grid step in canvas px; null or ≤ 0 = no grid snapping. */
  grid: number | null;
  /** Maximum snap distance in canvas px. */
  threshold: number;
}

/** Canvas edges and centre plus the edges and centres of `others` (sorted, without duplicates). */
export function snapLines(canvas: Size, others: readonly Rect[]): SnapLines {
  const xs = new Set<number>([0, canvas.width / 2, canvas.width]);
  const ys = new Set<number>([0, canvas.height / 2, canvas.height]);
  for (const r of others) {
    xs.add(r.x)
      .add(r.x + r.w / 2)
      .add(r.x + r.w);
    ys.add(r.y)
      .add(r.y + r.h / 2)
      .add(r.y + r.h);
  }
  const sorted = (s: Set<number>) => [...s].sort((a, b) => a - b);
  return { x: sorted(xs), y: sorted(ys) };
}

interface Hit {
  /** Offset to add to the moving value(s). */
  offset: number;
  /** Target line, for a guide (null for the grid). */
  line: number | null;
}

/** Closest line to any of `values` within `threshold` (first value wins ties). */
function closestLine(
  values: readonly number[],
  lines: readonly number[],
  threshold: number,
): Hit | null {
  let best: Hit | null = null;
  for (const v of values) {
    for (const l of lines) {
      const d = l - v;
      if (Math.abs(d) <= threshold && (best === null || Math.abs(d) < Math.abs(best.offset)))
        best = { offset: d, line: l };
    }
  }
  return best;
}

/** Closest grid line to any of `values` within `threshold`. */
function closestGrid(
  values: readonly number[],
  grid: number | null,
  threshold: number,
): Hit | null {
  if (grid === null || !(grid > 0)) return null;
  let best: Hit | null = null;
  for (const v of values) {
    const d = Math.round(v / grid) * grid - v;
    if (Math.abs(d) <= threshold && (best === null || Math.abs(d) < Math.abs(best.offset)))
      best = { offset: d, line: null };
  }
  return best;
}

function snapAxis(
  edges: readonly number[],
  gridEdges: readonly number[],
  lines: readonly number[],
  opts: SnapOptions,
): Hit | null {
  return (
    closestLine(edges, lines, opts.threshold) ?? closestGrid(gridEdges, opts.grid, opts.threshold)
  );
}

/**
 * Snaps a move of `box` by (dx, dy) (raw canvas px, may be fractional). The box's left, centre
 * and right (top, centre, bottom) are tested against the lines; its left/right (top/bottom)
 * edges against the grid. Returns the rounded delta and guides for element/canvas snaps.
 */
export function snapMove(
  box: Rect,
  dx: number,
  dy: number,
  opts: SnapOptions,
): { dx: number; dy: number; guides: Guide[] } {
  const guides: Guide[] = [];
  const left = box.x + dx;
  const top = box.y + dy;
  const hx = snapAxis(
    [left, left + box.w / 2, left + box.w],
    [left, left + box.w],
    opts.lines.x,
    opts,
  );
  const hy = snapAxis([top, top + box.h / 2, top + box.h], [top, top + box.h], opts.lines.y, opts);
  if (hx?.line != null) guides.push({ axis: "x", pos: hx.line });
  if (hy?.line != null) guides.push({ axis: "y", pos: hy.line });
  return {
    dx: Math.round(dx + (hx?.offset ?? 0)),
    dy: Math.round(dy + (hy?.offset ?? 0)),
    guides,
  };
}

/**
 * Snaps one moving edge at `value` on `axis` (resizing). Returns the snapped value (rounded) and
 * a guide for element/canvas snaps.
 */
export function snapEdge(
  value: number,
  axis: "x" | "y",
  opts: SnapOptions,
): { value: number; guide: Guide | null } {
  const hit = snapAxis([value], [value], axis === "x" ? opts.lines.x : opts.lines.y, opts);
  return {
    value: Math.round(value + (hit?.offset ?? 0)),
    guide: hit?.line != null ? { axis, pos: hit.line } : null,
  };
}

/**
 * Guides for a final rectangle: element/canvas lines that its edges or centre lie on exactly
 * (within half a px, because centres can be fractional). Used after clamping, so a guide is only
 * shown where the element really ended up.
 */
export function guidesFor(r: Rect, lines: SnapLines): Guide[] {
  const out: Guide[] = [];
  const on = (vals: number[], ls: number[], axis: "x" | "y") => {
    for (const l of ls)
      if (
        vals.some((v) => Math.abs(v - l) <= 0.5) &&
        !out.some((g) => g.axis === axis && g.pos === l)
      )
        out.push({ axis, pos: l });
  };
  on([r.x, r.x + r.w / 2, r.x + r.w], lines.x, "x");
  on([r.y, r.y + r.h / 2, r.y + r.h], lines.y, "y");
  return out;
}
