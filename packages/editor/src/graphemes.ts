// Grapheme-cluster boundaries in UTF-16 code units (the cs.page chord anchor unit, ADR-0013).
// A chord anchor must sit on a boundary: never inside a surrogate pair, never between a base
// character and its combining marks, never inside an emoji ZWJ/flag sequence.

const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** All grapheme boundaries of `text`, ascending, including 0 and `text.length`. */
export function boundaries(text: string): number[] {
  const out: number[] = [];
  for (const s of segmenter.segment(text)) out.push(s.index);
  out.push(text.length);
  return out;
}

export function isBoundary(text: string, at: number): boolean {
  return boundaries(text).includes(at);
}

/** Largest boundary <= at (clamped to the text). */
export function floorBoundary(text: string, at: number): number {
  let best = 0;
  for (const b of boundaries(text)) {
    if (b <= at) best = b;
    else break;
  }
  return best;
}

/** Next boundary > at, or null at the end. */
export function nextBoundary(text: string, at: number): number | null {
  for (const b of boundaries(text)) if (b > at) return b;
  return null;
}

/** Previous boundary < at, or null at the start. */
export function prevBoundary(text: string, at: number): number | null {
  let best: number | null = null;
  for (const b of boundaries(text)) {
    if (b < at) best = b;
    else break;
  }
  return best;
}
