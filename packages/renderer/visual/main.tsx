/// <reference types="vite/client" />
// Visual test harness. Reproduces the reconstruction's main box: a 2 px white border (content-box)
// around the 1500×1080 page at the screen origin, at 1920×1080. Query:
// ?page=reconstruction|chords|pdf-fonts and ?font=arimo|arial. Sets document.title = "DONE" once
// fonts are loaded and laid out (pdf-fonts: once the PDF is rendered and the references drawn).
import { createRoot } from "react-dom/client";
import "../src/fonts.css";
import { StagePage } from "../src/StagePage.js";
import { legacyTheme, type StageTheme } from "../src/theme.js";
import { chordPage, reconstructionPage } from "./samples.js";
import {
  PDF_FONTS_BOX,
  PDF_FONTS_HASH,
  PDF_FONTS_REF_TOP,
  drawReference,
  pdfFontsBytes,
  pdfFontsPage,
} from "./pdfFonts.js";

const q = new URLSearchParams(location.search);
const root = document.getElementById("root");
if (!root) throw new Error("#root missing");

if (q.get("page") === "pdf-fonts") {
  void renderPdfFonts(root);
} else {
  const document_ = q.get("page") === "chords" ? chordPage : reconstructionPage;
  const theme: StageTheme =
    q.get("font") === "arial"
      ? { ...legacyTheme, fontFamily: "Arial", fallbackFonts: ["Arial", "sans-serif"] }
      : legacyTheme;

  createRoot(root).render(
    <div
      style={{
        position: "fixed",
        left: 0,
        top: 0,
        width: 1500,
        height: 1080,
        border: "2px solid #fff",
        boxSizing: "content-box",
      }}
    >
      <StagePage document={document_} theme={theme} style={undefined} />
    </div>,
  );

  // Load both weights explicitly (fonts.ready alone does not wait for faces not yet requested).
  void Promise.all([document.fonts.load("400 42px Arimo"), document.fonts.load("700 42px Arimo")])
    .then(() => document.fonts.ready)
    .then(() => setTimeout(() => (document.title = "DONE"), 200));
}

async function renderPdfFonts(host: HTMLElement) {
  const bytes = await pdfFontsBytes();
  const url = URL.createObjectURL(new Blob([bytes as BlobPart], { type: "application/pdf" }));
  createRoot(host).render(
    <>
      <div style={{ position: "fixed", left: 0, top: 0, width: 1500, height: 1080 }}>
        <StagePage
          document={pdfFontsPage}
          style={undefined}
          assetUrl={(hash) => (hash === PDF_FONTS_HASH ? url : "about:blank")}
        />
      </div>
      <canvas
        id="ref-arimo"
        style={{ position: "fixed", left: PDF_FONTS_BOX.x, top: PDF_FONTS_REF_TOP }}
      />
    </>,
  );
  const arimo = await waitFor(() => document.querySelector<HTMLCanvasElement>("#ref-arimo"));
  await drawReference(arimo, "arimo");
  const serif = document.createElement("canvas"); // negative control, not shown
  serif.id = "ref-serif";
  await drawReference(serif, "serif");
  (window as unknown as { refSerif: HTMLCanvasElement }).refSerif = serif;
  await waitFor(() =>
    document.querySelector(
      ".cs-pdf-view[data-pdf-state=ready], .cs-pdf-view[data-pdf-state=error]",
    ),
  );
  setTimeout(() => (document.title = "DONE"), 200);
}

async function waitFor<T>(probe: () => T | null | undefined, timeoutMs = 20000): Promise<T> {
  const t0 = performance.now();
  for (;;) {
    const v = probe();
    if (v) return v;
    if (performance.now() - t0 > timeoutMs) throw new Error("timeout");
    await new Promise((r) => setTimeout(r, 50));
  }
}
