// Band PDFs (M3.5b): model, texts in five locales and the views (static markup; the previews
// draw the renderer's placeholder box without the IPC-backed PDF support). Synthetic data only.
import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { LOCALES, type Locale } from "./i18n.js";
import type {
  AssetUse,
  PageReplacement,
  PersonalReplacement,
  ReplacementPreview,
  UndoEntry,
} from "./ipc.js";
import { actionText } from "./editModel.js";
import {
  MAX_PDF_PAGES_PER_STEP,
  addedNotice,
  canApply,
  checkRange,
  defaultNewPage,
  fileStateText,
  mappingRows,
  pdfAssets,
  pdfPageDocument,
  pdfRowText,
  pdfViewsOf,
  personalText,
  previewPages,
  replaceSummary,
  replacementRequest,
  sizeText,
  usesText,
} from "./pdfModel.js";
import { assetUrlFor, parseAssetUrl } from "./pdfPreview.js";
import {
  AddPdfPagesDialogView,
  PdfAssetsView,
  ReplacePdfView,
  type AddPdfPagesViewProps,
  type ReplacePdfViewProps,
} from "./pdfView.js";
import { PageListView } from "./pageView.js";
import { pageList, summary } from "./pageFixtures.js";
import { pageRows } from "./pageModel.js";

const noop = () => undefined;
/** No message key or `{placeholder}` leaked into the markup. */
const LEAK = /\b(pdf|pages)\.[a-zA-Z.]+|\{[a-z]+\}/;

const H1 = "a".repeat(64);
const H2 = "b".repeat(64);
const H3 = "c".repeat(64);

function asset(hash: string, name: string, pages: number, over: Partial<AssetUse> = {}): AssetUse {
  return {
    hash,
    mime: "application/pdf",
    sizeBytes: 12_345,
    originalName: name,
    pdfPageCount: pages,
    pages: 0,
    personalContents: 0,
    drafts: 0,
    historyEntries: 0,
    referenced: false,
    file: "present",
    ...over,
  };
}

const oldPdf = asset(H1, "sheet-v1.pdf", 4, { pages: 4, personalContents: 2, referenced: true });
const newPdf = asset(H2, "sheet-v2.pdf", 3);
const png = { ...asset(H3, "logo.png", 0), mime: "image/png" as const, pdfPageCount: null };

function pageRepl(n: number, after: number[] | null, over: Partial<PageReplacement> = {}) {
  return {
    pageId: `p${n}`,
    songId: "s1",
    songTitle: "Synthetic Song",
    arrangementId: "a1",
    arrangementName: "Standard",
    pageNumber: n,
    views: [{ block: 0, element: 0, before: [n], after }],
    changes: after !== null,
    hasDraft: false,
    ...over,
  } satisfies PageReplacement;
}

const personal: PersonalReplacement = {
  id: "pc1",
  memberId: "m1",
  memberName: "Synthetic Member",
  arrangementId: "a1",
  arrangementName: "Standard",
  songTitle: "Synthetic Song",
  scope: "page",
  pageId: "p2",
  pageNumber: 2,
  views: [{ block: null, element: null, before: [2], after: [2] }],
};

const preview: ReplacementPreview = {
  revision: "prev-1",
  oldAsset: oldPdf,
  newAsset: newPdf,
  arrangementId: null,
  pages: [pageRepl(1, [1]), pageRepl(4, null)],
  personalContents: [personal, { ...personal, id: "pc2", memberName: null, pageNumber: null }],
  blockingDrafts: [],
  changedPages: 1,
  keptViews: 1,
};

