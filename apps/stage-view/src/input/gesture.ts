// Foot-switch gesture recognizer: TypeScript port of crates/cs-input (ADR-0006, M2.6). Pure, no
// clock reads (times are monotonic milliseconds passed in). Must stay rule-for-rule identical to
// the Rust crate: both run the shared vectors in crates/cs-input/tests/vectors.json. Replaced by
// cs-input as WASM once the browser runs cs-live (ADR-0015).
//
// Rules (details in crates/cs-input/src/lib.rs): short press fires on release; long press
// (>= longPressMs) fires once while held, release does nothing; auto-repeat ignored; debounce
// window after each accepted edge (change accepted at window end if it persisted); the first key
// down owns the gesture, a second key is ignored until released; reset() forgets everything
// without firing; time going backwards is clamped.

export type Pedal = "next" | "prev";
export type Edge = "down" | "up" | "repeat";
export type Gesture = "next_page" | "prev_page" | "next_song" | "prev_song";

export interface Fired {
  gesture: Gesture;
  atMs: number;
}

export interface Timing {
  longPressMs: number;
  bounceMs: number;
}

export const DEFAULT_TIMING: Timing = { longPressMs: 600, bounceMs: 50 };

interface Key {
  rawDown: boolean;
  down: boolean;
  lastAccept: number | null;
}

interface Active {
  pedal: Pedal;
  downMs: number;
  longFired: boolean;
}

const PEDALS: readonly Pedal[] = ["next", "prev"];

const gestureOf = (pedal: Pedal, long: boolean): Gesture =>
  pedal === "next" ? (long ? "next_song" : "next_page") : long ? "prev_song" : "prev_page";

const newKey = (): Key => ({ rawDown: false, down: false, lastAccept: null });

export class GestureRecognizer {
  private keys: Record<Pedal, Key> = { next: newKey(), prev: newKey() };
  private active: Active | null = null;
  private now = 0;

  constructor(readonly timing: Timing = DEFAULT_TIMING) {}

  /** One key edge at `tMs`; deadlines up to `tMs` are processed first. */
  event(pedal: Pedal, edge: Edge, tMs: number): Fired[] {
    const t = Math.max(tMs, this.now);
    const out = this.advance(t);
    if (edge === "repeat") return out;
    const key = this.keys[pedal];
    key.rawDown = edge === "down";
    if (
      key.rawDown !== key.down &&
      (key.lastAccept === null || t >= key.lastAccept + this.timing.bounceMs)
    ) {
      this.accept(pedal, t, out);
    }
    return out;
  }

  /** Processes deadlines up to `tMs` (long press, end of a debounce window). */
  tick(tMs: number): Fired[] {
    return this.advance(Math.max(tMs, this.now));
  }

  /** Earliest time at which tick() may fire or settle something. */
  nextDeadline(): number | null {
    const candidates = PEDALS.map((p) => this.settleDeadline(p));
    candidates.push(this.longDeadline());
    const present = candidates.filter((d): d is number => d !== null);
    return present.length === 0 ? null : Math.min(...present);
  }

  /** Forgets all key state without firing (device lost, window lost focus). */
  reset(): void {
    this.keys = { next: newKey(), prev: newKey() };
    this.active = null;
  }

  private settleDeadline(pedal: Pedal): number | null {
    const k = this.keys[pedal];
    if (k.rawDown === k.down || k.lastAccept === null) return null;
    return k.lastAccept + this.timing.bounceMs;
  }

  private longDeadline(): number | null {
    return this.active && !this.active.longFired
      ? this.active.downMs + this.timing.longPressMs
      : null;
  }

  private advance(t: number): Fired[] {
    const out: Fired[] = [];
    for (;;) {
      let settle: { d: number; p: Pedal } | null = null;
      for (const p of PEDALS) {
        const d = this.settleDeadline(p);
        if (d !== null && (settle === null || d < settle.d)) settle = { d, p };
      }
      const long = this.longDeadline();
      if (settle !== null && settle.d <= t && (long === null || settle.d <= long)) {
        this.now = Math.max(this.now, settle.d);
        this.accept(settle.p, settle.d, out);
      } else if (long !== null && long <= t && this.active) {
        this.now = Math.max(this.now, long);
        this.active.longFired = true;
        out.push({ gesture: gestureOf(this.active.pedal, true), atMs: long });
      } else {
        break;
      }
    }
    this.now = t;
    return out;
  }

  private accept(pedal: Pedal, t: number, out: Fired[]): void {
    const key = this.keys[pedal];
    key.down = key.rawDown;
    key.lastAccept = t;
    if (key.down) {
      // A second key while one is held is ignored until released.
      this.active ??= { pedal, downMs: t, longFired: false };
    } else if (this.active?.pedal === pedal) {
      if (!this.active.longFired) out.push({ gesture: gestureOf(pedal, false), atMs: t });
      this.active = null;
    }
  }
}
