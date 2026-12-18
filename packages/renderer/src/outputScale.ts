// Output resolution for rasterized content (PDF pages): device px per canvas px =
// stage scale (ScaledCanvas transform) × devicePixelRatio. A PDF page is rendered at exactly this
// resolution instead of at design size and then scaled by the CSS transform (which would blur it).
import { createContext, useContext, useEffect, useState } from "react";

/**
 * Scale of the enclosing ScaledCanvas: a number, or `null` while it has not measured its
 * container yet (rasterizing views wait). Outside any ScaledCanvas: 1.
 */
export const StageScaleContext = createContext<number | null>(1);

function currentDpr(): number {
  const dpr = typeof window === "undefined" ? 1 : window.devicePixelRatio;
  return Number.isFinite(dpr) && dpr > 0 ? dpr : 1;
}

/** `window.devicePixelRatio`, updated when it changes (zoom, moving to another monitor). */
export function useDevicePixelRatio(): number {
  const [dpr, setDpr] = useState(currentDpr);
  useEffect(() => {
    if (typeof window === "undefined" || typeof window.matchMedia !== "function") return;
    const mq = window.matchMedia(`(resolution: ${String(dpr)}dppx)`);
    const onChange = () => setDpr(currentDpr());
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, [dpr]);
  return dpr;
}

/** Device px per canvas px, or `null` while the stage scale is not known yet. */
export function useOutputScale(): number | null {
  const scale = useContext(StageScaleContext);
  const dpr = useDevicePixelRatio();
  return scale === null ? null : scale * dpr;
}
