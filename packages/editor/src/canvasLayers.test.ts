import { describe, expect, it } from "vitest";
import { applyLayerOp, stackOrder, topZ, type LayerOp } from "./canvasLayers.js";

const els = (...z: number[]) => z.map((v, i) => ({ z: v, id: String.fromCharCode(97 + i) }));
/** Ids from back to front. */
const stack = (e: readonly { z: number; id: string }[]) =>
  stackOrder(e)
    .map((i) => e[i]?.id)
    .join("");

describe("stacking order", () => {
  it("is z ascending, ties by array index (as StagePage draws)", () => {
    expect(stack(els(5, -1, 5, 0))).toBe("bdac");
    expect(topZ(els(5, -1, 7))).toBe(8);
    expect(topZ([])).toBe(0);
  });
});

describe("applyLayerOp", () => {
  const base = els(0, 1, 2, 3); // a b c d (back to front)
  const run = (sel: number[], op: LayerOp, e = base) => stack(applyLayerOp(e, sel, op));

  it("forward / backward move one step past the next unselected element", () => {
    expect(run([1], "forward")).toBe("acbd");
    expect(run([1], "backward")).toBe("bacd");
    expect(run([3], "forward")).toBe("abcd");
    expect(run([0, 1], "forward")).toBe("cabd");
    expect(run([0, 2], "forward")).toBe("badc");
  });

  it("front / back keep the relative order of the selection", () => {
    expect(run([0, 2], "front")).toBe("bdac");
    expect(run([1, 3], "back")).toBe("bdac");
  });

  it("rewrites z to 0..n-1 and keeps the array order", () => {
    const out = applyLayerOp(els(10, 20, 30), [0], "front");
    expect(out.map((e) => e.id)).toEqual(["a", "b", "c"]);
    expect(out.map((e) => e.z)).toEqual([2, 0, 1]);
  });

  it("a no-op returns the same array (no z rewrite, no undo step)", () => {
    const e = els(10, 20, 30);
    expect(applyLayerOp(e, [2], "front")).toBe(e);
    expect(applyLayerOp(e, [0], "back")).toBe(e);
    expect(applyLayerOp(e, [], "forward")).toBe(e);
    expect(applyLayerOp(e, [7], "forward")).toBe(e);
  });

  it("is deterministic with equal z values", () => {
    const e = els(0, 0, 0);
    expect(stack(applyLayerOp(e, [0], "forward"))).toBe("bac");
    expect(applyLayerOp(e, [0], "forward").map((x) => x.z)).toEqual([1, 0, 2]);
  });
});
