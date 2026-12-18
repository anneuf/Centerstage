// Browser test page for @cs/editor: <LyricsToolbar> + <LyricsEditor> next to the real
// @cs/renderer <StagePage> fed with the editor's output. Synthetic samples only.
import { StrictMode, useState } from "react";
import { createRoot } from "react-dom/client";
import type { PageDocument } from "@cs/contracts";
import { ScaledCanvas, StagePage, legacyVoicePalette } from "@cs/renderer";
import "@cs/renderer/fonts.css";
import "../../src/editor.css";
import "./harness.css";
import {
  LyricsEditor,
  LyricsToolbar,
  lineProblems,
  pageLyrics,
  problemText,
  type LyricsEditorHandle,
} from "../../src/index.js";
import { SAMPLES } from "../../src/testing/samples.js";
import { CanvasApp } from "./canvas.js";

const params = new URLSearchParams(location.search);
const SAMPLE = params.get("sample") ?? "basic";
const SCALE = Number(params.get("scale") ?? "0.5");
const LOCALE = params.get("locale") ?? "en";
const palette = legacyVoicePalette;
const initial: PageDocument = {
  schema: params.get("schema") ?? "cs.page/1",
  blocks: [{ type: "lyrics", lines: SAMPLE === "empty" ? [] : (SAMPLES[SAMPLE] ?? []) }],
};

export interface Harness {
  handle: LyricsEditorHandle;
  doc: () => PageDocument;
  changes: () => number;
  /** Simulates "discard changes": the app passes a fresh copy of the original page. */
  reset: () => void;
  /** Replaces the line marks (flow-line indexes). */
  setMarks: (lines: number[]) => void;
  violations: string[];
}
declare global {
  interface Window {
    __editor?: Harness;
  }
}
const violations: string[] = [];
document.addEventListener("securitypolicyviolation", (e) =>
  violations.push(`${e.violatedDirective} ${e.blockedURI}`),
);

function App() {
  const [doc, setDoc] = useState(initial);
  const [changes, setChanges] = useState(0);
  const [handle, setHandle] = useState<LyricsEditorHandle | null>(null);
  const [marks, setMarks] = useState<number[]>(() =>
    (params.get("marks") ?? "").split(",").filter(Boolean).map(Number),
  );
  if (handle)
    window.__editor = {
      handle,
      doc: () => handle.getDocument(),
      changes: () => changes,
      reset: () => setDoc(structuredClone(initial)),
      setMarks,
      violations,
    };
  const problems = lineProblems(pageLyrics(doc));
  const cls = [params.has("compare") ? "compare" : "", params.has("nudge") ? "nudge" : ""];
  return (
    <div className={cls.join(" ")}>
      <div className="toolbar-row">
        <LyricsToolbar editor={handle} palette={palette} locale={LOCALE} />
      </div>
      <div className="panes">
        <section id="editor-pane">
          <LyricsEditor
            ref={setHandle}
            value={doc}
            palette={palette}
            locale={LOCALE}
            scale={SCALE}
            clip={params.has("clip")}
            readOnly={params.has("readonly")}
            lineMarks={marks.map((line) => ({
              line,
              kind: "error",
              label: `problem ${String(line)}`,
            }))}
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
            <StagePage document={doc} voices={palette} />
          </ScaledCanvas>
        </section>
      </div>
      <ul id="problems">
        {problems.length === 0 ? (
          <li>ok</li>
        ) : (
          problems.map((p, i) => <li key={i}>{problemText(LOCALE, p)}</li>)
        )}
      </ul>
    </div>
  );
}

const root = document.getElementById("root");
if (root)
  createRoot(root).render(
    <StrictMode>
      {params.get("mode") === "canvas" ? <CanvasApp violations={violations} /> : <App />}
    </StrictMode>,
  );