describe("PDF model (M3.5b)", () => {
  it("lists the band's PDFs by name, without other assets", () => {
    const list = pdfAssets([newPdf, png, oldPdf]);
    expect(list.map((a) => a.originalName)).toEqual(["sheet-v1.pdf", "sheet-v2.pdf"]);
  });

  it("checks page ranges against the PDF and the per-step limit", () => {
    expect(checkRange("en", { first: "2", last: "3" }, 4)).toEqual({
      ok: true,
      first: 2,
      last: 3,
      count: 2,
    });
    expect(checkRange("en", { first: " 1 ", last: "4" }, 4)).toMatchObject({ ok: true, count: 4 });
    for (const [first, last] of [
      ["0", "2"],
      ["3", "2"],
      ["1", "5"],
      ["", "2"],
      ["1.5", "2"],
      ["x", "2"],
      ["-1", "2"],
    ] as const) {
      const r = checkRange("en", { first, last }, 4);
      expect(r.ok, `${first}-${last}`).toBe(false);
      if (!r.ok) expect(r.message).toContain("1 to 4");
    }
    const big = checkRange("de", { first: "1", last: String(MAX_PDF_PAGES_PER_STEP + 1) }, 1000);
    expect(big).toEqual({ ok: false, message: expect.stringContaining("500") as string });
    expect(previewPages(2, 9)).toEqual([2, 3, 4, 5]);
    expect(previewPages(3, 3)).toEqual([3]);
  });

  it("maps old pages to new ones: same number by default, none past the end", () => {
    expect(defaultNewPage(3, 3)).toBe(3);
    expect(defaultNewPage(4, 3)).toBeNull();
    const rows = mappingRows(4, 3, new Map());
    expect(rows.map((r) => r.newPage)).toEqual([1, 2, 3, null]);
    expect(rows.some((r) => r.changed)).toBe(false);
    expect(replacementRequest(H1, H2, null, rows)).toEqual({ oldAsset: H1, newAsset: H2 });
    const changed = mappingRows(
      4,
      3,
      new Map<number, number | null>([
        [4, 3],
        [2, null],
        [1, 1],
        // Past the new PDF's end (picked for an earlier, longer PDF): back to the default.
        [3, 9],
      ]),
    );
    expect(changed.map((r) => r.newPage)).toEqual([1, null, 3, 3]);
    expect(replacementRequest(H1, H2, "a1", changed)).toEqual({
      oldAsset: H1,
      newAsset: H2,
      arrangementId: "a1",
      mapping: [
        { oldPage: 2, newPage: null },
        { oldPage: 4, newPage: 3 },
      ],
    });
  });

  it("builds the stage form of a PDF page and reads PDF views back", () => {
    const doc = pdfPageDocument(H1, 2, "width");
    expect(pdfViewsOf(doc)).toEqual([{ asset: H1, pages: [2], fit: "width" }]);
    const block = doc.blocks[0];
    expect(block?.type === "canvas" && block.elements[0]).toMatchObject({
      x: 0,
      y: 0,
      w: 1500,
      h: 1080,
      kind: { type: "pdf_view", rotation: 0, zoom_percent: 100 },
    });
    expect(pdfViewsOf({ schema: "cs.page/1", blocks: [{ type: "lyrics", lines: [] }] })).toEqual(
      [],
    );
    const names = new Map([[H1, "sheet-v1.pdf"]]);
    expect(pdfRowText("en", { asset: H1, pages: [2], fit: "page" }, names)).toBe(
      "PDF “sheet-v1.pdf”, page 2",
    );
    expect(pdfRowText("de", { asset: H2, pages: [1, 2], fit: "page" }, names)).toBe(
      "PDF „unbekanntes PDF“, Seite 1, 2",
    );
  });

  it("names members' content, uses, file states and results", () => {
    expect(personalText("en", personal)).toBe("Synthetic Member: “Synthetic Song”, page 2");
    expect(personalText("fr", { ...personal, memberName: null, pageNumber: null })).toBe(
      "Un membre : « Synthetic Song » (tout le morceau)",
    );
    expect(replaceSummary("en", preview)).toContain("1");
    expect(canApply(preview)).toBe(true);
    expect(canApply(null)).toBe(false);
    expect(canApply({ ...preview, changedPages: 0 })).toBe(false);
    const draft = {
      pageId: "p1",
      arrangementId: "a1",
      arrangementName: "Standard",
      pageNumber: 1,
      savedAtMs: 1,
    };
    expect(canApply({ ...preview, blockingDrafts: [draft] })).toBe(false);
    expect(usesText("en", oldPdf)).toBe("Band pages: 4, member contents: 2");
    expect(usesText("en", newPdf)).toBe("Not used");
    expect(fileStateText("en", newPdf)).toBeNull();
    expect(fileStateText("en", { ...newPdf, file: "missing" })).toBe("File missing");
    expect(fileStateText("de", { ...newPdf, file: "wrong_size" })).toBe("Datei beschädigt");
    expect(sizeText("en", 12_345)).toMatch(/12\.3\s?kB/);
    expect(sizeText("de", 2_500_000)).toMatch(/2,5\s?MB/);
    const added = { asset: oldPdf, alreadyPresent: false, fileRepaired: false };
    expect(addedNotice("en", added)).toEqual({
      kind: "success",
      lines: ["“sheet-v1.pdf” was added to the band's PDFs."],
    });
    const again = addedNotice("en", { ...added, alreadyPresent: true, fileRepaired: true });
    expect(again.kind).toBe("info");
    expect(again.lines).toHaveLength(2);
  });

  it("names the PDF undo actions in every locale", () => {
    const entry: UndoEntry = {
      id: 1,
      action: "add_pdf",
      songId: null,
      songTitle: null,
      arrangementId: null,
      arrangementName: null,
      bandName: null,
      assetHash: H1,
      assetName: "sheet-v1.pdf",
      atMs: 0,
    };
    for (const l of LOCALES) {
      for (const action of ["add_pdf", "add_pdf_pages", "replace_pdf"] as const) {
        const text = actionText(l, {
          ...entry,
          action,
          songTitle: "Synthetic Song",
          arrangementName: "Standard",
        });
        expect(text, `${l} ${action}`).toContain("sheet-v1.pdf");
        expect(text, `${l} ${action}`).not.toMatch(LEAK);
      }
    }
    expect(
      actionText("en", { ...entry, action: "add_pdf_pages", songTitle: "S", arrangementName: "A" }),
    ).toBe("PDF pages of “sheet-v1.pdf” added to “A” (“S”)");
  });

  it("addresses band assets by a pseudo URL the renderer never loads itself", () => {
    const url = assetUrlFor("band-1")(H1);
    expect(url).toBe(`cs-asset:band-1/${H1}`);
    expect(parseAssetUrl(url)).toEqual({ bandId: "band-1", hash: H1 });
    for (const bad of ["https://example.com/x", "cs-asset:", "cs-asset:b", "cs-asset:b/h/x"]) {
      expect(parseAssetUrl(bad), bad).toBeNull();
    }
  });
});

