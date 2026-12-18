// Wall clock for the clock region. Injectable so tests and the visual check use a fixed time.
import { useEffect, useState } from "react";

/** Returns the current time. Production: `() => new Date()`. */
export type Clock = () => Date;

export const systemClock: Clock = () => new Date();

/** Fixed clock for tests/visual checks: today at the given local time. */
export function fixedClock(h: number, m: number, s: number): Clock {
  return () => new Date(2026, 0, 1, h, m, s);
}

const pad = (n: number) => String(n).padStart(2, "0");

/** Local time, 24 h, `HH:MM:SS` (legacy layout spec, clock region). */
export function formatClock(d: Date): string {
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/** Formatted clock, updated just after every full second (first value rendered synchronously). */
export function useClockText(clock: Clock): string {
  const [text, setText] = useState(() => formatClock(clock()));
  useEffect(() => {
    let id: ReturnType<typeof setTimeout>;
    const tick = () => {
      const now = clock();
      setText(formatClock(now));
      // Align to the next second boundary so the display never skips or lags a second.
      id = setTimeout(tick, 1000 - (now.getTime() % 1000) + 10);
    };
    tick();
    return () => clearTimeout(id);
  }, [clock]);
  return text;
}
