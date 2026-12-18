import type { Page, PageDocument } from "@cs/contracts";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { LOCALES } from "./i18n.js";
import type { DesktopApi, MemberSummary, MemberView, PersonalDetail, PersonalItem } from "./ipc.js";
import { PdfAssignDialog, personalSource } from "./memberPages.js";
import { EditForPicker, MembersScreen } from "./membersScreens.js";
import { EditorWordingContext, FitDialog, KeepMineDialog } from "./pageView.js";

const never = () => new Promise<never>(() => undefined);
const noop = () => undefined;

/** An API whose calls never answer (the first render). */
const pending = new Proxy({}, { get: () => never }) as DesktopApi;

function member(over: Partial<MemberSummary> = {}): MemberSummary {
  return {
    id: "m1",
    revision: "r1",
    displayName: "Synthetic Rao",
    instruments: [],
    role: "member",
    active: true,
    personalContents: 0,
    unreferenced: 0,
    drafts: 0,
    deviceAccount: false,
    ...over,
  };
}

/** No `{placeholder}` and no raw message key leaked into visible text. */
function expectNoLeaks(html: string, what: string) {
  const text = html.replace(/<[^>]+>/g, " ");
  expect(text, what).not.toMatch(/\{\w+\}/);
  expect(text, what).not.toMatch(/\b(members|editFor|assign|memberPages|unreferenced)\.\w+/);
}

describe("Edit for", () => {
  it("is a labelled choice of the band and the members, with a hint", () => {
    const members = [member(), member({ id: "m2", displayName: "Synthetic Ada", active: false })];
    const html = renderToStaticMarkup(
      <EditForPicker locale="en" members={members} value="m2" onChange={noop} />,
    );
    expect(html).toMatch(/<label for="([^"]+)">Edit for:<\/label><select id="\1"/);
    expect(html).toContain('<option value="">Band (shared)</option>');
    expect(html).toContain('<option value="m2" selected="">Synthetic Ada (left the band)</option>');
    expect(html).toContain("You edit this member&#x27;s own versions");
    const band = renderToStaticMarkup(
      <EditForPicker locale="de" members={members} value={null} onChange={noop} />,
    );
    expect(band).toContain("Du bearbeitest die Seiten der Band");
    // Not loaded yet: the choice waits.
    const loading = renderToStaticMarkup(
      <EditForPicker locale="en" members={null} value={null} onChange={noop} />,
    );
    expect(loading).toContain("disabled");
    for (const locale of LOCALES) {
      expectNoLeaks(
        renderToStaticMarkup(
          <EditForPicker locale={locale} members={members} value="m1" onChange={noop} />,
        ),
        locale,
      );
    }
  });
});

describe("members screen", () => {
  it("renders its heading and the loading state before the first answer", () => {
    for (const locale of LOCALES) {
      const html = renderToStaticMarkup(
        <MembersScreen api={pending} locale={locale} bandId="b1" reloadToken={0} onEdited={noop} />,
      );
      expect(html).toContain('<h1 id="members-title">');
      expectNoLeaks(html, locale);
    }
    const en = renderToStaticMarkup(
      <MembersScreen api={pending} locale="en" bandId="b1" reloadToken={0} onEdited={noop} />,
    );
    expect(en).toContain("Members");
    expect(en).toContain("Loading…");
  });
});

const doc = { schema: "cs.page/1", blocks: [] } as unknown as PageDocument;
const frame: Page = {
  id: "p1",
  band_id: "b1",
  arrangement_id: "a1",
  design: { width: 1280, height: 720 } as Page["design"],
  layout: "flow",
  style: {} as Page["style"],
  document: doc,
};

describe("PDF assignment dialog", () => {
  it("offers PDF pages, a stage page range, the mode and the fit", () => {
    const view: MemberView = {
      memberId: "m1",
      memberName: "Synthetic Rao",
      memberActive: true,
      songId: "s1",
      songTitle: "Synthetic Blue Hour",
      arrangementId: "a1",
      arrangementName: "Standard",
      arrangementRevision: "r",
      pages: [1, 2, 3].map((n) => ({
        pageId: `p${n}`,
        number: n,
        source: "shared" as const,
        personalContentId: null,
        ownPageItem: null,
        shown: frame,
        fits: true,
        hasDraft: false,
        sharedRevision: "r",
        newWithoutPersonal: false,
      })),
      songItem: null,
      items: [],
      pagesWithoutPersonal: 0,
    };
    for (const locale of LOCALES) {
      const html = renderToStaticMarkup(
        <PdfAssignDialog
          api={pending}
          locale={locale}
          bandId="b1"
          view={view}
          onEdited={noop}
          onCancel={noop}
          onDone={noop}
        />,
      );
      expectNoLeaks(html, locale);
      expect(html, locale).toContain('type="radio"');
    }
    const en = renderToStaticMarkup(
      <PdfAssignDialog
        api={pending}
        locale="en"
        bandId="b1"
        view={view}
        onEdited={noop}
        onCancel={noop}
        onDone={noop}
      />,
    );
    expect(en).toContain("PDF pages for Synthetic Rao");
    expect(en).toContain("Stage pages from");
    expect(en).toContain("One PDF page per stage page, in order");
  });
});

