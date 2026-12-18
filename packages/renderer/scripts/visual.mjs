// Visual test of @cs/renderer against the approved legacy baseline (NOT part of the gate: needs
// Chrome). Builds visual/ with Vite, serves it, screenshots it at 1920×1080 in headless Chrome
// (CDP, DPR 1), crops the main area (0,0 1500×1080) and pixel-diffs it against the same crop of
// docs/development/legacy-reference/reconstruction-1920x1080.png.
//
// M2.9c: PDF standard font check (`?page=pdf-fonts`, visual/pdfFonts.tsx): a synthetic PDF with
// non-embedded Helvetica (4 styles), Times and Courier, rendered by <StagePage> with pdf.js. The
// Helvetica lines must be drawn with the shipped Arimo files (fetched, no Liberation request) and
// match a reference drawn with the same Arimo files as FontFace (differing ink share
// ≤ PDF_FONT_MAX_DIFF), clearly closer than a serif reference (negative control); Times and
// Courier (Foxit) must have ink.
//
// Usage: npm run visual -w @cs/renderer   (env CHROME = path to Chrome if not the Windows default)
// Output: visual/out/*.png (git-ignored), visual/RESULTS.md (rewritten on every run).
// Exit code 1 if the Arimo diff exceeds THRESHOLD_PERCENT or the PDF font check fails.
/* global document, window, performance -- pdfFontProbe runs in the page */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { execFileSync } from "node:child_process";
import os from "node:os";
import process from "node:process";
import console from "node:console";
import { build, preview } from "vite";
import { PNG } from "pngjs";
import pixelmatch from "pixelmatch";
import { CHROME_PATH, openPage } from "./cdp.mjs";
import { pdfjsAssets } from "../vite/pdfjsAssets.mjs";

/** Max share of differing pixels in the main-area crop (Arimo vs the Arial baseline). */
const THRESHOLD_PERCENT = 0.25;
/** pixelmatch per-pixel colour threshold (0..1, YIQ distance); antialiasing pixels are ignored. */
const PIXEL_THRESHOLD = 0.1;
const CROP = { x: 0, y: 0, w: 1500, h: 1080 };
/**
 * PDF font check: max share of ink pixels (dark in either image) that differ strongly between the
 * pdf.js rendering and the Arimo reference, per Helvetica line; the serif control must differ at
 * least SERIF_FACTOR times more.
 */
const PDF_FONT_MAX_DIFF = 0.1;
const SERIF_FACTOR = 3;
/** [name, baseline px, Helvetica?] – mirrors PDF_FONT_LINES in visual/pdfFonts.tsx. */
const FONT_LINES = [
  ["Helvetica", 60, true],
  ["Helvetica-Bold", 130, true],
  ["Helvetica-Oblique", 200, true],
  ["Helvetica-BoldOblique", 270, true],
  ["Times-Roman (Foxit)", 360, false],
  ["Courier (Foxit)", 440, false],
];
const ARIMO_TTF = [
  "Arimo-Regular.ttf",
  "Arimo-Bold.ttf",
  "Arimo-Italic.ttf",
  "Arimo-BoldItalic.ttf",
];

