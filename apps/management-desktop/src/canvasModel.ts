// Pure logic of canvas pages in the desktop (M3.6c, ADR-0013 M3.6a/M3.6b amendments): which
// canvas element a fit problem names (the editor's element index), localized problem texts for
// canvas elements, the image picker's result notice and its placement size, the PDF view
// picker's page check and page size. Tested without a DOM.
import type { CanvasElement, PageDocument } from "@cs/contracts";
import type { NewImage } from "@cs/editor";
import { t, type Locale } from "./i18n.js";
import type { AssetSummary, FitProblem, FitReport, ImageAdded } from "./ipc.js";
import type { Notice } from "./viewModel.js";

// ---------------------------------------------------------------------------------------------
// Elements

/**
 * Every canvas element of the page in the order `<CanvasEditor>` indexes them (the elements of
 * all canvas blocks, block by block – a canvas page has one).
 */
export function canvasElementsOf(doc: PageDocument): CanvasElement[] {
  return doc.blocks.flatMap((b) => (b.type === "canvas" ? b.elements : []));
}

/**
 * The editor's index of element `element` of block `block` (as a fit problem names it); `null`
 * if that block is not a canvas block of `doc` or has no such element.
 */
export function canvasElementIndex(
  doc: PageDocument,
  block: number | null,
  element: number | null,
): number | null {
  if (block === null || element === null) return null;
  let before = 0;
  for (const [i, b] of doc.blocks.entries()) {
    if (b.type !== "canvas") continue;
    if (i === block) return element < b.elements.length ? before + element : null;
    before += b.elements.length;
  }
  return null;
}

/** The element a problem names, as the editor's index (`null`: none, or not in `doc`). */
export function problemElement(doc: PageDocument, p: FitProblem): number | null {
  return canvasElementIndex(doc, p.block, p.element);
}

/** The first problem's element (for "fix now" on a canvas page). */
export function firstProblemElement(report: FitReport | null, doc: PageDocument): number | null {
  if (report === null) return null;
  for (const p of report.problems) {
    const i = problemElement(doc, p);
    if (i !== null) return i;
  }
  return null;
}

/** "Text box 2", "Image 1", "PDF view 3" (numbers as the editor's element labels). */
export function elementName(locale: Locale, el: CanvasElement | undefined, index: number): string {
  const n = index + 1;
  switch (el?.kind.type) {
    case "text_box":
      return t(locale, "canvas.element.text_box", { n });
    case "image":
      return t(locale, "canvas.element.image", { n });
    case "pdf_view":
      return t(locale, "canvas.element.pdf_view", { n });
    default:
      return t(locale, "canvas.element.unknown", { n });
  }
}

// ---------------------------------------------------------------------------------------------
// Fit problems of canvas elements

function chordSymbolAt(el: CanvasElement | undefined, line: number | null, i: number | null) {
  if (i === null) return "?";
  if (el?.kind.type !== "text_box" || line === null) return String(i + 1);
  return el.kind.lines[line]?.chords[i]?.symbol ?? String(i + 1);
}

/**
 * The text of a problem that names a canvas element ("Image 2: it reaches 30 px past the edge
 * of the stage."); `null` for problems without an element. Element numbers follow the editor
 * when the element is in `doc`, else the reported position.
 */
export function canvasProblemText(locale: Locale, doc: PageDocument, p: FitProblem): string | null {
  // Older or hand-made reports may lack the field: treat it like `null`.
  if ((p.element ?? null) === null) return null;
  const index = problemElement(doc, p);
  const el = index === null ? undefined : canvasElementsOf(doc)[index];
  const name = elementName(locale, el, index ?? p.element ?? 0);
  const line = p.line === null ? "?" : p.line + 1;
  const px = p.excessPx ?? 0;
  let problem: string;
  switch (p.code) {
    case "line_too_wide":
      problem = t(locale, "problem.box_line_too_wide", { line, px });
      break;
    case "too_tall":
      problem = t(locale, "problem.box_too_tall", { px });
      break;
    case "chord_past_right_edge":
      problem = t(locale, "problem.box_chord_past_right_edge", { line, px });
      break;
    case "chords_overlap":
      problem = t(locale, "problem.box_chords_overlap", {
        line,
        a: chordSymbolAt(el, p.line, p.otherChord),
        b: chordSymbolAt(el, p.line, p.chord),
      });
      break;
    case "outside_frame":
      problem = t(locale, "problem.element_outside_frame", { px });
      break;
    case "element_too_small":
      problem = t(locale, "problem.element_too_small", { px });
      break;
    case "unknown_asset":
      problem = t(locale, "problem.unknown_asset");
      break;
    case "wrong_asset_type":
      problem = t(locale, "problem.wrong_asset_type");
      break;
    case "pdf_page_out_of_range":
      problem = t(locale, "problem.pdf_page_out_of_range");
      break;
    default:
      problem = t(locale, "problem.element_invalid", { detail: p.detail });
  }
  return t(locale, "problem.inElement", { element: name, problem });
}

// ---------------------------------------------------------------------------------------------
// Image picker

/** Where an image goes: its hash and pixel size (`null` when the size is unknown). */
export function newImageOf(asset: AssetSummary): NewImage | null {
  const w = asset.pixelWidth ?? null;
  const h = asset.pixelHeight ?? null;
  if (w === null || h === null || !(w > 0) || !(h > 0)) return null;
  return { asset: asset.hash, width: w, height: h };
}

/** The notice after "Add image…" (added / already there / repaired / not placeable). */
export function imageAddedNotice(locale: Locale, added: ImageAdded, placed: boolean): Notice {
  const file = added.asset.originalName;
  if (!placed) return { kind: "error", lines: [t(locale, "canvas.image.noSize", { file })] };
  const lines = [
    t(locale, added.alreadyPresent ? "canvas.image.alreadyPresent" : "canvas.image.added", {
      file,
    }),
  ];
  if (added.fileRepaired) lines.push(t(locale, "canvas.image.repaired"));
  return { kind: "success", lines };
}

// ---------------------------------------------------------------------------------------------
// PDF view picker

/** The page number typed for a PDF view: an integer from 1 to `count`, else `null`. */
export function parsePdfPage(text: string, count: number): number | null {
  const s = text.trim();
  if (!/^\d{1,6}$/.test(s)) return null;
  const n = Number(s);
  return n >= 1 && n <= count ? n : null;
}

/**
 * The shown size of a PDF page (for the view's aspect ratio): its size at scale 1, sides swapped
 * when the page's own rotation is 90° or 270°.
 */
export function pdfPageSize(
  size: { width: number; height: number },
  rotate: number,
): { width: number; height: number } {
  const quarter = (((Math.round(rotate / 90) % 4) + 4) % 4) % 2 === 1;
  return quarter ? { width: size.height, height: size.width } : size;
}
