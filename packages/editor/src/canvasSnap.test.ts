import { describe, expect, it } from "vitest";
import { guidesFor, snapEdge, snapLines, snapMove, type SnapOptions } from "./canvasSnap.js";

const canvas = { width: 1500, height: 1080 };

describe("snapLines", () => {
  it("has the canvas edges and centre plus the other elements' edges and centres", () => {
    const l = snapLines(canvas, [{ x: 100, y: 200, w: 300, h: 101 }]);
    expect(l.x).toEqual([0, 100, 250, 400, 750, 1500]);
    expect(l.y).toEqual([0, 200, 250.5, 301, 540, 1080]);
  });
});

describe("snapMove", () => {
  const lines = snapLines(canvas, [{ x: 500, y: 500, w: 200, h: 100 }]);
  const opts = (grid: number | null, threshold = 6): SnapOptions => ({ lines, grid, threshold });
  const box = { x: 0, y: 0, w: 100, h: 50 };

  it("snaps the left edge, the centre or the right edge to the nearest line, with a guide", () => {
    // left edge 497 -> 500 (element left)
    expect(snapMove(box, 497, 300, opts(null))).toEqual({
      dx: 500,
      dy: 300,
      guides: [{ axis: "x", pos: 500 }],
    });
    // centre 703 -> 700 (element right)
    expect(snapMove(box, 653, 300, opts(null)).dx).toBe(650);
    // right edge 1496 -> 1500 (canvas edge)
    expect(snapMove(box, 1396, 300, opts(null)).dx).toBe(1400);
    // centre on the canvas centre (y 540)
    const r = snapMove(box, 300, 517, opts(null));
    expect(r.dy).toBe(515);
    expect(r.guides).toEqual([{ axis: "y", pos: 540 }]);
  });

  it("does not snap beyond the threshold; rounds the delta", () => {
    expect(snapMove(box, 480.4, 300.6, opts(null))).toEqual({ dx: 480, dy: 301, guides: [] });
  });

  it("snaps to the grid without a guide when no line is near", () => {
    expect(snapMove(box, 233, 304, opts(20, 12))).toEqual({ dx: 240, dy: 300, guides: [] });
    // the right edge may snap to the grid too (left 205, right 305 -> 300)
    expect(snapMove({ x: 0, y: 0, w: 95, h: 50 }, 207, 300, opts(20, 3)).dx).toBe(205);
  });

  it("element and canvas lines win over a nearer grid line", () => {
    // left edge 498: the grid line 497 (step 7) is 1 px away, the element edge 500 is 2 px away
    const r = snapMove(box, 498, 300, { lines, grid: 7, threshold: 6 });
    expect(r.dx).toBe(500);
    expect(r.guides).toEqual([{ axis: "x", pos: 500 }]);
  });
});

describe("snapEdge and guidesFor", () => {
  const lines = snapLines(canvas, [{ x: 500, y: 500, w: 200, h: 100 }]);

  it("snapEdge snaps one edge", () => {
    expect(snapEdge(703, "x", { lines, grid: null, threshold: 6 })).toEqual({
      value: 700,
      guide: { axis: "x", pos: 700 },
    });
    expect(snapEdge(1063, "y", { lines, grid: 20, threshold: 6 })).toEqual({
      value: 1060,
      guide: null,
    });
    expect(snapEdge(1063.4, "y", { lines, grid: null, threshold: 6 })).toEqual({
      value: 1063,
      guide: null,
    });
  });

  it("guidesFor lists the lines a rectangle lies on (centres within half a px)", () => {
    expect(guidesFor({ x: 500, y: 10, w: 501, h: 20 }, lines)).toEqual([
      { axis: "x", pos: 500 },
      { axis: "x", pos: 750 },
    ]);
    expect(guidesFor({ x: 1, y: 1, w: 10, h: 10 }, lines)).toEqual([]);
  });
});
