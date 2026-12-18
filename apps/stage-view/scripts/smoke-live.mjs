// End-to-end smoke of the live stage view and the local admin against the real stage server
// (M2.7b). NOT part of the gate: needs Chrome and a Rust build. Synthetic fixtures only.
//
// 1. builds the web app (dist/web) and cs-stage-server (debug),
// 2. temp data dir + config (free port, web_root = dist/web, foot switch off), imports
//    tests/fixtures/repos/small,
// 3. starts the server; headless Chrome opens /admin and / (two browsers),
// 4. admin: load "Show 1 Zarn", start, page/song steps, go to, start set, a browser pedal key on
//    the stage view,
//    blackout on/off – after each step the stage view, the admin and GET /api/v1/status must agree,
// 5. kills the server (hard), checks the stale marker, restarts it, checks the stage view
//    reconnects to the same position,
// 6. end show via the confirmation step.
// Also (M2.7c): the stage view cancels the browser context menu, the admin page does not.
// 7. (M2.9b) PDF pages: a second temp stage box imports tests/fixtures/repos/medium; "Show 2 Kel",
//    set "Set 2 Velosa", song 2 has 5 pdf_view pages (fit page, rotation 90, fit width with two
//    pdf_pages at 150 %, and a text box + rotated PDF at 25 % + PNG image). The stage view gets
//    the bytes from GET /api/v1/assets/{hash}; every PDF canvas must be non-blank (ink on a white
//    sheet), the image must load, no element may show the error box. Timings: pedal key on the
//    stage page → PDF canvas swapped in (cold = first PDF in a fresh browser; warm = cached).
// 8. (M2.9c) fast double press: two PageDown presses on the stage page, 55 ms key-up → key-down
//    (just past the 50 ms key debounce), must give exactly 2 revisions and pages and no more
//    (the live client keeps one pending press while the first command is in flight); run once
//    with timers and once with a busy main thread that forces the pending slot (page 1 → 3 → 5).
//
// 9. (M3.1b) the admin page in every UI locale (en, de, fr, it, es): `?lang=`, connected, no
//    text wider than its box or the window; screenshots visual/out/smoke-admin-<locale>.png.
//
// Usage: npm run smoke -w @cs/stage-view   (env CHROME = path to Chrome if not the Windows default)
// Output: visual/out/smoke-*.png and visual/out/smoke-results.json (git-ignored).
/* global fetch */
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import net from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";
import process from "node:process";
import console from "node:console";
import { build } from "vite";
import { openPage } from "../../../packages/renderer/scripts/cdp.mjs";

const W = 1920;
const H = 1080;
// Canonical path (Windows drive-letter case): see scripts/visual.mjs (duplicate React otherwise).
const app = realpathSync.native(join(dirname(fileURLToPath(import.meta.url)), ".."));
const repo = join(app, "..", "..");
const webRoot = join(app, "dist", "web");
const out = join(app, "visual", "out");
const fixture = join(repo, "tests", "fixtures", "repos", "small");
const fixtureMedium = join(repo, "tests", "fixtures", "repos", "medium");
const PDF_SHOW = "Show 2 Kel";
/** Set and song (0-based) of the PDF arrangement in PDF_SHOW (medium fixture). */
const PDF_SET = 0;
const PDF_SONG = 1;
const PDF_PAGES = 5;
/** Pause between pedal presses in the PDF phase (ms). */
const PEDAL_GAP_MS = 300;
/** Fast double press: hold time and key-up → next key-down (each just past the 50 ms debounce). */
const PRESS_HOLD_MS = 55;
const DOUBLE_PRESS_GAP_MS = 55;
const exe = join(
  repo,
  "target",
  "debug",
  process.platform === "win32" ? "cs-stage-server.exe" : "cs-stage-server",
);
mkdirSync(out, { recursive: true });

const log = [];
const note = (msg) => {
  log.push(msg);
  console.log(msg);
};

function freePort() {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.once("error", reject);
    s.listen(0, "127.0.0.1", () => {
      const { port } = s.address();
      s.close(() => resolve(port));
    });
  });
}

