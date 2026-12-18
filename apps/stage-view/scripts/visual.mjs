// Visual check of @cs/stage-view against the approved legacy baseline (NOT part of the gate: needs
// Chrome). Builds the app with Vite, serves it, screenshots demo states at 1920×1080 in headless
// Chrome (CDP driver of @cs/renderer, DPR 1) and pixel-diffs the full screen of the
// `reconstruction` state against docs/development/legacy-reference/reconstruction-1920x1080.png.
// Other demo states are only saved for review (no baseline exists for them).
//
// Frame mask (M2.7c): the baseline has white lines along the top and left screen edge; the owner
// removed every screen-edge line (approved deviation). The compare therefore ignores the outer
// FRAME_PX-wide frame of the screen (both images painted black there before pixelmatch: 11 984 px,
// 0.578 % of the screen); the threshold still counts against the full 1920×1080. The unmasked
// diff is reported for information.
//
// Also checks in the real browser that the stage view cancels the context menu (M2.7c) and that
// the app rendered at all (a blank screen would otherwise only show up as a large diff).
//
// M2.7d: measures in the browser (DOM ranges) that no set box line and no setlist title line
// extends past the visible screen (x 1502…1920 for the set box, ≤ 1920 for the setlist) and that
// each set box line stays on one line; a violation fails the run.
//
// M2.9b: PDF view states (demo chart, src/demo/demo-chart.pdf). Reference = what the PDF must
// look like, derived without the browser: the canvas must sit exactly where pdfLayout (pure,
// unit-tested) puts the visible part of the page (main region origin + element box + layout),
// at the real output resolution (canvas px = CSS px x stage scale x DPR; checked at DPR 1, DPR 2
// and a 1280x720 window), the page must be the right one (page N of the chart has N red marker
// blocks, counted from the canvas pixels; fit width hides them: top-aligned), and it must have
// ink (dark staff/notes) on a mostly white sheet. The error state must show the error box.
// Timings: page change (pedal key) -> PDF canvas swapped in, cold (fresh browser) and warm.
//
// M3.1b (ADR-0016): stage markers in every UI locale. Demo `pause` state with `&lang=<locale>`
// and `&stale=1` (pause + offline marker together), screenshot per locale; measured in the
// browser: each marker on one line inside its region, the pause marker clear of the set box text,
// the offline marker above the clock digits' ink (screenshot pixels). A violation fails the run.
//
// M3.2e (ADR-0018): key field in the band's key notation. Demo states `keys-<key>` (English) and
// `keys-<key>-german` (set 6 "Keys": B, Bb, Bm, Bbm, B#m; synthetic). Measured in the browser:
// the key text on one line inside the key region; the English and German screenshots of the same
// slot must differ only inside the key region (nothing else moves). A violation fails the run.
//
// Usage: npm run visual -w @cs/stage-view [-- --before=<dir>]
//   (env CHROME = path to Chrome if not the Windows default)
//   --before=<dir>: also compare every pre-existing state screenshot exactly (RGB) with the
//   same-named PNG in <dir> (e.g. a copy of visual/out from before a change); any difference fails.
// Output: visual/out/*.png (git-ignored), visual/RESULTS.md (rewritten on every run).
// Exit code 1 if the diff exceeds THRESHOLD_PERCENT or a PDF check fails.
import { mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { execFileSync } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";
import os from "node:os";
import process from "node:process";
import console from "node:console";
import { build, preview } from "vite";
import { PNG } from "pngjs";
import pixelmatch from "pixelmatch";
import { CHROME_PATH, openPage } from "../../../packages/renderer/scripts/cdp.mjs";
import { pdfLayout } from "../../../packages/renderer/dist/src/pdf/pdfLayout.js";

/** Max share of differing pixels over the full 1920×1080 screen (Arimo vs the Arial baseline). */
const THRESHOLD_PERCENT = 0.25;
/** pixelmatch per-pixel colour threshold (0..1, YIQ distance); antialiased pixels are ignored. */
const PIXEL_THRESHOLD = 0.1;
const W = 1920;
const H = 1080;
const PORT = 15412;
const CLOCK = "21:34:56"; // the baseline's clock text
/** Width of the screen-edge frame excluded from the compare (the removed outer lines). */
const FRAME_PX = 2;
const STATES = [
  "pause",
  "blackout",
  "set-end",
  "set-boundary",
  "empty-page",
  "unknown-key-bpm",
  "long-labels",
  "long-names",
  "overlong-names",
];
/** PDF demo states (M2.9b) with their expected element, PDF page and visible marker blocks. */
const A4 = { pageWidth: 595, pageHeight: 842 };
const MAIN_ORIGIN = { x: 2, y: 2 }; // main region content box (regionLayout("main").content)
const PDF_STATES = {
  "pdf-page": {
    box: { x: 0, y: 0, w: 1500, h: 1080 },
    view: { pdfPage: 1, fit: "page", rotation: 0, zoom: 100 },
    markers: 1,
  },
  "pdf-width": {
    box: { x: 0, y: 0, w: 1500, h: 1080 },
    view: { pdfPage: 2, fit: "width", rotation: 0, zoom: 100 },
    markers: 0, // bottom of the page (marker blocks) is below the box: fit width is top-aligned
  },
  "pdf-mixed": {
    box: { x: 0, y: 200, w: 1500, h: 880 },
    view: { pdfPage: 3, fit: "page", rotation: 90, zoom: 80 },
    markers: 3,
  },
};
const PDF_ERROR_STATE = "pdf-error";
const PDF_ERROR_TEXT = "PDF page 9 does not exist";
/** Marker block edge (PDF units) in the demo chart. */
const MARKER_PT = 20;
const TIMING_COLD_RUNS = 3;
const TIMING_WARM_RUNS = 10;
const beforeArg = process.argv.find((a) => a.startsWith("--before="));
const beforeDir = beforeArg ? beforeArg.slice("--before=".length) : null;

/** UI locales whose stage markers are checked (M3.1b, ADR-0016). */
const MARKER_LOCALES = ["en", "de", "fr", "it", "es"];

/** Set 6 keys (M3.2e): demo states `keys-<name>` (English) and `keys-<name>-german`. */
const KEY_NAMES = ["b", "bb", "bm", "bbm", "bism"];

/** States whose text extents are measured in the browser (set box fit, setlist wrap; M2.7d). */
const MEASURED = ["reconstruction", "long-labels", "long-names", "overlong-names"];

// Canonical path (Windows: real drive-letter case). With a lowercase `d:` cwd Vite otherwise
// resolves React under two differently cased ids, bundles it twice and the app renders nothing.
const app = realpathSync.native(join(dirname(fileURLToPath(import.meta.url)), ".."));
const repo = join(app, "..", "..");
const out = join(app, "visual", "out");
const outDir = join(app, "dist", "web"); // dist/ is ignored by git, eslint, prettier, vitest
const ref = join(repo, "docs", "development", "legacy-reference");
const baselinePath = join(ref, "reconstruction-1920x1080.png");
const reconstructionUrl = pathToFileURL(join(ref, "reconstruction.html")).href;
mkdirSync(out, { recursive: true });

const expected = PNG.sync.read(readFileSync(baselinePath));

/** Copy of `png` with the outer FRAME_PX frame painted opaque black. */
function maskFrame(png) {
  const m = new PNG({ width: W, height: H });
  png.data.copy(m.data);
  for (let y = 0; y < H; y++)
    for (let x = 0; x < W; x++) {
      if (x >= FRAME_PX && x < W - FRAME_PX && y >= FRAME_PX && y < H - FRAME_PX) continue;
      const i = (y * W + x) * 4;
      m.data[i] = m.data[i + 1] = m.data[i + 2] = 0;
      m.data[i + 3] = 255;
    }
  return m;
}
const expectedMasked = maskFrame(expected);
const opts = { threshold: PIXEL_THRESHOLD };

function compare(name, actual) {
  const diff = new PNG({ width: W, height: H });
  const n = pixelmatch(maskFrame(actual).data, expectedMasked.data, diff.data, W, H, opts);
  const unmasked = pixelmatch(actual.data, expected.data, null, W, H, opts);
  writeFileSync(join(out, `${name}.png`), PNG.sync.write(actual));
  writeFileSync(join(out, `${name}-diff.png`), PNG.sync.write(diff));
  const pct = (p) => (100 * p) / (W * H);
  return {
    name,
    pixels: n,
    percent: pct(n),
    unmaskedPixels: unmasked,
    unmaskedPercent: pct(unmasked),
  };
}

/** A `contextmenu` event on the page body: true if the page cancelled it. */
const CONTEXT_MENU_PREVENTED = `(() => {
  const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2 });
  document.body.dispatchEvent(e);
  return e.defaultPrevented;
})()`;

/** Text extents (DOM ranges, CSS px = screen px at this viewport) of set box lines and titles. */
const MEASURE = `(() => {
  const rects = (el) => {
    const r = document.createRange();
    r.selectNodeContents(el);
    return [...r.getClientRects()].filter((x) => x.width > 0);
  };
  const lines = (el) => new Set(rects(el).map((x) => Math.round(x.top))).size;
  const set = [...document.querySelectorAll(".cs-set-lines > div")].map((el) => {
    const rs = rects(el);
    const span = el.firstElementChild;
    return {
      cls: el.className,
      fontPx: parseFloat(getComputedStyle(span).fontSize),
      lines: lines(el),
      left: Math.min(...rs.map((x) => x.left)),
      right: Math.max(...rs.map((x) => x.right)),
      top: el.getBoundingClientRect().top,
      bottom: el.getBoundingClientRect().bottom,
    };
  });
  const entries = [...document.querySelectorAll(".cs-entry")];
  const titleRight = Math.max(...entries.flatMap((el) => rects(el).map((x) => x.right)));
  const maxLines = Math.max(...entries.map(lines));
  return { set, titleRight, maxTitleLines: maxLines };
})()`;

/** Measurement violations: text past the visible area or a set box line wrapped. */
function violations(m) {
  const v = [];
  for (const l of m.set) {
    if (l.lines !== 1) v.push(`${l.cls}: ${l.lines} lines`);
    if (l.left < 1502 - 0.01 || l.right > 1920 + 0.01)
      v.push(`${l.cls}: x ${l.left.toFixed(2)}…${l.right.toFixed(2)}`);
  }
  if (m.titleRight > 1920 + 0.01) v.push(`setlist title right ${m.titleRight.toFixed(2)}`);
  return v;
}

/** Marker extents (M3.1b): markers, their regions and the text they must not cover. */
const MARKER_MEASURE = `(() => {
  const box = (el) => {
    if (!el) return null;
    const r = el.getBoundingClientRect();
    return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, text: el.textContent };
  };
  const textRects = (el) => {
    const r = document.createRange();
    r.selectNodeContents(el);
    return [...r.getClientRects()].filter((x) => x.width > 0)
      .map((x) => ({ left: x.left, right: x.right, top: x.top, bottom: x.bottom }));
  };
  const lines = (el) => new Set(textRects(el).map((x) => Math.round(x.top))).size;
  const pause = document.querySelector(".cs-pause-marker");
  const stale = document.querySelector(".cs-stale-marker");
  return {
    pause: box(pause), pauseLines: pause ? lines(pause) : 0,
    stale: box(stale), staleLines: stale ? lines(stale) : 0,
    setRegion: box(document.querySelector(".cs-region-set")),
    clockRegion: box(document.querySelector(".cs-region-clock")),
    setText: [...document.querySelectorAll(".cs-set-lines > div")].flatMap(textRects),
    clockText: textRects(document.querySelector(".cs-clock")),
  };
})()`;

/** Key field extents (M3.2e): the key text, its font size and the key region's content box. */
const KEY_MEASURE = `(() => {
  const el = document.querySelector(".cs-key");
  const r = document.createRange();
  r.selectNodeContents(el);
  const rects = [...r.getClientRects()].filter((x) => x.width > 0);
  const content = document.querySelector(".cs-region-key .cs-region-content").getBoundingClientRect();
  const region = document.querySelector(".cs-region-key").getBoundingClientRect();
  return {
    text: el.textContent,
    fontPx: parseFloat(getComputedStyle(el).fontSize),
    lines: new Set(rects.map((x) => Math.round(x.top))).size,
    left: Math.min(...rects.map((x) => x.left)),
    right: Math.max(...rects.map((x) => x.right)),
    width: rects.reduce((w, x) => w + x.width, 0),
    content: { left: content.left, right: content.right, top: content.top, bottom: content.bottom },
    region: { left: region.left, right: region.right, top: region.top, bottom: region.bottom },
  };
})()`;

/** Key field violations of one measurement. */
function keyViolations(m) {
  const v = [];
  if (!m.text) v.push("no key text");
  if (m.lines !== 1) v.push(`${m.lines} lines`);
  if (m.left < m.content.left - 0.01 || m.right > m.content.right + 0.01)
    v.push(
      `text x ${m.left.toFixed(1)}…${m.right.toFixed(1)} outside ${m.content.left}…${m.content.right}`,
    );
  return v;
}

/** Pixels (RGB) that differ between two screenshots outside `box` (CSS px = screen px). */
function diffOutside(a, b, box) {
  let n = 0;
  for (let y = 0; y < H; y++)
    for (let x = 0; x < W; x++) {
      if (x >= box.left && x < box.right && y >= box.top && y < box.bottom) continue;
      const i = (y * W + x) * 4;
      if (
        a.data[i] !== b.data[i] ||
        a.data[i + 1] !== b.data[i + 1] ||
        a.data[i + 2] !== b.data[i + 2]
      )
        n++;
    }
  return n;
}

/** The key region of a screenshot as its own PNG (for side-by-side review). */
function crop(png, box) {
  const x0 = Math.floor(box.left);
  const y0 = Math.floor(box.top);
  const w = Math.ceil(box.right) - x0;
  const h = Math.ceil(box.bottom) - y0;
  const c = new PNG({ width: w, height: h });
  for (let y = 0; y < h; y++)
    png.data.copy(c.data, y * w * 4, ((y0 + y) * W + x0) * 4, ((y0 + y) * W + x0 + w) * 4);
  return c;
}

const overlaps = (a, b) =>
  a.left < b.right - 0.01 &&
  b.left < a.right - 0.01 &&
  a.top < b.bottom - 0.01 &&
  b.top < a.bottom - 0.01;
const inside = (a, r) =>
  a.left >= r.left - 0.01 &&
  a.right <= r.right + 0.01 &&
  a.top >= r.top - 0.01 &&
  a.bottom <= r.bottom + 0.01;

/** Topmost row of clock digit ink (cyan, #00FFFF) inside the clock box of a screenshot. */
function clockInkTop(png) {
  for (let y = 882; y < 980; y++)
    for (let x = 1502; x < W; x++) {
      const i = (y * W + x) * 4;
      if (png.data[i] < 100 && png.data[i + 1] > 150 && png.data[i + 2] > 150) return y;
    }
  return Infinity;
}

/** Marker violations of one locale. */
function markerViolations(m) {
  const v = [];
  if (!m.pause) v.push("no pause marker");
  if (!m.stale) v.push("no offline marker");
  if (v.length) return v;
  if (m.pauseLines !== 1) v.push(`pause marker: ${m.pauseLines} lines`);
  if (m.staleLines !== 1) v.push(`offline marker: ${m.staleLines} lines`);
  if (!inside(m.pause, m.setRegion)) v.push("pause marker outside the set box");
  if (!inside(m.stale, m.clockRegion)) v.push("offline marker outside the clock box");
  if (m.setText.some((t) => overlaps(m.pause, t))) v.push("pause marker covers set box text");
  // The clock's line box is taller than its digits: the marker must end above the digits' ink
  // (cyan pixels counted in the screenshot) or left of the digits.
  const clockLeft = Math.min(...m.clockText.map((t) => t.left));
  if (m.stale.bottom > m.clockInkTop + 0.01 && m.stale.right > clockLeft + 0.01)
    v.push(
      `offline marker touches the clock digits (bottom ${m.stale.bottom.toFixed(1)} > ink top ${m.clockInkTop})`,
    );
  return v;
}

/** In-page probe of every PDF view: state, canvas geometry and pixel statistics. */
const PDF_PROBE = `(() => [...document.querySelectorAll(".cs-pdf-view")].map((v) => {
  const c = v.querySelector("canvas");
  const host = v.querySelector(".cs-pdf-host");
  const out = {
    state: v.dataset.pdfState, error: v.dataset.pdfError ?? null, page: Number(v.dataset.pdfPage),
    status: v.querySelector(".cs-asset-status")?.textContent ?? null,
    start: Number(host?.dataset.pdfStart), ready: Number(host?.dataset.pdfReady),
    canvas: null,
  };
  if (c) {
    const r = c.getBoundingClientRect();
    const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
    let dark = 0, red = 0, white = 0;
    for (let i = 0; i < d.length; i += 4) {
      const R = d[i], G = d[i + 1], B = d[i + 2];
      if (R < 128 && G < 128 && B < 128) dark++;
      else if (R > 150 && G < 80 && B < 80) red++;
      else if (R > 240 && G > 240 && B > 240) white++;
    }
    out.canvas = { width: c.width, height: c.height, x: r.left, y: r.top, w: r.width, h: r.height,
      pixels: c.width * c.height, dark, red, white };
  }
  return out;
}))()`;

/** Waits until no PDF view is loading (ready or error). */
async function waitPdf(page, timeoutMs = 20000) {
  const t0 = Date.now();
  for (;;) {
    const views = await page.evaluate(PDF_PROBE);
    if (views.length && views.every((v) => v.state !== "loading")) return views;
    if (Date.now() - t0 > timeoutMs) throw new Error(`PDF still loading: ${JSON.stringify(views)}`);
    await sleep(50);
  }
}

/** Expected canvas of a PDF state at a stage scale × DPR. */
function expectedPdf(spec, stageScale, dpr) {
  const l = pdfLayout({
    ...A4,
    rotation: spec.view.rotation,
    fit: spec.view.fit,
    zoomPercent: spec.view.zoom,
    boxWidth: spec.box.w,
    boxHeight: spec.box.h,
    outputScale: stageScale * dpr,
  });
  return {
    layout: l,
    // CSS px in the window (the 16:9 stage canvas fills 1920×1080 and 1280×720 exactly)
    x: (MAIN_ORIGIN.x + spec.box.x + l.visible.x) * stageScale,
    y: (MAIN_ORIGIN.y + spec.box.y + l.visible.y) * stageScale,
    w: l.visible.w * stageScale,
    h: l.visible.h * stageScale,
  };
}

/** Checks one probed PDF view against its expectation; returns a list of violations. */
function checkPdf(name, spec, v, stageScale, dpr) {
  if (!v) return [`${name}: no PDF view`];
  const e = expectedPdf(spec, stageScale, dpr);
  const bad = [];
  if (v.state !== "ready") bad.push(`${name}: state ${v.state} (${v.error})`);
  if (v.page !== spec.view.pdfPage) bad.push(`${name}: page ${v.page}`);
  const c = v.canvas;
  if (!c) return [...bad, `${name}: no canvas`];
  if (c.width !== e.layout.canvasWidth || c.height !== e.layout.canvasHeight)
    bad.push(
      `${name}: canvas ${c.width}×${c.height}, expected ${e.layout.canvasWidth}×${e.layout.canvasHeight}`,
    );
  for (const k of ["x", "y", "w", "h"])
    if (Math.abs(c[k] - e[k]) > 0.02)
      bad.push(`${name}: ${k} ${c[k].toFixed(3)}, expected ${e[k].toFixed(3)}`);
  if (c.dark < c.pixels * 0.005) bad.push(`${name}: too little ink (${c.dark} dark px)`);
  if (c.white < c.pixels * 0.5) bad.push(`${name}: sheet not mostly white (${c.white} white px)`);
  const block = (MARKER_PT * e.layout.scale * e.layout.outputScale) ** 2;
  const markers = c.red / block;
  if (Math.round(markers) !== spec.markers)
    bad.push(`${name}: ${markers.toFixed(2)} marker blocks, expected ${spec.markers}`);
  return bad;
}

/** Page change by pedal key in the page; resolves when a PDF view shows `pdfPage` (swap time). */
const STEP_TIMING = (key, pdfPage) => `(async () => {
  const t0 = performance.now();
  for (const t of ["keydown", "keyup"])
    window.dispatchEvent(new KeyboardEvent(t, { key: ${JSON.stringify(key)} }));
  for (;;) {
    const v = document.querySelector(".cs-pdf-view");
    const ready = Number(v?.querySelector(".cs-pdf-host")?.dataset.pdfReady);
    if (v && v.dataset.pdfState === "ready" && Number(v.dataset.pdfPage) === ${pdfPage} && ready > t0) {
      await new Promise((r) => requestAnimationFrame(() => r()));
      return { swapMs: ready - t0, nextFrameMs: performance.now() - t0 };
    }
    if (v?.dataset.pdfState === "error") return { error: v.dataset.pdfError };
    if (performance.now() - t0 > 20000) return { error: "timeout" };
    await new Promise((r) => setTimeout(r, 2));
  }
})()`;

/** Exact RGB compare of two PNG files: number of differing pixels (or a size mismatch). */
function exactDiff(aPath, bPath) {
  const a = PNG.sync.read(readFileSync(aPath));
  const b = PNG.sync.read(readFileSync(bPath));
  if (a.width !== b.width || a.height !== b.height) return { pixels: -1, note: "size differs" };
  let n = 0;
  for (let i = 0; i < a.data.length; i += 4)
    if (
      a.data[i] !== b.data[i] ||
      a.data[i + 1] !== b.data[i + 1] ||
      a.data[i + 2] !== b.data[i + 2]
    )
      n++;
  return { pixels: n };
}

await build({ root: app, base: "./", logLevel: "warn", build: { outDir, emptyOutDir: true } });
const server = await preview({
  root: app,
  logLevel: "warn",
  build: { outDir },
  preview: { port: PORT, strictPort: true, host: "127.0.0.1" },
});
const url = (state, font = "arimo", extra = "") =>
  `http://127.0.0.1:${PORT}/index.html?state=${state}&clock=${CLOCK}&font=${font}${extra}`;

const page = await openPage({ width: W, height: H });
const results = [];
const pdfChecks = [];
const timings = { cold: [], warmNewPage: [], warmBack: [] };
let chromeVersion;
let contextMenuPrevented;
const measures = [];
const markers = [];
const keyChecks = [];
try {
  chromeVersion = await page.evaluate("navigator.userAgent");
  await page.load(reconstructionUrl, 1500);
  results.push(compare("control-reconstruction", PNG.sync.read(await page.screenshot())));
  if (!(await page.load(url("reconstruction")))) throw new Error("app did not signal DONE");
  const regions = await page.evaluate("document.querySelectorAll('.cs-region').length");
  if (regions !== 7) throw new Error(`stage view rendered ${regions} regions, expected 7`);
  contextMenuPrevented = await page.evaluate(CONTEXT_MENU_PREVENTED);
  results.push(compare("stage-view-reconstruction", PNG.sync.read(await page.screenshot())));
  if (!(await page.load(url("reconstruction", "arial")))) throw new Error("arial run failed");
  results.push(compare("stage-view-arial", PNG.sync.read(await page.screenshot())));
  for (const s of STATES) {
    if (!(await page.load(url(s)))) throw new Error(`state ${s} did not signal DONE`);
    writeFileSync(join(out, `state-${s}.png`), await page.screenshot());
  }
  // Stage markers in every UI locale (M3.1b): pause + offline marker together.
  for (const l of MARKER_LOCALES) {
    if (!(await page.load(url("pause", "arimo", `&lang=${l}&stale=1`))))
      throw new Error(`markers ${l} did not signal DONE`);
    const shot = await page.screenshot();
    writeFileSync(join(out, `locale-markers-${l}.png`), shot);
    const m = {
      ...(await page.evaluate(MARKER_MEASURE)),
      clockInkTop: clockInkTop(PNG.sync.read(shot)),
    };
    markers.push({ locale: l, ...m, violations: markerViolations(m) });
  }
  // Key notation (M3.2e): the same slot in English and German.
  for (const k of KEY_NAMES) {
    const run = {};
    for (const [notation, suffix] of [
      ["english", ""],
      ["german", "-german"],
    ]) {
      const state = `keys-${k}${suffix}`;
      if (!(await page.load(url(state)))) throw new Error(`state ${state} did not signal DONE`);
      const shot = await page.screenshot();
      writeFileSync(join(out, `state-${state}.png`), shot);
      const m = await page.evaluate(KEY_MEASURE);
      const png = PNG.sync.read(shot);
      writeFileSync(
        join(out, `key-field-${k}-${notation}.png`),
        PNG.sync.write(crop(png, m.region)),
      );
      run[notation] = { ...m, png, violations: keyViolations(m) };
    }
    const outside = diffOutside(run.english.png, run.german.png, run.german.region);
    const violations = [
      ...run.english.violations.map((v) => `en: ${v}`),
      ...run.german.violations.map((v) => `de: ${v}`),
    ];
    if (outside !== 0) violations.push(`${outside} px differ outside the key region`);
    keyChecks.push({
      key: k,
      english: { ...run.english, png: undefined },
      german: { ...run.german, png: undefined },
      outside,
      violations,
    });
  }
  for (const s of MEASURED) {
    if (!(await page.load(url(s)))) throw new Error(`state ${s} did not signal DONE`);
    const m = await page.evaluate(MEASURE);
    measures.push({ state: s, ...m, violations: violations(m) });
  }
  // PDF states (M2.9b), DPR 1, 1920×1080.
  for (const [s, spec] of Object.entries(PDF_STATES)) {
    if (!(await page.load(url(s)))) throw new Error(`state ${s} did not signal DONE`);
    const [v] = await waitPdf(page);
    writeFileSync(join(out, `state-${s}.png`), await page.screenshot());
    pdfChecks.push({
      run: `${s} (1920×1080, DPR 1)`,
      probe: v,
      violations: checkPdf(s, spec, v, 1, 1),
    });
  }
  if (!(await page.load(url(PDF_ERROR_STATE)))) throw new Error("pdf-error did not signal DONE");
  {
    const [v] = await waitPdf(page);
    writeFileSync(join(out, `state-${PDF_ERROR_STATE}.png`), await page.screenshot());
    const bad = [];
    if (v?.state !== "error" || v.error !== "page") bad.push(`state ${v?.state} / ${v?.error}`);
    if (!v?.status?.startsWith(PDF_ERROR_TEXT)) bad.push(`error text ${JSON.stringify(v?.status)}`);
    if (v?.canvas) bad.push("canvas present in the error state");
    pdfChecks.push({ run: `${PDF_ERROR_STATE} (error box)`, probe: v, violations: bad });
  }
} finally {
  await page.close();
}

// Output resolution: DPR 2 (3840×2160 device px) and a 1280×720 window (stage scale 2/3).
try {
  for (const run of [
    { label: "DPR 2", tag: "dpr2", width: W, height: H, dpr: 2, stageScale: 1, port: 15421 },
    {
      label: "1280×720",
      tag: "1280x720",
      width: 1280,
      height: 720,
      dpr: 1,
      stageScale: 1280 / 1920,
      port: 15422,
    },
  ]) {
    const p = await openPage({
      width: run.width,
      height: run.height,
      deviceScaleFactor: run.dpr,
      port: run.port,
    });
    try {
      for (const s of ["pdf-page", "pdf-mixed"]) {
        if (!(await p.load(url(s)))) throw new Error(`${s} (${run.label}) did not signal DONE`);
        const [v] = await waitPdf(p);
        writeFileSync(join(out, `state-${s}-${run.tag}.png`), await p.screenshot());
        pdfChecks.push({
          run: `${s} (${run.label})`,
          probe: v,
          violations: checkPdf(s, PDF_STATES[s], v, run.stageScale, run.dpr),
        });
      }
    } finally {
      await p.close();
    }
  }

  // Timings (demo, same-origin preview server): pedal key → PDF canvas swapped in.
  for (let i = 0; i < TIMING_COLD_RUNS; i++) {
    const p = await openPage({ width: W, height: H, port: 15423 + i });
    try {
      if (!(await p.load(url("before-charts"))))
        throw new Error("before-charts did not signal DONE");
      timings.cold.push(await p.evaluate(STEP_TIMING("PageDown", 1)));
      if (i === 0) {
        for (let k = 0; k < TIMING_WARM_RUNS; k++) {
          timings.warmNewPage.push(await p.evaluate(STEP_TIMING("PageDown", 2)));
          timings.warmBack.push(await p.evaluate(STEP_TIMING("PageUp", 1)));
        }
      }
    } finally {
      await p.close();
    }
  }
} finally {
  await new Promise((resolve) => server.httpServer.close(resolve));
}

// Pre-existing states vs screenshots from before a change (exact RGB).
const beforeCompare = [];
if (beforeDir) {
  for (const name of [
    "stage-view-reconstruction",
    "stage-view-arial",
    ...STATES.map((s) => `state-${s}`),
  ]) {
    beforeCompare.push({
      name,
      ...exactDiff(join(out, `${name}.png`), join(beforeDir, `${name}.png`)),
    });
  }
}

const main = results.find((r) => r.name === "stage-view-reconstruction");
const measuredOk =
  measures.length === MEASURED.length && measures.every((m) => !m.violations.length);
// 3 PDF states + error state at DPR 1, 2 states each at DPR 2 and 1280×720.
const pdfOk =
  pdfChecks.length === Object.keys(PDF_STATES).length + 1 + 4 &&
  pdfChecks.every((c) => !c.violations.length);
const timingOk = [...timings.cold, ...timings.warmNewPage, ...timings.warmBack].every(
  (t) => !t.error,
);
const beforeOk = beforeCompare.every((b) => b.pixels === 0);
const markersOk =
  markers.length === MARKER_LOCALES.length && markers.every((m) => !m.violations.length);
const keysOk =
  keyChecks.length === KEY_NAMES.length && keyChecks.every((k) => !k.violations.length);
const pass =
  main.percent <= THRESHOLD_PERCENT &&
  contextMenuPrevented === true &&
  measuredOk &&
  pdfOk &&
  timingOk &&
  beforeOk &&
  markersOk &&
  keysOk;
const stats = (xs) => {
  const v = xs.map((x) => x.swapMs).sort((a, b) => a - b);
  const f = (q) => v[Math.min(v.length - 1, Math.floor(q * v.length))]?.toFixed(1) ?? "–";
  return `n ${v.length}, min ${f(0)}, median ${f(0.5)}, max ${f(1)}`;
};
let gitRev = "?";
try {
  gitRev = execFileSync("git", ["rev-parse", "--short", "HEAD"], { cwd: repo }).toString().trim();
} catch {
  // not a git checkout
}

const md = `# @cs/stage-view – visual check results

Generated by \`npm run visual -w @cs/stage-view\` (scripts/visual.mjs); rewritten on every run.

- Date: ${new Date().toISOString()} · base commit ${gitRev} (plus working tree)
- Host: ${os.platform()} ${os.release()} · Node ${process.version}
- Browser: ${chromeVersion} (${CHROME_PATH}), headless, ${W}×${H}, DPR 1
- Baseline: \`docs/development/legacy-reference/reconstruction-1920x1080.png\`, **full screen**
- App state: demo \`?state=reconstruction&clock=${CLOCK}\` (synthetic content equal to the reconstruction)
- Compare: pixelmatch, per-pixel threshold ${PIXEL_THRESHOLD}, antialiased pixels ignored
- **Mask:** the outer ${FRAME_PX} px screen-edge frame is excluded (both images black there): the
  baseline's top/left screen-edge lines were removed by the owner (2026-11-30, M2.7c, approved
  deviation). Shares are of the full 1920×1080 screen; "unmasked" = without the mask, for info.
- Context menu on the stage view (demo mode, real Chrome): ${contextMenuPrevented ? "cancelled" : "NOT cancelled"}
- **Acceptance: stage-view-reconstruction ≤ ${THRESHOLD_PERCENT} % differing pixels (masked), the context menu cancelled, no text past the visible screen (measured below), the stage markers of every locale fit, all PDF checks and timing runs passed${beforeDir ? " and the pre-existing states pixel-identical to `--before`" : ""} → ${pass ? "PASS" : "FAIL"}**

| Run | Differing px (masked) | Share of screen | Unmasked px | Unmasked share | Diff image (git-ignored) |
| --- | ---: | ---: | ---: | ---: | --- |
${results.map((r) => `| ${r.name} | ${r.pixels} | ${r.percent.toFixed(3)} % | ${r.unmaskedPixels} | ${r.unmaskedPercent.toFixed(3)} % | \`visual/out/${r.name}-diff.png\` |`).join("\n")}