describe("own version in the page editor", () => {
  const item: PersonalItem = {
    id: "c1",
    revision: "rev1",
    memberId: "m1",
    memberName: "Synthetic Rao",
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
  const detail = (over: Partial<PersonalDetail> = {}): PersonalDetail => ({
    item,
    library: null,
    libraryPage: frame,
    libraryFit: null,
    draft: null,
    ...over,
  });

  it("loads, saves the editor's layout as the body and finishes through cs-app", async () => {
    const calls: unknown[][] = [];
    const api = {
      personalDetail: (...a: unknown[]) => {
        calls.push(["detail", ...a]);
        return Promise.resolve(detail());
      },
      savePersonalDraft: (...a: unknown[]) => {
        calls.push(["save", ...a]);
        return Promise.resolve({
          personalContentId: "c1",
          savedAtMs: 5,
          baseRevision: "rev1",
          stale: false,
          fit: { fits: true },
        });
      },
      finishPersonal: (...a: unknown[]) => {
        calls.push(["finish", ...a]);
        return Promise.resolve({ value: detail(), undo: null });
      },
      discardPersonalDraft: (...a: unknown[]) => {
        calls.push(["discard", ...a]);
        return Promise.resolve();
      },
    } as unknown as DesktopApi;
    const src = personalSource(api, "b1", "c1", {
      member: "Synthetic Rao",
      arrangement: "Standard",
    });
    const d = await src.load();
    expect(d).toMatchObject({ number: 2, revision: "rev1", library: frame, draft: null });
    expect(src.title("en", d)).toBe("Page 2 of “Standard” – own version of Synthetic Rao");

    const saved = await src.save("rev1", doc, "canvas");
    expect(saved.pageId).toBe("c1");
    expect(calls[1]).toEqual(["save", "b1", "c1", "rev1", { type: "canvas", content: doc }]);
    await src.save(null, doc, "flow");
    expect(calls[2]?.[4]).toEqual({ type: "richtext", content: doc });

    const done = await src.finish("rev1");
    expect(done.undo).toBeNull();
    expect(calls[3]).toEqual(["finish", "b1", "c1", "rev1"]);
    await src.discard();
    expect(calls[4]).toEqual(["discard", "b1", "c1"]);
  });

  it("names a song-wide version and one without a page", async () => {
    const names = { member: "Synthetic Rao", arrangement: "Standard" };
    const song = personalSource(
      {
        personalDetail: () =>
          Promise.resolve(detail({ item: { ...item, scope: "song", pageNumber: null } })),
      } as unknown as DesktopApi,
      "b1",
      "c1",
      names,
    );
    const d = await song.load();
    expect(d.number).toBeNull();
    expect(song.title("en", d)).toBe("“Standard” – Synthetic Rao's version for the whole song");
    const lost = personalSource(
      {
        personalDetail: () => Promise.resolve(detail({ item: { ...item, unreferenced: true } })),
      } as unknown as DesktopApi,
      "b1",
      "c1",
      names,
    );
    expect(lost.title("de", await lost.load())).toBe(
      "„Standard“ – eigene Fassung von Synthetic Rao (ohne Seite)",
    );
  });

  it("speaks of the own version, not the band's, in the editor's dialogs", () => {
    const src = personalSource(pending, "b1", "c1", { member: "R", arrangement: "A" });
    for (const locale of LOCALES) {
      const html = renderToStaticMarkup(
        <EditorWordingContext.Provider value={src.wording ?? {}}>
          <FitDialog locale={locale} problems={[]} onFix={noop} onKeep={noop} onDiscard={noop} />
          <KeepMineDialog locale={locale} busy={false} onConfirm={noop} onCancel={noop} />
        </EditorWordingContext.Provider>,
      );
      expectNoLeaks(html, locale);
      expect(html, locale).not.toMatch(/personalEditor\./);
    }
    const band = renderToStaticMarkup(
      <FitDialog locale="en" problems={[]} onFix={noop} onKeep={noop} onDiscard={noop} />,
    );
    const own = renderToStaticMarkup(
      <EditorWordingContext.Provider value={src.wording ?? {}}>
        <FitDialog locale="en" problems={[]} onFix={noop} onKeep={noop} onDiscard={noop} />
      </EditorWordingContext.Provider>,
    );
    expect(band).toContain("It cannot become the band&#x27;s version yet.");
    expect(own).toContain("It cannot be saved as the own version yet.");
    expect(own).not.toContain("band&#x27;s version");
  });
});
