// Images and PDF views inside the canvas editor (M3.6c). The renderer's own image element loads
// `<img src=url>`, which the desktop cannot serve: band assets travel over IPC (`asset_bytes`,
// band-scoped and verified in Rust) and the CSP allows images only from the app itself (no
// `blob:` or `data:`, SECURITY.md). So the editor's `renderAsset` draws an image by decoding
// its bytes (`createImageBitmap`) into a `<canvas>` – no CSP source is added – and a PDF view
// with the renderer's PdfView through the app's PDF cache (`PdfPreviewContext`, as the PDF
// previews). Without that support (tests) the renderer's placeholder box is shown instead.
import { useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import type { CanvasElement } from "@cs/contracts";
import { AssetStatusBox, PdfView, rendererText } from "@cs/renderer";
import type { DesktopApi } from "./ipc.js";
import type { Locale } from "./i18n.js";
import { PdfPreviewContext } from "./pdfPreview.js";

/** Decoded images kept per band and hash (assets are immutable). */
const MAX_CACHED_IMAGES = 12;
/** `asset_bytes` allows a few reads at a time (`busy` otherwise): wait and ask again. */
const BUSY_RETRY_MS = 150;
const BUSY_RETRIES = 40;
/** Largest drawn side in device px (a 50-megapixel photo is not drawn at full size). */
const MAX_DRAWN_SIDE = 4096;

const blobs = new Map<string, Promise<Blob>>();

const wait = (ms: number) => new Promise((ok) => setTimeout(ok, ms));

/** The verified bytes of a band image as a Blob (cached; `busy` is retried). */
export function imageBlob(
  api: Pick<DesktopApi, "assetBytes">,
  bandId: string,
  hash: string,
): Promise<Blob> {
  const key = `${bandId}/${hash}`;
  const cached = blobs.get(key);
  if (cached) {
    // Most recently used last.
    blobs.delete(key);
    blobs.set(key, cached);
    return cached;
  }
  const load = (async () => {
    for (let attempt = 0; ; attempt++) {
      try {
        return new Blob([await api.assetBytes(bandId, hash)]);
      } catch (e) {
        const busy =
          typeof e === "object" && e !== null && (e as { code?: unknown }).code === "busy";
        if (!busy || attempt >= BUSY_RETRIES) throw e;
        await wait(BUSY_RETRY_MS);
      }
    }
  })();
  blobs.set(key, load);
  // A failed read is not kept (the next render asks again).
  load.catch(() => blobs.get(key) === load && blobs.delete(key));
  while (blobs.size > MAX_CACHED_IMAGES) {
    const oldest = blobs.keys().next().value;
    if (oldest === undefined) break;
    blobs.delete(oldest);
  }
  return load;
}

/** Test hook: forget the cached image bytes. */
export function forgetImageCache(): void {
  blobs.clear();
}

/**
 * Where an image of `image` px goes inside a box of `box` px, whole and centred (as the
 * renderer's `object-fit: contain`), in percent of the box.
 */
export function containPercent(
  box: { width: number; height: number },
  image: { width: number; height: number },
): { left: number; top: number; width: number; height: number } {
  if (!(box.width > 0 && box.height > 0 && image.width > 0 && image.height > 0)) {
    return { left: 0, top: 0, width: 100, height: 100 };
  }
  const s = Math.min(box.width / image.width, box.height / image.height);
  const w = (image.width * s * 100) / box.width;
  const h = (image.height * s * 100) / box.height;
  return { left: (100 - w) / 2, top: (100 - h) / 2, width: w, height: h };
}

/** Device px of the drawn image: its fitted size × 1.5 (sharp at editor scales), ≤ natural. */
export function drawnSize(
  box: { width: number; height: number },
  image: { width: number; height: number },
): { width: number; height: number } {
  const s = Math.min(box.width / image.width, box.height / image.height, 1) * 1.5;
  const limit = Math.min(1, MAX_DRAWN_SIDE / Math.max(image.width, image.height));
  const k = Math.min(s, 1, limit);
  return {
    width: Math.max(1, Math.round(image.width * k)),
    height: Math.max(1, Math.round(image.height * k)),
  };
}

type ImageState = { kind: "loading" } | { kind: "ready"; bitmap: ImageBitmap } | { kind: "error" };

/** One image element: decoded from its bytes, drawn whole and centred in its box. */
export function DesktopImage(p: {
  api: Pick<DesktopApi, "assetBytes">;
  bandId: string;
  asset: string;
  /** Element box in canvas px. */
  width: number;
  height: number;
  locale: Locale;
}) {
  const { api, bandId, asset } = p;
  const [state, setState] = useState<ImageState>({ kind: "loading" });
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    let alive = true;
    let bitmap: ImageBitmap | null = null;
    setState({ kind: "loading" });
    if (typeof createImageBitmap !== "function") {
      setState({ kind: "error" });
      return;
    }
    imageBlob(api, bandId, asset)
      .then((blob) => createImageBitmap(blob))
      .then((b) => {
        if (!alive) {
          b.close();
          return;
        }
        bitmap = b;
        setState({ kind: "ready", bitmap: b });
      })
      .catch(() => alive && setState({ kind: "error" }));
    return () => {
      alive = false;
      bitmap?.close();
    };
  }, [api, bandId, asset]);

  const bitmap = state.kind === "ready" ? state.bitmap : null;
  const { width, height } = p;
  useEffect(() => {
    const c = canvas.current;
    if (c === null || bitmap === null) return;
    const size = drawnSize({ width, height }, { width: bitmap.width, height: bitmap.height });
    if (c.width !== size.width) c.width = size.width;
    if (c.height !== size.height) c.height = size.height;
    const ctx = c.getContext("2d");
    if (ctx === null) return;
    ctx.clearRect(0, 0, c.width, c.height);
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(bitmap, 0, 0, c.width, c.height);
  }, [bitmap, width, height]);

  if (state.kind === "error") {
    return (
      <div className="cs-image-view desktop-image" data-asset={asset} data-image-state="error">
        <AssetStatusBox
          text={rendererText(p.locale, "image.unavailable")}
          detail={asset.slice(0, 12)}
          tone="error"
        />
      </div>
    );
  }
  const place = bitmap
    ? containPercent({ width, height }, { width: bitmap.width, height: bitmap.height })
    : null;
  return (
    <div
      className="cs-image-view desktop-image"
      data-asset={asset}
      data-image-state={state.kind === "ready" ? "ready" : "loading"}
    >
      {place && (
        <canvas
          ref={canvas}
          aria-hidden="true"
          style={{
            left: `${place.left}%`,
            top: `${place.top}%`,
            width: `${place.width}%`,
            height: `${place.height}%`,
          }}
        />
      )}
    </div>
  );
}

/**
 * The canvas editor's `renderAsset` for one band: images from their bytes, PDF views with
 * pdf.js; `null` (the renderer's placeholder) for a PDF view without preview support.
 */
export function useCanvasAssets(
  api: Pick<DesktopApi, "assetBytes">,
  bandId: string,
  locale: Locale,
): (element: CanvasElement) => ReactNode {
  const support = useContext(PdfPreviewContext);
  return useCallback(
    (el: CanvasElement) => {
      const k = el.kind;
      if (k.type === "image") {
        return (
          <DesktopImage
            api={api}
            bandId={bandId}
            asset={k.asset}
            width={el.w}
            height={el.h}
            locale={locale}
          />
        );
      }
      if (k.type === "pdf_view" && support !== null) {
        return (
          <PdfView
            view={k}
            width={el.w}
            height={el.h}
            assetUrl={support.assetUrl}
            cache={support.pdfCache}
            locale={locale}
          />
        );
      }
      return null;
    },
    [api, bandId, locale, support],
  );
}