- \`control-reconstruction\`: the baseline HTML re-rendered on this host (environment check).
- \`stage-view-reconstruction\`: the app (bundled Arimo, product) vs the baseline (system Arial).
- \`stage-view-arial\`: the app with the system Arial (\`&font=arial\`) – isolates layout from
  glyph differences between Arimo and Arial.
- Sensitivity (baseline vs itself shifted, NOTES.md): whole screen 1 px down 0.71 %, only the
  right column 1 px down 0.30 % – both above the threshold; a single small region is not.

## Text extents (browser DOM ranges, M2.7d)

Set box lines must stay on one line inside x 1502…1920; setlist title lines must end at x ≤ 1920.

| State | Show name (px, x from…to, y) | Set label (px, x from…to, y) | Setlist max right | Max title lines | Violations |
| --- | --- | --- | ---: | ---: | --- |
${measures
  .map((m) => {
    const l = (cls) => {
      const x = m.set.find((e) => e.cls === cls);
      return x
        ? `${x.fontPx} px, ${x.left.toFixed(1)}…${x.right.toFixed(1)}, ${x.top.toFixed(1)}…${x.bottom.toFixed(1)}`
        : "–";
    };
    return `| ${m.state} | ${l("cs-show-name")} | ${l("cs-set-label")} | ${m.titleRight.toFixed(1)} | ${m.maxTitleLines} | ${m.violations.join("; ") || "none"} |`;
  })
  .join("\n")}

## Stage markers per UI locale (M3.1b, ADR-0016)

Demo \`?state=pause&lang=<locale>&stale=1\`: pause marker (set box) and offline marker (clock box)
together. Each must be one line inside its region, the pause marker must not cover set box text,
the offline marker must end above the clock digits' ink (or left of them). **Markers → ${markersOk ? "PASS" : "FAIL"}**

| Locale | Pause marker (text, x from…to, y) | Offline marker (text, x from…to, y) | Clock digit ink from y | Screenshot (git-ignored) | Violations |
| --- | --- | --- | ---: | --- | --- |
${markers
  .map((m) => {
    const b = (x) =>
      x
        ? `${x.text}, ${x.left.toFixed(1)}…${x.right.toFixed(1)}, ${x.top.toFixed(1)}…${x.bottom.toFixed(1)}`
        : "–";
    return `| ${m.locale} | ${b(m.pause)} | ${b(m.stale)} | ${m.clockInkTop} | \`visual/out/locale-markers-${m.locale}.png\` | ${m.violations.join("; ") || "none"} |`;
  })
  .join("\n")}

