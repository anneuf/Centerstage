import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { legacyVoicePalette } from "@cs/renderer";
import { LOCALES, type Locale } from "./i18n.js";
import {
  doc,
  draftSummary,
  line,
  lyrics,
  page,
  pageList,
  problem,
  summary,
  unfit,
} from "./pageFixtures.js";
import { initialSaveState, pageRows, saveFailed, saveStarted, saveEdited } from "./pageModel.js";
import {
  DiscardDialog,
  FitDialog,
  FitPanel,
  KeepMineDialog,
  PageDeleteDialogView,
  PageEditorView,
  PageListView,
  StaleDialog,
  type PageEditorViewProps,
  type PageListViewProps,
} from "./pageView.js";

const noop = () => undefined;
/** No message key (`pages.title`, `fitDialog.fix` …) or `{placeholder}` leaked into the markup. */
const LEAK =
  /\b(pages|pageEditor|pageDelete|save|fit|fitDialog|stale|keepMine|discardDialog|problem)\.[a-zA-Z]+|\{[a-z]+\}/;

const rows = pageRows(
  pageList([
    summary(1),
    summary(2, { fits: false, hasDraft: true, draftFits: false }),
    summary(3, { preview: null }),
  ]),
  [draftSummary("p2", { stale: true })],
);

const listBase: PageListViewProps = {
  locale: "en",
  songTitle: "Amber Lights",
  arrangementName: "Standard",
  rows,
  unlisted: [],
  busy: false,
  notice: null,
  announce: null,
  onBack: noop,
  onNew: noop,
  onImportText: noop,
  onOpen: noop,
  onDuplicate: noop,
  onDelete: noop,
  onMove: noop,
};

const d = doc(lyrics(line("Synthetic first line"), line("A second synthetic line")));

const editorBase: PageEditorViewProps = {
  locale: "en",
  title: "Page 2 of “Standard”",
  songTitle: "Amber Lights",
  doc: d,
  page: page("p2", d),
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
  nextPageId: "p3",
  onPrev: noop,
  onNext: noop,
  onFinish: noop,
  onBack: noop,
  onDiscard: noop,
};

/** The `<button>` elements of the markup with their `disabled` state. */
function buttons(html: string): [string, boolean][] {
  return [...html.matchAll(/<button([^>]*)>(.*?)<\/button>/g)].map(([, attrs, inner]) => [
    (inner ?? "").replace(/<[^>]+>/g, ""),
    /\sdisabled=""/.test(attrs ?? ""),
  ]);
}

describe("page list view", () => {
  it("lists the pages with their marks; first up and last down are disabled", () => {
    const html = renderToStaticMarkup(<PageListView {...listBase} />);
    expect(html).toContain("Pages of “Standard”");
    expect(html).toContain("Synthetic line of page 1");
    expect(html).toContain("(empty page)");
    expect(html).toContain("Fits the stage");
    expect(html).toContain("Doesn&#x27;t fit the stage");
    expect(html).toContain("Draft is out of date");
    const ups = buttons(html).filter(([label]) => label.includes("Move up"));
    const downs = buttons(html).filter(([label]) => label.includes("Move down"));
    expect(ups.map(([, off]) => off)).toEqual([true, false, false]);
    expect(downs.map(([, off]) => off)).toEqual([false, false, true]);
    expect(html).toContain('aria-label="Move page 2 up"');
    expect(html).not.toMatch(LEAK);
  });

  it("shows loading, empty and the drafts of removed pages", () => {
    expect(renderToStaticMarkup(<PageListView {...listBase} rows={null} />)).toContain("Loading");
    const empty = renderToStaticMarkup(<PageListView {...listBase} rows={[]} />);
    expect(empty).toContain("no pages yet");
    const unlisted = renderToStaticMarkup(
      <PageListView {...listBase} unlisted={[{ pageId: "p9", savedAtMs: null, fits: false }]} />,
    );
    expect(unlisted).toContain("New pages that are only drafts");
  });

  it("disables every action while busy", () => {
    const html = renderToStaticMarkup(<PageListView {...listBase} busy />);
    const enabled = buttons(html).filter(([label, off]) => !off && !label.includes("Back"));
    expect(enabled).toEqual([]);
  });
});

describe("page delete dialog", () => {
  const row = rows[1];
  if (row === undefined) throw new Error("fixture: two rows");
  it("asks before deleting and mentions the trash", () => {
    const html = renderToStaticMarkup(
      <PageDeleteDialogView
        locale="en"
        dialog={{ row, blockedByDraft: null, busy: false, notice: null }}
        onConfirm={noop}
        onCancel={noop}
      />,
    );
    expect(html).toContain("Delete page 2?");
    expect(buttons(html).map(([l]) => l)).toEqual(["Cancel", "Move to trash"]);
  });

  it("refuses while a draft exists and offers only Close", () => {
    const html = renderToStaticMarkup(
      <PageDeleteDialogView
        locale="de"
        dialog={{ row, blockedByDraft: { savedAtMs: null }, busy: false, notice: null }}
        onConfirm={noop}
        onCancel={noop}
      />,
    );
    expect(html).toContain("Entwurf");
    expect(buttons(html)).toHaveLength(1);
  });
});

