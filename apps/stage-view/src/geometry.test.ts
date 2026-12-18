// Region geometry (M2.7c, owner decision "no outer border"): the tiles cover the screen exactly,
// lines only between regions, and the inner lines sit exactly where the legacy overlapping
// content-box borders drew them. Checked on a 1-bit raster of the full 1920×1080 screen.
import { describe, expect, it } from "vitest";
import { LINE, REGIONS, SCREEN, regionLayout, type Rect, type RegionName } from "./StageView.js";

const W = SCREEN.width;
const H = SCREEN.height;
const NAMES = Object.keys(REGIONS) as RegionName[];

/** 1 = white, 0 = black; rectangles are clipped to the screen like the canvas does. */
function raster() {
  return new Uint8Array(W * H);
}
function fill(px: Uint8Array, r: Rect, v: 0 | 1) {
  for (let y = Math.max(0, r.y); y < Math.min(H, r.y + r.h); y++)
    px.fill(v, y * W + Math.max(0, r.x), y * W + Math.min(W, r.x + r.w));
}

/** The pre-M2.7c rendering: content-box + 2 px white border on all sides, DOM = paint order. */
function legacyPaint() {
  const px = raster();
  for (const n of NAMES) {
    const r = REGIONS[n];
    fill(px, { x: r.x, y: r.y, w: r.w + 4, h: r.h + 4 }, 1);
    fill(px, { x: r.x + 2, y: r.y + 2, w: r.w, h: r.h }, 0);
  }
  return px;
}

/** The current rendering per regionLayout: black tiles, lines on top/left where set. */
function currentPaint() {
  const px = raster();
  for (const n of NAMES) {
    const g = regionLayout(n);
    fill(px, g.tile, 0);
    if (g.borderTop) fill(px, { ...g.tile, h: g.borderTop }, 1);
    if (g.borderLeft) fill(px, { ...g.tile, w: g.borderLeft }, 1);
  }
  return px;
}

const inside = (r: Rect) => r.x >= 0 && r.y >= 0 && r.x + r.w <= W && r.y + r.h <= H;
const overlap = (a: Rect, b: Rect) =>
  a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

describe("region geometry", () => {
  it("tiles the 1920×1080 screen exactly: inside, no overlap, full cover", () => {
    const tiles = NAMES.map((n) => regionLayout(n).tile);
    for (const t of tiles) expect(inside(t)).toBe(true);
    for (let i = 0; i < tiles.length; i++)
      for (let j = i + 1; j < tiles.length; j++)
        expect(overlap(tiles[i] as Rect, tiles[j] as Rect)).toBe(false);
    expect(tiles.reduce((a, t) => a + t.w * t.h, 0)).toBe(W * H);
  });

  it("draws lines only on top/left sides facing a neighbour, never along a screen edge", () => {
    for (const n of NAMES) {
      const g = regionLayout(n);
      expect(g.borderTop).toBe(g.tile.y > 0 ? LINE.px : 0);
      expect(g.borderLeft).toBe(g.tile.x > 0 ? LINE.px : 0);
    }
    expect(regionLayout("main")).toMatchObject({ borderTop: 0, borderLeft: 0 });
    expect(regionLayout("set")).toMatchObject({ borderTop: 0, borderLeft: 2 });
  });

  it("keeps every inner line pixel of the legacy rendering and removes only the screen-edge lines", () => {
    const before = legacyPaint();
    const after = currentPaint();
    // Expected: the legacy raster with its top (y < 2) and left (x < 2) screen-edge lines removed,
    // except where an inner line meets the edge (the vertical line at x 1500..1501 reaches y 0).
    const expected = before.slice();
    for (let y = 0; y < H; y++)
      for (let x = 0; x < W; x++) {
        const onEdgeLine = y < 2 || x < 2;
        const innerCrossing = y < 2 && x >= 1500 && x < 1502;
        if (onEdgeLine && !innerCrossing) expected[y * W + x] = 0;
      }
    let mismatches = 0;
    for (let i = 0; i < W * H; i++) if (after[i] !== expected[i]) mismatches++;
    expect(mismatches).toBe(0);
    // The legacy raster really had the top/left lines (the test would be void otherwise) …
    expect(before[0]).toBe(1);
    expect(before[(H / 2) * W]).toBe(1);
    // … and no line runs along any edge: in the 2 px frame, white pixels only where an inner
    // line meets the edge at a right angle.
    const between = (v: number, ...starts: number[]) => starts.some((s) => v >= s && v < s + 2);
    for (let x = 0; x < W; x++)
      for (const y of [0, 1, H - 2, H - 1]) {
        const crossing = y < 2 ? between(x, 1500) : between(x, 1500, 1600, 1740);
        expect(after[y * W + x], `x ${x} y ${y}`).toBe(crossing ? 1 : 0);
      }
    for (let y = 0; y < H; y++)
      for (const x of [0, 1, W - 2, W - 1]) {
        const crossing = x >= W - 2 && between(y, 80, 880, 980);
        expect(after[y * W + x], `x ${x} y ${y}`).toBe(crossing ? 1 : 0);
      }
  });

  it("lists the inner lines at the legacy positions (2 px wide)", () => {
    const lines = NAMES.flatMap((n) => {
      const g = regionLayout(n);
      const out: string[] = [];
      if (g.borderTop) out.push(`h y=${g.tile.y} x=${g.tile.x}..${g.tile.x + g.tile.w}`);
      if (g.borderLeft) out.push(`v x=${g.tile.x} y=${g.tile.y}..${g.tile.y + g.tile.h}`);
      return out;
    });
    expect(lines.sort()).toEqual(
      [
        "v x=1500 y=0..80",
        "v x=1500 y=80..880",
        "v x=1500 y=880..980",
        "v x=1500 y=980..1080",
        "v x=1600 y=980..1080",
        "v x=1740 y=980..1080",
        "h y=80 x=1500..1920",
        "h y=880 x=1500..1920",
        "h y=980 x=1500..1600",
        "h y=980 x=1600..1740",
        "h y=980 x=1740..1920",
      ].sort(),
    );
  });

  it("keeps the content at the legacy content box and fits fields to its visible centred span", () => {
    for (const n of NAMES) {
      const r = REGIONS[n];
      expect(regionLayout(n).content).toEqual({ x: r.x + 2, y: r.y + 2, w: r.w, h: r.h });
    }
    // Visible span symmetric around the legacy centre = w − 4; minus 2 × 2 px safety margin.
    expect(regionLayout("page").fitWidthPx).toBe(92);
    expect(regionLayout("key").fitWidthPx).toBe(132);
    expect(regionLayout("bpm").fitWidthPx).toBe(172);
    expect(regionLayout("clock").fitWidthPx).toBe(412);
  });
});
