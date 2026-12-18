/// <reference types="vite/client" />
// The real PDF engine: pdfjs-dist 6.5.438 (ADR-0013), loaded lazily.
//
// - pdf.js (`pdfjs-dist`) and its worker (`pdf.worker.min.mjs?url`) are dynamic imports: the
//   bundler emits them as separate files that are only fetched when the first PDF is shown.
//   Everything is served by the app itself (offline-first, no CDN).
// - One shared worker for all documents (a worker per document would re-parse 1.3 MB per PDF).
// - Asset bytes are fetched by us (clear HTTP status → error kind) and handed to pdf.js as data;
//   assets are immutable and ≤ 50 MB (ADR-0007), so no range requests.
// - Safety (ADR-0007/0013): no XFA, no scripting (pdf.js only runs PDF scripts through its
//   separate sandbox bundle, which is never loaded), annotation layer off (links are neither drawn
//   as widgets nor followable), standard fonts from the bundled data (`useSystemFonts: false`: the
//   same glyphs on every device, deterministic; Helvetica is drawn with Arimo instead of the
//   GPL-licensed Liberation Sans, see standardFonts.ts), no eval (pdfjs-dist 6 has none; the
//   stage-view build checks the emitted files).
// - pdf.js data folders (standard_fonts/, cmaps/, wasm/, iccs/) are expected under `dataBaseUrl`
//   (the stage-view build copies them to `pdfjs/`).
import type * as PdfjsModule from "pdfjs-dist";
import {
  PdfLoadError,
  type PdfDocumentLike,
  type PdfEngine,
  type PdfPageLike,
  type PdfRenderTaskLike,
} from "./engine.js";
import { StageBinaryDataFactory } from "./standardFonts.js";

type Pdfjs = typeof PdfjsModule;

export interface PdfjsEngineOptions {
  /**
   * Base URL of the pdf.js data folders, with a trailing slash. Default: `pdfjs/` relative to
   * the document (`new URL("pdfjs/", document.baseURI)`).
   */
  dataBaseUrl?: string | undefined;
  /** Fetch implementation (tests); default the global `fetch`. */
  fetch?: typeof fetch | undefined;
}

/**
 * Features pdfjs-dist 6 (modern build) uses without polyfills. Missing → error kind
 * "unsupported" instead of an obscure failure. The legacy build is not used: it contains a
 * `Function(` call (core-js), which breaks the eval-free rule.
 */
export function pdfjsSupported(g: typeof globalThis = globalThis): boolean {
  const map = g.Map?.prototype as unknown as Record<string, unknown> | undefined;
  const math = g.Math as unknown as Record<string, unknown> | undefined;
  const promise = g.Promise as unknown as Record<string, unknown> | undefined;
  return (
    typeof map?.["getOrInsertComputed"] === "function" &&
    typeof math?.["sumPrecise"] === "function" &&
    typeof promise?.["withResolvers"] === "function" &&
    typeof g.Worker === "function"
  );
}

function wrapPage(pdfjs: Pdfjs, page: PdfjsModule.PDFPageProxy): PdfPageLike {
  return {
    rotate: page.rotate,
    size() {
      const v = page.getViewport({ scale: 1, rotation: 0 });
      return { width: v.width, height: v.height };
    },
    render({ canvas, rotation, scale, offsetX, offsetY }): PdfRenderTaskLike {
      const viewport = page.getViewport({ scale, rotation, offsetX, offsetY });
      const task = page.render({
        canvas,
        viewport,
        intent: "display",
        annotationMode: pdfjs.AnnotationMode.DISABLE,
      });
      return { promise: task.promise, cancel: () => task.cancel() };
    },
  };
}

export function pdfjsEngine(options: PdfjsEngineOptions = {}): PdfEngine {
  let lib: Promise<{ pdfjs: Pdfjs; worker: PdfjsModule.PDFWorker }> | null = null;
  const loadLib = () => {
    lib ??= (async () => {
      if (!pdfjsSupported()) {
        throw new PdfLoadError("unsupported", "browser lacks features required by pdf.js");
      }
      const [pdfjs, workerUrl] = await Promise.all([
        import("pdfjs-dist"),
        import("pdfjs-dist/build/pdf.worker.min.mjs?url"),
      ]);
      pdfjs.GlobalWorkerOptions.workerSrc = workerUrl.default;
      return { pdfjs, worker: new pdfjs.PDFWorker() };
    })().catch((e: unknown) => {
      lib = null; // a failed chunk load (e.g. server restarting) is retried on the next PDF
      throw e instanceof PdfLoadError ? e : new PdfLoadError("unavailable", String(e));
    });
    return lib;
  };

  return {
    async load(url: string): Promise<PdfDocumentLike> {
      const { pdfjs, worker } = await loadLib();
      const doFetch = options.fetch ?? fetch;
      let res: Response;
      try {
        res = await doFetch(url);
      } catch (e) {
        throw new PdfLoadError("unavailable", `fetch failed: ${String(e)}`);
      }
      if (!res.ok) throw new PdfLoadError("unavailable", `HTTP ${res.status.toString()}`);
      const data = new Uint8Array(await res.arrayBuffer());
      const base = options.dataBaseUrl ?? new URL("pdfjs/", document.baseURI).href;
      const task = pdfjs.getDocument({
        data,
        worker,
        enableXfa: false,
        useSystemFonts: false,
        disableFontFace: false,
        standardFontDataUrl: `${base}standard_fonts/`,
        cMapUrl: `${base}cmaps/`,
        cMapPacked: true,
        wasmUrl: `${base}wasm/`,
        iccUrl: `${base}iccs/`,
        // Data files are fetched on the main thread through our factory, which maps the
        // Liberation Sans file names to the shipped Arimo files (standardFonts.ts).
        useWorkerFetch: false,
        BinaryDataFactory: StageBinaryDataFactory,
        disableRange: true,
        disableStream: true,
        disableAutoFetch: true,
        verbosity: 0,
      });
      const doc = await task.promise;
      return {
        numPages: doc.numPages,
        getPage: async (n) => wrapPage(pdfjs, await doc.getPage(n)),
        destroy: () => task.destroy(), // pdf.js 6: documents are destroyed via their loading task
      };
    },
  };
}