async function waitFor(what, fn, timeoutMs = 15000) {
  const t0 = Date.now();
  for (;;) {
    const v = await fn();
    if (v) return { value: v, ms: Date.now() - t0 };
    if (Date.now() - t0 > timeoutMs) throw new Error(`timeout waiting for ${what}`);
    await sleep(100);
  }
}

// ---- build
await build({ root: app, logLevel: "warn", build: { outDir: webRoot, emptyOutDir: true } });
execFileSync("cargo", ["build", "-q", "-p", "cs-stage-server", "--locked"], {
  cwd: repo,
  stdio: "inherit",
});

// ---- temp stage box
const tmp = mkdtempSync(join(tmpdir(), "cs-smoke-"));
const port = await freePort();
const band = JSON.parse(readFileSync(join(fixture, "band.json"), "utf8")).id;
let config = join(tmp, "config.json");
writeFileSync(
  config,
  JSON.stringify({
    band_id: band,
    data_dir: "data",
    display_name: "Smoke stage",
    foot_switch: { enabled: false },
    http: { port, web_root: webRoot },
  }),
);
execFileSync(exe, ["import", config, fixture], { stdio: "inherit" });
note(`temp dir ${tmp}, port ${port}`);

let server = null;
async function startServer() {
  const child = spawn(exe, [config], { stdio: ["ignore", "ignore", "pipe"] });
  let stderr = "";
  child.stderr.on("data", (d) => (stderr += d.toString()));
  await waitFor("server listening", () => /listening on 127\.0\.0\.1:\d+/.test(stderr), 30000);
  server = child;
}
function killServer() {
  return new Promise((resolve) => {
    if (!server) return resolve();
    server.once("exit", () => resolve());
    server.kill("SIGKILL");
    server = null;
  });
}

let base = `http://127.0.0.1:${port}`;
const status = async () => (await fetch(`${base}/api/v1/status`)).json();

/** In-page probe of the stage page's asset elements (PDF views and images). */
const ASSET_PROBE = `(() => ({
  label: document.querySelector(".cs-page-label")?.textContent ?? null,
  pdf: [...document.querySelectorAll(".cs-pdf-view")].map((v) => {
    const c = v.querySelector("canvas");
    const o = {
      state: v.dataset.pdfState, error: v.dataset.pdfError ?? null, page: Number(v.dataset.pdfPage),
      pages: Number(v.dataset.pdfPages), asset: v.dataset.asset,
      ready: Number(v.querySelector(".cs-pdf-host")?.dataset.pdfReady),
      start: Number(v.querySelector(".cs-pdf-host")?.dataset.pdfStart), canvas: null,
    };
    if (c) {
      const d = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
      let dark = 0, white = 0;
      for (let i = 0; i < d.length; i += 4) {
        if (d[i] < 128 && d[i + 1] < 128 && d[i + 2] < 128) dark++;
        else if (d[i] > 240 && d[i + 1] > 240 && d[i + 2] > 240) white++;
      }
      const r = c.getBoundingClientRect();
      o.canvas = { width: c.width, height: c.height, x: r.left, y: r.top, w: r.width, h: r.height,
        pixels: c.width * c.height, dark, white };
    }
    return o;
  }),
  images: [...document.querySelectorAll(".cs-image-view")].map((v) => {
    const img = v.querySelector("img");
    return { state: v.dataset.imageState ?? null, loaded: !!img && img.complete && img.naturalWidth > 0,
      src: img?.getAttribute("src") ?? null };
  }),
  placeholders: document.querySelectorAll(".cs-asset-placeholder").length,
  errors: document.querySelectorAll(".cs-asset-status-error").length,
}))()`;

/**
 * Pedal key on the stage page (in-page clock): resolves when the page label reads `label` and
 * every PDF view is ready with a canvas swapped in after the key (or reports an error).
 */