/** Runs in the pdf-fonts page: PDF state, fetched font files, per-line pixel comparison. */
function pdfFontProbe(LINES) {
  const view = document.querySelector(".cs-pdf-view");
  const pdf = view?.querySelector(".cs-pdf-host canvas");
  const refA = document.querySelector("#ref-arimo");
  const refS = window.refSerif;
  const fonts = performance
    .getEntriesByType("resource")
    .filter((e) => e.name.includes("/standard_fonts/"))
    .map((e) => ({ name: e.name.split("/").pop(), status: e.responseStatus, by: e.initiatorType }));
  const res = { state: view?.dataset.pdfState, error: view?.dataset.pdfError ?? null, fonts };
  if (!pdf || !refA || !refS) return { ...res, lines: [] };
  const w = pdf.width;
  const h = pdf.height;
  const lum = (c) => {
    const d = c.getContext("2d").getImageData(0, 0, w, h).data;
    const out = new Uint8Array(w * h);
    for (let i = 0; i < out.length; i++) {
      out[i] = (d[i * 4] * 299 + d[i * 4 + 1] * 587 + d[i * 4 + 2] * 114) / 1000;
    }
    return out;
  };
  const P = lum(pdf);
  const A = lum(refA);
  const S = lum(refS);
  const rows = (y0, y1, fn) => {
    for (let y = Math.max(0, y0); y < Math.min(h, y1); y++) {
      for (let x = 0; x < w; x++) fn(y * w + x);
    }
  };
  const compare = (R, y0, y1) => {
    let ink = 0;
    let diff = 0;
    rows(y0, y1, (i) => {
      if (P[i] < 128 || R[i] < 128) {
        ink++;
        if (Math.abs(P[i] - R[i]) > 96) diff++;
      }
    });
    return ink ? diff / ink : 1;
  };
  res.size = [w, h];
  res.lines = LINES.map(([name, baseline, helvetica]) => {
    let ink = 0;
    rows(baseline - 36, baseline + 12, (i) => {
      if (P[i] < 128) ink++;
    });
    return {
      name,
      ink,
      arimo: helvetica ? compare(A, baseline - 36, baseline + 12) : null,
      serif: helvetica ? compare(S, baseline - 36, baseline + 12) : null,
    };
  });
  return res;
}
const PDF_FONT_PROBE = `(${pdfFontProbe.toString()})(${JSON.stringify(FONT_LINES)})`;

function checkFonts(p) {
  if (!p) return ["no probe result"];
  const bad = [];
  if (p.state !== "ready") bad.push(`PDF state ${p.state} (${p.error})`);
  if (p.size?.[0] !== 1000 || p.size?.[1] !== 520) bad.push(`PDF canvas ${JSON.stringify(p.size)}`);
  for (const f of ARIMO_TTF) {
    // pdf.js's requests (through StageBinaryDataFactory) are `fetch`; the reference canvas loads
    // the same files as FontFace (`css`/`other`), which does not count.
    const e = p.fonts.find((x) => x.name === f && x.by === "fetch");
    if (!e) bad.push(`${f} not fetched by pdf.js`);
    else if (e.status !== 200) bad.push(`${f}: HTTP ${e.status}`);
  }
  const names = p.fonts.map((f) => f.name);
  if (names.some((n) => /liberation/i.test(n)))
    bad.push(`Liberation requested: ${names.join(", ")}`);
  if (p.lines.length !== FONT_LINES.length) bad.push(`${p.lines.length} lines probed`);
  for (const l of p.lines) {
    if (l.ink < 2000) bad.push(`${l.name}: too little ink (${l.ink} px)`);
    if (l.arimo === null) continue;
    if (l.arimo > PDF_FONT_MAX_DIFF) {
      bad.push(`${l.name}: ${(l.arimo * 100).toFixed(2)} % differs from the Arimo reference`);
    }
    if (l.serif < l.arimo * SERIF_FACTOR) {
      bad.push(`${l.name}: serif control not distinct (${(l.serif * 100).toFixed(2)} %)`);
    }
  }
  return bad;
}
const PORT = 15411;

const pkg = join(dirname(fileURLToPath(import.meta.url)), "..");
const repo = join(pkg, "..", "..");
const visual = join(pkg, "visual");
const out = join(visual, "out");
const baselinePath = join(
  repo,
  "docs",
  "development",
  "legacy-reference",
  "reconstruction-1920x1080.png",
);
const reconstructionUrl = pathToFileURL(
  join(repo, "docs", "development", "legacy-reference", "reconstruction.html"),
).href;
mkdirSync(out, { recursive: true });

function crop(png) {
  const c = new PNG({ width: CROP.w, height: CROP.h });
  PNG.bitblt(png, c, CROP.x, CROP.y, CROP.w, CROP.h, 0, 0);
  return c;
}

function compare(name, actualPng, expected) {
  const actual = crop(actualPng);
  const diff = new PNG({ width: CROP.w, height: CROP.h });
  const n = pixelmatch(actual.data, expected.data, diff.data, CROP.w, CROP.h, {
    threshold: PIXEL_THRESHOLD,
  });
  writeFileSync(join(out, `${name}.png`), PNG.sync.write(actual));
  writeFileSync(join(out, `${name}-diff.png`), PNG.sync.write(diff));
  return { name, pixels: n, percent: (100 * n) / (CROP.w * CROP.h) };
}

