// The PDF engine seam: the renderer talks to pdf.js only through these small interfaces, so the
// view logic and the cache are unit-testable in Node with a fake engine (no canvas, no worker).
// The real implementation (pdfjsEngine) loads pdf.js lazily on first use: pdf.js and its worker
// are separate chunks, never part of the main bundle (ADR-0013).

/** Viewport size as pdf.js reports it (`PageViewport.width/height`). */
export interface PdfViewportLike {
  width: number;
  height: number;
}

export interface PdfRenderTaskLike {
  promise: Promise<void>;
  cancel(): void;
}

export interface PdfPageRenderParams {
  canvas: HTMLCanvasElement;
  /** Effective rotation (page /Rotate + view rotation). */
  rotation: number;
  /** Device px per PDF unit. */
  scale: number;
  /** Viewport offset in device px (see pdfLayout). */
  offsetX: number;
  offsetY: number;
}

export interface PdfPageLike {
  /** The page's own /Rotate (0/90/180/270). */
  readonly rotate: number;
  /** Size at scale 1 without rotation. */
  size(): PdfViewportLike;
  render(params: PdfPageRenderParams): PdfRenderTaskLike;
}

export interface PdfDocumentLike {
  readonly numPages: number;
  getPage(pageNumber: number): Promise<PdfPageLike>;
  destroy(): Promise<void>;
}

export interface PdfEngine {
  /** Loads a document from `url` (rejects with a classified PdfLoadError where possible). */
  load(url: string): Promise<PdfDocumentLike>;
}

/** Why a PDF view could not be shown. */
export type PdfErrorKind =
  /** Asset bytes not reachable (HTTP error, network down): retried. */
  | "unavailable"
  /** Not a PDF / broken file. */
  | "invalid"
  /** Encrypted with a user password (ADR-0007: rejected). */
  | "password"
  /** The requested page is not in the document. */
  | "page"
  /** This browser lacks features pdf.js needs. */
  | "unsupported"
  /** Anything else while rendering. */
  | "render";

export class PdfLoadError extends Error {
  readonly kind: PdfErrorKind;
  constructor(kind: PdfErrorKind, message: string) {
    super(message);
    this.name = "PdfLoadError";
    this.kind = kind;
  }
}

/** Retry interval (ms) for transient asset errors while the element is shown. */
export const RETRY_MS = 3000;

/** Errors that may go away on their own (server restart, Wi-Fi): worth a retry. */
export function isTransient(kind: PdfErrorKind): boolean {
  return kind === "unavailable";
}

/** Maps any thrown value (pdf.js exceptions by `name`, our own errors) to a PdfErrorKind. */
export function classifyPdfError(e: unknown): PdfErrorKind {
  if (e instanceof PdfLoadError) return e.kind;
  const name = typeof e === "object" && e !== null && "name" in e ? String(e.name) : "";
  switch (name) {
    case "PasswordException":
      return "password";
    case "InvalidPDFException":
    case "FormatError":
      return "invalid";
    case "ResponseException":
    case "UnexpectedResponseException":
    case "MissingPDFException":
      return "unavailable";
    default:
      return "render";
  }
}

/** True if a render rejection only means "superseded" (we cancelled it ourselves). */
export function isCancelled(e: unknown): boolean {
  return (
    typeof e === "object" &&
    e !== null &&
    "name" in e &&
    String(e.name) === "RenderingCancelledException"
  );
}
