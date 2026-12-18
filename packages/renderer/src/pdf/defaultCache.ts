// The process-wide PDF document cache used when the app does not pass its own. Created on first
// use; pdf.js itself is only imported when the first document loads.
import { PdfDocumentCache } from "./pdfCache.js";
import { pdfjsEngine } from "./pdfjsEngine.js";

let shared: PdfDocumentCache | null = null;

export function defaultPdfCache(): PdfDocumentCache {
  shared ??= new PdfDocumentCache(pdfjsEngine());
  return shared;
}
