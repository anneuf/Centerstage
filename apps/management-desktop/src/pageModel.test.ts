import { describe, expect, it } from "vitest";
import { LOCALES } from "./i18n.js";
import { unfitPage } from "./importFixtures.js";
import {
  doc,
  draftSummary,
  line,
  lyrics,
  pageList,
  problem,
  saved,
  summary,
  unfit,
} from "./pageFixtures.js";
import { legacyVoicePalette } from "@cs/renderer";
import {
  clippedEdges,
  editorPalette,
  editorScale,
  firstTarget,
  flowLineIndex,
  hasUnsavedText,
  initialSaveState,
  movedOrder,
  pageMarks,
  pageRows,
  previewText,
  problemLineMarks,
  problemTarget,
  problemText,
  retryDelayMs,
  saveEdited,
  saveFailed,
  saveStarted,
  saveStatusText,
  saveSucceeded,
  unfitLines,
  unlistedDrafts,
} from "./pageModel.js";

/** The first two rows (fails the test if missing). */
function rowsOf<T>(rows: readonly T[]): [T, T] {
  const [a, b] = rows;
  if (a === undefined || b === undefined) throw new Error("expected two rows");
  return [a, b];
}

const failure = { code: "failed" as const, message: "disk full" };

describe("page list", () => {
  it("joins the drafts (stale, last save) to the rows", () => {
    const list = pageList([summary(1), summary(2, { hasDraft: true, draftFits: false })], ["p9"]);
    const drafts = [
      draftSummary("p2", { stale: true, savedAtMs: 42 }),
      draftSummary("p9", { inLibrary: false, pageNumber: null, fits: false, savedAtMs: 7 }),
    ];
    const rows = pageRows(list, drafts);
    expect(rows.map((r) => [r.id, r.stale, r.draftSavedAtMs])).toEqual([
      ["p1", false, null],
      ["p2", true, 42],
    ]);
    expect(unlistedDrafts(list, drafts)).toEqual([{ pageId: "p9", savedAtMs: 7, fits: false }]);
  });

  it("marks fit, draft, unfit draft and stale draft in words", () => {
    const [fits, bad] = rowsOf(
      pageRows(
        pageList([summary(1), summary(2, { fits: false, hasDraft: true, draftFits: false })]),
        [draftSummary("p2", { stale: true })],
      ),
    );
    expect(pageMarks("en", fits).map((m) => m.text)).toEqual(["Fits the stage"]);
    const marks = pageMarks("en", bad);
    expect(marks.map((m) => m.kind)).toEqual(["doesNotFit", "draft", "draftDoesNotFit", "stale"]);
    expect(marks[0]?.hint).toContain("cannot be loaded");
    expect(pageMarks("de", bad)[3]?.text).toBe("Entwurf ist veraltet");
  });

  it("shows a placeholder for empty and canvas pages", () => {
    expect(previewText("en", summary(1, { preview: null }))).toBe("(empty page)");
    expect(previewText("de", summary(1, { preview: "  ", layout: "canvas" }))).toBe(
      "(Canvas-Seite)",
    );
    expect(previewText("en", summary(1))).toBe("Synthetic line of page 1");
  });

  it("moves a page up or down, never past the ends", () => {
    const ids = ["a", "b", "c"];
    expect(movedOrder(ids, 1, -1)).toEqual(["b", "a", "c"]);
    expect(movedOrder(ids, 1, 1)).toEqual(["a", "c", "b"]);
    expect(movedOrder(ids, 0, -1)).toBeNull();
    expect(movedOrder(ids, 2, 1)).toBeNull();
    expect(movedOrder(ids, 5, 1)).toBeNull();
    expect(ids).toEqual(["a", "b", "c"]);
  });
});