await build({
  root: visual,
  base: "./",
  logLevel: "warn",
  plugins: [pdfjsAssets()],
  build: { outDir: join(visual, "dist"), emptyOutDir: true },
});
const server = await preview({
  root: visual,
  logLevel: "warn",
  build: { outDir: join(visual, "dist") },
  preview: { port: PORT, strictPort: true, host: "127.0.0.1" },
});
const base = `http://127.0.0.1:${PORT}/index.html`;

const expected = crop(PNG.sync.read(readFileSync(baselinePath)));
writeFileSync(join(out, "baseline-crop.png"), PNG.sync.write(expected));

const page = await openPage({ width: 1920, height: 1080 });
const results = [];
let chordProbe;
let fontProbe;
let chromeVersion;
try {
  chromeVersion = await page.evaluate("navigator.userAgent");
  // Control: the reconstruction itself, re-rendered here, vs the committed baseline.
  await page.load(reconstructionUrl, 1500);
  results.push(compare("control-reconstruction", PNG.sync.read(await page.screenshot()), expected));
  for (const font of ["arimo", "arial"]) {
    if (!(await page.load(`${base}?page=reconstruction&font=${font}`))) {
      throw new Error(`page did not signal DONE (${font})`);
    }
    results.push(compare(`renderer-${font}`, PNG.sync.read(await page.screenshot()), expected));
  }
  // Chord geometry: label left edge vs anchored character, label inside the chord row.
  if (!(await page.load(`${base}?page=chords`))) throw new Error("chord page did not load");
  writeFileSync(join(out, "chords.png"), await page.screenshot());
  chordProbe = await page.evaluate(`(() => {
    const res = [];
    for (const lineEl of document.querySelectorAll(".cs-line")) {
      const texts = [];
      const walk = document.createTreeWalker(lineEl, NodeFilter.SHOW_TEXT);
      while (walk.nextNode()) {
        if (!walk.currentNode.parentElement.closest(".cs-chord")) texts.push(walk.currentNode);
      }
      const lineBox = lineEl.getBoundingClientRect();
      for (const ch of lineEl.querySelectorAll(".cs-chord")) {
        const at = Number(ch.dataset.at);
        let pos = 0, x = null;
        for (const t of texts) {
          if (at < pos + t.data.length) {
            const r = document.createRange();
            r.setStart(t, at - pos); r.setEnd(t, at - pos + 1);
            x = r.getBoundingClientRect().left; break;
          }
          pos += t.data.length;
        }
        if (x === null && texts.length) {
          const t = texts[texts.length - 1], r = document.createRange();
          r.setStart(t, t.data.length - 1); r.setEnd(t, t.data.length);
          x = r.getBoundingClientRect().right;
        }
        const b = ch.getBoundingClientRect();
        res.push({ at, symbol: ch.textContent, dx: b.left - x,
                   top: b.top - lineBox.top, height: b.height });
      }
    }
    return res;
  })()`);
  // Standard fonts in a PDF (M2.9c).
  if (!(await page.load(`${base}?page=pdf-fonts`))) throw new Error("pdf-fonts page did not load");
  writeFileSync(join(out, "pdf-fonts.png"), await page.screenshot());
  fontProbe = await page.evaluate(PDF_FONT_PROBE);
} finally {
  await page.close();
  await new Promise((resolve) => server.httpServer.close(resolve));
}

const maxDx = Math.max(...chordProbe.map((c) => Math.abs(c.dx)));
const fontViolations = checkFonts(fontProbe);
const arimo = results.find((r) => r.name === "renderer-arimo");
const pass = arimo.percent <= THRESHOLD_PERCENT && fontViolations.length === 0;
const pct = (v) => (v === null ? "–" : `${(v * 100).toFixed(2)} %`);
const fontRows = (fontProbe?.lines ?? [])
  .map((l) => `| ${l.name} | ${l.ink} | ${pct(l.arimo)} | ${pct(l.serif)} |`)
  .join("\n");
