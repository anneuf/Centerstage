// Members' notes on old PDFs (M3.5b part 2): model, texts in five locales and the views (static
// markup; previews draw the renderer's placeholder). One member's item at a time, no "move all".
// Synthetic data only.
import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { LOCALES, type Locale } from "./i18n.js";
import type {
  AssetSummary,
  AssetUse,
  PersonalMovePreview,
  PersonalOnReplacedPdf,
  PersonalReplacement,
  UndoEntry,
} from "./ipc.js";
import { actionText } from "./editModel.js";
import {
  defaultMoveTarget,
  mappingRows,
  moveChoices,
  moveSummary,
  movedNotice,
  movedViews,
  personalItems,
  personalMoveRequest,
  personalPageText,
  personalWhereText,
} from "./pdfModel.js";
import {
  PersonalMoveView,
  PersonalOnOldPdfsView,
  type PersonalMoveViewProps,
} from "./personalPdfView.js";

const noop = () => undefined;
const LEAK = /\b(pdf|pages)\.[a-zA-Z.]+|\{[a-z]+\}/;
const H1 = "a".repeat(64);
const H2 = "b".repeat(64);
const H3 = "c".repeat(64);

function summary(hash: string, name: string, pages: number): AssetSummary {
  return {
    hash,
    mime: "application/pdf",
    sizeBytes: 12_345,
    originalName: name,
    pdfPageCount: pages,
  };
}

function use(s: AssetSummary): AssetUse {
  return {
    ...s,
    pages: 0,
    personalContents: 0,
    drafts: 0,
    historyEntries: 0,
    referenced: false,
    file: "present",
  };
}

const oldPdf = summary(H1, "sheet-v1.pdf", 4);
const newPdf = summary(H2, "sheet-v2.pdf", 3);
const otherPdf = summary(H3, "another.pdf", 2);

function pc(over: Partial<PersonalReplacement> = {}): PersonalReplacement {
  return {
    id: "pc1",
    memberId: "m1",
    memberName: "Synthetic Member",
    arrangementId: "a1",
    arrangementName: "Standard",
    songTitle: "Synthetic Song",
    scope: "page",
    pageId: "p1",
    pageNumber: 2,
    views: [{ block: null, element: null, before: [4], after: null }],
    ...over,
  };
}

const item: PersonalOnReplacedPdf = {
  personalContent: pc(),
  oldAsset: oldPdf,
  suggestedAssets: [newPdf],
};

function movePreview(over: Partial<PersonalMovePreview> = {}): PersonalMovePreview {
  return {
    revision: "rev-1",
    oldAsset: oldPdf,
    newAsset: newPdf,
    personalContent: pc({
      views: [
        { block: 0, element: 0, before: [1], after: [1] },
        { block: 0, element: 1, before: [4], after: null },
      ],
    }),
    changes: true,
    keptViews: 1,
    ...over,
  };
}

describe("members' notes on old PDFs: model (M3.5b part 2)", () => {
  it("lists items by song, arrangement, member and page, optionally for one old PDF", () => {
    const b = { ...item, personalContent: pc({ id: "pc2", memberName: "Another Member" }) };
    const c = {
      ...item,
      personalContent: pc({ id: "pc3", songTitle: "A Synthetic Song" }),
      oldAsset: otherPdf,
    };
    expect(personalItems([item, b, c], null).map((i) => i.personalContent.id)).toEqual([
      "pc3",
      "pc2",
      "pc1",
    ]);
    expect(personalItems([item, b, c], H1).map((i) => i.personalContent.id)).toEqual([
      "pc2",
      "pc1",
    ]);
  });

  it("offers the suggested PDFs first and starts with the first suggestion", () => {
    const choices = moveChoices([use(oldPdf), use(otherPdf), use(newPdf)], item);
    expect(choices.map((c) => [c.asset.hash, c.suggested])).toEqual([
      [H2, true],
      [H3, false],
    ]);
    expect(defaultMoveTarget(item)).toBe(H2);
    // The new PDF of the replacement just made wins over the file-name order.
    const two = { ...item, suggestedAssets: [otherPdf, newPdf] };
    expect(defaultMoveTarget(two)).toBe(H3);
    expect(defaultMoveTarget(two, H2)).toBe(H2);
    expect(defaultMoveTarget(two, "f".repeat(64))).toBe(H3);
    expect(moveChoices([], two, H2).map((c) => c.asset.hash)).toEqual([H2, H3]);
    expect(defaultMoveTarget({ ...item, suggestedAssets: [] })).toBeNull();
  });

  it("sends one item with only the mapping exceptions", () => {
    const rows = mappingRows(4, 3, new Map());
    expect(personalMoveRequest(item, H2, rows)).toEqual({
      personalContentId: "pc1",
      oldAsset: H1,
      newAsset: H2,
    });
    const mapped = mappingRows(4, 3, new Map([[4, 3]]));
    expect(personalMoveRequest(item, H2, mapped)).toEqual({
      personalContentId: "pc1",
      oldAsset: H1,
      newAsset: H2,
      mapping: [{ oldPage: 4, newPage: 3 }],
    });
  });

  it("names the item, the result and kept views", () => {
    expect(personalPageText("en", item.personalContent)).toBe("Page 2");
    expect(personalPageText("en", pc({ pageNumber: null }))).toBe("Whole song");
    expect(personalWhereText("en", item.personalContent)).toBe(
      "“Synthetic Song” – Standard, page 2",
    );
    const p = movePreview();
    expect(movedViews(p)).toBe(1);
    expect(moveSummary("en", p)).toBe(
      "Views switching to the new PDF: 1. Views staying on the old PDF: 1.",
    );
    expect(moveSummary("en", movePreview({ changes: false }))).toContain("nothing would change");
    expect(movedNotice("en", p).lines[0]).toBe(
      "The notes of Synthetic Member on “Synthetic Song” now use “sheet-v2.pdf”.",
    );
  });

  it("names the move in the undo history in every locale", () => {
    const entry: UndoEntry = {
      id: 1,
      action: "move_personal_pdf",
      songId: "s1",
      songTitle: "Synthetic Song",
      arrangementId: "a1",
      arrangementName: "Standard",
      bandName: null,
      assetHash: H1,
      assetName: "sheet-v1.pdf",
      atMs: 0,
    };
    for (const l of LOCALES) {
      const text = actionText(l, entry);
      expect(text, l).toContain("sheet-v1.pdf");
      expect(text, l).toContain("Synthetic Song");
      expect(text, l).not.toMatch(LEAK);
    }
  });
});