describe("page editor view", () => {
  it("renders the editor, the save status and the actions", () => {
    const html = renderToStaticMarkup(<PageEditorView {...editorBase} />);
    expect(html).toContain("Page 2 of “Standard”");
    expect(html).toContain("No changes");
    const b = Object.fromEntries(buttons(html));
    expect(b["← Previous page"]).toBe(true);
    expect(b["Next page →"]).toBe(false);
    expect(b["Discard changes…"]).toBe(true);
    expect(b["Finish page"]).toBe(false);
    expect(html).not.toMatch(LEAK);
  });

  it("shows a failed save with Retry and the reason", () => {
    const save = saveFailed(saveStarted(saveEdited(initialSaveState(null))), {
      code: "failed",
      message: "disk full",
    });
    const html = renderToStaticMarkup(<PageEditorView {...editorBase} save={save} hasDraft />);
    expect(html).toContain("Not saved – retrying");
    expect(html).toContain("disk full");
    expect(buttons(html).map(([l]) => l)).toContain("Retry now");
  });

  it("shows the stale panel with the band's version", () => {
    const stale = renderToStaticMarkup(
      <PageEditorView {...editorBase} stale={{ library: page("p2", d) }} hasDraft />,
    );
    expect(stale).toContain("editor-columns comparing");
    expect(stale).toContain("Keep mine…");
    expect(stale).toContain("Discard mine…");
    const gone = renderToStaticMarkup(<PageEditorView {...editorBase} stale={{ library: null }} />);
    expect(gone).toContain("no longer");
  });

  it("clips at the frame and marks the cut-off edges (M3.3f)", () => {
    const fits = renderToStaticMarkup(<PageEditorView {...editorBase} />);
    expect(fits).toContain('class="canvas-frame"');
    expect(fits).not.toContain("clip-note");
    const html = renderToStaticMarkup(
      <PageEditorView
        {...editorBase}
        fit={unfit(problem(), problem({ code: "too_tall" }))}
        fitDoc={d}
      />,
    );
    expect(html).toContain('class="canvas-frame clipped-right clipped-bottom"');
    expect(html).toContain("Text past the right edge is cut off here, as on the stage.");
    expect(html).toContain("Lines below the bottom edge are cut off here");
    // Only the editor area scrolls; the save status sits with the actions.
    expect(html).toMatch(/class="editor-scroll"[\s\S]*class="editor-footer"[\s\S]*save-status/);
    for (const locale of LOCALES) {
      const text = renderToStaticMarkup(
        <PageEditorView
          {...editorBase}
          locale={locale}
          fit={unfit(problem({ code: "too_tall" }), problem())}
          fitDoc={d}
        />,
      );
      expect(text, locale).not.toMatch(LEAK);
    }
  });

  it("disables the actions while finishing", () => {
    const html = renderToStaticMarkup(<PageEditorView {...editorBase} busy="finish" hasDraft />);
    expect(buttons(html).every(([, off]) => off)).toBe(true);
  });

  it("renders in every UI language without leaked keys", () => {
    for (const locale of LOCALES) {
      const html = renderToStaticMarkup(
        <PageEditorView
          {...editorBase}
          locale={locale}
          stale={{ library: page("p2", d) }}
          fit={unfit(problem())}
          fitDoc={d}
        />,
      );
      expect(html, locale).not.toMatch(LEAK);
    }
  });
});

describe("fit panel and dialogs", () => {
  it("lists the problems as buttons that jump to the line", () => {
    const html = renderToStaticMarkup(
      <FitPanel locale="en" fit={unfit(problem({ line: 1 }))} doc={d} onJump={noop} />,
    );
    expect(html).toContain("Line 2 is 37 px too wide.");
    expect(html).toContain("1 problem. You can keep typing – fix it");
    const two = renderToStaticMarkup(
      <FitPanel
        locale="de"
        fit={unfit(problem({ line: 0 }), problem({ line: 1 }))}
        doc={d}
        onJump={noop}
      />,
    );
    expect(two).toContain("2 Probleme");
    expect(html).toMatch(/<button[^>]*>Line 2 is 37 px too wide\.<\/button>/);
    expect(
      renderToStaticMarkup(
        <FitPanel
          locale="en"
          fit={{ fits: true, problems: [], missingGlyphs: [] }}
          doc={d}
          onJump={noop}
        />,
      ),
    ).toContain("Fits the stage");
  });

  it("offers fix (default) / keep as draft / discard", () => {
    const html = renderToStaticMarkup(
      <FitDialog
        locale="en"
        problems={["Line 2 is 37 px too wide."]}
        onFix={noop}
        onKeep={noop}
        onDiscard={noop}
      />,
    );
    expect(buttons(html).map(([l]) => l)).toEqual([
      "Fix it now",
      "Keep as draft",
      "Discard my changes…",
    ]);
    expect(html).toMatch(/<button[^>]*autofocus=""[^>]*>Fix it now/i);
  });

  it("renders all dialogs in every language", () => {
    for (const locale of LOCALES as readonly Locale[]) {
      const html = [
        renderToStaticMarkup(
          <FitDialog locale={locale} problems={[]} onFix={noop} onKeep={noop} onDiscard={noop} />,
        ),
        renderToStaticMarkup(
          <DiscardDialog locale={locale} draftOnly busy={false} onCancel={noop} onConfirm={noop} />,
        ),
        renderToStaticMarkup(
          <StaleDialog
            locale={locale}
            onKeepMine={noop}
            onDiscardMine={noop}
            onLater={noop}
            onCancel={noop}
          />,
        ),
        renderToStaticMarkup(
          <KeepMineDialog locale={locale} busy={false} onConfirm={noop} onCancel={noop} />,
        ),
      ].join("");
      expect(html, locale).not.toMatch(LEAK);
    }
  });
});