## Key notation (M3.2e, ADR-0018)

Demo \`?state=keys-<key>\` (English band) and \`keys-<key>-german\` (German band), set 6 "Keys"
(synthetic). The key text must be one line inside the key region's content box; the two
screenshots of a slot must be identical outside the key region. **Keys → ${keysOk ? "PASS" : "FAIL"}**

| Stored key | English (text, font px, text x from…to) | German (text, font px, text x from…to) | Region content x | Px differing outside the key region | Crops (git-ignored) | Violations |
| --- | --- | --- | --- | ---: | --- | --- |
${keyChecks
  .map((k) => {
    const f = (m) => `${m.text}, ${m.fontPx} px, ${m.left.toFixed(1)}…${m.right.toFixed(1)}`;
    return `| ${k.key} | ${f(k.english)} | ${f(k.german)} | ${k.german.content.left}…${k.german.content.right} | ${k.outside} | \`visual/out/key-field-${k.key}-english.png\`, \`-german.png\` | ${k.violations.join("; ") || "none"} |`;
  })
  .join("\n")}

## PDF views (M2.9b)

Demo chart \`src/demo/demo-chart.pdf\` (synthetic). Expected canvas = \`pdfLayout\` of the
element box (pure, unit-tested) at stage scale × DPR; page identity = red marker blocks counted
from the canvas pixels (page N has N; fit width hides them); ink = dark px ≥ 0.5 %, white ≥ 50 %.
**PDF checks → ${pdfOk ? "PASS" : "FAIL"}**

| Run | State | Page | Canvas px | CSS rect (x, y, w×h) | Dark / red / white px | Violations |
| --- | --- | ---: | --- | --- | --- | --- |
${pdfChecks
  .map((c) => {
    const v = c.probe ?? {};
    const k = v.canvas;
    const rect = k
      ? `${k.x.toFixed(1)}, ${k.y.toFixed(1)}, ${k.w.toFixed(1)}×${k.h.toFixed(1)}`
      : "–";
    const px = k ? `${k.dark} / ${k.red} / ${k.white}` : (v.status ?? "–");
    return `| ${c.run} | ${v.state}${v.error ? ` (${v.error})` : ""} | ${v.page} | ${k ? `${k.width}×${k.height}` : "–"} | ${rect} | ${px} | ${c.violations.join("; ") || "none"} |`;
  })
  .join("\n")}

Timings (headless Chrome, demo via the Vite preview server on 127.0.0.1): pedal key (PageDown) on
the stage page → PDF canvas swapped into the DOM (\`swapMs\`; the next frame follows within one
frame). Cold = fresh browser profile (pdf.js chunk, worker, document and fonts loaded on demand);
warm = same document cached, a different page (page 1 → 2) or back (2 → 1).

- Cold (lyrics page → PDF page 1): ${stats(timings.cold)} ms
- Warm, new page of the cached PDF (1 → 2, fit width): ${stats(timings.warmNewPage)} ms
- Warm, back (2 → 1): ${stats(timings.warmBack)} ms
${
  beforeDir
    ? `
