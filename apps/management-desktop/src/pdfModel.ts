// Pure logic of the band PDFs (M3.5b, ADR-0007): the band's PDF list, page ranges, the
// replacement mapping (old PDF page → new PDF page), texts for uses, members' content and
// results. No I/O; the screens (pdfScreens.tsx) call the backend, the views (pdfView.tsx) render.
import type { PageDocument } from "@cs/contracts";
import { t, type Locale } from "./i18n.js";
import type {
  AssetUse,
  PdfAdded,
  PdfFit,
  AssetSummary,
  PdfReplacement,
  PersonalMovePreview,
  PersonalOnReplacedPdf,
  PersonalPdfMove,
  PersonalReplacement,
  ReplacementPreview,
  ViewReplacement,
} from "./ipc.js";
import type { Notice } from "./viewModel.js";

/** The stage design canvas of PDF pages (cs-app: default 1500×1080). */
export const PDF_DESIGN = { width: 1500, height: 1080 } as const;

/** Most pages one `addPdfPages` call creates (cs-app `MAX_PDF_PAGES_PER_STEP`). */
export const MAX_PDF_PAGES_PER_STEP = 500;

/** Most stage-scale previews the add dialog shows for a range. */
export const MAX_RANGE_PREVIEWS = 4;

/** The band's PDFs (no images or fonts), by file name. */
export function pdfAssets(list: readonly AssetUse[]): AssetUse[] {
  return list
    .filter((a) => a.mime === "application/pdf")
    .sort((a, b) => a.originalName.localeCompare(b.originalName) || a.hash.localeCompare(b.hash));
}

/** Pages of a PDF ("1 page", "4 pages"). */
export function pageCountText(locale: Locale, n: number): string {
  return n === 1 ? t(locale, "pdf.pageCountOne") : t(locale, "pdf.pageCount", { n });
}

/** A file size in kB or MB, in the locale's number format. */
export function sizeText(locale: Locale, bytes: number): string {
  const mb = bytes >= 1_000_000;
  return new Intl.NumberFormat(locale, {
    style: "unit",
    unit: mb ? "megabyte" : "kilobyte",
    unitDisplay: "short",
    maximumFractionDigits: 1,
  }).format(Math.max(mb ? bytes / 1_000_000 : bytes / 1000, bytes > 0 ? 0.1 : 0));
}

/** Name, page count and size of a PDF for a choice list. */
export function pdfChoiceText(locale: Locale, a: AssetSummary): string {
  return `${pageCountText(locale, a.pdfPageCount ?? 0)}, ${sizeText(locale, a.sizeBytes)}`;
}

/**
 * The page document of a stage page showing PDF page `page` of `asset` – the form cs-app
 * creates for PDF pages (one PDF view over the whole 1500×1080 frame, zoom 100 %, no rotation),
 * used for the stage-scale previews.
 */
export function pdfPageDocument(asset: string, page: number, fit: PdfFit): PageDocument {
  return {
    schema: "cs.page/1",
    blocks: [
      {
        type: "canvas",
        elements: [
          {
            x: 0,
            y: 0,
            w: PDF_DESIGN.width,
            h: PDF_DESIGN.height,
            z: 0,
            kind: {
              type: "pdf_view",
              asset,
              pdf_pages: [page],
              rotation: 0,
              fit,
              zoom_percent: 100,
            },
          },
        ],
      },
    ],
  };
}

/** A PDF view of a page: which PDF and which of its pages. */
export interface PdfRef {
  asset: string;
  pages: number[];
  fit: PdfFit;
}

/** The PDF views of a page document, in document order. */
export function pdfViewsOf(doc: PageDocument): PdfRef[] {
  const refs: PdfRef[] = [];
  for (const block of doc.blocks) {
    if (block.type !== "canvas") continue;
    for (const el of block.elements) {
      if (el.kind.type === "pdf_view") {
        refs.push({ asset: el.kind.asset, pages: [...el.kind.pdf_pages], fit: el.kind.fit });
      }
    }
  }
  return refs;
}

