// Browser test page for <CanvasEditor> (`?mode=canvas`): <CanvasToolbar> + <CanvasEditor> next to
// the real @cs/renderer <StagePage> fed with the editor's output. Synthetic content only; image
// and PDF previews are plain coloured boxes drawn by the host callback (no asset files).
import { useState } from "react";
import type { CanvasElement, PageDocument } from "@cs/contracts";
import { ScaledCanvas, StagePage, legacyVoicePalette } from "@cs/renderer";
import { CanvasEditor, CanvasToolbar, type CanvasEditorHandle } from "../../src/index.js";
import { SAMPLES } from "../../src/testing/samples.js";

export const IMAGE_HASH = "1a".repeat(32);
export const PDF_HASH = "2b".repeat(32);

const params = new URLSearchParams(location.search);
const SCALE = Number(params.get("scale") ?? "0.5");
const LOCALE = params.get("locale") ?? "en";
const palette = legacyVoicePalette;

const initial: PageDocument = {
  schema: "cs.page/1",
  blocks: [
    {
      type: "canvas",
      elements:
        params.get("sample") === "empty"
          ? []
          : [
              // 0: text box with chords and voices (synthetic sample lines)
              {
                x: 100,
                y: 100,
                w: 700,
                h: 300,
                z: 0,
                kind: { type: "text_box", lines: SAMPLES["basic"]?.slice(0, 2) ?? [] },
              },
              // 1: image
              { x: 900, y: 100, w: 400, h: 300, z: 1, kind: { type: "image", asset: IMAGE_HASH } },
              // 2: PDF view
              {
                x: 900,
                y: 600,
                w: 300,
                h: 400,
                z: 2,
                kind: {
                  type: "pdf_view",
                  asset: PDF_HASH,
                  pdf_pages: [1],
                  fit: "page",
                  rotation: 0,
                  zoom_percent: 100,
                },
              },
            ],
    },
  ],
};

export interface CanvasHarness {
  handle: CanvasEditorHandle;
  /** The last document emitted by onChange (the initial one before any change). */
  doc: () => PageDocument;
  changes: () => number;
  reset: () => void;
  violations: string[];
}
declare global {
  interface Window {
    __canvas?: CanvasHarness;
  }
}

function FakeAsset({ element }: { element: CanvasElement }) {
  return (
    <div
      className={`fake-asset fake-${element.kind.type}`}
      data-asset={"asset" in element.kind ? element.kind.asset : ""}
    />
  );
}

export function CanvasApp({ violations }: { violations: string[] }) {
  const [doc, setDoc] = useState(initial);
  const [changes, setChanges] = useState(0);
  const [handle, setHandle] = useState<CanvasEditorHandle | null>(null);
  if (handle)
    window.__canvas = {
      handle,
      doc: () => doc,
      changes: () => changes,
      reset: () => setDoc(structuredClone(initial)),
      violations,
    };
  const renderAsset = (el: CanvasElement) => <FakeAsset element={el} />;
  return (
    <div>
      <div className="toolbar-row">
        <CanvasToolbar
          editor={handle}
          palette={palette}
          locale={LOCALE}
          onAddImage={() => handle?.addImage({ asset: IMAGE_HASH, width: 400, height: 200 })}
          onAddPdf={() => handle?.addPdfView({ asset: PDF_HASH, page: 2 })}
        />
      </div>
      <div className="panes">
        <section id="editor-pane">
          <CanvasEditor
            ref={setHandle}
            value={doc}
            palette={palette}
            locale={LOCALE}
            scale={SCALE}
            readOnly={params.has("readonly")}
            renderAsset={renderAsset}
            onChange={(d) => {
              setDoc(d);
              setChanges((n) => n + 1);
            }}
          />
        </section>
        <section id="preview">
          <ScaledCanvas
            width={1500}
            height={1080}
            viewport={{ width: 1500 * SCALE, height: 1080 * SCALE }}
          >
            <StagePage document={doc} voices={palette} renderAsset={renderAsset} />
          </ScaledCanvas>
        </section>
      </div>
      <input id="outside" aria-label="outside field" />
    </div>
  );
}
