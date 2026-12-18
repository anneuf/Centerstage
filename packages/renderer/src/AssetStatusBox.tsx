// Quiet status box for an asset element (PDF/image) that cannot be shown (yet): dark, grey
// dashed frame, centred text. Clear enough to notice, calm enough not to distract on stage.
import type { CSSProperties } from "react";

export const ASSET_STATUS_STYLE = {
  background: "#141414",
  border: "#6E6E6E",
  errorText: "#C8C8C8",
  infoText: "#8C8C8C",
  fontPx: 28,
  detailFontPx: 18,
} as const;

export function AssetStatusBox({
  text,
  detail,
  tone,
}: {
  text: string;
  detail?: string | undefined;
  tone: "error" | "info";
}) {
  const box: CSSProperties = {
    position: "absolute",
    inset: 0,
    boxSizing: "border-box",
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    justifyContent: "center",
    gap: 8,
    padding: 12,
    overflow: "hidden",
    textAlign: "center",
    whiteSpace: "normal",
    background: tone === "error" ? ASSET_STATUS_STYLE.background : "transparent",
    border: tone === "error" ? `2px dashed ${ASSET_STATUS_STYLE.border}` : undefined,
    color: tone === "error" ? ASSET_STATUS_STYLE.errorText : ASSET_STATUS_STYLE.infoText,
    fontSize: ASSET_STATUS_STYLE.fontPx,
    lineHeight: 1.2,
    fontWeight: 400,
  };
  return (
    <div className={`cs-asset-status cs-asset-status-${tone}`} role="status" style={box}>
      <div>{text}</div>
      {detail && (
        <div style={{ fontSize: ASSET_STATUS_STYLE.detailFontPx, opacity: 0.8 }}>{detail}</div>
      )}
    </div>
  );
}
