// Scales a fixed-size canvas uniformly into its container (letterbox) with a CSS transform.
// Layout happens once at canvas size; only the transform changes with the container, so there is
// no reflow (ADR-0013, P4: 0 px drift at scales 0.5–2.0).
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { fitScale } from "./layout.js";
import { StageScaleContext } from "./outputScale.js";

export interface ScaledCanvasProps {
  width: number;
  height: number;
  /**
   * Fixed container size. When omitted the component fills its parent (100% × 100%) and
   * follows its size with a ResizeObserver; content stays hidden until the first measurement.
   */
  viewport?: { width: number; height: number } | undefined;
  /** Letterbox colour. */
  background?: string | undefined;
  children: ReactNode;
}

export function ScaledCanvas({
  width,
  height,
  viewport,
  background = "#000000",
  children,
}: ScaledCanvasProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [measured, setMeasured] = useState<{ width: number; height: number } | null>(null);

  useLayoutEffect(() => {
    const el = ref.current;
    if (viewport || !el) return;
    const update = () => {
      const r = el.getBoundingClientRect();
      setMeasured((m) =>
        m && m.width === r.width && m.height === r.height
          ? m
          : { width: r.width, height: r.height },
      );
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [viewport]);

  const box = viewport ?? measured;
  const fit = box ? fitScale({ width, height }, box) : null;
  return (
    <div
      ref={ref}
      className="cs-scaled"
      style={{
        position: "relative",
        overflow: "hidden",
        background,
        width: viewport ? viewport.width : "100%",
        height: viewport ? viewport.height : "100%",
      }}
    >
      <div
        className="cs-scaled-canvas"
        data-scale={fit?.scale}
        style={{
          position: "absolute",
          width,
          height,
          left: fit?.offsetX ?? 0,
          top: fit?.offsetY ?? 0,
          transformOrigin: "0 0",
          transform: `scale(${fit?.scale ?? 1})`,
          visibility: fit ? "visible" : "hidden",
        }}
      >
        {/* Children that rasterize (PDF views) render at the real output resolution. */}
        <StageScaleContext value={fit ? fit.scale : null}>{children}</StageScaleContext>
      </div>
    </div>
  );
}
