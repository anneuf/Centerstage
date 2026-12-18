// Canvas pages in the desktop (M3.6c): element numbers and problem texts, the image and PDF view
// pickers, the asset drawing helpers, the canvas editor in the page editor view, strings in all
// five locales. Synthetic data only (hashes and file names are made up).
import { afterEach, describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { CanvasElement, PageDocument } from "@cs/contracts";
import { legacyVoicePalette } from "@cs/renderer";
import {
  canvasElementIndex,
  canvasElementsOf,
  canvasProblemText,
  elementName,
  firstProblemElement,
  imageAddedNotice,
  newImageOf,
  parsePdfPage,
  pdfPageSize,
  problemElement,
} from "./canvasModel.js";
import {
  DesktopImage,
  containPercent,
  drawnSize,
  forgetImageCache,
  imageBlob,
  useCanvasAssets,
} from "./canvasAssets.js";
import { pickImage } from "./canvasScreens.js";
import { AddPdfViewDialogView, type AddPdfViewForm } from "./canvasView.js";
import { actionText } from "./editModel.js";
import { LOCALES, t, type Locale } from "./i18n.js";
import type { AssetUse, DesktopApi, ImageAdded, UndoEntry } from "./ipc.js";
import { doc, line, lyrics, page, problem, unfit } from "./pageFixtures.js";
import { clippedEdges, fitProblemTexts, problemText } from "./pageModel.js";
import { FitPanel, PageEditorView, PageListView, type PageEditorViewProps } from "./pageView.js";
import { initialSaveState } from "./pageModel.js";
import { errorNotice } from "./viewModel.js";

const noop = () => undefined;
const H1 = "a".repeat(64);
const H2 = "b".repeat(64);
/** No message key or `{placeholder}` leaked into a text. */
const LEAK = /\b(pages|pageEditor|canvas|problem|fit|pdf|error|action)\.[a-zA-Z_]+|\{[a-z]+\}/;

const textBox = (x: number, text: string): CanvasElement => ({
  x,
  y: 40,
  w: 600,
  h: 120,
  z: 0,
  kind: { type: "text_box", lines: [line(text, [[0, "Am"]]), line("Second", [[0, "C"]])] },
});
const image = (asset: string, z = 1): CanvasElement => ({
  x: 100,
  y: 300,
  w: 400,
  h: 300,
  z,
  kind: { type: "image", asset },
});
const pdfView = (asset: string, page: number): CanvasElement => ({
  x: 900,
  y: 40,
  w: 500,
  h: 700,
  z: 2,
  kind: { type: "pdf_view", asset, pdf_pages: [page], fit: "page", rotation: 0, zoom_percent: 100 },
});
const canvasBlock = (...elements: CanvasElement[]): PageDocument["blocks"][number] => ({
  type: "canvas",
  elements,
});

/** A canvas page with two canvas blocks (older data) after a lyrics block. */
const twoBlocks: PageDocument = doc(
  lyrics(line("Synthetic flow")),
  canvasBlock(textBox(40, "Synthetic box"), image(H1)),
  canvasBlock(pdfView(H2, 3)),
);
const oneBlock: PageDocument = doc(
  canvasBlock(textBox(40, "Synthetic box"), image(H1), pdfView(H2, 3)),
);

function el(i: number, code: string, over: Record<string, unknown> = {}) {
  return problem({
    code: code as never,
    path: `page.document.blocks[0].elements[${i}]`,
    block: 0,
    line: null,
    element: i,
    excessPx: null,
    ...over,
  });
}

describe("canvas elements and their problems", () => {
  it("numbers elements as the canvas editor does, across canvas blocks", () => {
    expect(canvasElementsOf(twoBlocks).map((e) => e.kind.type)).toEqual([
      "text_box",
      "image",
      "pdf_view",
    ]);
    expect(canvasElementIndex(twoBlocks, 1, 1)).toBe(1);
    expect(canvasElementIndex(twoBlocks, 2, 0)).toBe(2);
    // Not a canvas block, out of range, or nothing named.
    expect(canvasElementIndex(twoBlocks, 0, 0)).toBeNull();
    expect(canvasElementIndex(twoBlocks, 2, 5)).toBeNull();
    expect(canvasElementIndex(twoBlocks, null, 0)).toBeNull();
    expect(canvasElementIndex(twoBlocks, 1, null)).toBeNull();
    expect(problemElement(twoBlocks, el(0, "unknown_asset", { block: 2 }))).toBe(2);
    expect(problemElement(twoBlocks, problem())).toBeNull();
  });

  it("finds the first problem with an element (fix now)", () => {
    const report = unfit(problem({ block: null, line: null }), el(1, "outside_frame"));
    expect(firstProblemElement(report, oneBlock)).toBe(1);
    expect(firstProblemElement(unfit(problem()), oneBlock)).toBeNull();
    expect(firstProblemElement(null, oneBlock)).toBeNull();
  });

  it("names elements in every locale", () => {
    const els = canvasElementsOf(oneBlock);
    expect(elementName("en", els[0], 0)).toBe("Text box 1");
    expect(elementName("en", els[1], 1)).toBe("Image 2");
    expect(elementName("de", els[2], 2)).toBe("PDF-Ansicht 3");
    expect(elementName("en", undefined, 4)).toBe("Element 5");
    for (const l of LOCALES) {
      for (const [i, e] of els.entries()) expect(elementName(l, e, i)).not.toMatch(LEAK);
    }
  });

  it("words every canvas problem code with its element", () => {
    const cases: [ReturnType<typeof el>, string][] = [
      [el(0, "line_too_wide", { line: 1, excessPx: 30 }), "Text box 1: line 2 is 30 px wider"],
      [el(0, "too_tall", { excessPx: 12 }), "Text box 1: the text is 12 px taller than the box."],
      [el(0, "chord_past_right_edge", { line: 0, excessPx: 5 }), "a chord goes 5 px past"],
      [
        el(0, "chords_overlap", { line: 1, chord: 0, otherChord: 0 }),
        "two chords overlap (C and C)",
      ],
      [el(1, "outside_frame", { excessPx: 40 }), "Image 2: it reaches 40 px past the edge"],
      [el(1, "element_too_small", { excessPx: 3 }), "Image 2: it is 3 px too small"],
      [el(1, "unknown_asset"), "Image 2: its file is not in this band's data."],
      [el(1, "wrong_asset_type"), "Image 2: its file has the wrong type"],
      [el(2, "pdf_page_out_of_range"), "PDF view 3: it shows a page the PDF does not have."],
      [el(2, "invalid", { detail: "bad zoom" }), "PDF view 3: it is not valid (bad zoom)."],
    ];
    for (const [p, expected] of cases) {
      expect(canvasProblemText("en", oneBlock, p)).toContain(expected);
      // problemText delegates to it for element problems.
      expect(problemText("en", oneBlock, p)).toBe(canvasProblemText("en", oneBlock, p));
      for (const l of LOCALES) {
        const text = canvasProblemText(l, oneBlock, p) ?? "";
        expect(text, `${l} ${p.code}`).not.toMatch(LEAK);
        expect(text.length, `${l} ${p.code}`).toBeGreaterThan(10);
      }
    }
    // Problems without an element stay lyrics problems.
    expect(canvasProblemText("en", oneBlock, problem())).toBeNull();
    expect(problemText("en", doc(lyrics(line("a"), line("b"))), problem())).toBe(
      "Line 2 is 37 px too wide.",
    );
    // Without the document (an import's unfit list): the reported element number.
    const empty = doc();
    expect(problemText("en", empty, el(3, "unknown_asset"))).toBe(
      "Element 4: its file is not in this band's data.",
    );
    expect(fitProblemTexts("de", unfit(el(1, "unknown_asset")), oneBlock)).toEqual([
      "Bild 2: Seine Datei ist nicht in den Daten dieser Band.",
    ]);
  });

  it("does not mark clipped edges for text box problems", () => {
    expect(clippedEdges(unfit(el(0, "line_too_wide", { line: 0, excessPx: 9 })))).toEqual({
      right: false,
      bottom: false,
    });
    expect(clippedEdges(unfit(problem()))).toEqual({ right: true, bottom: false });
  });
});

describe("image picker", () => {
  const asset = {
    hash: H1,
    mime: "image/png" as const,
    sizeBytes: 1234,
    originalName: "synthetic-photo.png",
    pdfPageCount: null,
    pixelWidth: 640,
    pixelHeight: 480,
  };
  const added: ImageAdded = { asset, alreadyPresent: false, fileRepaired: false };
  const undo: UndoEntry = {
    id: 7,
    action: "add_image",
    songId: null,
    songTitle: null,
    arrangementId: null,
    arrangementName: null,
    bandName: null,
    assetHash: H1,
    assetName: "synthetic-photo.png",
    atMs: 0,
  };

  it("places an image at its pixel size, or not at all", () => {
    expect(newImageOf(asset)).toEqual({ asset: H1, width: 640, height: 480 });
    expect(newImageOf({ ...asset, pixelWidth: null })).toBeNull();
    expect(newImageOf({ ...asset, pixelHeight: 0 })).toBeNull();
    const { pixelWidth: _w, pixelHeight: _h, ...withoutSize } = asset;
    expect(newImageOf(withoutSize)).toBeNull();
  });

  it("says what happened", () => {
    expect(imageAddedNotice("en", added, true)).toEqual({
      kind: "success",
      lines: ["“synthetic-photo.png” was added to the band's files and placed on the page."],
    });
    const again = imageAddedNotice(
      "en",
      { ...added, alreadyPresent: true, fileRepaired: true },
      true,
    );
    expect(again.lines).toHaveLength(2);
    expect(again.lines[0]).toContain("already has this image");
    expect(imageAddedNotice("en", added, false).kind).toBe("error");
    for (const l of LOCALES) {
      for (const n of [
        imageAddedNotice(l, added, true),
        imageAddedNotice(l, { ...added, alreadyPresent: true, fileRepaired: true }, true),
        imageAddedNotice(l, added, false),
      ])
        for (const text of n.lines) expect(text, l).not.toMatch(LEAK);
    }
  });

  it("goes through the Rust-side dialog and offers the undo entry", async () => {
    const edited: (UndoEntry | null)[] = [];
    const api = (r: () => Promise<unknown>) =>
      ({ addImage: r }) as unknown as Pick<DesktopApi, "addImage">;
    const ok = await pickImage(
      api(() => Promise.resolve({ status: "added", value: added, undo })),
      "en",
      "b1",
      (u) => edited.push(u),
    );
    expect(ok.image).toEqual({ asset: H1, width: 640, height: 480 });
    expect(ok.notice.kind).toBe("success");
    expect(edited).toEqual([undo]);
    const cancelled = await pickImage(
      api(() => Promise.resolve({ status: "cancelled" })),
      "de",
      "b1",
      noop,
    );
    expect(cancelled.image).toBeNull();
    expect(cancelled.notice).toEqual({ kind: "info", lines: ["Es wurde kein Bild gewählt."] });
    const refused = await pickImage(
      api(() => Promise.reject({ code: "image_unsupported", message: "GIF" })),
      "en",
      "b1",
      noop,
    );
    expect(refused.image).toBeNull();
    expect(refused.notice.lines[0]).toContain("choose a PNG or JPEG");
    // Already present: no undo entry to offer.
    edited.length = 0;
    await pickImage(
      api(() =>
        Promise.resolve({ status: "added", value: { ...added, alreadyPresent: true }, undo: null }),
      ),
      "en",
      "b1",
      (u) => edited.push(u),
    );
    expect(edited).toEqual([]);
  });

  it("has a text for every image refusal and the undo action in every locale", () => {
    for (const l of LOCALES) {
      for (const code of [
        "image_empty",
        "image_too_large",
        "not_an_image",
        "image_unsupported",
        "image_malformed",
        "image_dimensions_too_large",
      ] as const) {
        const n = errorNotice({ code, message: "x" }, l);
        expect(n.lines[0], `${l} ${code}`).not.toMatch(LEAK);
        expect(n.lines[0], `${l} ${code}`).not.toBe(t(l, "error.failed"));
      }
      const text = actionText(l, undo);
      expect(text, l).toContain("synthetic-photo.png");
      expect(text, l).not.toMatch(LEAK);
    }
    expect(actionText("en", undo)).toBe("Image “synthetic-photo.png” added");
  });
});

describe("PDF view picker", () => {
  const pdf = (hash: string, name: string, pages: number): AssetUse =>
    ({
      hash,
      mime: "application/pdf",
      sizeBytes: 50_000,
      originalName: name,
      pdfPageCount: pages,
      pages: 0,
      personalContents: 0,
      drafts: 0,
      historyEntries: 0,
      referenced: false,
      file: "present",
    }) as AssetUse;
  const pdfs = [pdf(H1, "synthetic-sheet.pdf", 4), pdf(H2, "synthetic-chart.pdf", 1)];

  it("checks the page number and the page size", () => {
    expect(parsePdfPage("3", 4)).toBe(3);
    expect(parsePdfPage(" 4 ", 4)).toBe(4);
    for (const bad of ["0", "5", "", "2.5", "-1", "x", "1e2"])
      expect(parsePdfPage(bad, 4)).toBeNull();
    expect(pdfPageSize({ width: 595, height: 842 }, 0)).toEqual({ width: 595, height: 842 });
    expect(pdfPageSize({ width: 595, height: 842 }, 90)).toEqual({ width: 842, height: 595 });
    expect(pdfPageSize({ width: 595, height: 842 }, 270)).toEqual({ width: 842, height: 595 });
    expect(pdfPageSize({ width: 595, height: 842 }, 180)).toEqual({ width: 595, height: 842 });
  });

  const view = (form: AddPdfViewForm, list: AssetUse[] | null = pdfs, locale: Locale = "en") =>
    renderToStaticMarkup(
      <AddPdfViewDialogView
        locale={locale}
        pdfs={list}
        form={form}
        busy={false}
        addingFile={false}
        notice={null}
        onForm={noop}
        onAddFile={noop}
        onSubmit={noop}
        onCancel={noop}
      />,
    );

  it("lists the band's PDFs, the page field and a preview of the chosen page", () => {
    const none = view({ asset: null, page: "1" }, []);
    expect(none).toContain("The band has no PDFs yet");
    expect(none).toContain("Add a PDF file…");
    expect(none).toMatch(/<button type="submit" class="primary" disabled="">/);
    const chosen = view({ asset: H1, page: "2" });
    expect(chosen).toContain("synthetic-sheet.pdf");
    expect(chosen).toContain("synthetic-chart.pdf");
    expect(chosen).toContain("A page from 1 to 4.");
    expect(chosen).toContain("Page 2 of “synthetic-sheet.pdf” on the stage");
    expect(chosen).toMatch(/<button type="submit" class="primary">Add the PDF view/);
    const bad = view({ asset: H1, page: "9" });
    expect(bad).toContain("Choose a page from 1 to 4.");
    expect(bad).toContain('aria-invalid="true"');
    expect(bad).not.toContain("on the stage");
    expect(bad).toMatch(/<button type="submit" class="primary" disabled="">/);
    for (const l of LOCALES) {
      const html = view({ asset: H1, page: "2" }, pdfs, l);
      expect(html.replace(/synthetic-[a-z]+\.pdf/g, ""), l).not.toMatch(LEAK);
    }
  });
});

describe("drawing images", () => {
  afterEach(() => forgetImageCache());

  it("fits an image whole and centred into its box", () => {
    expect(containPercent({ width: 400, height: 300 }, { width: 800, height: 600 })).toEqual({
      left: 0,
      top: 0,
      width: 100,
      height: 100,
    });
    const tall = containPercent({ width: 400, height: 200 }, { width: 100, height: 100 });
    expect(tall).toEqual({ left: 25, top: 0, width: 50, height: 100 });
    expect(containPercent({ width: 0, height: 10 }, { width: 1, height: 1 }).width).toBe(100);
    // Drawn size: never above the natural size, sharp enough for the editor scale.
    expect(drawnSize({ width: 400, height: 300 }, { width: 4000, height: 3000 })).toEqual({
      width: 600,
      height: 450,
    });
    expect(drawnSize({ width: 1500, height: 1080 }, { width: 64, height: 48 })).toEqual({
      width: 64,
      height: 48,
    });
  });

  it("reads image bytes once per band and asks again while the reads are busy", async () => {
    let calls = 0;
    const api = {
      assetBytes: () => {
        calls += 1;
        return calls < 3
          ? Promise.reject({ code: "busy", message: "other files are being read" })
          : Promise.resolve(new Uint8Array([137, 80, 78, 71]).buffer);
      },
    };
    const blob = await imageBlob(api, "b1", H1);
    expect(blob.size).toBe(4);
    expect(calls).toBe(3);
    await imageBlob(api, "b1", H1);
    expect(calls).toBe(3);
    // Another error is not retried and not kept.
    const failing = { assetBytes: () => Promise.reject({ code: "not_found", message: "x" }) };
    await expect(imageBlob(failing, "b1", H2)).rejects.toMatchObject({ code: "not_found" });
  });

  it("renders images as a loading box first and PDF views only with preview support", () => {
    const api = { assetBytes: () => new Promise<ArrayBuffer>(noop) };
    const html = renderToStaticMarkup(
      <DesktopImage api={api} bandId="b1" asset={H1} width={400} height={300} locale="en" />,
    );
    expect(html).toContain('data-image-state="loading"');
    expect(html).toContain(`data-asset="${H1}"`);
    function Probe(p: { element: CanvasElement }) {
      const render = useCanvasAssets(api, "b1", "en");
      return <div className="probe">{render(p.element) ?? "placeholder"}</div>;
    }
    expect(renderToStaticMarkup(<Probe element={pdfView(H2, 1)} />)).toContain("placeholder");
    expect(renderToStaticMarkup(<Probe element={image(H1)} />)).toContain("desktop-image");
  });
});

describe("the canvas page in the page list and the editor", () => {
  const canvasDoc = oneBlock;
  const canvasPage = { ...page("p2", canvasDoc), layout: "canvas" as const };
  const base: PageEditorViewProps = {
    locale: "en",
    title: "Page 2 of “Standard”",
    songTitle: "Amber Lights",
    doc: canvasDoc,
    page: canvasPage,
    palette: legacyVoicePalette,
    scale: 0.5,
    editorRef: null,
    handle: null,
    canvasBoxRef: null,
    onChange: noop,
    onEditorBlur: noop,
    save: initialSaveState(null),
    onRetry: noop,
    fit: null,
    fitDoc: null,
    onJump: noop,
    stale: null,
    onKeepMine: noop,
    onDiscardMine: noop,
    busy: null,
    notice: null,
    hasDraft: false,
    prevPageId: null,
    nextPageId: null,
    onPrev: noop,
    onNext: noop,
    onFinish: noop,
    onBack: noop,
    onDiscard: noop,
    onAddImage: noop,
    onAddPdf: noop,
    onSelectElement: noop,
  };

  it("offers a canvas page next to the new page", () => {
    const html = renderToStaticMarkup(
      <PageListView
        locale="en"
        songTitle="Amber Lights"
        arrangementName="Standard"
        rows={[]}
        unlisted={[]}
        busy={false}
        notice={null}
        announce={null}
        onBack={noop}
        onNew={noop}
        onNewCanvas={noop}
        onImportText={noop}
        onOpen={noop}
        onDuplicate={noop}
        onDelete={noop}
        onMove={noop}
      />,
    );
    expect(html.indexOf("New page")).toBeLessThan(html.indexOf("Add canvas page"));
    for (const l of LOCALES) expect(t(l, "pages.newCanvas"), l).not.toMatch(LEAK);
  });

  it("edits a canvas page with the canvas editor and its toolbar pickers", () => {
    const html = renderToStaticMarkup(<PageEditorView {...base} />);
    expect(html).toContain("cs-canvas-toolbar");
    expect(html).toContain("cs-canvas-add-image");
    expect(html).toContain("cs-canvas-add-pdf");
    expect(html).toContain("cs-canvas-editor");
    expect(html).toContain('aria-label="Canvas page editor"');
    expect(html).not.toContain("cs-editor-toolbar");
    expect(html).toContain("double-click a text box");
    expect(html).toContain("Only add what the band may share");
    // No red clip edges for canvas pages.
    expect(html).not.toContain("clipped-right");
    // Without pickers (no handlers) the toolbar has no image / PDF buttons.
    const plain = renderToStaticMarkup(
      <PageEditorView {...base} onAddImage={undefined} onAddPdf={undefined} />,
    );
    expect(plain).not.toContain("cs-canvas-add-image");
    // A stale canvas draft shows the band's canvas version read-only.
    const stale = renderToStaticMarkup(
      <PageEditorView {...base} stale={{ library: canvasPage }} hasDraft />,
    );
    expect(stale).toContain("cs-canvas-editor-readonly");
    for (const l of LOCALES) {
      const text = renderToStaticMarkup(<PageEditorView {...base} locale={l} />);
      expect(text.replace(/<[^>]*>/g, " "), l).not.toMatch(LEAK);
    }
  });

  it("lets canvas problems select their element", () => {
    const fit = unfit(el(1, "unknown_asset"), el(2, "pdf_page_out_of_range"));
    const html = renderToStaticMarkup(
      <FitPanel locale="en" fit={fit} doc={canvasDoc} onJump={noop} onElement={noop} />,
    );
    expect(html).toContain("Choose a problem to select its element.");
    expect(html).toMatch(/<button type="button" class="link-button">Image 2: its file/);
    expect(html).toMatch(/<button type="button" class="link-button">PDF view 3: it shows/);
    // Without the handler they are plain text (lyrics pages).
    const plain = renderToStaticMarkup(
      <FitPanel locale="en" fit={fit} doc={canvasDoc} onJump={noop} />,
    );
    expect(plain).toContain("<span>Image 2: its file");
    expect(plain).toContain("Choose a problem to go to its line.");
  });
});
