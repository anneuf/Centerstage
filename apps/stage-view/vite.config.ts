// Vite multi-page build (M2.7b): the stage view (`index.html`, served at `/`) and the local
// admin (`admin.html`, served at `/admin` by the stage server) into dist/web/.
// M2.9b: pdf.js data folders under `pdfjs/` (served in dev, emitted in the build) and the
// eval-free check of every emitted script (@cs/renderer/vite-plugin).
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import { pdfjsAssets } from "@cs/renderer/vite-plugin";

const page = (name: string) => fileURLToPath(new URL(name, import.meta.url));

export default defineConfig({
  plugins: [pdfjsAssets()],
  build: {
    rolldownOptions: {
      input: { index: page("./index.html"), admin: page("./admin.html") },
    },
  },
});
