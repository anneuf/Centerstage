// Measures the shared fit vectors (crates/cs-domain/tests/fit_vectors.json) in headless Chrome and
// compares the browser's line widths with the cs-domain ArimoMetrics widths (M2.4b). NOT part of
// the gate (needs Chrome). Each vector is rendered as one flow line of <StagePage> (legacy theme,
// bundled Arimo via @fontsource/arimo, page font size = vector size) and measured with a DOM Range
// over the line.
//
// Usage: npm run typecheck && node packages/renderer/scripts/measure-vectors.mjs
//        (imports the compiled renderer from packages/renderer/dist; env CHROME = Chrome path)
// Exit code 1 if any |browser - expected| exceeds MAX_ERROR_PX.
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, extname, join, normalize } from "node:path";
import { URL, fileURLToPath } from "node:url";
import process from "node:process";
import console from "node:console";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { CHROME_PATH, openPage } from "./cdp.mjs";

const MAX_ERROR_PX = 0.5;
const PORT = 15412;

const pkg = join(dirname(fileURLToPath(import.meta.url)), "..");
const repo = join(pkg, "..", "..");
const { StagePage } = await import(new URL("../dist/src/StagePage.js", import.meta.url).href);
const { vectors } = JSON.parse(
  readFileSync(join(repo, "crates", "cs-domain", "tests", "fit_vectors.json"), "utf8"),
);

const pages = vectors
  .map(
    (v, i) =>
      `<div class="vector" data-i="${i}">${renderToStaticMarkup(
        createElement(StagePage, {
          document: {
            schema: "cs.page/1",
            blocks: [{ type: "lyrics", lines: [{ spans: v.spans, chords: [] }] }],
          },
          style: { font_size_px: v.font_size_px },
        }),
      )}</div>`,
  )
  .join("\n");
const loads = vectors
  .flatMap((v) => v.spans.map((s) => [`${s.bold ? 700 : 400} ${v.font_size_px}px Arimo`, s.text]))
  .map(([font, text]) => `document.fonts.load(${JSON.stringify(font)}, ${JSON.stringify(text)})`)
  .join(",\n");
const html = `<!doctype html><html><head><meta charset="utf-8">
<link rel="stylesheet" href="/node_modules/@fontsource/arimo/400.css">
<link rel="stylesheet" href="/node_modules/@fontsource/arimo/700.css">
<style>body{margin:0;background:#000}</style></head><body>
${pages}
<script>
Promise.all([${loads}]).then(() => document.fonts.ready).then(() => { document.title = "DONE"; });
</script></body></html>`;

const types = { ".css": "text/css", ".woff2": "font/woff2", ".woff": "font/woff" };
const server = createServer((req, res) => {
  const url = new URL(req.url, "http://x");
  if (url.pathname === "/") {
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    res.end(html);
    return;
  }
  const file = normalize(join(repo, decodeURIComponent(url.pathname)));
  if (!file.startsWith(join(repo, "node_modules", "@fontsource", "arimo"))) {
    res.writeHead(404).end();
    return;
  }
  try {
    const body = readFileSync(file);
    res.writeHead(200, { "content-type": types[extname(file)] ?? "application/octet-stream" });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((resolve) => server.listen(PORT, "127.0.0.1", resolve));

const page = await openPage({ width: 1600, height: 1200 });
let measured;
let browser;
try {
  browser = await page.evaluate("navigator.userAgent");
  if (!(await page.load(`http://127.0.0.1:${PORT}/`))) throw new Error("page did not load fonts");
  measured = await page.evaluate(`[...document.querySelectorAll(".vector .cs-line")].map((l) => {
    const r = document.createRange();
    r.selectNodeContents(l);
    return r.getBoundingClientRect().width;
  })`);
} finally {
  await page.close();
  await new Promise((resolve) => server.close(resolve));
}

let maxErr = 0;
console.log(`Browser: ${browser} (${CHROME_PATH})`);
console.log(
  "| vector | size px | expected px | Chrome px | error px |\n| --- | ---: | ---: | ---: | ---: |",
);
vectors.forEach((v, i) => {
  const err = measured[i] - v.width_px;
  maxErr = Math.max(maxErr, Math.abs(err));
  console.log(
    `| ${v.name} | ${v.font_size_px} | ${v.width_px.toFixed(3)} | ${measured[i].toFixed(3)} | ${err.toFixed(3)} |`,
  );
});
console.log(`max |error| = ${maxErr.toFixed(3)} px (limit ${MAX_ERROR_PX})`);
process.exitCode = maxErr <= MAX_ERROR_PX ? 0 : 1;
