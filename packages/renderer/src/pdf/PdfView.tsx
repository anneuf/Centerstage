// PDF view element (ADR-0007 `pdf_view`) on the stage page.
//
// - Renders one PDF page into the element box at the real output resolution (useOutputScale).
// - Page turns never flash: the new page is rendered off-screen and swapped in when complete;
//   until then the previous content stays. Only if that takes longer than LOADING_LABEL_DELAY_MS
//   the old content is removed and a small "Loading PDF…" label is shown (a stale page next to a
//   new page number would mislead).
// - Rendering is asynchronous and cancellable: navigation (state changes) never waits for it; a
//   newer page cancels the older render.
// - Errors show a quiet, localized box instead of a crash or a blank page; transient errors
//   (asset not reachable) are retried every RETRY_MS while the page is shown.
// - Several `pdf_pages`: only `pdf_pages[pageIndex]` (default the first) is shown; local
//   sub-navigation (ADR-0007) is a later step.
import { useEffect, useRef, useState } from "react";
import type { PdfView as PdfViewModel } from "@cs/contracts";
import { useOutputScale } from "../outputScale.js";
import { rendererText } from "../strings.js";
import { AssetStatusBox } from "../AssetStatusBox.js";
import { RETRY_MS, classifyPdfError, isTransient, type PdfErrorKind } from "./engine.js";
import type { PdfDocumentCache } from "./pdfCache.js";
import { startPdfRender, type PdfRenderResult } from "./renderJob.js";

export const LOADING_LABEL_DELAY_MS = 400;

export interface PdfViewProps {
  view: PdfViewModel;
  /** Element box (canvas px). */
  width: number;
  height: number;
  assetUrl: (hash: string) => string;
  cache: PdfDocumentCache;
  /** Locale of the renderer's own status texts (en/de/fr/it/es); unknown or missing: English. */
  locale?: string | undefined;
  /** Index into `view.pdf_pages` (local sub-navigation, later); default 0. */
  pageIndex?: number | undefined;
  /** Called after a page was swapped in (measurements, tests). */
  onRendered?: ((result: PdfRenderResult) => void) | undefined;
}

type Status =
  { kind: "loading"; slow: boolean } | { kind: "ready" } | { kind: "error"; error: PdfErrorKind };

export function PdfView({
  view,
  width,
  height,
  assetUrl,
  cache,
  locale,
  pageIndex = 0,
  onRendered,
}: PdfViewProps) {
  const host = useRef<HTMLDivElement>(null);
  const outputScale = useOutputScale();
  const [status, setStatus] = useState<Status>({ kind: "loading", slow: false });
  const [retry, setRetry] = useState(0);
  const pageNumber = view.pdf_pages[pageIndex] ?? view.pdf_pages[0] ?? 0;
  const url = assetUrl(view.asset);
  const onRenderedRef = useRef(onRendered);
  onRenderedRef.current = onRendered;

  useEffect(() => {
    const el = host.current;
    if (!el || outputScale === null) return;
    const started = performance.now();
    el.dataset["pdfStart"] = started.toFixed(1);
    setStatus((s) => (s.kind === "loading" && !s.slow ? s : { kind: "loading", slow: false }));
    const slowTimer = setTimeout(() => {
      el.replaceChildren(); // do not keep showing another page while this one is slow
      setStatus((s) => (s.kind === "loading" ? { kind: "loading", slow: true } : s));
    }, LOADING_LABEL_DELAY_MS);
    let retryTimer: ReturnType<typeof setTimeout> | undefined;
    const job = startPdfRender({
      cache,
      asset: view.asset,
      url,
      pageNumber,
      fit: view.fit,
      rotation: view.rotation,
      zoomPercent: view.zoom_percent,
      boxWidth: width,
      boxHeight: height,
      outputScale,
      createCanvas: () => {
        const c = document.createElement("canvas");
        c.className = "cs-pdf-canvas";
        return c;
      },
    });
    job.promise.then(
      (result) => {
        if (!result) return;
        clearTimeout(slowTimer);
        el.replaceChildren(result.canvas);
        el.dataset["pdfReady"] = performance.now().toFixed(1);
        setStatus({ kind: "ready" });
        onRenderedRef.current?.(result);
      },
      (e: unknown) => {
        clearTimeout(slowTimer);
        const kind = classifyPdfError(e);
        el.replaceChildren();
        setStatus({ kind: "error", error: kind });
        if (isTransient(kind)) retryTimer = setTimeout(() => setRetry((n) => n + 1), RETRY_MS);
      },
    );
    return () => {
      job.cancel();
      clearTimeout(slowTimer);
      clearTimeout(retryTimer);
    };
  }, [
    cache,
    url,
    view.asset,
    pageNumber,
    view.fit,
    view.rotation,
    view.zoom_percent,
    width,
    height,
    outputScale,
    retry,
  ]);

  return (
    <div
      className="cs-pdf-view"
      data-asset={view.asset}
      data-pdf-page={pageNumber}
      data-pdf-pages={view.pdf_pages.length}
      data-pdf-state={status.kind}
      data-pdf-error={status.kind === "error" ? status.error : undefined}
      style={{ position: "relative", width: "100%", height: "100%", overflow: "hidden" }}
    >
      <div ref={host} className="cs-pdf-host" style={{ position: "absolute", inset: 0 }} />
      {status.kind === "loading" && status.slow && (
        <AssetStatusBox text={rendererText(locale, "pdf.loading")} tone="info" />
      )}
      {status.kind === "error" && (
        <AssetStatusBox
          text={rendererText(locale, `pdf.${status.error}`, { page: pageNumber })}
          detail={`${view.asset.slice(0, 12)} · p. ${String(pageNumber)}`}
          tone="error"
        />
      )}
    </div>
  );
}
