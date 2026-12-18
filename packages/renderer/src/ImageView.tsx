// Image view element (PNG/JPEG asset): the whole image, scaled to fit the element box and
// centred (`object-fit: contain`). Load errors show the quiet status box and are retried every
// RETRY_MS while the page is shown (e.g. stage server restarting).
import { useEffect, useState } from "react";
import { AssetStatusBox } from "./AssetStatusBox.js";
import { RETRY_MS } from "./pdf/engine.js";
import { rendererText } from "./strings.js";

export interface ImageViewProps {
  asset: string;
  assetUrl: (hash: string) => string;
  /** Locale of the renderer's own status texts (en/de/fr/it/es); unknown or missing: English. */
  locale?: string | undefined;
}

export function ImageView({ asset, assetUrl, locale }: ImageViewProps) {
  const url = assetUrl(asset);
  const [failed, setFailed] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (failed !== url) return;
    const t = setTimeout(() => {
      setFailed(null);
      setAttempt((n) => n + 1);
    }, RETRY_MS);
    return () => clearTimeout(t);
  }, [failed, url]);
  return (
    <div
      className="cs-image-view"
      data-asset={asset}
      data-image-state={failed === url ? "error" : undefined}
      style={{ position: "relative", width: "100%", height: "100%", overflow: "hidden" }}
    >
      {failed === url ? (
        <AssetStatusBox
          text={rendererText(locale, "image.unavailable")}
          detail={asset.slice(0, 12)}
          tone="error"
        />
      ) : (
        <img
          key={attempt}
          src={url}
          alt=""
          draggable={false}
          onError={() => setFailed(url)}
          style={{ display: "block", width: "100%", height: "100%", objectFit: "contain" }}
        />
      )}
    </div>
  );
}
