import type { Page, PageDocument, PersonalContent } from "@cs/contracts";
import type { SnapshotBody } from "@cs/stage-view";
import { describe, expect, it } from "vitest";
import { LOCALES } from "./i18n.js";
import type { MemberSummary, PersonalItem, StagePageView } from "./ipc.js";
import {
  assignmentRequest,
  chordProLines,
  editorBody,
  itemText,
  memberContentText,
  memberDeleteBlockers,
  memberFacts,
  memberForm,
  memberInput,
  memberOptions,
  memberSnapshot,
  membersInOrder,
  parseLayer,
  parsePdfPages,
  pdfPagesText,
  personalPageOn,
  resolvePersonal,
  stagePageMarks,
  withActive,
  type AssignForm,
  type PersonalLayer,
} from "./personalModel.js";

function member(over: Partial<MemberSummary> = {}): MemberSummary {
  return {
    id: "m1",
    revision: "r1",
    displayName: "Synthetic Rao",
    instruments: ["Guitar", "Vocals"],
    role: "member",
    active: true,
    personalContents: 0,
    unreferenced: 0,
    drafts: 0,
    deviceAccount: false,
    ...over,
  };
}

const doc = (text: string): PageDocument =>
  ({
    schema: "cs.page/1",
    blocks: [
      { type: "lyrics", lines: [{ spans: [{ text, voice: null, bold: false }], chords: [] }] },
    ],
  }) as unknown as PageDocument;

function page(id: string, over: Partial<Page> = {}): Page {
  return {
    id,
    band_id: "b1",
    arrangement_id: "a1",
    design: { width: 1280, height: 720 },
    layout: "flow",
    style: { font_size: 40 } as unknown as Page["style"],
    document: doc(`band ${id}`),
    ...over,
  };
}

function item(id: string, scope: PersonalContent["scope"], text: string): PersonalContent {
  return {
    id,
    band_id: "b1",
    member_id: "m1",
    arrangement_id: "a1",
    scope,
    body: { type: "richtext", content: doc(text) },
  };
}

const layer = (items: PersonalContent[]): PersonalLayer => ({
  format: "cs-snapshot-personal",
  snapshot_id: "ab".repeat(32),
  member_id: "m1",
  items,
});

describe("members", () => {
  it("splits instruments at commas and keeps the rest of the form", () => {
    expect(
      memberInput({
        displayName: "Rao",
        instruments: " Bass ,, Keys,",
        role: "admin",
        active: true,
      }),
    ).toEqual({ displayName: "Rao", instruments: ["Bass", "Keys"], role: "admin", active: true });
    expect(memberForm(member()).instruments).toBe("Guitar, Vocals");
    expect(withActive(member(), false)).toEqual({
      displayName: "Synthetic Rao",
      instruments: ["Guitar", "Vocals"],
      role: "member",
      active: false,
    });
  });

  it("lists members in the band first and marks those who left in the choice", () => {
    const left = member({ id: "m0", displayName: "Synthetic Ada", active: false });
    const list = [left, member()];
    expect(membersInOrder(list).map((m) => m.id)).toEqual(["m1", "m0"]);
    expect(memberOptions("en", list)).toEqual([
      { value: "", label: "Band (shared)" },
      { value: "m1", label: "Synthetic Rao" },
      { value: "m0", label: "Synthetic Ada (left the band)" },
    ]);
    expect(memberOptions("en", [], "tp.asBand")).toEqual([{ value: "", label: "Band" }]);
  });

  it("describes facts, content and why a delete is refused", () => {
    expect(memberFacts("en", member())).toBe("Guitar, Vocals · Member");
    expect(memberFacts("de", member({ instruments: [], role: "admin" }))).toBe(
      "Keine Instrumente · Verwaltung",
    );
    expect(memberContentText("en", member({ personalContents: 3, unreferenced: 1 }))).toBe(
      "Own versions: 3 · without a page: 1",
    );
    const usage = {
      sets: [],
      shows: [],
      isDefaultArrangement: false,
      pageDrafts: 0,
      arrangements: 0,
      pages: 0,
      personalContents: 2,
    };
    expect(memberDeleteBlockers("en", usage)).toEqual([]);
    expect(
      memberDeleteBlockers("en", { ...usage, personalDrafts: 2, deviceAccount: true }),
    ).toEqual([
      "The member has 2 unfinished own versions on this computer. Finish or discard them first.",
      "This member is the band account of this computer.",
    ]);
  });

  it("has every member text in every locale", () => {
    for (const locale of LOCALES) {
      const text = [
        memberFacts(locale, member({ role: "editor" })),
        memberContentText(locale, member({ unreferenced: 1, drafts: 1 })),
        ...memberOptions(locale, [member({ active: false })]).map((o) => o.label),
      ].join(" ");
      expect(text, locale).not.toMatch(/\{\w+\}|members\.|editFor\./);
    }
  });
});