/** The page list's text for a PDF page: "PDF “x.pdf”, page 2". */
export function pdfRowText(
  locale: Locale,
  ref: PdfRef,
  names: ReadonlyMap<string, string>,
): string {
  return t(locale, "pages.pdfPreview", {
    file: names.get(ref.asset) ?? t(locale, "pdf.unknownFile"),
    pages: ref.pages.join(", "),
  });
}

// ---------------------------------------------------------------------------------------------
// Page range (add dialog)

export interface RangeForm {
  first: string;
  last: string;
}

export type RangeCheck =
  { ok: true; first: number; last: number; count: number } | { ok: false; message: string };

function wholeNumber(s: string): number | null {
  const v = s.trim();
  return /^\d{1,6}$/.test(v) ? Number(v) : null;
}

/** The whole PDF as the default range. */
export function fullRange(pageCount: number): RangeForm {
  return { first: "1", last: String(Math.max(1, pageCount)) };
}

/** Checks a typed range against the PDF's page count and the per-step limit. */
export function checkRange(locale: Locale, form: RangeForm, pageCount: number): RangeCheck {
  const first = wholeNumber(form.first);
  const last = wholeNumber(form.last);
  if (first === null || last === null || first < 1 || last > pageCount || first > last) {
    return { ok: false, message: t(locale, "pdf.add.rangeError", { pages: pageCount }) };
  }
  const count = last - first + 1;
  if (count > MAX_PDF_PAGES_PER_STEP) {
    return { ok: false, message: t(locale, "pdf.add.tooMany", { max: MAX_PDF_PAGES_PER_STEP }) };
  }
  return { ok: true, first, last, count };
}

/** The PDF pages previewed for a range (the first few). */
export function previewPages(first: number, last: number, max = MAX_RANGE_PREVIEWS): number[] {
  const n = Math.max(0, Math.min(last - first + 1, max));
  return Array.from({ length: n }, (_, i) => first + i);
}

/** The notice after a PDF file was added (or found already present). */
export function addedNotice(locale: Locale, added: PdfAdded): Notice {
  const file = added.asset.originalName;
  const lines = [
    added.alreadyPresent
      ? t(locale, "pdf.add.alreadyPresent", { file })
      : t(locale, "pdf.add.added", { file }),
  ];
  if (added.fileRepaired) lines.push(t(locale, "pdf.add.repaired"));
  return { kind: added.alreadyPresent ? "info" : "success", lines };
}

export function pagesAddedText(locale: Locale, n: number): string {
  return n === 1 ? t(locale, "pdf.add.doneOne") : t(locale, "pdf.add.done", { n });
}

// ---------------------------------------------------------------------------------------------
// Replacement mapping (ADR-0007: explicit old page → new page)

/** cs-app's default: the same page number while the new PDF has it, else none. */
export function defaultNewPage(oldPage: number, newCount: number): number | null {
  return oldPage <= newCount ? oldPage : null;
}

export interface MappingRow {
  oldPage: number;
  newPage: number | null;
  /** The user changed it from the default. */
  changed: boolean;
}

/** One row per old PDF page with the user's choice or the default. */
export function mappingRows(
  oldCount: number,
  newCount: number,
  overrides: ReadonlyMap<number, number | null>,
): MappingRow[] {
  return Array.from({ length: Math.max(0, oldCount) }, (_, i) => {
    const oldPage = i + 1;
    const fallback = defaultNewPage(oldPage, newCount);
    const chosen = overrides.get(oldPage);
    // A choice past the new PDF's end (another new PDF was picked) falls back to the default.
    const valid = chosen !== undefined && (chosen === null || chosen <= newCount);
    const newPage = valid ? chosen : fallback;
    return { oldPage, newPage, changed: newPage !== fallback };
  });
}

