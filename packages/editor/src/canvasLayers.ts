// Stacking order of canvas elements (pure). `@cs/renderer` StagePage draws elements sorted by
// `z`, ties by array index; the editor uses the same order. Layer operations keep the array order
// (so element indexes and the selection stay valid) and rewrite `z` deterministically to 0..n-1
// in the new stacking order. A no-op leaves the elements (and their z values) untouched.

/** Element indexes from back to front (z ascending, then array index). */
export function stackOrder(elements: readonly { z: number }[]): number[] {
  return elements
    .map((el, i) => ({ z: el.z, i }))
    .sort((a, b) => a.z - b.z || a.i - b.i)
    .map((e) => e.i);
}

/** A z value in front of every element (0 for an empty canvas). */
export function topZ(elements: readonly { z: number }[]): number {
  return elements.reduce((m, el) => Math.max(m, el.z + 1), 0);
}

export type LayerOp = "forward" | "backward" | "front" | "back";

function reordered(order: readonly number[], selected: ReadonlySet<number>, op: LayerOp): number[] {
  const out = [...order];
  const sel = (i: number | undefined) => i !== undefined && selected.has(i);
  switch (op) {
    case "front":
      return [...out.filter((i) => !selected.has(i)), ...out.filter((i) => selected.has(i))];
    case "back":
      return [...out.filter((i) => selected.has(i)), ...out.filter((i) => !selected.has(i))];
    case "forward":
      // Top-down: each selected element swaps with the unselected one directly above it.
      for (let k = out.length - 2; k >= 0; k--) {
        if (sel(out[k]) && !sel(out[k + 1]))
          [out[k], out[k + 1]] = [out[k + 1] as number, out[k] as number];
      }
      return out;
    case "backward":
      for (let k = 1; k < out.length; k++) {
        if (sel(out[k]) && !sel(out[k - 1]))
          [out[k], out[k - 1]] = [out[k - 1] as number, out[k] as number];
      }
      return out;
  }
}

/**
 * Applies a layer operation to the selected elements. Returns the same array when the stacking
 * order does not change; otherwise new elements with `z` = position in the new order.
 */
export function applyLayerOp<T extends { z: number }>(
  elements: readonly T[],
  selection: readonly number[],
  op: LayerOp,
): readonly T[] {
  const selected = new Set(selection.filter((i) => i >= 0 && i < elements.length));
  if (selected.size === 0) return elements;
  const order = stackOrder(elements);
  const next = reordered(order, selected, op);
  if (next.every((i, k) => i === order[k])) return elements;
  const z = new Array<number>(elements.length);
  next.forEach((i, k) => (z[i] = k));
  return elements.map((el, i) => ({ ...el, z: z[i] as number }));
}
