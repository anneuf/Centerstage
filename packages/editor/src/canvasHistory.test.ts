import { describe, expect, it } from "vitest";
import {
  HISTORY_LIMIT,
  canRedo,
  canUndo,
  commit,
  initHistory,
  redo,
  seal,
  undo,
} from "./canvasHistory.js";

describe("canvas history", () => {
  it("undo and redo walk the committed states", () => {
    let h = initHistory("a");
    expect(canUndo(h)).toBe(false);
    h = commit(h, "b", { now: 1 });
    h = commit(h, "c", { now: 2 });
    expect(h.present).toBe("c");
    h = undo(h);
    expect(h.present).toBe("b");
    expect(canRedo(h)).toBe(true);
    h = undo(h);
    expect(h.present).toBe("a");
    expect(undo(h)).toBe(h);
    h = redo(redo(h));
    expect(h.present).toBe("c");
    expect(redo(h)).toBe(h);
  });

  it("a new commit after undo drops the redo states", () => {
    let h = commit(commit(initHistory(1), 2, { now: 1 }), 3, { now: 2 });
    h = commit(undo(h), 9, { now: 3 });
    expect(h.present).toBe(9);
    expect(canRedo(h)).toBe(false);
    expect(undo(h).present).toBe(2);
  });

  it("commits with the same key within the window form one step", () => {
    let h = initHistory("x");
    h = commit(h, "x1", { key: "nudge", window: 1000, now: 0 });
    h = commit(h, "x2", { key: "nudge", window: 1000, now: 500 });
    h = commit(h, "x3", { key: "nudge", window: 1000, now: 1400 });
    expect(h.present).toBe("x3");
    expect(h.past).toEqual(["x"]);
    // after the window: a new step
    h = commit(h, "x4", { key: "nudge", window: 1000, now: 5000 });
    expect(h.past).toEqual(["x", "x3"]);
    // another key: a new step
    h = commit(h, "y", { key: "text:1", now: 5001 });
    expect(h.past).toEqual(["x", "x3", "x4"]);
  });

  it("undo and seal end coalescing", () => {
    let h = commit(initHistory(0), 1, { key: "k", now: 0 });
    h = commit(seal(h), 2, { key: "k", now: 1 });
    expect(h.past).toEqual([0, 1]);
    h = commit(undo(h), 3, { key: "k", now: 2 });
    expect(h.past).toEqual([0, 1]);
    expect(h.present).toBe(3);
  });

  it("keeps at most HISTORY_LIMIT undo steps", () => {
    let h = initHistory(0);
    for (let i = 1; i <= HISTORY_LIMIT + 50; i++) h = commit(h, i, { now: i });
    expect(h.past.length).toBe(HISTORY_LIMIT);
    expect(h.past[0]).toBe(50);
  });
});