/** The request for preview and apply: only the exceptions to the default mapping. */
export function replacementRequest(
  oldAsset: string,
  newAsset: string,
  arrangementId: string | null,
  rows: readonly MappingRow[],
): PdfReplacement {
  const mapping = rows
    .filter((r) => r.changed)
    .map((r) => ({ oldPage: r.oldPage, newPage: r.newPage }));
  return {
    oldAsset,
    newAsset,
    ...(arrangementId === null ? {} : { arrangementId }),
    ...(mapping.length === 0 ? {} : { mapping }),
  };
}

/** The PDF page a view shows first (for its preview); `null` without pages. */
export function firstPage(pages: readonly number[] | null): number | null {
  return pages !== null && pages.length > 0 ? (pages[0] ?? null) : null;
}

/** A view stays on the old PDF (one of its pages has no counterpart). */
export function staysOnOld(view: ViewReplacement): boolean {
  return view.after === null;
}

/** A member's content in the replacement preview (listed, never changed by the band). */
export function personalText(locale: Locale, pc: PersonalReplacement): string {
  const member = pc.memberName ?? t(locale, "pdf.replace.memberUnknown");
  const song = pc.songTitle ?? pc.arrangementName ?? "";
  return pc.pageNumber === null
    ? t(locale, "pdf.replace.personalSong", { member, song })
    : t(locale, "pdf.replace.personalItem", { member, song, page: pc.pageNumber });
}

export function replaceSummary(locale: Locale, p: ReplacementPreview): string {
  if (p.changedPages === 0 && p.keptViews === 0) return t(locale, "pdf.replace.noPages");
  return t(locale, "pdf.replace.summary", { changed: p.changedPages, kept: p.keptViews });
}

/** The apply button: "Replace in 3 pages". */
export function applyText(locale: Locale, n: number): string {
  return n === 1 ? t(locale, "pdf.replace.applyOne") : t(locale, "pdf.replace.apply", { n });
}

/** The replacement can be applied: something changes and no draft blocks it. */
export function canApply(p: ReplacementPreview | null): boolean {
  return p !== null && p.changedPages > 0 && p.blockingDrafts.length === 0;
}

// ---------------------------------------------------------------------------------------------
// Band PDF list (settings)

/** "Used by" of a PDF: band pages and members' content, or "Not used". */
export function usesText(locale: Locale, a: AssetUse): string {
  if (!a.referenced) return t(locale, "pdf.assets.notUsed");
  return t(locale, "pdf.assets.uses", { pages: a.pages, personal: a.personalContents });
}

/** The file state mark (`null` when the file is fine). */
export function fileStateText(locale: Locale, a: AssetUse): string | null {
  if (a.file === "missing") return t(locale, "pdf.assets.fileMissing");
  if (a.file === "wrong_size") return t(locale, "pdf.assets.fileWrongSize");
  return null;
}

// ---------------------------------------------------------------------------------------------
// Members' notes on old PDFs (M3.5b part 2): one member's item at a time, never "move all"

/** The member of a personal content item ("A member" when the name is unknown). */
export function memberText(locale: Locale, pc: PersonalReplacement): string {
  return pc.memberName ?? t(locale, "pdf.replace.memberUnknown");
}

/** "Page 2" or "Whole song" for a personal content item. */
export function personalPageText(locale: Locale, pc: PersonalReplacement): string {
  return pc.pageNumber === null
    ? t(locale, "pdf.personal.wholeSong")
    : t(locale, "pdf.page", { n: pc.pageNumber });
}

/** "“Song” – Arrangement, page 2" (or "whole song") for the move screen. */
export function personalWhereText(locale: Locale, pc: PersonalReplacement): string {
  const song = pc.songTitle ?? "";
  const arrangement = pc.arrangementName ?? "";
  return pc.pageNumber === null
    ? t(locale, "pdf.move.whatSong", { song, arrangement })
    : t(locale, "pdf.replace.pageWhat", { song, arrangement, page: pc.pageNumber });
}

