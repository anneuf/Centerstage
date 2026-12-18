import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { legacyVoicePalette } from "@cs/renderer";
import { LOCALES, type Locale } from "./i18n.js";
import { songDetail } from "./editFixtures.js";
import { proposal, proposedPage } from "./textImportFixtures.js";
import { LeaveImportDialog, TextImportView, type TextImportViewProps } from "./textImportView.js";

const noop = () => undefined;
const LEAK = /\b(textImport|pages|error|problem)\.[a-zA-Z_.]+|\{[a-z]+\}/;

function base(over: Partial<TextImportViewProps> = {}): TextImportViewProps {
  const p = proposal();
  return {
    locale: "en",
    proposal: p,
    choice: "auto",
    breaks: p.breaks,
    pages: p.pages,
    busy: false,
    notice: null,
    palette: legacyVoicePalette,
    pageCount: 3,
    arrangementName: "Standard",
    position: "end",
    song: songDetail(),
    applied: [],
    keyNotation: "english",
    onBack: noop,
    onFormat: noop,
    onBreaks: noop,
    onPosition: noop,
    onApply: noop,
    onImport: noop,
    ...over,
  };
}

function render(over: Partial<TextImportViewProps> = {}, locale: Locale = "en"): string {
  return renderToStaticMarkup(<TextImportView {...base({ locale, ...over })} />);
}

/** The markup without the stage previews (they show the synthetic page text verbatim). */
function chrome(html: string): string {
  return html.replace(/<div class="ti-preview">[\s\S]*?<div class="ti-info">/g, "");
}

describe("text import screen", () => {
  it("shows the pages as stage previews with fit marks, problems and break controls", () => {
    const html = render();
    expect(html).toContain("Import “synthetic.cho”");
    expect(html.match(/class="cs-stage-page"/g)).toHaveLength(2);
    expect(html).toContain("Page 1 · lines 5–7");
    expect(html).toContain("Page 2 · lines 9–14");
    expect(html).toContain("Fits the stage");
    expect(html).toContain("Doesn&#x27;t fit the stage");
    expect(html).toContain("imported as a draft");
    expect(html).toContain('class="ti-page ti-unfit"');
    // The problem text of page 2 (line relative to the page).
    expect(html).toContain("Line 1 is 37 px too wide");
    // One break (before page 2) at line 9 of the file, at a block boundary: no snap offer.
    expect(html).toContain('aria-label="Page break before page 2"');
    expect(html).toContain("Page break before line 9");
    expect(html).not.toContain("This break splits a block.");
    expect(html).toContain("Move the break before page 2 one line earlier");
    // Add a break: text lines of a page but its first.
    expect(html).toContain("New break in page 2 before");
    expect(html).toContain("line 10: Chorus synthetic line");
  });

  it("names a one-line page by its line", () => {
    const p = proposal();
    const html = render({
      breaks: [4, 9],
      pages: [...p.pages, proposedPage(p.lines, 9, 10)],
    });
    expect(html).toContain("Page 3 · line 14");
  });

  it("offers block starts for a break inside a block", () => {
    const html = render({ breaks: [6] });
    expect(html).toContain("This break splits a block.");
    expect(html).toContain(
      'aria-label="Move the break before page 2 to the block start at line 9"',
    );
    expect(html).toContain("To line 13");
  });

  it("disables moves that would leave a page without text", () => {
    const p = proposal();
    const html = render({ breaks: [1], pages: p.pages });
    expect(html).toMatch(
      /<button type="button" disabled="" aria-label="Move the break before page 2 one line earlier"/,
    );
  });

  it("shows format, encoding, notes, metadata, position and summary", () => {
    const html = render({ applied: [{ status: "applied" }] });
    expect(html).toContain("Automatic (ChordPro)");
    expect(html).toContain("Windows-1252");
    expect(html).toContain("Line 4: “{capo: 2}” is not imported");
    expect(html).toContain("3 control characters removed");
    expect(html).toContain("Synthetic subtitle");
    expect(html).toContain("songs have no subtitle field");
    // Title applied; tempo already in the song (92.5): no apply buttons for either.
    expect(html).not.toContain('aria-label="Apply Title');
    expect(html).not.toContain('aria-label="Apply Tempo');
    expect(html).toContain("In the song");
    expect(html).toContain("After the last page");
    expect(html).toContain("Before the first page");
    expect(html).toContain("After page 2");
    expect(html).toContain("2 pages: 1 to the library, 1 as drafts to fix");
    const fresh = render({ song: songDetail({ title: "Old title", bpm: null }) });
    expect(fresh).toContain('aria-label="Apply Title “Synthetic Song” to the song"');
    expect(fresh).toContain("Now: Old title");
    expect(fresh).toContain("The song has none yet.");
    expect(
      render({
        applied: [{ status: "failed", message: "Refused." }],
        song: songDetail({ title: "x" }),
      }),
    ).toContain("Refused.");
  });

  it("shows and offers keys in the key notation in effect (ADR-0018)", () => {
    const p = proposal({
      metadataSuggestions: [{ field: "key", value: "Bb", line: 4 }],
    });
    const html = render({
      proposal: p,
      keyNotation: "german",
      song: songDetail({ key: "Bm" }),
    });
    expect(html).toContain('<span class="ti-meta-value">B</span>');
    expect(html).toContain("Now: Hm");
    expect(html).toContain('aria-label="Apply Key “B” to the song"');
  });

  it("asks before leaving when breaks were changed", () => {
    const html = renderToStaticMarkup(
      <LeaveImportDialog locale="en" onKeep={noop} onLeave={noop} />,
    );
    expect(html).toContain("Leave the import?");
    expect(html).toContain("Stay here");
    expect(html).toContain("Leave without importing");
    for (const l of LOCALES) {
      expect(
        renderToStaticMarkup(<LeaveImportDialog locale={l} onKeep={noop} onLeave={noop} />),
      ).not.toMatch(LEAK);
    }
  });

  it("disables everything while busy and Import until the page list is loaded", () => {
    const busy = render({ busy: true });
    expect(busy).not.toMatch(/<button type="button" class="primary">/);
    const loading = render({ pageCount: null });
    expect(loading).toMatch(/<button type="button" class="primary" disabled="">Import<\/button>/);
    // No position choice without pages.
    expect(render({ pageCount: 0 })).not.toContain("Elsewhere:");
  });

  it("is localized in every locale without leaked keys", () => {
    for (const l of LOCALES) {
      const html = chrome(render({ breaks: [6] }, l));
      expect(html).not.toMatch(LEAK);
    }
    expect(render({}, "de")).toContain("„synthetic.cho“ importieren");
  });
});
