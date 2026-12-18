// Stage page renderer for `cs.page/1` (ADR-0013): a fixed design canvas (default 1500×1080)
// laid out once with absolute positions and explicit line heights; no wrapping, no runtime
// measurement. Scale it with <ScaledCanvas>.
import type { CSSProperties, ReactNode } from "react";
import type {
  CanvasElement,
  CanvasSize,
  Line,
  PageDocument,
  PageStyle,
  Voice,
} from "@cs/contracts";
import {
  DEFAULT_DESIGN,
  centredTop,
  lineBoxHeight,
  linesHeight,
  resolveText,
  splitLine,
  voiceColor,
  type ResolvedText,
} from "./layout.js";
import { legacyTheme, legacyVoicePalette, type StageTheme } from "./theme.js";
import { ImageView } from "./ImageView.js";
import { PdfView } from "./pdf/PdfView.js";
import { defaultPdfCache } from "./pdf/defaultCache.js";
import type { PdfDocumentCache } from "./pdf/pdfCache.js";

export const PAGE_SCHEMA_V1 = "cs.page/1";

export interface StagePageProps {
  document: PageDocument;
  /** Page text/background style (`Page.style`); theme defaults when omitted. */
  style?: PageStyle | undefined;
  /** Design canvas (`Page.design`); 1500×1080 when omitted. */
  design?: CanvasSize | undefined;
  theme?: StageTheme | undefined;
  /** Band voice palette (`BandSettings.voice_palette`). */
  voices?: readonly Voice[] | undefined;
  /**
   * Resolves an asset hash to the URL of its bytes (e.g. `/api/v1/assets/<hash>` on the stage
   * box). With it, PDF views are rendered with pdf.js and images with `<img>`; without it (and
   * without `renderAsset`) they are placeholder boxes naming the asset.
   */
  assetUrl?: ((hash: string) => string) | undefined;
  /** Document cache for PDF views; default a shared cache (pdf.js loaded lazily). */
  pdfCache?: PdfDocumentCache | undefined;
  /** Locale of the renderer's own status texts (en/de/fr/it/es); unknown or missing: English. */
  locale?: string | undefined;
  /** Renders image / PDF view elements itself (overrides `assetUrl`). */
  renderAsset?: ((element: CanvasElement) => ReactNode) | undefined;
}

interface Ctx {
  t: ResolvedText;
  theme: StageTheme;
  voices: readonly Voice[];
}

const TEXT_DETERMINISM: CSSProperties = {
  // A ligature would merge two anchored characters; synthesis would differ between platforms.
  // No kerning: the cs-domain fit check (ArimoMetrics) measures a line as the plain sum of glyph
  // advances, so the browser must lay it out the same way.
  fontKerning: "none",
  fontVariantLigatures: "none",
  fontSynthesis: "none",
  whiteSpace: "pre",
  textAlign: "left",
};

function LineView({ line, ctx }: { line: Line; ctx: Ctx }) {
  const { t, theme, voices } = ctx;
  const hasChords = line.chords.length > 0;
  return (
    <div
      className="cs-line"
      style={{
        position: "relative",
        height: lineBoxHeight(line, t),
        paddingTop: hasChords ? t.chordRowPx : 0,
        boxSizing: "border-box",
        lineHeight: `${t.lineHeightPx}px`,
      }}
    >
      {splitLine(line).map((p, i) =>
        p.kind === "text" ? (
          <span
            key={i}
            style={{
              color: voiceColor(p.voice, voices, theme.textColor),
              fontWeight: p.bold ? 700 : 400,
            }}
          >
            {p.text}
          </span>
        ) : (
          // Zero-width anchor: absolutely positioned with `left: auto`, so its x is the static
          // inline position (exactly before the anchored character); `top: 0` puts it in the
          // chord row of this line. No font measurement needed.
          <span
            key={i}
            className="cs-chord"
            data-at={p.at}
            style={{
              position: "absolute",
              top: 0,
              height: t.chordRowPx,
              lineHeight: `${t.chordRowPx}px`,
              fontSize: t.chordFontSizePx,
              fontWeight: theme.chordBold ? 700 : 400,
              color: theme.chordColor,
            }}
          >
            {p.symbol}
          </span>
        ),
      )}
    </div>
  );
}

