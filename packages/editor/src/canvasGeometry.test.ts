import { describe, expect, it } from "vitest";
import {
  HANDLES,
  MIN_ELEMENT_PX,
  boundsOf,
  centredRect,
  clampDelta,
  clampRect,
  fitCentred,
  naturalCentred,
  moveRects,
  movingEdges,
  resizeRect,
  type Rect,
} from "./canvasGeometry.js";

const canvas = { width: 1500, height: 1080 };
const R = (x: number, y: number, w: number, h: number): Rect => ({ x, y, w, h });
const inside = (r: Rect) =>
  r.x >= 0 &&
  r.y >= 0 &&
  r.x + r.w <= canvas.width &&
  r.y + r.h <= canvas.height &&
  r.w >= MIN_ELEMENT_PX &&
  r.h >= MIN_ELEMENT_PX &&
  [r.x, r.y, r.w, r.h].every(Number.isInteger);

describe("clampRect", () => {
  it("rounds, enforces the minimum size and moves (not shrinks) the box inside", () => {
    expect(clampRect(R(10.4, 20.6, 100.5, 50.2), canvas)).toEqual(R(10, 21, 101, 50));
    expect(clampRect(R(5, 5, 2, 1), canvas)).toEqual(R(5, 5, 8, 8));
    expect(clampRect(R(1450, 1000, 100, 100), canvas)).toEqual(R(1400, 980, 100, 100));
    expect(clampRect(R(-30, -5, 100, 100), canvas)).toEqual(R(0, 0, 100, 100));
  });

  it("limits a box larger than the canvas to the canvas", () => {
    expect(clampRect(R(100, 100, 2000, 3000), canvas)).toEqual(R(0, 0, 1500, 1080));
  });
});

describe("moving", () => {
  it("boundsOf covers all boxes; null for none", () => {
    expect(boundsOf([R(10, 20, 30, 40), R(100, 5, 10, 10)])).toEqual(R(10, 5, 100, 55));
    expect(boundsOf([])).toBeNull();
  });

  it("clampDelta keeps the box inside the canvas", () => {
    const box = R(100, 100, 200, 100);
    expect(clampDelta(box, -500, -500, canvas)).toEqual({ dx: -100, dy: -100 });
    expect(clampDelta(box, 5000, 5000, canvas)).toEqual({ dx: 1200, dy: 880 });
    expect(clampDelta(box, 10.6, -3.4, canvas)).toEqual({ dx: 11, dy: -3 });
  });

  it("a box already sticking out is pulled back in on the next move", () => {
    expect(clampDelta(R(1450, 0, 100, 100), 0, 0, canvas)).toEqual({ dx: -50, dy: 0 });
  });

  it("moves a group together, stopping the whole group at the border", () => {
    const moved = moveRects([R(0, 0, 100, 100), R(1300, 500, 100, 100)], 500, 0, canvas);
    expect(moved).toEqual([R(100, 0, 100, 100), R(1400, 500, 100, 100)]);
    expect(moveRects([], 5, 5, canvas)).toEqual([]);
  });
});