const moveBase: PersonalMoveViewProps = {
  locale: "en",
  item,
  choices: [
    { asset: newPdf, suggested: true },
    { asset: otherPdf, suggested: false },
  ],
  newAsset: H2,
  overrides: new Map(),
  preview: movePreview(),
  loading: false,
  busy: false,
  notice: null,
  onNewAsset: noop,
  onMap: noop,
  onApply: noop,
  onBack: noop,
};

describe("members' notes on old PDFs: views (M3.5b part 2)", () => {
  it("lists member, song, arrangement, page and old PDF with one move button per item", () => {
    const b = { ...item, personalContent: pc({ id: "pc2", memberName: null, pageNumber: null }) };
    const html = renderToStaticMarkup(
      <PersonalOnOldPdfsView
        locale="en"
        items={[item, b]}
        notice={null}
        afterReplace={false}
        onMove={noop}
      />,
    );
    expect(html).toContain("Members&#x27; notes on old PDFs");
    expect(html).toContain("do it by or with that member");
    for (const text of [
      "Synthetic Member",
      "Synthetic Song",
      "Standard",
      "Page 2",
      "sheet-v1.pdf",
    ]) {
      expect(html).toContain(text);
    }
    expect(html).toContain("A member");
    expect(html).toContain("Whole song");
    expect(html.match(/>Move to new PDF…<\/button>/g)?.length).toBe(2);
    expect(html).toContain(
      'aria-label="Move the notes of Synthetic Member on “Synthetic Song” to a new PDF"',
    );
    // No batch action: each member decides for their own content.
    expect(html.toLowerCase()).not.toContain("move all");
    expect(html.match(/<button/g)?.length).toBe(2);
  });

  it("introduces the list after a replacement and says when nothing is left", () => {
    const html = renderToStaticMarkup(
      <PersonalOnOldPdfsView
        locale="en"
        items={[]}
        notice={null}
        afterReplace
        onMove={noop}
        onDone={noop}
      />,
    );
    expect(html).toContain("<h1");
    expect(html).toContain("The band pages now show the new PDF");
    expect(html).toContain("No member&#x27;s notes are on an old PDF.");
    expect(html).toContain(">Done</button>");
  });

  it("moves one item: warning, suggested PDF, mapping, before/after and kept views", () => {
    const html = renderToStaticMarkup(<PersonalMoveView {...moveBase} />);
    expect(html).toContain("Move the notes of Synthetic Member to a new PDF");
    expect(html).toContain("This changes the own content of Synthetic Member");
    expect(html).toContain("shown by the band pages now");
    expect(html).toContain("now on “sheet-v1.pdf”");
    expect(html.match(/<select/g)?.length).toBe(4);
    expect(html).toContain("Stays on the old PDF");
    expect(html).toContain("Views staying on the old PDF: 1.");
    expect(html).toMatch(
      /<button type="button" class="primary">Move the notes of Synthetic Member/,
    );
  });

  it("cannot apply a move that changes nothing", () => {
    const html = renderToStaticMarkup(
      <PersonalMoveView {...moveBase} preview={movePreview({ changes: false })} />,
    );
    expect(html).toMatch(/<button type="button" class="primary" disabled="">/);
    expect(html).toContain("nothing would change");
  });

  it("renders in every locale without leaked keys", () => {
    for (const locale of LOCALES as readonly Locale[]) {
      for (const html of [
        renderToStaticMarkup(<PersonalMoveView {...moveBase} locale={locale} />),
        renderToStaticMarkup(
          <PersonalOnOldPdfsView
            locale={locale}
            items={[item]}
            notice={null}
            afterReplace
            onMove={noop}
            onDone={noop}
          />,
        ),
      ]) {
        expect(html, locale).not.toMatch(LEAK);
      }
    }
  });
});