describe("member-mode page list", () => {
  it("marks fit, drafts and new pages without an own version", () => {
    const row: StagePageView = {
      pageId: "p1",
      number: 1,
      source: "own_song",
      personalContentId: "c1",
      ownPageItem: null,
      shown: page("p1"),
      fits: false,
      hasDraft: true,
      sharedRevision: "r",
      newWithoutPersonal: true,
    };
    expect(stagePageMarks("en", row).map((m) => m.kind)).toEqual([
      "doesNotFit",
      "draft",
      "newWithout",
    ]);
    expect(
      stagePageMarks("en", { ...row, fits: true, hasDraft: false, newWithoutPersonal: false }),
    ).toEqual([{ kind: "fits", text: expect.any(String) as string }]);
  });

  it("names an item by its target", () => {
    const base: PersonalItem = {
      id: "c1",
      revision: "r",
      memberId: "m1",
      memberName: "Rao",
      arrangementId: "a1",
      arrangementName: "Standard",
      songId: "s1",
      songTitle: "Synthetic Blue Hour",
      scope: "page",
      pageId: "p1",
      pageNumber: 2,
      unreferenced: false,
      kind: "richtext",
      preview: null,
      inLibrary: true,
      fits: true,
      hasDraft: false,
      draftFits: null,
    };
    expect(itemText("en", base)).toBe("Page 2 of “Standard” (“Synthetic Blue Hour”)");
    expect(itemText("en", { ...base, scope: "song", pageId: null, pageNumber: null })).toBe(
      "Whole song: “Standard” (“Synthetic Blue Hour”)",
    );
    expect(itemText("en", { ...base, unreferenced: true, pageNumber: null })).toBe(
      "Without a page: “Standard” (“Synthetic Blue Hour”)",
    );
  });

  it("saves lyrics as rich text and canvas pages as canvas", () => {
    expect(editorBody("flow", doc("x")).type).toBe("richtext");
    expect(editorBody("canvas", doc("x")).type).toBe("canvas");
  });
});

describe("PDF assignment", () => {
  it("parses page numbers and ranges and refuses anything outside the PDF", () => {
    expect(parsePdfPages("1, 3-5", 5)).toEqual([1, 3, 4, 5]);
    expect(parsePdfPages("2–3;1", 3)).toEqual([2, 3, 1]);
    expect(parsePdfPages("", 3)).toBeNull();
    expect(parsePdfPages("0", 3)).toBeNull();
    expect(parsePdfPages("4", 3)).toBeNull();
    expect(parsePdfPages("3-1", 3)).toBeNull();
    expect(parsePdfPages("a", 3)).toBeNull();
    expect(parsePdfPages("1-600", 1000)).toBeNull();
  });

  it("builds the request or names the problem", () => {
    const form: AssignForm = {
      asset: "ef".repeat(32),
      pdfPages: "1-2",
      firstPage: 2,
      lastPage: 3,
      mode: "one_each",
      fit: "page",
    };
    expect(assignmentRequest(form, "m1", "a1", 4, 3)).toEqual({
      request: {
        memberId: "m1",
        arrangementId: "a1",
        asset: "ef".repeat(32),
        pdfPages: [1, 2],
        firstPage: 2,
        lastPage: 3,
        mode: "one_each",
        fit: "page",
      },
    });
    expect(assignmentRequest({ ...form, asset: "" }, "m1", "a1", 4, 3)).toEqual({
      problem: "assign.problem.noPdf",
    });
    expect(assignmentRequest({ ...form, pdfPages: "9" }, "m1", "a1", 4, 3)).toEqual({
      problem: "assign.problem.pdfPages",
    });
    expect(assignmentRequest({ ...form, lastPage: 4 }, "m1", "a1", 4, 3)).toEqual({
      problem: "assign.problem.range",
    });
    expect(assignmentRequest({ ...form, pdfPages: "1" }, "m1", "a1", 4, 3)).toEqual({
      problem: "assign.problem.oneEach",
    });
    expect(
      "request" in assignmentRequest({ ...form, pdfPages: "1", mode: "all" }, "m1", "a1", 4, 3),
    ).toBe(true);
  });

  it("names the PDF pages", () => {
    expect(pdfPagesText("en", [2])).toBe("PDF page 2");
    expect(pdfPagesText("de", [1, 2])).toBe("PDF-Seiten 1, 2");
  });
});

