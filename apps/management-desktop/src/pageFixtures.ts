// Synthetic page data for the tests (M3.3c). No real lyrics.
import type { Line, Page, PageDocument } from "@cs/contracts";
import type {
  DraftSaved,
  DraftSummary,
  FitProblem,
  FitReport,
  PageDetail,
  PageList,
  PageSummary,
} from "./ipc.js";

export const BAND = "018f0000-0000-7000-8000-0000000000f1";
export const ARR = "018f0000-0000-7000-8000-0000000000b1";
export const SONG = "018f0000-0000-7000-8000-0000000000a1";

export function line(text: string, chords: [number, string][] = []): Line {
  return {
    spans: text === "" ? [] : [{ text, voice: null, bold: false }],
    chords: chords.map(([at, symbol]) => ({ at, symbol })),
  };
}

export function lyrics(...lines: Line[]): PageDocument["blocks"][number] {
  return { type: "lyrics", lines };
}

export function doc(...blocks: PageDocument["blocks"]): PageDocument {
  return { schema: "cs.page/1", blocks };
}

export function page(id: string, document: PageDocument): Page {
  return {
    id,
    band_id: BAND,
    arrangement_id: ARR,
    layout: "flow",
    design: { width: 1500, height: 1080 },
    style: {
      background: "#000000",
      font_family: "Arimo",
      font_size_px: 42,
      line_height_px: null,
    },
    document,
  } as Page;
}

export function summary(n: number, over: Partial<PageSummary> = {}): PageSummary {
  return {
    id: `p${n}`,
    number: n,
    revision: `rev-p${n}`,
    layout: "flow",
    preview: `Synthetic line of page ${n}`,
    fits: true,
    hasDraft: false,
    draftFits: null,
    ...over,
  };
}

export function pageList(pages: PageSummary[], unlisted: string[] = []): PageList {
  return {
    arrangementId: ARR,
    songId: SONG,
    arrangementRevision: "rev-arr",
    pages,
    unlistedDrafts: unlisted,
  };
}

export function draftSummary(pageId: string, over: Partial<DraftSummary> = {}): DraftSummary {
  return {
    pageId,
    arrangementId: ARR,
    arrangementName: "Standard",
    songId: SONG,
    songTitle: "Synthetic Song",
    pageNumber: 1,
    inLibrary: true,
    stale: false,
    fits: true,
    savedAtMs: Date.UTC(2026, 11, 8, 13, 5),
    ...over,
  };
}

export function problem(over: Partial<FitProblem> = {}): FitProblem {
  return {
    code: "line_too_wide",
    path: "page.document.blocks[0].lines[1]",
    block: 0,
    line: 1,
    element: null,
    chord: null,
    otherChord: null,
    excessPx: 37,
    detail: "the line is 1534.0 px wide, 1497.0 px are available",
    ...over,
  };
}

export const FITS: FitReport = { fits: true, problems: [], missingGlyphs: [] };

export function unfit(...problems: FitProblem[]): FitReport {
  return { fits: false, problems, missingGlyphs: [] };
}

export function saved(over: Partial<DraftSaved> = {}): DraftSaved {
  return {
    pageId: "p1",
    savedAtMs: Date.UTC(2026, 11, 8, 13, 5),
    baseRevision: "rev-p1",
    stale: false,
    fit: FITS,
    ...over,
  };
}

export function detail(document: PageDocument, over: Partial<PageDetail> = {}): PageDetail {
  return {
    pageId: "p1",
    arrangementId: ARR,
    songId: SONG,
    number: 1,
    revision: "rev-p1",
    library: page("p1", document),
    libraryFit: FITS,
    draft: null,
    ...over,
  };
}
