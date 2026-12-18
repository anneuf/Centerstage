/// <reference types="vite/client" />
import { afterEach, describe, expect, it, vi } from "vitest";
import { GestureRecognizer, type Edge, type Fired, type Gesture, type Pedal } from "./gesture.js";
import { attachFootSwitchKeys } from "./keys.js";
// Shared with the Rust crate (crates/cs-input/tests/vectors.rs).
import vectorsJson from "../../../../crates/cs-input/tests/vectors.json?raw";

type Step = [Edge, Pedal, number] | ["tick" | "reset", number];

interface Vector {
  name: string;
  timing?: { long_press_ms: number; bounce_ms: number };
  steps: Step[];
  expect: [Gesture, number][];
}

const doc = JSON.parse(vectorsJson) as { format: string; vectors: Vector[] };

function run(v: Vector): Fired[] {
  const r = new GestureRecognizer(
    v.timing ? { longPressMs: v.timing.long_press_ms, bounceMs: v.timing.bounce_ms } : undefined,
  );
  const fired: Fired[] = [];
  for (const s of v.steps) {
    if (s[0] === "tick") fired.push(...r.tick(s[1]));
    else if (s[0] === "reset") r.reset();
    else {
      const [edge, pedal, t] = s as [Edge, Pedal, number];
      fired.push(...r.event(pedal, edge, t));
    }
  }
  return fired;
}

describe("gesture recognizer (shared vectors)", () => {
  it("reads the vector file", () => {
    expect(doc.format).toBe("cs-input-vectors/1");
    expect(doc.vectors.length).toBeGreaterThanOrEqual(25);
  });
  for (const v of doc.vectors) {
    it(v.name, () => {
      expect(run(v)).toEqual(v.expect.map(([gesture, atMs]) => ({ gesture, atMs })));
    });
  }
});

describe("browser key path", () => {
  afterEach(() => vi.useRealTimers());

  function rig() {
    vi.useFakeTimers();
    let t = 1000;
    const target = new EventTarget();
    const gestures: Gesture[] = [];
    const detach = attachFootSwitchKeys(target, (g) => gestures.push(g), { now: () => t });
    let prevented = 0;
    const key = (type: "keydown" | "keyup", k: string, repeat = false) => {
      const ev = Object.assign(new Event(type), { key: k, repeat });
      ev.preventDefault = () => void prevented++;
      target.dispatchEvent(ev);
    };
    const advance = (ms: number) => {
      t += ms;
      vi.advanceTimersByTime(ms);
    };
    return { target, gestures, detach, key, advance, prevented: () => prevented };
  }

  it("short press pages on release, long press steps songs while held, repeat ignored", () => {
    const r = rig();
    r.key("keydown", "PageDown");
    r.advance(100);
    expect(r.gestures).toEqual([]);
    r.key("keyup", "PageDown");
    expect(r.gestures).toEqual(["next_page"]);

    r.advance(200);
    r.key("keydown", "PageUp");
    r.advance(300);
    r.key("keydown", "PageUp", true);
    r.advance(299);
    expect(r.gestures).toEqual(["next_page"]);
    r.advance(1); // 600 ms held: fires from the timer, before any keyup
    expect(r.gestures).toEqual(["next_page", "prev_song"]);
    r.key("keydown", "PageUp", true);
    r.advance(500);
    r.key("keyup", "PageUp");
    expect(r.gestures).toEqual(["next_page", "prev_song"]);

    r.advance(200);
    r.key("keydown", "ArrowRight");
    r.advance(50);
    r.key("keyup", "ArrowRight");
    r.advance(200);
    r.key("keydown", "ArrowLeft");
    r.advance(50);
    r.key("keyup", "ArrowLeft");
    expect(r.gestures).toEqual(["next_page", "prev_song", "next_page", "prev_page"]);
    expect(r.prevented()).toBe(10);

    r.key("keydown", "a");
    r.key("keyup", "a");
    expect(r.prevented()).toBe(10);
    r.detach();
  });

  it("focus loss mid-hold fires nothing; detach stops the timer", () => {
    const r = rig();
    r.key("keydown", "PageDown");
    r.advance(100);
    r.target.dispatchEvent(new Event("blur"));
    r.advance(1000);
    r.key("keyup", "PageDown");
    expect(r.gestures).toEqual([]);

    r.key("keydown", "PageDown");
    r.detach();
    r.advance(1000);
    expect(r.gestures).toEqual([]);
  });
});

describe("demo wiring", () => {
  it("gestures move the demo show by page and by song", async () => {
    const { DEMO_STATES, demoGesture, demoIndex } = await import("../demo/demoShow.js");
    const s0 = DEMO_STATES.reconstruction; // set 1, entry 3, page 2
    expect(demoGesture(s0, "next_page").index).toBe(s0.index + 1);
    expect(demoGesture(s0, "prev_page").index).toBe(s0.index - 1);
    expect(demoGesture(s0, "prev_song").index).toBe(demoIndex(1, 3, 1));
    expect(demoGesture({ ...s0, index: demoIndex(1, 3, 1) }, "prev_song").index).toBe(
      demoIndex(1, 2, 1),
    );
    expect(demoGesture(s0, "next_song").index).toBe(demoIndex(1, 4, 1));
    expect(demoGesture({ ...s0, index: 0 }, "prev_song").index).toBe(0);
    expect(demoGesture({ ...s0, blackout: true }, "next_song")).toEqual(s0);
    const paused = { ...s0, phase: "paused" as const };
    expect(demoGesture(paused, "next_song")).toBe(paused);
  });
});