const fontFiles = (fontProbe?.fonts ?? [])
  .map((f) => `\`${f.name}\` (${f.by}, ${f.status})`)
  .join(", ");
const fontBad = fontViolations.length
  ? `\nViolations:\n\n${fontViolations.map((v) => `- ${v}`).join("\n")}\n`
  : "";
const fmt = (r) =>
  `| ${r.name} | ${r.pixels} | ${r.percent.toFixed(3)} % | \`visual/out/${r.name}-diff.png\` |`;
let gitRev = "?";
try {
  gitRev = execFileSync("git", ["rev-parse", "--short", "HEAD"], { cwd: repo }).toString().trim();
} catch {
  // not a git checkout
}

const md = `# @cs/renderer – visual test results

Generated by \`npm run visual -w @cs/renderer\` (scripts/visual.mjs); rewritten on every run.

- Date: ${new Date().toISOString()} · base commit ${gitRev} (plus working tree)
- Host: ${os.platform()} ${os.release()} · Node ${process.version}
- Browser: ${chromeVersion} (${CHROME_PATH}), headless, 1920×1080, DPR 1
- Baseline: \`docs/development/legacy-reference/reconstruction-1920x1080.png\`, crop main area
  x ${CROP.x}, y ${CROP.y}, ${CROP.w}×${CROP.h} (incl. the left/top 2 px box border drawn by the harness)
- Compare: pixelmatch, per-pixel threshold ${PIXEL_THRESHOLD}, antialiased pixels ignored
- **Acceptance: renderer-arimo ≤ ${THRESHOLD_PERCENT} % differing pixels and the PDF standard font check (below) → ${pass ? "PASS" : "FAIL"}**

| Run | Differing px | Share of crop | Diff image (git-ignored) |
| --- | ---: | ---: | --- |
${results.map(fmt).join("\n")}

- \`control-reconstruction\`: the baseline HTML re-rendered on this host (environment check).
- \`renderer-arimo\`: \`<StagePage>\` with the legacy theme and the bundled Arimo font (product).
- \`renderer-arial\`: same with the system Arial (what the baseline uses) – isolates layout from
  glyph differences.

## Chord anchors (synthetic chord page, \`visual/out/chords.png\`)

Label left edge minus anchored character left edge (end-of-line anchor: right edge of the last
character); \`top\` = label top relative to the line box (chord row starts at 0).

| at | symbol | dx (px) | top (px) | height (px) |
| ---: | --- | ---: | ---: | ---: |
${chordProbe.map((c) => `| ${c.at} | ${c.symbol} | ${c.dx.toFixed(3)} | ${c.top.toFixed(2)} | ${c.height.toFixed(2)} |`).join("\n")}

Max |dx|: ${maxDx.toFixed(3)} px.

## PDF standard fonts (M2.9c, \`visual/out/pdf-fonts.png\`)

Synthetic PDF with non-embedded standard fonts, rendered by \`<StagePage>\` (pdf.js, fit page,
scale 1). Screenshot top: the PDF; below: the Helvetica lines drawn by the browser with the
shipped Arimo files. Diff = share of ink pixels (luminance < 128 in either image) whose luminance
differs by more than 96. Acceptance: Helvetica lines vs Arimo reference ≤ ${pct(PDF_FONT_MAX_DIFF)},
serif control ≥ ${SERIF_FACTOR}× that, Times/Courier have ink, the four Arimo files fetched, no
Liberation request → **${fontViolations.length ? "FAIL" : "PASS"}**

- PDF view state: ${fontProbe?.state ?? "?"}${fontProbe?.error ? ` (${fontProbe.error})` : ""}
- Standard font files fetched: ${fontFiles}

| Line | Ink px (PDF) | Diff vs Arimo ref | Diff vs serif ref |
| --- | ---: | ---: | ---: |
${fontRows}
${fontBad}`;
writeFileSync(join(visual, "RESULTS.md"), md);
console.log(
  JSON.stringify(
    { pass, threshold: THRESHOLD_PERCENT, results, maxChordDx: maxDx, fontProbe, fontViolations },
    null,
    1,
  ),
);
process.exitCode = pass ? 0 : 1;