describe("resizeRect", () => {
  const start = R(100, 100, 400, 200);

  it("each handle moves only its edges", () => {
    expect(resizeRect(start, "e", 50, 999, { canvas })).toEqual(R(100, 100, 450, 200));
    expect(resizeRect(start, "w", 50, 999, { canvas })).toEqual(R(150, 100, 350, 200));
    expect(resizeRect(start, "n", 999, -50, { canvas })).toEqual(R(100, 50, 400, 250));
    expect(resizeRect(start, "s", 999, 30, { canvas })).toEqual(R(100, 100, 400, 230));
    expect(resizeRect(start, "se", 10, 20, { canvas })).toEqual(R(100, 100, 410, 220));
    expect(resizeRect(start, "nw", -10, -20, { canvas })).toEqual(R(90, 80, 410, 220));
    expect(resizeRect(start, "ne", 10, -20, { canvas })).toEqual(R(100, 80, 410, 220));
    expect(resizeRect(start, "sw", -10, 20, { canvas })).toEqual(R(90, 100, 410, 220));
  });

  it("stops at the minimum size without moving the opposite edge", () => {
    expect(resizeRect(start, "e", -1000, 0, { canvas })).toEqual(R(100, 100, 8, 200));
    expect(resizeRect(start, "w", 1000, 0, { canvas })).toEqual(R(492, 100, 8, 200));
    expect(resizeRect(start, "nw", 1000, 1000, { canvas, min: 20 })).toEqual(R(480, 280, 20, 20));
  });

  it("stops at the canvas border", () => {
    expect(resizeRect(start, "se", 5000, 5000, { canvas })).toEqual(R(100, 100, 1400, 980));
    expect(resizeRect(start, "nw", -5000, -5000, { canvas })).toEqual(R(0, 0, 500, 300));
  });

  it("keeps the aspect ratio from a corner, following the larger change", () => {
    expect(resizeRect(start, "se", 200, 0, { canvas, keepAspect: true })).toEqual(
      R(100, 100, 600, 300),
    );
    expect(resizeRect(start, "se", 0, 100, { canvas, keepAspect: true })).toEqual(
      R(100, 100, 600, 300),
    );
    // anchored at the opposite corner
    expect(resizeRect(start, "nw", -50, 0, { canvas, keepAspect: true })).toEqual(
      R(50, 75, 450, 225),
    );
  });

  it("keeps the aspect ratio from an edge, centred on the other axis", () => {
    expect(resizeRect(start, "e", 200, 0, { canvas, keepAspect: true })).toEqual(
      R(100, 50, 600, 300),
    );
    expect(resizeRect(start, "s", 0, 100, { canvas, keepAspect: true })).toEqual(
      R(0, 100, 600, 300),
    );
  });

  it("with the aspect ratio kept, the box shrinks to the room left on the canvas", () => {
    const r = resizeRect(R(1000, 800, 200, 100), "se", 1000, 1000, { canvas, keepAspect: true });
    expect(r).toEqual(R(1000, 800, 500, 250));
    expect(r.w / r.h).toBe(2);
  });

  it("every handle, any delta: inside the canvas, at least the minimum, integers", () => {
    const starts = [R(0, 0, 8, 8), R(700, 500, 100, 80), R(1, 1, 1498, 1078), R(1492, 1072, 8, 8)];
    const deltas = [-3000, -77.3, -1, 0, 0.4, 13.5, 2999];
    for (const s of starts)
      for (const h of HANDLES)
        for (const dx of deltas)
          for (const dy of deltas)
            for (const keepAspect of [false, true]) {
              const r = resizeRect(s, h, dx, dy, { canvas, keepAspect });
              expect(inside(r), JSON.stringify({ s, h, dx, dy, keepAspect, r })).toBe(true);
            }
  });

  it("movingEdges names the edges of a handle", () => {
    expect(movingEdges("nw")).toEqual({ x: "left", y: "top" });
    expect(movingEdges("e")).toEqual({ x: "right", y: null });
    expect(movingEdges("s")).toEqual({ x: null, y: "bottom" });
  });
});

describe("placement of new elements", () => {
  it("centredRect centres and clamps", () => {
    expect(centredRect(600, 200, canvas)).toEqual(R(450, 440, 600, 200));
    expect(centredRect(4000, 50, canvas)).toEqual(R(0, 515, 1500, 50));
  });

  it("fitCentred fits the aspect ratio into the canvas", () => {
    expect(fitCentred({ width: 800, height: 600 }, canvas)).toEqual(R(30, 0, 1440, 1080));
    expect(fitCentred({ width: 3000, height: 500 }, canvas)).toEqual(R(0, 415, 1500, 250));
    // A4 portrait
    expect(fitCentred({ width: 595, height: 842 }, canvas)).toEqual(R(369, 0, 763, 1080));
    expect(fitCentred({ width: 0, height: 10 }, canvas)).toEqual(R(0, 0, 1500, 1080));
  });

  it("naturalCentred keeps the natural size and never scales up", () => {
    expect(naturalCentred({ width: 480, height: 320 }, canvas)).toEqual(R(510, 380, 480, 320));
    expect(naturalCentred({ width: 1500, height: 1080 }, canvas)).toEqual(R(0, 0, 1500, 1080));
    expect(naturalCentred({ width: 1, height: 1 }, canvas)).toEqual(R(746, 536, 8, 8));
  });

  it("naturalCentred scales a larger image down at its aspect ratio", () => {
    // wide: limited by the canvas width
    expect(naturalCentred({ width: 3000, height: 1000 }, canvas)).toEqual(R(0, 290, 1500, 500));
    // tall: limited by the canvas height
    expect(naturalCentred({ width: 1000, height: 2160 }, canvas)).toEqual(R(500, 0, 500, 1080));
    // larger in both, the height limits
    expect(naturalCentred({ width: 2000, height: 2000 }, canvas)).toEqual(R(210, 0, 1080, 1080));
  });

  it("naturalCentred grows a side below the minimum at the aspect ratio", () => {
    expect(naturalCentred({ width: 4, height: 2 }, canvas)).toEqual(R(742, 536, 16, 8));
    expect(naturalCentred({ width: 300, height: 3 }, canvas)).toEqual(R(350, 536, 800, 8));
    // after the downscale: 6000×10 → 1500×2.5 → grows to 4800×8, clamped to the canvas width
    expect(naturalCentred({ width: 6000, height: 10 }, canvas)).toEqual(R(0, 536, 1500, 8));
    expect(naturalCentred({ width: 0, height: 10 }, canvas)).toEqual(R(0, 0, 1500, 1080));
    expect(
      [
        { width: 1, height: 5000 },
        { width: 7, height: 7 },
        { width: 12345, height: 6789 },
      ].every((c) => inside(naturalCentred(c, canvas))),
    ).toBe(true);
  });
});