describe("fit problems", () => {
  // Two lyrics blocks and a canvas block: the editor shows the lyrics as one flow.
  const d = doc(
    lyrics(line("one"), line("two")),
    { type: "canvas", elements: [] },
    lyrics(
      line("three", [
        [0, "Am"],
        [2, "G"],
      ]),
      line("a very long fourth line"),
    ),
  );

  it("maps block/line to the editor's flow line", () => {
    expect(flowLineIndex(d, 0, 1)).toBe(1);
    expect(flowLineIndex(d, 2, 0)).toBe(2);
    expect(flowLineIndex(d, 2, 1)).toBe(3);
    expect(flowLineIndex(d, 1, 0)).toBeNull(); // canvas block
    expect(flowLineIndex(d, 2, 9)).toBeNull();
    expect(flowLineIndex(d, null, 0)).toBeNull();
  });

  it("puts the caret where the problem is", () => {
    expect(problemTarget(d, problem({ block: 2, line: 1 }))).toEqual({ line: 3, offset: 23 });
    expect(
      problemTarget(
        d,
        problem({ code: "chords_overlap", block: 2, line: 0, chord: 1, otherChord: 0 }),
      ),
    ).toEqual({ line: 2, offset: 2 });
    expect(problemTarget(d, problem({ code: "too_tall", block: 0, line: null }))).toEqual({
      line: 3,
      offset: 23,
    });
    expect(
      problemTarget(d, problem({ code: "outside_frame", block: 1, line: null, element: 0 })),
    ).toBeNull();
    expect(
      firstTarget(
        unfit(
          problem({ code: "outside_frame", block: 1, line: null }),
          problem({ block: 0, line: 0 }),
        ),
        d,
      ),
    ).toEqual({ line: 0, offset: 3 });
    expect(firstTarget(null, d)).toBeNull();
  });

  it("turns the problems into one editor mark per line, labels joined (M3.3f)", () => {
    const report = unfit(
      problem({ block: 2, line: 1, excessPx: 12 }),
      problem({
        code: "chords_overlap",
        block: 2,
        line: 0,
        chord: 1,
        otherChord: 0,
        excessPx: null,
      }),
      problem({ code: "too_tall", block: 0, line: null, excessPx: 96 }),
      problem({ code: "outside_frame", block: 1, line: null, element: 0 }),
    );
    const marks = problemLineMarks("en", report, d);
    expect(marks.map((m) => [m.line, m.kind])).toEqual([
      [2, "error"],
      [3, "error"],
    ]);
    expect(marks[0]?.label).toBe("Line 3: two chords overlap (Am and G).");
    expect(marks[1]?.label).toMatch(/^Line 4 is 12 px too wide\. .*96 px too tall/);
    expect(problemLineMarks("de", report, d)[0]?.label).toContain("Zeile 3");
    // Nothing to mark: the page fits, or no result yet.
    expect(problemLineMarks("en", { fits: true, problems: [], missingGlyphs: [] }, d)).toEqual([]);
    expect(problemLineMarks("en", null, d)).toEqual([]);
    expect(problemLineMarks("en", report, null)).toEqual([]);
  });

  it("describes problems in every UI language (1-based flow lines)", () => {
    expect(problemText("en", d, problem({ block: 2, line: 1, excessPx: 12 }))).toBe(
      "Line 4 is 12 px too wide.",
    );
    expect(
      problemText(
        "en",
        d,
        problem({
          code: "chords_overlap",
          block: 2,
          line: 0,
          chord: 1,
          otherChord: 0,
          excessPx: null,
        }),
      ),
    ).toBe("Line 3: two chords overlap (Am and G).");
    expect(problemText("de", d, problem({ code: "too_tall", line: null, excessPx: 96 }))).toContain(
      "96 px zu hoch",
    );
    expect(
      problemText("en", d, problem({ code: "invalid", block: null, line: null, detail: "x" })),
    ).toBe("The page is not valid (x).");
    for (const l of LOCALES) {
      for (const code of [
        "line_too_wide",
        "too_tall",
        "chords_overlap",
        "chord_past_right_edge",
        "outside_frame",
        "invalid",
      ] as const) {
        const text = problemText(l, d, problem({ code }));
        expect(text, `${l} ${code}`).not.toMatch(/\{\w+\}|problem\./);
      }
    }
  });
});

