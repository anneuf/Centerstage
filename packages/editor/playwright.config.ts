// Browser tests of @cs/editor (not part of the gate: they need Playwright browsers and a build).
//   npm run e2e:install -w @cs/editor   (once; browsers go to packages/editor/.pw-browsers)
//   npm run e2e -w @cs/editor
// PLAYWRIGHT_BROWSERS_PATH overrides the browser folder. Projects: Playwright Chromium, the
// installed Microsoft Edge (engine of WebView2) and Playwright WebKit (stand-in for WKWebView /
// WebKitGTK).
import { defineConfig, devices } from "@playwright/test";
import { fileURLToPath } from "node:url";

process.env["PLAYWRIGHT_BROWSERS_PATH"] ??= fileURLToPath(
  new URL("./.pw-browsers", import.meta.url),
);

const PORT = 15440;
const view = { viewport: { width: 1700, height: 1000 }, deviceScaleFactor: 1 };

export default defineConfig({
  testDir: "e2e",
  testMatch: "*.pw.ts",
  timeout: 60_000,
  workers: 1,
  reporter: [["list"]],
  outputDir: "test-results",
  use: { baseURL: `http://localhost:${String(PORT)}`, ...view },
  webServer: {
    command: `npx vite build --config e2e/vite.config.ts && npx vite preview --config e2e/vite.config.ts --port ${String(PORT)} --strictPort`,
    url: `http://localhost:${String(PORT)}`,
    reuseExistingServer: false,
    timeout: 120_000,
  },
  projects: [
    { name: "chromium", use: { ...devices["Desktop Chrome"], ...view } },
    { name: "msedge", use: { ...devices["Desktop Edge"], channel: "msedge", ...view } },
    { name: "webkit", use: { ...devices["Desktop Safari"], ...view } },
  ],
});