const addBase: AddPdfPagesViewProps = {
  locale: "en",
  pdfs: [oldPdf, newPdf],
  form: { asset: H1, first: "1", last: "4", fit: "page", position: "end" },
  pageCount: 2,
  busy: false,
  addingFile: false,
  notice: null,
  onForm: noop,
  onAddFile: noop,
  onSubmit: noop,
  onCancel: noop,
};

const replaceBase: ReplacePdfViewProps = {
  locale: "en",
  old: oldPdf,
  others: [newPdf],
  newAsset: H2,
  arrangementName: "Standard",
  scoped: true,
  overrides: new Map(),
  preview,
  loading: false,
  busy: false,
  addingFile: false,
  notice: null,
  onNewAsset: noop,
  onAddFile: noop,
  onScoped: noop,
  onMap: noop,
  onApply: noop,
  onBack: noop,
};

describe("PDF views (M3.5b)", () => {
  it("adds PDF pages: the ADR-0007 warning, the band's PDFs, range, fit, position, previews", () => {
    const html = renderToStaticMarkup(<AddPdfPagesDialogView {...addBase} />);
    expect(html).toContain("copyright");
    expect(html).toContain("sheet-v1.pdf");
    expect(html).toContain("Add a PDF file…");
    expect(html).toContain("Whole page visible");
    expect(html).toContain("After the last page");
    // Four pages: four previews (renderer placeholders naming the PDF), no "more".
    expect(html.match(/class="pdf-preview"/g)).toHaveLength(4);
    expect(html).toContain('aria-label="Page 1 of “sheet-v1.pdf” on the stage"');
    expect(html).toContain("Add 4 pages");
    expect(html).not.toMatch(LEAK);
  });

  it("refuses a wrong range in place and disables adding", () => {
    const html = renderToStaticMarkup(
      <AddPdfPagesDialogView {...addBase} form={{ ...addBase.form, first: "3", last: "2" }} />,
    );
    expect(html).toContain('aria-invalid="true"');
    expect(html).toContain("Choose pages from 1 to 4");
    expect(html).not.toContain('class="pdf-preview"');
    expect(html).toMatch(/<button type="submit" class="primary" disabled="">/);
  });

  it("asks for a PDF first when the band has none", () => {
    const html = renderToStaticMarkup(
      <AddPdfPagesDialogView {...addBase} pdfs={[]} form={{ ...addBase.form, asset: null }} />,
    );
    expect(html).toContain("The band has no PDFs yet");
    expect(html).not.toContain("From page");
  });

  it("replaces a PDF: mapping, before/after, stays on the old PDF, members decide", () => {
    const html = renderToStaticMarkup(<ReplacePdfView {...replaceBase} />);
    expect(html).toContain("Replace “sheet-v1.pdf”");
    expect(html).toContain("Only the pages of “Standard”");
    // Four old pages; page 4 has no counterpart in a three-page PDF by default.
    expect(html.match(/<tr/g)).toHaveLength(5);
    expect(html).toContain('aria-label="New page for old page 4"');
    expect(html).toMatch(/<option value="" selected="">None \(stays on the old PDF\)/);
    expect(html).toContain("Stays on the old PDF");
    expect(html).toContain("Members&#x27; own content");
    expect(html).toContain("each member decides for their own content");
    expect(html).toContain("Synthetic Member: “Synthetic Song”, page 2");
    expect(html).toContain("A member: “Synthetic Song” (whole song)");
    expect(html).toContain("Replace in 1 page");
    expect(html).not.toMatch(LEAK);
  });

  it("lists blocking drafts and does not apply while they exist", () => {
    const blocked = {
      ...preview,
      pages: [pageRepl(1, [1], { hasDraft: true })],
      blockingDrafts: [
        {
          pageId: "p1",
          arrangementId: "a1",
          arrangementName: "Standard",
          pageNumber: 1,
          savedAtMs: 1,
        },
      ],
    };
    const html = renderToStaticMarkup(<ReplacePdfView {...replaceBase} preview={blocked} />);
    expect(html).toContain("Unsaved drafts block the replacement");
    expect(html).toContain("“Standard”, page 1");
    expect(html).toContain("Has a local draft");
    expect(html).toMatch(/<button type="button" class="primary" disabled="">Replace in 1 page/);
  });

  it("needs another PDF before mapping", () => {
    const html = renderToStaticMarkup(
      <ReplacePdfView {...replaceBase} others={[]} newAsset={null} preview={null} />,
    );
    expect(html).toContain("The band has no other PDF yet");
    expect(html).not.toContain("Page mapping");
  });

  it("lists the band's PDFs and the unused ones read-only", () => {
    const html = renderToStaticMarkup(
      <PdfAssetsView
        locale="en"
        pdfs={[oldPdf, { ...newPdf, file: "missing" }]}
        unused={{ assets: [{ ...newPdf, historyEntries: 1 }, png], orphanFiles: [H3] }}
        notice={null}
        busy={false}
        onReplace={noop}
      />,
    );
    expect(html).toContain("Sheets/PDFs");
    expect(html).toContain('aria-label="Replace “sheet-v1.pdf”"');
    expect(html).toContain("File missing");
    expect(html).toContain("Unused PDFs");
    expect(html).toContain("named by the undo history");
    expect(html).not.toContain("logo.png");
    expect(html).toContain("Stored files without a library record: 1");
    // Only "Replace…" buttons: nothing offers to delete.
    expect(html.match(/<button/g)).toHaveLength(2);
  });

  it("shows PDF pages in the page list with their PDF and a replace button", () => {
    const rows = pageRows(
      pageList([summary(1), summary(2, { layout: "canvas", preview: null })]),
      [],
    );
    const html = renderToStaticMarkup(
      <PageListView
        locale="en"
        songTitle="Synthetic Song"
        arrangementName="Standard"
        rows={rows}
        unlisted={[]}
        busy={false}
        notice={null}
        announce={null}
        onBack={noop}
        onNew={noop}
        onImportText={noop}
        onOpen={noop}
        onDuplicate={noop}
        onDelete={noop}
        onMove={noop}
        onAddPdf={noop}
        pdfs={new Map([["p2", { asset: H1, text: "PDF “sheet-v1.pdf”, page 2" }]])}
        onReplacePdf={noop}
      />,
    );
    expect(html).toContain("Add PDF pages…");
    expect(html).toContain("PDF “sheet-v1.pdf”, page 2");
    expect(html.match(/Replace PDF…/g)).toHaveLength(1);
    expect(html).toContain('aria-label="Replace the PDF of page 2"');
  });

  it("renders every view in every locale without leaked keys", () => {
    for (const locale of LOCALES as readonly Locale[]) {
      for (const html of [
        renderToStaticMarkup(<AddPdfPagesDialogView {...addBase} locale={locale} />),
        renderToStaticMarkup(<ReplacePdfView {...replaceBase} locale={locale} />),
        renderToStaticMarkup(
          <PdfAssetsView
            locale={locale}
            pdfs={[oldPdf]}
            unused={{ assets: [newPdf], orphanFiles: [] }}
            notice={null}
            busy={false}
            onReplace={noop}
          />,
        ),
      ]) {
        expect(html, locale).not.toMatch(LEAK);
      }
    }
  });
});