describe("autosave state", () => {
  it("goes pending → saving → saved, and shows the time", () => {
    let s = initialSaveState(null);
    expect(saveStatusText("en", s)).toBe("No changes");
    s = saveEdited(s);
    expect(saveStatusText("en", s)).toBe("Changes not saved yet…");
    expect(hasUnsavedText(s)).toBe(true);
    s = saveStarted(s);
    expect(saveStatusText("en", s)).toBe("Saving…");
    s = saveSucceeded(s, saved({ savedAtMs: Date.UTC(2026, 0, 1, 9, 7) }), false);
    expect(s.status).toBe("saved");
    expect(s.hasDraft).toBe(true);
    expect(hasUnsavedText(s)).toBe(false);
    expect(saveStatusText("en", s)).toMatch(/^Saved \d{1,2}:07/);
    // Newer text arrived during the save: still pending.
    expect(saveSucceeded(s, saved(), true).status).toBe("pending");
    // Equal to the band's version: no draft kept.
    const none = saveSucceeded(s, saved({ savedAtMs: null }), false);
    expect(none.hasDraft).toBe(false);
    expect(saveStatusText("de", none)).toBe("Gespeichert (wie die Version der Band)");
  });

  it("keeps a failure visible until a save succeeds", () => {
    let s = saveFailed(saveStarted(saveEdited(initialSaveState(5))), failure);
    expect(s.failures).toBe(1);
    expect(saveStatusText("en", s)).toBe("Not saved – retrying");
    s = saveEdited(s);
    expect(s.status).toBe("failed");
    s = saveFailed(saveStarted(s), failure);
    expect(s.failures).toBe(2);
    expect(hasUnsavedText(s)).toBe(true);
    s = saveSucceeded(s, saved(), false);
    expect([s.status, s.failures, s.error]).toEqual(["saved", 0, null]);
  });

  it("retries after 1 s, 2 s, 4 s … at most 30 s", () => {
    expect([1, 2, 3, 4, 5, 6, 9].map(retryDelayMs)).toEqual([
      1000, 2000, 4000, 8000, 16000, 30000, 30000,
    ]);
  });

  it("starts as saved when the page has a stored draft", () => {
    const s = initialSaveState(123);
    expect([s.status, s.hasDraft, s.savedAtMs]).toEqual(["saved", true, 123]);
  });
});

describe("unfit pages from imports", () => {
  it("names song, arrangement, page and the first problem; counts the rest", () => {
    expect(unfitLines("en", [unfitPage(2)])).toEqual([
      "“Amber Lights” – “Standard”, page 2: Line 3 is 37 px too wide.",
    ]);
    const many = Array.from({ length: 12 }, (_, i) => unfitPage(i + 1));
    const lines = unfitLines("de", many, 10);
    expect(lines).toHaveLength(11);
    expect(lines[10]).toBe("… und 2 weitere.");
  });
});

describe("palette, canvas scale and clipping (M3.3f)", () => {
  it("uses the band's palette, the legacy one only if the band has none", () => {
    const own = [{ id: "voice-1", name: "Lead", color: "#FF0000" }];
    expect(editorPalette({ voicePalette: own })).toBe(own);
    expect(editorPalette({ voicePalette: [] })).toBe(legacyVoicePalette);
    expect(editorPalette({})).toBe(legacyVoicePalette);
  });

  it("fits the canvas into the width and the height of the editor area", () => {
    const design = { width: 1500, height: 1080 };
    expect(editorScale(900, null, design)).toBe(0.6);
    expect(editorScale(900, 324, design)).toBe(0.3);
    // Large windows stop at 0.75, tiny ones at 0.2 (then the area scrolls).
    expect(editorScale(3000, 2000, design)).toBe(0.75);
    expect(editorScale(600, 100, design)).toBe(0.2);
    expect(editorScale(0, 300, design)).toBe(0.5);
  });

  it("marks the right edge for wide lines and chords, the bottom for a tall page", () => {
    expect(clippedEdges(null)).toEqual({ right: false, bottom: false });
    expect(clippedEdges(unfit(problem()))).toEqual({ right: true, bottom: false });
    expect(clippedEdges(unfit(problem({ code: "chord_past_right_edge" })))).toEqual({
      right: true,
      bottom: false,
    });
    expect(clippedEdges(unfit(problem({ code: "too_tall" }), problem()))).toEqual({
      right: true,
      bottom: true,
    });
    expect(clippedEdges(unfit(problem({ code: "chords_overlap" })))).toEqual({
      right: false,
      bottom: false,
    });
  });
});
