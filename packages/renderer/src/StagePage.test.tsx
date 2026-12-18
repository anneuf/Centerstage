import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { PageDocument } from "@cs/contracts";
import { StagePage } from "./StagePage.js";
import { ScaledCanvas } from "./ScaledCanvas.js";
import { legacyTheme } from "./theme.js";
import { PdfDocumentCache } from "./pdf/pdfCache.js";
import { fakeEngine } from "./pdf/testkit.js";
import { rendererText } from "./strings.js";

const doc = (blocks: PageDocument["blocks"]): PageDocument => ({ schema: "cs.page/1", blocks });

describe("StagePage (static markup)", () => {
  it("renders chord anchors with their UTF-16 offsets and voice colours", () => {
    const html = renderToStaticMarkup(
      <StagePage
        document={doc([
          {
            type: "lyrics",
            lines: [
              {
                spans: [
                  { text: "Sing ", voice: "voice-2", bold: false },
                  { text: "along", voice: "voice-1-2", bold: true },
                ],
                chords: [
                  { at: 0, symbol: "Em" },
                  { at: 5, symbol: "C" },
                ],
              },
              { spans: [{ text: "plain", voice: null, bold: false }], chords: [] },
            ],
          },
        ])}
      />,
    );
    expect(html.match(/class="cs-chord"/g)).toHaveLength(2);
    expect(html).toContain('data-at="0"');
    expect(html).toContain('data-at="5"');
    expect(html).toContain(">Em</span>");
    expect(html).toContain("color:#FFFF00");
    expect(html).toMatch(/color:#88FF88;font-weight:700">along/);
    expect(html).toMatch(/color:#FFFFFF;font-weight:400">plain/);
    // chord line: 48 + 38.4 chord row; plain line 48; centred: (1080 - 134.4) / 2
    expect(html).toContain("height:86.4px");
    expect(html).toContain("top:472.8px");
  });

  it("renders an empty page as an empty area of the design size", () => {
    const html = renderToStaticMarkup(<StagePage document={doc([])} />);
    expect(html).toContain("width:1500px;height:1080px");
    expect(html).not.toContain("cs-line");
    expect(html).not.toContain("cs-flow");
  });

  it("renders nothing for an unsupported schema", () => {
    const html = renderToStaticMarkup(
      <StagePage
        document={{
          schema: "cs.page/2",
          blocks: [
            { type: "lyrics", lines: [{ spans: [{ text: "x", bold: false }], chords: [] }] },
          ],
        }}
      />,
    );
    expect(html).toContain('data-unsupported="true"');
    expect(html).not.toContain("cs-line");
  });

  it("positions canvas elements by z order with asset placeholders", () => {
    const asset = "a".repeat(64);
    const html = renderToStaticMarkup(
      <StagePage
        document={doc([
          {
            type: "canvas",
            elements: [
              { x: 10, y: 20, w: 300, h: 200, z: 2, kind: { type: "image", asset } },
              {
                x: 0,
                y: 0,
                w: 1500,
                h: 100,
                z: 1,
                kind: { type: "text_box", lines: [{ spans: [], chords: [] }] },
              },
            ],
          },
        ])}
      />,
    );
    expect(html.indexOf("cs-element-text_box")).toBeLessThan(html.indexOf("cs-element-image"));
    expect(html).toContain("left:10px;top:20px;width:300px;height:200px");
    expect(html).toContain(`data-asset="${asset}"`);
  });

  it("with an asset resolver: PDF views and images instead of placeholders", () => {
    const pdf = "b".repeat(64);
    const img = "c".repeat(64);
    const engine = fakeEngine();
    const html = renderToStaticMarkup(
      <StagePage
        assetUrl={(h) => `/api/v1/assets/${h}`}
        pdfCache={new PdfDocumentCache(engine)}
        document={doc([
          {
            type: "canvas",
            elements: [
              {
                x: 100,
                y: 0,
                w: 1300,
                h: 1080,
                z: 0,
                kind: {
                  type: "pdf_view",
                  asset: pdf,
                  pdf_pages: [2, 3],
                  rotation: 0,
                  fit: "width",
                  zoom_percent: 150,
                },
              },
              { x: 10, y: 20, w: 300, h: 200, z: 1, kind: { type: "image", asset: img } },
            ],
          },
        ])}
      />,
    );
    expect(html).not.toContain("cs-asset-placeholder");
    // Several pdf_pages: the first one is shown (sub-navigation is a later step).
    expect(html).toMatch(
      new RegExp(
        `class="cs-pdf-view" data-asset="${pdf}" data-pdf-page="2" data-pdf-pages="2" data-pdf-state="loading"`,
      ),
    );
    expect(html).toContain(`<img src="/api/v1/assets/${img}" alt="" draggable="false"`);
    expect(html).toContain("object-fit:contain");
    // Server rendering never touches the engine (effects only run in the browser).
    expect(engine.loads).toEqual([]);
  });

  it("without a resolver keeps the placeholder (renderer visual check, editor previews)", () => {
    const html = renderToStaticMarkup(
      <StagePage
        document={doc([
          {
            type: "canvas",
            elements: [
              {
                x: 0,
                y: 0,
                w: 100,
                h: 100,
                z: 0,
                kind: {
                  type: "pdf_view",
                  asset: "d".repeat(64),
                  pdf_pages: [1],
                  rotation: 90,
                  fit: "page",
                  zoom_percent: 100,
                },
              },
            ],
          },
        ])}
      />,
    );
    expect(html).toContain("cs-asset-placeholder");
    expect(html).not.toContain("cs-pdf-view");
  });

  it("lays text out like the cs-domain fit check: no kerning, no ligatures, 3 px flow inset", () => {
    const html = renderToStaticMarkup(
      <StagePage
        document={doc([
          { type: "lyrics", lines: [{ spans: [{ text: "AV", bold: false }], chords: [] }] },
        ])}
      />,
    );
    expect(html).toContain("font-kerning:none");
    expect(html).toContain("font-variant-ligatures:none");
    // cs-domain fit.rs FLOW_INSET_X_PX
    expect(legacyTheme.flowInsetXPx).toBe(3);
    expect(html).toMatch(/class="cs-flow" style="position:absolute;left:3px/);
  });
});

describe("renderer strings", () => {
  it("has en and de for every key and fills placeholders", () => {
    expect(rendererText("en", "pdf.page", { page: 7 })).toBe("PDF page 7 does not exist");
    expect(rendererText("de", "pdf.page", { page: 7 })).toBe("PDF-Seite 7 gibt es nicht");
    expect(rendererText(undefined, "pdf.unavailable")).toBe("PDF not available");
    expect(rendererText("de", "pdf.unavailable")).toBe("PDF nicht verfügbar");
  });
});

describe("ScaledCanvas", () => {
  it("scales the canvas to a fixed viewport with letterbox", () => {
    const html = renderToStaticMarkup(
      <ScaledCanvas width={1500} height={1080} viewport={{ width: 750, height: 1000 }}>
        <i />
      </ScaledCanvas>,
    );
    expect(html).toContain('data-scale="0.5"');
    expect(html).toContain("top:230px");
    expect(html).toContain("transform:scale(0.5)");
  });
});
