// Stage-scale previews of PDF pages (M3.5b) with the stage renderer (@cs/renderer, pdf.js).
//
// The PDF bytes come over IPC (`asset_bytes`, band-scoped and verified in Rust), never by a file
// URL: the renderer asks for `cs-asset:<band>/<hash>` and our fetch answers it from the IPC
// call. pdf.js itself (lazy chunk, worker, data files under `pdfjs/`) is served by the app
// (CSP `worker-src 'self'`, `connect-src 'self'`, SECURITY.md). Without a provider (tests) the
// renderer draws a placeholder box naming the PDF instead.
import { createContext, useContext, useMemo } from "react";
import { PdfDocumentCache, ScaledCanvas, StagePage, pdfjsEngine } from "@cs/renderer";
import type { Locale } from "./i18n.js";
import type { DesktopApi, PdfFit } from "./ipc.js";
import { PDF_DESIGN, pdfPageDocument } from "./pdfModel.js";

/** What the previews need to draw real PDF pages. */
export interface PdfPreviewSupport {
  assetUrl: (hash: string) => string;
  pdfCache: PdfDocumentCache;
}

export const PdfPreviewContext = createContext<PdfPreviewSupport | null>(null);

const SCHEME = "cs-asset:";

/** The renderer's URL of a band asset (resolved by `desktopPdfCache`'s fetch, never loaded). */
export function assetUrlFor(bandId: string): (hash: string) => string {
  return (hash) => `${SCHEME}${bandId}/${hash}`;
}

/** Band and hash of a `cs-asset:` URL; `null` for anything else. */
export function parseAssetUrl(url: string): { bandId: string; hash: string } | null {
  if (!url.startsWith(SCHEME)) return null;
  const [bandId, hash, ...rest] = url.slice(SCHEME.length).split("/");
  if (!bandId || !hash || rest.length > 0) return null;
  return { bandId, hash };
}

function urlOf(input: RequestInfo | URL): string {
  if (typeof input === "string") return input;
  return input instanceof URL ? input.href : input.url;
}

/** A PDF document cache whose engine reads band assets over IPC. */
export function desktopPdfCache(api: Pick<DesktopApi, "assetBytes">): PdfDocumentCache {
  const fetchAsset = async (input: RequestInfo | URL): Promise<Response> => {
    const target = parseAssetUrl(urlOf(input));
    if (target === null) return new Response(null, { status: 404 });
    try {
      return new Response(await api.assetBytes(target.bandId, target.hash));
    } catch {
      // Unknown asset, missing or damaged file: the renderer shows its "unavailable" box.
      return new Response(null, { status: 404 });
    }
  };
  return new PdfDocumentCache(pdfjsEngine({ fetch: fetchAsset as typeof fetch }));
}

/** Preview support for one band (`null` without a band). */
export function usePdfPreviewSupport(
  cache: PdfDocumentCache,
  bandId: string | null,
): PdfPreviewSupport | null {
  return useMemo(
    () => (bandId === null ? null : { assetUrl: assetUrlFor(bandId), pdfCache: cache }),
    [cache, bandId],
  );
}

/** One PDF page as it looks on the stage (the whole 1500×1080 frame), scaled to `width`. */
export function PdfPagePreview(p: {
  locale: Locale;
  asset: string;
  page: number;
  fit: PdfFit;
  /** Accessible name ("Page 2 of “x.pdf” on the stage"). */
  label: string;
  width?: number;
}) {
  const support = useContext(PdfPreviewContext);
  const doc = useMemo(() => pdfPageDocument(p.asset, p.page, p.fit), [p.asset, p.page, p.fit]);
  const width = p.width ?? 240;
  const height = Math.round((width * PDF_DESIGN.height) / PDF_DESIGN.width);
  return (
    <div className="pdf-preview" role="img" aria-label={p.label}>
      <ScaledCanvas
        width={PDF_DESIGN.width}
        height={PDF_DESIGN.height}
        viewport={{ width, height }}
      >
        <StagePage
          document={doc}
          design={PDF_DESIGN}
          locale={p.locale}
          assetUrl={support?.assetUrl}
          pdfCache={support?.pdfCache}
        />
      </ScaledCanvas>
    </div>
  );
}
