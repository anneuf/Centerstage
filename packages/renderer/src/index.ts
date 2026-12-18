// @cs/renderer – stage page renderer for `cs.page/1` documents (ADR-0013).
// Fonts: import "@cs/renderer/fonts.css" once in the app (bundled Arimo 400/700).
export { StagePage, PAGE_SCHEMA_V1, type StagePageProps } from "./StagePage.js";
export { ScaledCanvas, type ScaledCanvasProps } from "./ScaledCanvas.js";
export {
  ARIMO_METRICS,
  legacyTheme,
  legacyVoicePalette,
  type FontMetrics,
  type StageTheme,
} from "./theme.js";
export {
  DEFAULT_DESIGN,
  centredTop,
  fitScale,
  fontStack,
  lineBoxHeight,
  linesHeight,
  naturalLineHeightPx,
  resolveText,
  safeOffset,
  splitLine,
  voiceColor,
  type LinePiece,
  type ResolvedText,
} from "./layout.js";
export { StageScaleContext, useDevicePixelRatio, useOutputScale } from "./outputScale.js";
export { RENDERER_MESSAGES, rendererText, type RendererMessageKey } from "./strings.js";
export { AssetStatusBox, ASSET_STATUS_STYLE } from "./AssetStatusBox.js";
export { ImageView, type ImageViewProps } from "./ImageView.js";
export { PdfView, LOADING_LABEL_DELAY_MS, type PdfViewProps } from "./pdf/PdfView.js";
export {
  MAX_CANVAS_PIXELS,
  MAX_ZOOM_PERCENT,
  MIN_ZOOM_PERCENT,
  clampZoom,
  normalizeRotation,
  pdfLayout,
  type PdfLayout,
  type PdfLayoutInput,
  type Rect,
} from "./pdf/pdfLayout.js";
export { DEFAULT_PDF_CACHE_CAPACITY, PdfDocumentCache, type PdfLease } from "./pdf/pdfCache.js";
export {
  PdfLoadError,
  RETRY_MS,
  classifyPdfError,
  isTransient,
  type PdfDocumentLike,
  type PdfEngine,
  type PdfErrorKind,
  type PdfPageLike,
  type PdfPageRenderParams,
  type PdfRenderTaskLike,
  type PdfViewportLike,
} from "./pdf/engine.js";
export { pdfjsEngine, pdfjsSupported, type PdfjsEngineOptions } from "./pdf/pdfjsEngine.js";
export { defaultPdfCache } from "./pdf/defaultCache.js";
export { startPdfRender, type PdfRenderRequest, type PdfRenderResult } from "./pdf/renderJob.js";