function Lines({ lines, ctx }: { lines: readonly Line[]; ctx: Ctx }) {
  return (
    <>
      {lines.map((line, i) => (
        <LineView key={i} line={line} ctx={ctx} />
      ))}
    </>
  );
}

function AssetPlaceholder({ element }: { element: CanvasElement }) {
  const k = element.kind;
  if (k.type === "text_box") return null;
  const label =
    k.type === "image"
      ? `image ${k.asset.slice(0, 12)}`
      : `PDF ${k.asset.slice(0, 12)} p.${k.pdf_pages.join(",")}`;
  return (
    <div
      className="cs-asset-placeholder"
      data-asset={k.asset}
      style={{
        width: "100%",
        height: "100%",
        boxSizing: "border-box",
        border: "2px dashed #888888",
        color: "#888888",
        fontSize: 24,
        lineHeight: "30px",
        padding: 8,
        overflow: "hidden",
      }}
    >
      {label}
    </div>
  );
}

function AssetElement({
  element,
  assetUrl,
  pdfCache,
  locale,
}: {
  element: CanvasElement;
  assetUrl: (hash: string) => string;
  pdfCache: PdfDocumentCache | undefined;
  locale: string | undefined;
}) {
  const k = element.kind;
  if (k.type === "image") return <ImageView asset={k.asset} assetUrl={assetUrl} locale={locale} />;
  if (k.type === "pdf_view")
    return (
      <PdfView
        view={k}
        width={element.w}
        height={element.h}
        assetUrl={assetUrl}
        cache={pdfCache ?? defaultPdfCache()}
        locale={locale}
      />
    );
  return null;
}

/** One stage page on its fixed design canvas (unscaled, canvas px). */
export function StagePage({
  document,
  style,
  design = DEFAULT_DESIGN,
  theme = legacyTheme,
  voices = legacyVoicePalette,
  assetUrl,
  pdfCache,
  locale,
  renderAsset,
}: StagePageProps) {
  const t = resolveText(style, theme);
  const ctx: Ctx = { t, theme, voices };
  const supported = document.schema === PAGE_SCHEMA_V1;
  const blocks = supported ? document.blocks : [];
  const flowLines = blocks.flatMap((b) => (b.type === "lyrics" ? b.lines : []));
  const elements = blocks
    .flatMap((b) => (b.type === "canvas" ? b.elements : []))
    .map((el, i) => ({ el, i }))
    .sort((a, b) => a.el.z - b.el.z || a.i - b.i);
  const flowHeight = linesHeight(flowLines, t);

  return (
    <div
      className="cs-stage-page"
      data-schema={document.schema}
      data-unsupported={supported ? undefined : "true"}
      style={{
        position: "relative",
        width: design.width,
        height: design.height,
        overflow: "hidden",
        background: t.background,
        color: theme.textColor,
        fontFamily: t.fontFamilyCss,
        fontSize: t.fontSizePx,
        lineHeight: `${t.lineHeightPx}px`,
        ...TEXT_DETERMINISM,
      }}
    >
      {flowLines.length > 0 && (
        <div
          className="cs-flow"
          style={{
            position: "absolute",
            left: theme.flowInsetXPx,
            top: centredTop(flowHeight, design.height),
            height: flowHeight,
          }}
        >
          <Lines lines={flowLines} ctx={ctx} />
        </div>
      )}
      {elements.map(({ el, i }) => (
        <div
          key={i}
          className={`cs-element cs-element-${el.kind.type}`}
          style={{ position: "absolute", left: el.x, top: el.y, width: el.w, height: el.h }}
        >
          {el.kind.type === "text_box" ? (
            <Lines lines={el.kind.lines} ctx={ctx} />
          ) : renderAsset ? (
            (renderAsset(el) ?? <AssetPlaceholder element={el} />)
          ) : assetUrl ? (
            <AssetElement element={el} assetUrl={assetUrl} pdfCache={pdfCache} locale={locale} />
          ) : (
            <AssetPlaceholder element={el} />
          )}
        </div>
      ))}
    </div>
  );
}