## Pre-existing states vs before the change (exact RGB, \`--before\`)

| Screenshot | Differing px |
| --- | ---: |
${beforeCompare.map((b) => `| ${b.name} | ${b.pixels}${b.note ? ` (${b.note})` : ""} |`).join("\n")}
`
    : ""
}
## Other states (screenshots only, no baseline; git-ignored)

${[...STATES, ...Object.keys(PDF_STATES), PDF_ERROR_STATE].map((s) => `- \`visual/out/state-${s}.png\``).join("\n")}
- Key notation: \`visual/out/state-keys-<key>.png\`, \`state-keys-<key>-german.png\`
- DPR 2 / 1280×720: \`visual/out/state-pdf-page-dpr2.png\`, \`state-pdf-mixed-dpr2.png\`,
  \`state-pdf-page-1280x720.png\`, \`state-pdf-mixed-1280x720.png\`
`;
writeFileSync(join(app, "visual", "RESULTS.md"), md);
console.log(
  JSON.stringify(
    {
      pass,
      threshold: THRESHOLD_PERCENT,
      contextMenuPrevented,
      results,
      measures,
      pdfChecks: pdfChecks.map((c) => ({ run: c.run, violations: c.violations })),
      timings,
      beforeCompare,
      keyChecks: keyChecks.map((k) => ({
        key: k.key,
        english: k.english.text,
        german: k.german.text,
        violations: k.violations,
      })),
      markers: markers.map((m) => ({
        locale: m.locale,
        pause: m.pause,
        stale: m.stale,
        violations: m.violations,
      })),
    },
    null,
    1,
  ),
);
process.exitCode = pass ? 0 : 1;