const PEDAL_TO_PDF = (key, label) => `(async () => {
  const t0 = performance.now();
  for (const t of ["keydown", "keyup"])
    window.dispatchEvent(new KeyboardEvent(t, { key: ${JSON.stringify(key)} }));
  for (;;) {
    const views = [...document.querySelectorAll(".cs-pdf-view")];
    const lab = document.querySelector(".cs-page-label")?.textContent;
    const ready = views.map((v) => Number(v.querySelector(".cs-pdf-host")?.dataset.pdfReady));
    if (lab === ${JSON.stringify(label)} && views.length &&
        views.every((v, i) => v.dataset.pdfState === "ready" && ready[i] > t0)) {
      await new Promise((r) => requestAnimationFrame(() => r()));
      return { swapMs: Math.max(...ready) - t0, nextFrameMs: performance.now() - t0 };
    }
    const err = views.find((v) => v.dataset.pdfState === "error");
    if (lab === ${JSON.stringify(label)} && err) return { error: err.dataset.pdfError };
    if (performance.now() - t0 > 10000) return { error: "timeout at " + lab };
    await new Promise((r) => setTimeout(r, 2));
  }
})()`;

/** Violations of one probed PDF page (non-blank canvas, no error, image loaded). */
function pdfPageViolations(p) {
  const bad = [];
  if (!p.pdf.length) bad.push("no PDF view");
  for (const v of p.pdf) {
    if (v.state !== "ready") bad.push(`PDF ${v.asset?.slice(0, 8)} state ${v.state} (${v.error})`);
    const c = v.canvas;
    if (!c) bad.push(`PDF ${v.asset?.slice(0, 8)}: no canvas`);
    else if (c.dark < c.pixels * 0.002 || c.white < c.pixels * 0.3)
      bad.push(
        `PDF ${v.asset?.slice(0, 8)}: blank? dark ${c.dark}, white ${c.white} of ${c.pixels}`,
      );
  }
  for (const i of p.images) if (!i.loaded) bad.push(`image ${i.src} not loaded`);
  if (p.placeholders) bad.push(`${p.placeholders} placeholder(s)`);
  if (p.errors) bad.push(`${p.errors} error box(es)`);
  return bad;
}

