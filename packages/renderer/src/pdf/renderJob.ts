// One PDF render: lease the document from the cache, check the page, compute the layout, render
// into a fresh off-screen canvas. The caller swaps the finished canvas in (no white flash: the old
// content stays until the new one is complete). Framework-free, unit-tested with a fake engine.
import type { PdfFit, Rotation } from "@cs/contracts";
import { PdfLoadError, isCancelled, type PdfRenderTaskLike } from "./engine.js";
import type { PdfDocumentCache, PdfLease } from "./pdfCache.js";
import { normalizeRotation, pdfLayout, type PdfLayout } from "./pdfLayout.js";

export interface PdfRenderRequest {
  cache: PdfDocumentCache;
  /** Asset hash (cache key). */
  asset: string;
  /** Where the asset bytes are (the injected resolver's answer). */
  url: string;
  /** 1-based PDF page number. */
  pageNumber: number;
  fit: PdfFit;
  rotation: Rotation;
  zoomPercent: number;
  boxWidth: number;
  boxHeight: number;
  outputScale: number;
  /** Creates the off-screen canvas (tests pass a fake). */
  createCanvas: () => HTMLCanvasElement;
}

export interface PdfRenderResult {
  canvas: HTMLCanvasElement;
  layout: PdfLayout;
  numPages: number;
}

export interface PdfRenderJob {
  /** Resolves with the rendered canvas, or `null` if cancelled; rejects on errors. */
  promise: Promise<PdfRenderResult | null>;
  /** Stops the job (pending render task cancelled, lease released). */
  cancel(): void;
}

export function startPdfRender(r: PdfRenderRequest): PdfRenderJob {
  let cancelled = false;
  let task: PdfRenderTaskLike | null = null;
  let lease: PdfLease | null = null;

  const run = async (): Promise<PdfRenderResult | null> => {
    const l = await r.cache.acquire(r.asset, r.url);
    if (cancelled) {
      l.release();
      return null;
    }
    lease = l;
    const { doc } = l;
    if (!Number.isInteger(r.pageNumber) || r.pageNumber < 1 || r.pageNumber > doc.numPages) {
      throw new PdfLoadError(
        "page",
        `page ${String(r.pageNumber)} of ${String(doc.numPages)} requested`,
      );
    }
    const page = await doc.getPage(r.pageNumber);
    if (cancelled) return null;
    const size = page.size();
    const layout = pdfLayout({
      pageWidth: size.width,
      pageHeight: size.height,
      rotation: normalizeRotation(page.rotate + r.rotation),
      fit: r.fit,
      zoomPercent: r.zoomPercent,
      boxWidth: r.boxWidth,
      boxHeight: r.boxHeight,
      outputScale: r.outputScale,
    });
    const canvas = r.createCanvas();
    if (layout.visible) {
      canvas.width = layout.canvasWidth;
      canvas.height = layout.canvasHeight;
      const s = canvas.style;
      s.position = "absolute";
      s.left = `${String(layout.visible.x)}px`;
      s.top = `${String(layout.visible.y)}px`;
      s.width = `${String(layout.visible.w)}px`;
      s.height = `${String(layout.visible.h)}px`;
      task = page.render({
        canvas,
        rotation: layout.rotation,
        scale: layout.viewportScale,
        offsetX: layout.offsetX,
        offsetY: layout.offsetY,
      });
      try {
        await task.promise;
      } catch (e) {
        if (cancelled || isCancelled(e)) return null;
        throw e;
      }
    }
    if (cancelled) return null;
    return { canvas, layout, numPages: doc.numPages };
  };

  const promise = run().finally(() => {
    lease?.release();
    lease = null;
  });
  return {
    promise: promise.catch((e: unknown) => {
      if (cancelled) return null;
      throw e;
    }),
    cancel() {
      if (cancelled) return;
      cancelled = true;
      task?.cancel();
    },
  };
}
