// Undo/redo history of one editing session (pure, snapshot based). States are immutable values
// (the canvas element arrays); a step is one committed state. Commits with the same coalescing
// key within the time window replace the present state instead of adding a step (e.g. all
// edits of one text-editing session, consecutive arrow-key nudges). Drags commit once at the end.

/** Maximum number of undo steps kept. */
export const HISTORY_LIMIT = 200;

export interface History<T> {
  past: readonly T[];
  present: T;
  future: readonly T[];
  /** Coalescing key of the last commit (null: the next commit always adds a step). */
  key: string | null;
  /** Time of the last commit (ms), for the coalescing window. */
  at: number;
}

export interface CommitOptions {
  /** Coalescing key; commits with the same key within `window` ms form one step. */
  key?: string | undefined;
  /** Coalescing window in ms (default: unlimited). */
  window?: number | undefined;
  /** Current time in ms (default `Date.now()`). */
  now?: number | undefined;
}

export function initHistory<T>(present: T): History<T> {
  return { past: [], present, future: [], key: null, at: 0 };
}

/** Commits `next` as the present state. */
export function commit<T>(h: History<T>, next: T, opts: CommitOptions = {}): History<T> {
  const now = opts.now ?? Date.now();
  const key = opts.key ?? null;
  if (key !== null && h.key === key && now - h.at <= (opts.window ?? Infinity)) {
    return { ...h, present: next, future: [], at: now };
  }
  const past = [...h.past, h.present];
  return {
    past: past.length > HISTORY_LIMIT ? past.slice(past.length - HISTORY_LIMIT) : past,
    present: next,
    future: [],
    key,
    at: now,
  };
}

export const canUndo = <T>(h: History<T>): boolean => h.past.length > 0;
export const canRedo = <T>(h: History<T>): boolean => h.future.length > 0;

/** One step back (unchanged when there is nothing to undo). Ends coalescing. */
export function undo<T>(h: History<T>): History<T> {
  const prev = h.past[h.past.length - 1];
  if (h.past.length === 0) return h;
  return {
    past: h.past.slice(0, -1),
    present: prev as T,
    future: [h.present, ...h.future],
    key: null,
    at: h.at,
  };
}

/** One step forward (unchanged when there is nothing to redo). Ends coalescing. */
export function redo<T>(h: History<T>): History<T> {
  if (h.future.length === 0) return h;
  return {
    past: [...h.past, h.present],
    present: h.future[0] as T,
    future: h.future.slice(1),
    key: null,
    at: h.at,
  };
}

/** Ends coalescing: the next commit adds a new step even with the same key. */
export function seal<T>(h: History<T>): History<T> {
  return h.key === null ? h : { ...h, key: null };
}