let admin;
let stage;
const results = { port, steps: [] };
try {
  await startServer();
  admin = await openPage({ width: W, height: H, port: 15431 });
  stage = await openPage({ width: W, height: H, port: 15432 });
  await admin.load(`${base}/admin?lang=en`, 1500); // no DONE handshake on the admin page
  if (!(await stage.load(`${base}/`))) throw new Error("stage view did not signal DONE");

  const q = (page, sel, prop = "textContent") =>
    page.evaluate(`document.querySelector(${JSON.stringify(sel)})?.${prop} ?? null`);
  const click = async (sel) => {
    const ok = await admin.evaluate(
      `(() => { const b = document.querySelector(${JSON.stringify(sel)}); if (!b || b.disabled) return false; b.click(); return true; })()`,
    );
    if (!ok) throw new Error(`cannot click ${sel}`);
  };
  const adminReady = () =>
    waitFor(
      "admin connected",
      async () => (await q(admin, "[data-connection]", "dataset.connection")) === "connected",
    );
  await adminReady();

  // Context menu (M2.7c): blocked on the stage view, normal on the admin page.
  const contextMenuPrevented = (page) =>
    page.evaluate(`(() => {
      const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2 });
      document.body.dispatchEvent(e);
      return e.defaultPrevented;
    })()`);
  results.contextMenu = {
    stagePrevented: await contextMenuPrevented(stage),
    adminPrevented: await contextMenuPrevented(admin),
  };
  note(
    `context menu prevented: stage ${results.contextMenu.stagePrevented}, admin ${results.contextMenu.adminPrevented}`,
  );
  if (results.contextMenu.stagePrevented !== true || results.contextMenu.adminPrevented !== false)
    throw new Error("context menu: expected blocked on the stage view only");

  /** Stage view, admin and server status agree on the position. */
  async function agree(label) {
    const s = await status();
    const expectLabel = s.view ? `${s.view.page}/${s.view.page_count}` : null;
    await waitFor(`stage + admin at revision ${s.revision} (${label})`, async () => {
      const adminRev = await q(admin, '[data-field="revision"]');
      const stageLabel = await q(stage, ".cs-page-label");
      const blackout = (await q(stage, ".cs-stage-view", "dataset.blackout")) === "true";
      const stageOk = s.blackout ? blackout : stageLabel === expectLabel;
      return adminRev === String(s.revision) && stageOk;
    });
    const row = {
      step: label,
      revision: s.revision,
      phase: s.phase,
      blackout: s.blackout,
      server: s.view
        ? `set ${s.position.set_index} entry ${s.position.entry_index} page ${s.position.page}/${s.view.page_count}`
        : null,
      admin: {
        set: await q(admin, '[data-field="set"]'),
        song: await q(admin, '[data-field="song"]'),
        page: await q(admin, '[data-field="page"]'),
      },
      stage: s.blackout
        ? "blackout"
        : {
            page: await q(stage, ".cs-page-label"),
            song: await q(stage, ".cs-entry-current"),
            set: await q(stage, ".cs-region-set"),
          },
    };
    results.steps.push(row);
    note(`${label}: ${JSON.stringify(row)}`);
    return s;
  }

  async function step(label, sel) {
    const before = (await status()).revision;
    await click(sel);
    await waitFor(`${label} applied`, async () => (await status()).revision > before);
    return agree(label);
  }

  // Load a show (phase idle → prepared).
  const shows = await (await fetch(`${base}/api/v1/shows`)).json();
  const show = shows.find((s) => s.name === "Show 1 Zarn") ?? shows[0];
  note(`shows: ${shows.map((s) => s.name).join(", ")}`);
  await waitFor("show list", () =>
    q(admin, `[data-show-id="${show.id}"] button`, "disabled === false"),
  );
  await click(`[data-show-id="${show.id}"] button`);
  await waitFor("prepared", async () => (await status()).phase === "prepared");
  await agree("load show");
  await step("start", '[data-action="start"]');
  await step("next page", '[data-action="next_page"]');
  await step("next page", '[data-action="next_page"]');
  await step("next song", '[data-action="next_song"]');
  await step("next page", '[data-action="next_page"]');
  await step("prev page", '[data-action="prev_page"]');

  // Go to (set 2, song 2, page 3) and start set (Zugabe) through the admin selects.
  const choose = (id, value) =>
    admin.evaluate(
      `(() => { const s = document.getElementById(${JSON.stringify(id)}); const set = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set; set.call(s, ${JSON.stringify(String(value))}); s.dispatchEvent(new Event("change", { bubbles: true })); })()`,
    );
  await choose("cs-goto-set", 1);
  await choose("cs-goto-song", 1);
  await choose("cs-goto-page", 3);
  await step("go to set 2, song 2, page 3", '[data-action="goto"]');
  await choose("cs-goto-set", 2);
  await step("start set 3", '[data-action="start_set"]');
  await step("prev page (back across the set boundary)", '[data-action="prev_page"]');

  // Browser pedal key on the stage view (foot switch not attached on Windows).
  {
    const before = (await status()).revision;
    await stage.evaluate(
      `(() => { for (const t of ["keydown", "keyup"]) window.dispatchEvent(new KeyboardEvent(t, { key: "PageDown" })); })()`,
    );
    await waitFor("pedal applied", async () => (await status()).revision > before);
    await agree("pedal PageDown on the stage view");
  }

  await sleep(400);
  writeFileSync(join(out, "smoke-admin.png"), await admin.screenshot());
  writeFileSync(join(out, "smoke-stage.png"), await stage.screenshot());

  // Admin page in every UI locale (M3.1b, ADR-0016) in a third browser (the main admin page
  // stays as it is): connected, screenshot, and no text wider than its box or the window.
  {
    const loc = await openPage({ width: W, height: H, port: 15435 });
    results.adminLocales = {};
    try {
      for (const l of ["en", "de", "fr", "it", "es"]) {
        await loc.load(`${base}/admin?lang=${l}`, 1500);
        await waitFor(
          `admin ${l} connected`,
          async () => (await q(loc, "[data-connection]", "dataset.connection")) === "connected",
        );
        await sleep(300);
        writeFileSync(join(out, `smoke-admin-${l}.png`), await loc.screenshot());
        const r = await loc.evaluate(`(() => ({
          lang: document.documentElement.lang,
          title: document.title,
          pageWider: document.documentElement.scrollWidth > innerWidth,
          clipped: [...document.querySelectorAll("button, label, select, option, h1, h2, p, dt, dd")]
            .filter((e) => e.scrollWidth > e.clientWidth + 1 && getComputedStyle(e).overflowX !== "visible")
            .map((e) => e.textContent.slice(0, 40)),
          pastWindow: [...document.querySelectorAll("button, label, select, h1, h2, p")]
            .filter((e) => e.getBoundingClientRect().right > innerWidth + 1)
            .map((e) => e.textContent.slice(0, 40)),
        }))()`);
        results.adminLocales[l] = r;
        note(`admin ${l}: ${JSON.stringify(r)}`);
        if (r.lang !== l) throw new Error(`admin ?lang=${l} rendered ${r.lang}`);
        if (r.pageWider || r.clipped.length || r.pastWindow.length)
          throw new Error(`admin ${l}: text does not fit: ${JSON.stringify(r)}`);
      }
    } finally {
      await loc.close();
    }
  }

  await step("blackout on", '[data-action="blackout_on"]');
  writeFileSync(join(out, "smoke-stage-blackout.png"), await stage.screenshot());
  await step("blackout off", '[data-action="blackout_off"]');

  // Kill the server: the stage view keeps the page and shows the stale marker.
  const beforeKill = await agree("before kill");
  const labelBefore = await q(stage, ".cs-page-label");
  await killServer();
  const stale = await waitFor(
    "stale marker",
    async () => (await q(stage, ".cs-stage-view", "dataset.stale")) === "true",
  );
  results.staleAfterMs = stale.ms;
  const labelStale = await q(stage, ".cs-page-label");
  note(`server killed: stale marker after ${stale.ms} ms, page label kept: ${labelStale}`);
  if (labelStale !== labelBefore) throw new Error("page changed while disconnected");
  writeFileSync(join(out, "smoke-stage-offline.png"), await stage.screenshot());
  await waitFor(
    "admin disconnected",
    async () => (await q(admin, "[data-connection]", "dataset.connection")) !== "connected",
  );
  writeFileSync(join(out, "smoke-admin-offline.png"), await admin.screenshot());
  await sleep(4000); // let the backoff reach its cap

  // Restart: same position, revision and session (restored from the stage DB).
  const t0 = Date.now();
  await startServer();
  const started = Date.now() - t0;
  const back = await waitFor(
    "stage reconnected",
    async () => (await q(stage, ".cs-stage-view", "dataset.stale")) == null,
    15000,
  );
  results.reconnect = { serverStartMs: started, staleClearedAfterStartMs: back.ms };
  const after = await agree("after restart");
  note(`restart: server up after ${started} ms, stage reconnected ${back.ms} ms later`);
  if (after.revision !== beforeKill.revision || after.session_id !== beforeKill.session_id) {
    throw new Error("state not restored");
  }
  if ((await q(stage, ".cs-page-label")) !== labelBefore)
    throw new Error("page differs after restart");
  writeFileSync(join(out, "smoke-stage-reconnected.png"), await stage.screenshot());
  await adminReady();

  // End show: needs the confirmation step.
  await click('[data-action="end_show"]');
  if ((await status()).phase === "ended") throw new Error("end show without confirmation");
  await waitFor("confirm button", () =>
    q(admin, '[data-action="end_show_confirm"]', "disabled === false"),
  );
  writeFileSync(join(out, "smoke-admin-confirm.png"), await admin.screenshot());
  await step("end show (confirmed)", '[data-action="end_show_confirm"]');
  const loadEnabled = await q(admin, `[data-show-id="${show.id}"] button`, "disabled === false");
  note(`after end: load show enabled = ${loadEnabled}`);
  if (!loadEnabled) throw new Error("load show not enabled after end");

  // ---- 7. PDF pages in live mode (M2.9b): second stage box with the medium fixture.
  await admin.close();
  await stage.close();
  admin = stage = undefined;
  await killServer();
  const port2 = await freePort();
  config = join(tmp, "config-medium.json");
  writeFileSync(
    config,
    JSON.stringify({
      band_id: JSON.parse(readFileSync(join(fixtureMedium, "band.json"), "utf8")).id,
      data_dir: "data-medium",
      display_name: "Smoke stage (PDF)",
      foot_switch: { enabled: false },
      http: { port: port2, web_root: webRoot },
    }),
  );
  execFileSync(exe, ["import", config, fixtureMedium], { stdio: "inherit" });
  base = `http://127.0.0.1:${port2}`;
  await startServer();
  const pdf = { pages: [], timings: {} };
  results.pdf = pdf;
  // The stage box serves the asset bytes and the pdf.js data the renderer fetches.
  const head = async (path) => {
    const r = await fetch(`${base}${path}`);
    await r.arrayBuffer();
    return `${r.status} ${r.headers.get("content-type")}`;
  };
  pdf.served = {
    asset: await head(
      "/api/v1/assets/0d55cde203cc03a92cfe9a4f904aaf1bcf14306d6fc64ea208c47e8fc2a105d1",
    ),
    standardFont: await head("/pdfjs/standard_fonts/Arimo-Regular.ttf"),
    // Liberation Sans (GPL) must not be shipped (owner decision M2.9c).
    liberation: await head("/pdfjs/standard_fonts/LiberationSans-Regular.ttf"),
    wasm: await head("/pdfjs/wasm/openjpeg.wasm"),
  };
  note(`served: ${JSON.stringify(pdf.served)}`);
  if (!pdf.served.asset.startsWith("200 application/pdf")) throw new Error("asset not served");
  if (!pdf.served.standardFont.startsWith("200")) throw new Error("pdf.js fonts not served");
  if (!pdf.served.liberation.startsWith("404")) throw new Error("Liberation Sans is still served");

  admin = await openPage({ width: W, height: H, port: 15433 });
  stage = await openPage({ width: W, height: H, port: 15434 });
  await admin.load(`${base}/admin?lang=en`, 1500);
  if (!(await stage.load(`${base}/`))) throw new Error("stage view (PDF box) did not signal DONE");
  await adminReady();
  const shows2 = await (await fetch(`${base}/api/v1/shows`)).json();
  const pdfShow = shows2.find((x) => x.name === PDF_SHOW);
  if (!pdfShow) throw new Error(`${PDF_SHOW} missing in the medium fixture`);
  await waitFor("show list", () =>
    q(admin, `[data-show-id="${pdfShow.id}"] button`, "disabled === false"),
  );
  await click(`[data-show-id="${pdfShow.id}"] button`);
  await waitFor("prepared", async () => (await status()).phase === "prepared");
  await step("start (PDF show)", '[data-action="start"]');
  // Last page of the song before the PDF song, so the pedal key goes into the PDF (cold).
  await choose("cs-goto-set", PDF_SET);
  await choose("cs-goto-song", PDF_SONG - 1);
  const lastPage = await admin.evaluate(`document.getElementById("cs-goto-page").options.length`);
  await choose("cs-goto-page", lastPage);
  await step(`go to the page before the PDF song (${lastPage})`, '[data-action="goto"]');
  pdf.before = await stage.evaluate(ASSET_PROBE);

  const shoot = async (name) => writeFileSync(join(out, `${name}.png`), await stage.screenshot());
  const visit = async (key, n, kind) => {
    const t = await stage.evaluate(PEDAL_TO_PDF(key, `${n}/${PDF_PAGES}`));
    const probe = await stage.evaluate(ASSET_PROBE);
    const violations = t.error
      ? [`${t.error}`, ...pdfPageViolations(probe)]
      : pdfPageViolations(probe);
    pdf.pages.push({ key, page: n, kind, timing: t, probe, violations });
    note(
      `PDF ${kind} ${key} → ${n}/${PDF_PAGES}: ${JSON.stringify(t)} ${violations.join("; ") || "ok"}`,
    );
    return t;
  };
  await visit("PageDown", 1, "cold (first PDF in this browser)");
  await shoot("smoke-pdf-page1");
  await agree("PDF page 1");
  for (let n = 2; n <= PDF_PAGES; n++) {
    await sleep(PEDAL_GAP_MS);
    await visit("PageDown", n, n === 5 ? "new asset (pdf.js warm, document cold)" : "warm");
    await shoot(`smoke-pdf-page${n}`);
  }
  // Presses spaced like a real pedal (each waits for its PDF page anyway); fast presses: step 8.
  for (let n = PDF_PAGES - 1; n >= 1; n--) {
    await sleep(PEDAL_GAP_MS);
    await visit("PageUp", n, "warm (back)");
  }
  await agree("PDF back on page 1");

  // ---- 8. fast double press (M2.9c): two PageDown presses, each held PRESS_HOLD_MS, the second
  // going down DOUBLE_PRESS_GAP_MS after the first key-up – the fastest one pedal can produce two
  // gestures through the 50 ms debounce. Each run must give exactly 2 revisions and pages.
  // The page's WebSocket send is wrapped to count the command sends at the second key-up:
  // - "timers": presses timed with setTimeout (the page keeps processing messages). On loopback
  //   the first command usually ends before the second press, so it is sent at once.
  // - "busy main thread": the same presses as one synchronous busy-wait (like a long render
  //   blocking the page): the first command's result/state cannot be processed before the second
  //   press, so the second press MUST wait in the live client's pending slot (1 send at its
  //   key-up) and go out with the next revision once the state is handled.
  /** Runs one double press on the stage page; returns timings and the command sends. */
  const DOUBLE_PRESS = (blocking) => `(async () => {
    const sends = [];
    const orig = WebSocket.prototype.send;
    WebSocket.prototype.send = function (data) {
      if (typeof data === "string" && data.includes('"type":"command"'))
        sends.push({ t: performance.now(), rev: JSON.parse(data).expected_revision });
      return orig.call(this, data);
    };
    const key = (type) => window.dispatchEvent(new KeyboardEvent(type, { key: "PageDown" }));
    const spin = (ms) => { const end = performance.now() + ms; while (performance.now() < end); };
    const wait = ${blocking} ? async (ms) => spin(ms) : (ms) => new Promise((r) => setTimeout(r, ms));
    const ups = [];
    let sentAtSecondUp = null;
    for (let i = 0; i < 2; i++) {
      if (i) await wait(${DOUBLE_PRESS_GAP_MS});
      key("keydown");
      await wait(${PRESS_HOLD_MS});
      key("keyup");
      ups.push(performance.now());
      if (i) sentAtSecondUp = sends.length;
    }
    await new Promise((r) => setTimeout(r, 1000));
    WebSocket.prototype.send = orig;
    return {
      keyUpGapMs: ups[1] - ups[0],
      sentAtSecondUp,
      sends: sends.map((s, i) => ({
        afterKeyUpMs: ups[i] === undefined ? null : s.t - ups[i],
        expectedRevision: s.rev,
      })),
    };
  })()`;
  results.doublePress = {};
  for (const mode of ["timers", "busy main thread"]) {
    const before = await status();
    const tap = await stage.evaluate(DOUBLE_PRESS(mode !== "timers"));
    await sleep(1000); // nothing more may arrive
    const after = await status();
    const r = {
      ...tap,
      revisions: after.revision - before.revision,
      page: after.view ? `${after.view.page}/${after.view.page_count}` : null,
      stageLabel: await q(stage, ".cs-page-label"),
    };
    results.doublePress[mode] = r;
    note(`double press (${mode}): ${JSON.stringify(r)}`);
    const revs = tap.sends.map((x) => x.expectedRevision);
    if (
      after.revision !== before.revision + 2 ||
      after.view?.page !== before.view.page + 2 ||
      revs.join() !== [before.revision, before.revision + 1].join()
    )
      throw new Error(`double press (${mode}): expected exactly 2 revisions/pages`);
    if (mode !== "timers" && tap.sentAtSecondUp !== 1)
      throw new Error("double press (busy main thread): the second press did not wait as pending");
    await agree(`double PageDown (${mode})`);
  }
  const bad = pdf.pages.filter((x) => x.violations.length);
  if (bad.length)
    throw new Error(`PDF pages failed: ${JSON.stringify(bad.map((x) => [x.page, x.violations]))}`);
  results.pass = true;
} catch (e) {
  results.pass = false;
  results.error = String(e?.stack ?? e);
  console.error(e);
  try {
    if (stage) writeFileSync(join(out, "smoke-failure-stage.png"), await stage.screenshot());
    if (admin) writeFileSync(join(out, "smoke-failure-admin.png"), await admin.screenshot());
  } catch {
    // ignore
  }
} finally {
  await admin?.close();
  await stage?.close();
  await killServer();
  try {
    rmSync(tmp, { recursive: true, force: true });
  } catch {
    note(`could not remove ${tmp}`);
  }
}

results.log = log;
writeFileSync(join(out, "smoke-results.json"), JSON.stringify(results, null, 1));
console.log(results.pass ? "SMOKE PASS" : "SMOKE FAIL");
process.exitCode = results.pass ? 0 : 1;