describe("personal layer in the teleprompter", () => {
  it("parses only cs-snapshot-personal bytes", () => {
    const bytes = (v: unknown) => new TextEncoder().encode(JSON.stringify(v)).buffer;
    const ok = layer([]);
    expect(parseLayer(bytes(ok)).member_id).toBe("m1");
    expect(() => parseLayer(bytes({ format: "cs-snapshot", items: [] }))).toThrow();
    expect(() => parseLayer(bytes({ format: "cs-snapshot-personal" }))).toThrow();
  });

  it("resolves own page, then whole song, then the band's page; lowest ID wins", () => {
    const l = layer([
      item("c3", { type: "song" }, "song"),
      item("c2", { type: "page", page_id: "p1" }, "own p1 later"),
      item("c1", { type: "page", page_id: "p1" }, "own p1"),
    ]);
    expect(resolvePersonal(l, "a1", "p1")?.id).toBe("c1");
    expect(resolvePersonal(l, "a1", "p2")?.id).toBe("c3");
    expect(resolvePersonal(l, "a2", "p1")).toBeNull();
    expect(
      resolvePersonal(layer([item("c1", { type: "page", page_id: "p1" }, "x")]), "a1", "p2"),
    ).toBeNull();
  });

  it("draws a personal body in the band page's frame", () => {
    const band = page("p1", { design: { width: 1024, height: 768 } as Page["design"] });
    const shown = personalPageOn(item("c1", { type: "page", page_id: "p1" }, "mine"), band);
    expect(shown.id).toBe("p1");
    expect(shown.design).toEqual(band.design);
    expect(shown.style).toBe(band.style);
    expect(shown.layout).toBe("flow");
    expect(shown.document).toEqual(doc("mine"));

    const pdf: PersonalContent = {
      ...item("c2", { type: "song" }, ""),
      body: {
        type: "pdf_view",
        content: {
          asset: "ef".repeat(32),
          fit: "page",
          pdf_pages: [1],
          rotation: 0,
          zoom_percent: 100,
        },
      } as PersonalContent["body"],
    };
    const onPdf = personalPageOn(pdf, band);
    expect(onPdf.layout).toBe("canvas");
    const block = onPdf.document.blocks[0] as unknown as {
      type: string;
      elements: { w: number; h: number; kind: { type: string } }[];
    };
    expect(block.type).toBe("canvas");
    expect(block.elements[0]).toMatchObject({ w: 1024, h: 768, kind: { type: "pdf_view" } });
  });

  it("shows ChordPro lyrics with chords and comments, without other directives", () => {
    const lines = chordProLines("{title: X}\n# note\n{c: Chorus}\n[Am]Hello [G]world\n");
    expect(lines).toHaveLength(3);
    expect(lines[0]?.spans).toEqual([{ text: "Chorus", voice: null, bold: true }]);
    expect(lines[1]?.spans).toEqual([{ text: "Hello world", voice: null, bold: false }]);
    expect(lines[1]?.chords).toEqual([
      { at: 0, symbol: "Am" },
      { at: 6, symbol: "G" },
    ]);
    expect(lines[2]?.spans).toEqual([]);
  });

  it("replaces only the pages that resolve to the member's items", () => {
    const snapshot = { sets: [], pages: [page("p1"), page("p2")] } as unknown as SnapshotBody;
    expect(memberSnapshot(snapshot, layer([]))).toBe(snapshot);
    const seen = memberSnapshot(
      snapshot,
      layer([item("c1", { type: "page", page_id: "p2" }, "mine")]),
    );
    expect(seen.pages.map((p) => p.id)).toEqual(["p1", "p2"]);
    expect(seen.pages[0]).toBe(snapshot.pages[0]);
    expect(seen.pages[1]?.document).toEqual(doc("mine"));
    expect(snapshot.pages[1]?.document).toEqual(doc("band p2"));
  });
});
