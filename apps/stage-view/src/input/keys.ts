// Browser key path of the foot switch (ADR-0006, ADR-0008): keydown/keyup of PageDown/PageUp
// (the USB foot switch is a HID keyboard) and ArrowRight/ArrowLeft feed the gesture recognizer
// with performance.now(); auto-repeat (`event.repeat`) is passed as a repeat edge and ignored.
// Focus loss resets the recognizer (a keyup may never arrive), like an unplugged device.
import {
  DEFAULT_TIMING,
  GestureRecognizer,
  type Gesture,
  type Pedal,
  type Timing,
} from "./gesture.js";

export const PEDAL_KEYS: Readonly<Record<string, Pedal>> = {
  PageDown: "next",
  ArrowRight: "next",
  PageUp: "prev",
  ArrowLeft: "prev",
};

/** The subset of KeyboardEvent used here. */
export interface KeyLike {
  key: string;
  repeat: boolean;
  preventDefault(): void;
}

/** The subset of Window used here. */
export interface KeyTarget {
  addEventListener(type: string, listener: (ev: Event) => void): void;
  removeEventListener(type: string, listener: (ev: Event) => void): void;
}

export interface FootSwitchKeysOptions {
  timing?: Timing;
  /** Monotonic milliseconds (default performance.now). */
  now?: () => number;
}

/** Listens on `target`; calls `onGesture` for every recognized gesture. Returns a detach function. */
export function attachFootSwitchKeys(
  target: KeyTarget,
  onGesture: (g: Gesture) => void,
  options: FootSwitchKeysOptions = {},
): () => void {
  const now = options.now ?? (() => performance.now());
  const rec = new GestureRecognizer(options.timing ?? DEFAULT_TIMING);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const schedule = () => {
    clearTimeout(timer);
    timer = undefined;
    const d = rec.nextDeadline();
    if (d === null) return;
    timer = setTimeout(
      () => {
        for (const f of rec.tick(now())) onGesture(f.gesture);
        schedule();
      },
      Math.max(0, d - now()),
    );
  };

  const onKey = (ev: Event, down: boolean) => {
    const k = ev as unknown as KeyLike;
    const pedal = PEDAL_KEYS[k.key];
    if (!pedal) return;
    k.preventDefault();
    const edge = down ? (k.repeat ? "repeat" : "down") : "up";
    for (const f of rec.event(pedal, edge, now())) onGesture(f.gesture);
    schedule();
  };
  const onDown = (ev: Event) => onKey(ev, true);
  const onUp = (ev: Event) => onKey(ev, false);
  const onBlur = () => {
    rec.reset();
    schedule();
  };

  target.addEventListener("keydown", onDown);
  target.addEventListener("keyup", onUp);
  target.addEventListener("blur", onBlur);
  return () => {
    clearTimeout(timer);
    target.removeEventListener("keydown", onDown);
    target.removeEventListener("keyup", onUp);
    target.removeEventListener("blur", onBlur);
  };
}