/** Items of the list, optionally only those on one old PDF; by song, member, page. */
export function personalItems(
  items: readonly PersonalOnReplacedPdf[],
  onlyAsset: string | null,
): PersonalOnReplacedPdf[] {
  const key = (i: PersonalOnReplacedPdf) => [
    i.personalContent.songTitle ?? "",
    i.personalContent.arrangementName ?? "",
    i.personalContent.memberName ?? "",
  ];
  return items
    .filter((i) => onlyAsset === null || i.oldAsset.hash === onlyAsset)
    .sort((a, b) => {
      const [ka, kb] = [key(a), key(b)];
      for (let n = 0; n < ka.length; n += 1) {
        const c = (ka[n] ?? "").localeCompare(kb[n] ?? "");
        if (c !== 0) return c;
      }
      return (
        (a.personalContent.pageNumber ?? 0) - (b.personalContent.pageNumber ?? 0) ||
        a.personalContent.id.localeCompare(b.personalContent.id)
      );
    });
}

/**
 * The new-PDF choices of a move: the suggested PDFs first (`prefer`, the new PDF of the
 * replacement just made, at the top), then the band's other PDFs.
 */
export function moveChoices(
  pdfs: readonly AssetUse[],
  item: PersonalOnReplacedPdf,
  prefer: string | null = null,
): { asset: AssetSummary; suggested: boolean }[] {
  const suggested = new Set(item.suggestedAssets.map((a) => a.hash));
  const rest = pdfs.filter((a) => a.hash !== item.oldAsset.hash && !suggested.has(a.hash));
  const first = (a: AssetSummary) => (a.hash === prefer ? 0 : 1);
  return [
    ...item.suggestedAssets
      .filter((a) => a.hash !== item.oldAsset.hash)
      .sort((a, b) => first(a) - first(b))
      .map((asset) => ({ asset, suggested: true })),
    ...rest.map((asset) => ({ asset, suggested: false })),
  ];
}

/**
 * The PDF the move starts with: `prefer` (the new PDF of the replacement just made) when the
 * arrangement's band pages show it, else the first suggestion (`null` without one). The
 * suggestions are sorted by file name, so without `prefer` the user checks the choice.
 */
export function defaultMoveTarget(
  item: PersonalOnReplacedPdf,
  prefer: string | null = null,
): string | null {
  const candidates = item.suggestedAssets.filter((a) => a.hash !== item.oldAsset.hash);
  return (candidates.find((a) => a.hash === prefer) ?? candidates[0])?.hash ?? null;
}

/** The request for preview and apply of one item: only the exceptions to the default mapping. */
export function personalMoveRequest(
  item: PersonalOnReplacedPdf,
  newAsset: string,
  rows: readonly MappingRow[],
): PersonalPdfMove {
  const {
    oldAsset,
    newAsset: n,
    mapping,
  } = replacementRequest(item.oldAsset.hash, newAsset, null, rows);
  return {
    personalContentId: item.personalContent.id,
    oldAsset,
    newAsset: n,
    ...(mapping === undefined ? {} : { mapping }),
  };
}

/** Views of the item that switch to the new PDF. */
export function movedViews(p: PersonalMovePreview): number {
  return p.personalContent.views.filter((v) => v.after !== null).length;
}

/** "Views switching: 1. Views staying on the old PDF: 1." or "nothing would change". */
export function moveSummary(locale: Locale, p: PersonalMovePreview): string {
  if (!p.changes) return t(locale, "pdf.move.nothing");
  return t(locale, "pdf.move.summary", { moved: movedViews(p), kept: p.keptViews });
}

/** The notice after a move. */
export function movedNotice(locale: Locale, p: PersonalMovePreview): Notice {
  return {
    kind: "success",
    lines: [
      t(locale, "pdf.move.done", {
        member: memberText(locale, p.personalContent),
        song: p.personalContent.songTitle ?? p.personalContent.arrangementName ?? "",
        file: p.newAsset.originalName,
      }),
    ],
  };
}
