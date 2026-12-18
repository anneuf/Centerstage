// Minimal Chrome DevTools Protocol driver (no puppeteer), ported from the M0 prototype
// (prototypes/m0/p4-renderer/scripts/headless.mjs). Launches headless Chrome with a fresh temp
// profile (DPR 1 unless `deviceScaleFactor` is given), loads a URL, waits for
// `document.title === "DONE"`, evaluates expressions and takes PNG screenshots. Chrome path: env CHROME, else the default Windows install location.
/* global fetch, WebSocket */
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { Buffer } from "node:buffer";
import process from "node:process";

export const CHROME_PATH =
  process.env.CHROME ?? "C:/Program Files/Google/Chrome/Application/chrome.exe";

export async function openPage({ width, height, port = 15419, deviceScaleFactor = 1 }) {
  const profile = mkdtempSync(join(tmpdir(), "cs-renderer-chrome-"));
  const chrome = spawn(
    CHROME_PATH,
    [
      "--headless=new",
      "--disable-gpu",
      "--hide-scrollbars",
      `--remote-debugging-port=${port}`,
      `--user-data-dir=${profile}`,
      `--window-size=${width},${height}`,
      `--force-device-scale-factor=${deviceScaleFactor}`,
      "about:blank",
    ],
    { stdio: "ignore" },
  );
  let targets;
  for (let i = 0; i < 75 && !targets; i++) {
    try {
      targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
    } catch {
      await sleep(200);
    }
  }
  const target = targets?.find((t) => t.type === "page");
  if (!target) {
    chrome.kill();
    throw new Error(`Chrome did not expose a page target on port ${port} (${CHROME_PATH})`);
  }
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve) => ws.addEventListener("open", resolve, { once: true }));
  let nextId = 0;
  const pending = new Map();
  ws.addEventListener("message", (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
    }
  });
  const send = (method, params = {}) =>
    new Promise((resolve) => {
      const id = ++nextId;
      pending.set(id, resolve);
      ws.send(JSON.stringify({ id, method, params }));
    });
  const evaluate = async (expression) =>
    (await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true })).result
      ?.result?.value;

  await send("Emulation.setDeviceMetricsOverride", {
    width,
    height,
    deviceScaleFactor,
    mobile: false,
  });

  return {
    evaluate,
    /** Navigates and waits until the page sets document.title to "DONE" (or the timeout). */
    async load(url, timeoutMs = 20000) {
      await send("Page.navigate", { url });
      const t0 = Date.now();
      while (Date.now() - t0 < timeoutMs && (await evaluate("document.title")) !== "DONE") {
        await sleep(100);
      }
      return (await evaluate("document.title")) === "DONE";
    },
    async screenshot() {
      const r = await send("Page.captureScreenshot", { format: "png" });
      return Buffer.from(r.result.data, "base64");
    },
    async close() {
      ws.close();
      chrome.kill();
      await sleep(500);
      try {
        rmSync(profile, { recursive: true, force: true });
      } catch {
        // profile still locked by the exiting Chrome: leave it in the temp dir
      }
    },
  };
}
