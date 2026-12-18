// Vite build of the desktop UI (M3.1). The Tauri shell embeds dist/web/ (`tauri build`); the dev
// server is used only by development builds (`tauri dev`, devUrl http://localhost:1420).
// No inlined assets (the CSP allows no data: URLs) and no inline scripts.
// M3.5b: the pdf.js data folders under `pdfjs/` for the PDF previews, with the licence and
// eval-free checks of `@cs/renderer/vite-plugin`.
// M3.7c: two pages – the main window (`index.html`) and the teleprompter window
// (`teleprompter.html`, opened by `open_teleprompter_window`).
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import { pdfjsAssets } from "@cs/renderer/vite-plugin";

const page = (name: string) => fileURLToPath(new URL(name, import.meta.url));

export default defineConfig({
  clearScreen: false,
  plugins: [pdfjsAssets()],
  server: { host: "localhost", port: 1420, strictPort: true },
  build: {
    outDir: "dist/web",
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
    rolldownOptions: {
      input: { index: page("./index.html"), teleprompter: page("./teleprompter.html") },
    },
  },
});
