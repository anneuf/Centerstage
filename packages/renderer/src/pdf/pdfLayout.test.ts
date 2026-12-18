import { describe, expect, it } from "vitest";
import {
  MAX_CANVAS_PIXELS,
  clampZoom,
  normalizeRotation,
  pdfLayout,
  type PdfLayoutInput,
} from "./pdfLayout.js";

// A4 portrait in PDF points.
const A4 = { pageWidth: 595, pageHeight: 842 };
const base: PdfLayoutInput = {
  ...A4,
  rotation: 0,
  fit: "page",
  zoomPercent: 100,
  boxWidth: 1500,
  boxHeight: 1080,
  outputScale: 1,
};

describe("pdfLayout", () => {
  it("fit page: whole page in the box, centred, origin on whole px", () => {
    const l = pdfLayout(base);
    expect(l.scale).toBeCloseTo(1080 / 842, 10);
    expect(l.content.h).toBeCloseTo(1080, 10);
    expect(l.content.w).toBeCloseTo((595 * 1080) / 842, 10); // 763.18
    expect(l.content.x).toBe(368); // round((1500 - 763.18) / 2)
    expect(l.content.y).toBe(0);
    expect(l.visible).toEqual({ x: 368, y: 0, w: 764, h: 1080 });
    expect([l.canvasWidth, l.canvasHeight]).toEqual([764, 1080]);
    expect(l.viewportScale).toBeCloseTo(l.scale, 10);
    expect([l.offsetX, l.offsetY]).toEqual([0, 0]);
  });

  it("fit page with a landscape box limited by width centres vertically", () => {
    const l = pdfLayout({ ...base, boxWidth: 500, boxHeight: 1000 });
    expect(l.scale).toBeCloseTo(500 / 595, 10);
    expect(l.content.x).toBe(0);
    expect(l.content.y).toBe(Math.round((1000 - 842 * (500 / 595)) / 2)); // 146
    expect(l.visible).toEqual({ x: 0, y: 146, w: 500, h: 708 });
  });

  it("fit width: page width fills the box, top-aligned, clipped at the bottom", () => {
    const l = pdfLayout({ ...base, fit: "width" });
    expect(l.scale).toBeCloseTo(1500 / 595, 10);
    expect(l.content).toMatchObject({ x: 0, y: 0, w: 1500 });
    expect(l.content.h).toBeCloseTo(842 * (1500 / 595), 6); // 2122.7 > 1080
    expect(l.visible).toEqual({ x: 0, y: 0, w: 1500, h: 1080 });
    expect([l.canvasWidth, l.canvasHeight]).toEqual([1500, 1080]);
  });

  it("fit width with a short page stays top-aligned", () => {
    const l = pdfLayout({ ...base, fit: "width", pageWidth: 842, pageHeight: 595 });
    expect(l.content.y).toBe(0);
    expect(l.visible?.h).toBe(Math.ceil(595 * (1500 / 842))); // 1060
  });

  it("rotation 90/270 swaps the page axes", () => {
    for (const rotation of [90, 270] as const) {
      const l = pdfLayout({ ...base, rotation });
      expect(l.rotation).toBe(rotation);
      expect(l.scale).toBeCloseTo(1500 / 842, 10); // landscape page limited by the box width
      expect(l.content.w).toBeCloseTo(1500, 6);
      expect(l.content.h).toBeCloseTo(595 * (1500 / 842), 6);
      expect(l.content.y).toBe(10); // round((1080 - 1060.3) / 2)
    }
    const l180 = pdfLayout({ ...base, rotation: 180 });
    expect(l180.visible).toEqual(pdfLayout(base).visible);
  });

  it("fit width, zoom > 100 %: anchored top-left, cut right and bottom (fixture: 150 %, 1300 px)", () => {
    const l = pdfLayout({ ...base, fit: "width", zoomPercent: 150, boxWidth: 1300 });
    const s = (1300 / 595) * 1.5;
    expect(l.scale).toBeCloseTo(s, 10);
    // The page's left edge stays at the box's left edge: line starts are visible.
    expect(l.content).toMatchObject({ x: 0, y: 0 });
    expect(l.content.w).toBeCloseTo(1950, 6);
    expect(l.visible).toEqual({ x: 0, y: 0, w: 1300, h: 1080 });
    // The visible part is the page's top-left corner: no viewport shift.
    expect([l.offsetX, l.offsetY]).toEqual([0, 0]);
  });

  it("fit width, zoom > 100 % with rotation: the rotated page is anchored top-left", () => {
    for (const rotation of [90, 180, 270] as const) {
      const l = pdfLayout({ ...base, fit: "width", rotation, zoomPercent: 200, boxWidth: 1000 });
      const pw = rotation === 180 ? 595 : 842; // rotated page width
      expect(l.rotation).toBe(rotation);
      expect(l.scale).toBeCloseTo((1000 / pw) * 2, 10);
      expect(l.content).toMatchObject({ x: 0, y: 0 });
      expect(l.content.w).toBeCloseTo(2000, 6);
      expect(l.visible).toEqual({ x: 0, y: 0, w: 1000, h: 1080 });
      expect([l.offsetX, l.offsetY]).toEqual([0, 0]);
    }
  });

  it("fit width, zoom just above 100 % already anchors left; 400 % stays left", () => {
    const l101 = pdfLayout({ ...base, fit: "width", zoomPercent: 101 });
    expect(l101.content.x).toBe(0); // centred would be round(-7.5) = -7
    const l400 = pdfLayout({ ...base, fit: "width", zoomPercent: 1000 }); // clamped to 400
    expect(l400.scale).toBeCloseTo((1500 / 595) * 4, 10);
    expect(l400.content.x).toBe(0);
    expect(l400.visible).toEqual({ x: 0, y: 0, w: 1500, h: 1080 });
  });

  it("fit width, zoom <= 100 %: still centred horizontally, top-aligned", () => {
    const l = pdfLayout({ ...base, fit: "width", zoomPercent: 50 });
    expect(l.content.w).toBeCloseTo(750, 6);
    expect(l.content).toMatchObject({ x: 375, y: 0 });
    const r = pdfLayout({ ...base, fit: "width", rotation: 90, zoomPercent: 80, boxWidth: 1000 });
    expect(r.content.w).toBeCloseTo(800, 6);
    expect(r.content).toMatchObject({ x: 100, y: 0 });
    expect(pdfLayout({ ...base, fit: "width", zoomPercent: 100 }).content.x).toBe(0);
  });

  it("fit page, zoom > 100 %: still centred, cut on all sides", () => {
    const l = pdfLayout({ ...base, zoomPercent: 200 });
    const s = (1080 / 842) * 2;
    expect(l.scale).toBeCloseTo(s, 10);
    expect(l.content.x).toBe(Math.round((1500 - 595 * s) / 2)); // -13
    expect(l.content.y).toBe(-540); // (1080 - 2160) / 2
    expect(l.visible).toEqual({ x: 0, y: 0, w: 1500, h: 1080 });
    expect([l.offsetX, l.offsetY]).toEqual([l.content.x, -540]);
    const r = pdfLayout({ ...base, rotation: 90, zoomPercent: 150 });
    expect(r.content.x).toBe(Math.round((1500 - r.content.w) / 2));
    expect(r.content.y).toBe(Math.round((1080 - r.content.h) / 2));
  });

  it("zoom below 100 % leaves a margin (fixture: page, 25 %, rotated 270, 500×400)", () => {
    const l = pdfLayout({
      ...base,
      rotation: 270,
      zoomPercent: 25,
      boxWidth: 500,
      boxHeight: 400,
    });
    const s = Math.min(500 / 842, 400 / 595) * 0.25;
    expect(l.scale).toBeCloseTo(s, 10);
    expect(l.visible).toEqual({
      x: Math.round((500 - 842 * s) / 2),
      y: Math.round((400 - 595 * s) / 2),
      w: Math.ceil(842 * s),
      h: Math.ceil(595 * s),
    });
  });

  it("renders at the real output resolution (stage scale × DPR)", () => {
    const one = pdfLayout(base);
    const two = pdfLayout({ ...base, outputScale: 2 });
    expect(two.visible).toEqual(one.visible); // layout in canvas px does not change
    expect([two.canvasWidth, two.canvasHeight]).toEqual([1528, 2160]);
    expect(two.viewportScale).toBeCloseTo(one.scale * 2, 10);
    const half = pdfLayout({ ...base, outputScale: 0.5 });
    expect([half.canvasWidth, half.canvasHeight]).toEqual([382, 540]);
    const zoomed = pdfLayout({ ...base, zoomPercent: 250, outputScale: 2 }); // cut on all sides
    expect(zoomed.content.x).toBeLessThan(0);
    expect(zoomed.offsetX).toBe(zoomed.content.x * 2);
    expect(zoomed.offsetY).toBe(zoomed.content.y * 2);
  });

  it("caps the canvas backing store", () => {
    const l = pdfLayout({ ...base, fit: "width", outputScale: 8 });
    expect(l.canvasWidth * l.canvasHeight).toBeLessThanOrEqual(MAX_CANVAS_PIXELS * 1.001);
    expect(l.outputScale).toBeLessThan(8);
    expect(l.viewportScale).toBeCloseTo(l.scale * l.outputScale, 10);
  });

  it("degenerate input: nothing visible, no canvas", () => {
    for (const bad of [
      { boxWidth: 0 },
      { boxHeight: -5 },
      { pageWidth: 0 },
      { pageHeight: Number.NaN },
    ]) {
      const l = pdfLayout({ ...base, ...bad });
      expect(l.visible).toBeNull();
      expect([l.canvasWidth, l.canvasHeight]).toEqual([0, 0]);
    }
  });

  it("invalid output scale falls back to 1", () => {
    expect(pdfLayout({ ...base, outputScale: 0 }).canvasWidth).toBe(764);
    expect(pdfLayout({ ...base, outputScale: Number.NaN }).canvasWidth).toBe(764);
  });
});

describe("clampZoom / normalizeRotation", () => {
  it("clamps zoom to 25–400 %", () => {
    expect(clampZoom(10)).toBe(25);
    expect(clampZoom(1000)).toBe(400);
    expect(clampZoom(150)).toBe(150);
    expect(clampZoom(Number.NaN)).toBe(100);
  });
  it("adds page and view rotation modulo 360", () => {
    expect(normalizeRotation(90 + 270)).toBe(0);
    expect(normalizeRotation(270 + 180)).toBe(90);
    expect(normalizeRotation(-90)).toBe(270);
    expect(normalizeRotation(720)).toBe(0);
  });
});
