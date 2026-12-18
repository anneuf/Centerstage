import { describe, expect, it } from "vitest";
import { divergedPreview, newBandPreview, nothingPreview } from "./importFixtures.js";
import {
  autoIncluded,
  buildSelection,
  carryChoices,
  changedDependencies,
  changeLines,
  contentsLine,
  defaultChoices,
  fieldLabel,
  hasSomethingToImport,
  labelList,
  openScreen,
  outcomeNotice,
  plan,
  planLine,
  resolutionsFor,
  screenBusy,
  screenFailed,
  screenRefreshed,
  setGroupNew,
  setInclude,
  setResolution,
  writesSomething,
} from "./importModel.js";
import type { ImportReport } from "./ipc.js";
import { LOCALES, t } from "./i18n.js";

function at<T>(xs: readonly T[], i: number): T {
  const x = xs[i];
  if (x === undefined) throw new Error(`no element ${i}`);
  return x;
}

describe("default choices", () => {
  it("import every new item and keep every changed item local (the backend default)", () => {
    const p = divergedPreview();
    const c = defaultChoices(p);
    expect(Object.keys(c).sort()).toEqual(
      ["member:m2", "song:s1", "song:s3", "set:x1", "set:x2", "show:w1"].sort(),
    );
    expect(c["song:s3"]).toEqual({ include: true, resolution: "keep_local" });
    expect(c["song:s1"]?.resolution).toBe("keep_local");
    expect(plan(p, c)).toEqual({ add: 4, replace: 0, copy: 0, keep: 2 });
  });

  it("send the default as a selection without overwriting anything", () => {
    const p = divergedPreview();
    const sel = buildSelection(p, defaultChoices(p), " (imported)");
    expect(sel.revision).toBe("rev-1");
    expect(sel.copyTitleSuffix).toBeUndefined();
    // Every folder item, never a local-only one; changed ones explicitly kept local.
    expect(sel.items).toEqual([
      { id: "band:b1" },
      { id: "member:m1" },
      { id: "member:m2" },
      { id: "song:s1", resolution: "keep_local" },
      { id: "song:s2" },
      { id: "song:s3" },
      { id: "set:x1" },
      { id: "set:x2", resolution: "keep_local" },
      { id: "show:w1" },
    ]);
    expect(sel.items.some((i) => i.id === "song:s4")).toBe(false);
  });
});

describe("choices", () => {
  it("offer 'keep both' only for songs", () => {
    const p = divergedPreview();
    expect(resolutionsFor(at(p.songs.items, 0))).toEqual([
      "keep_local",
      "take_incoming",
      "keep_both",
    ]);
    expect(resolutionsFor(at(p.sets.items, 1))).toEqual(["keep_local", "take_incoming"]);
  });

  it("add the copy suffix only when an item keeps both, and never send 'keep both' for a set", () => {
    const p = divergedPreview();
    let c = setResolution(defaultChoices(p), "song:s1", "keep_both");
    c = setResolution(c, "set:x2", "keep_both");
    const sel = buildSelection(p, c, " (imported)");
    expect(sel.copyTitleSuffix).toBe(" (imported)");
    expect(sel.items).toContainEqual({ id: "song:s1", resolution: "keep_both" });
    expect(sel.items).toContainEqual({ id: "set:x2", resolution: "keep_local" });
    expect(plan(p, c)).toMatchObject({ copy: 1, keep: 1 });
  });

  it("leave out deselected new items and select or deselect a whole group", () => {
    const p = divergedPreview();
    let c = setInclude(defaultChoices(p), "show:w1", false);
    expect(buildSelection(p, c, "x").items.some((i) => i.id === "show:w1")).toBe(false);
    c = setGroupNew(c, p.songs, false);
    expect(c["song:s3"]?.include).toBe(false);
    expect(c["song:s1"]?.resolution).toBe("keep_local");
    c = setGroupNew(c, p.songs, true);
    expect(c["song:s3"]?.include).toBe(true);
  });

  it("know when nothing would be written", () => {
    const p = divergedPreview();
    let c = defaultChoices(p);
    for (const g of [p.members, p.songs, p.sets, p.shows]) c = setGroupNew(c, g, false);
    expect(plan(p, c)).toEqual({ add: 0, replace: 0, copy: 0, keep: 2 });
    expect(writesSomething(plan(p, c))).toBe(false);
    c = setResolution(c, "set:x2", "take_incoming");
    expect(writesSomething(plan(p, c))).toBe(true);
  });
});

describe("dependencies", () => {
  it("pull in new dependencies of selected items, transitively, with who needs them", () => {
    const p = divergedPreview();
    let c = defaultChoices(p);
    for (const g of [p.members, p.songs, p.sets]) c = setGroupNew(c, g, false);
    // Only the show is selected: its set, the set's new song and that song's member follow.
    const auto = autoIncluded(p, c);
    expect([...auto.keys()].sort()).toEqual(["member:m2", "set:x1", "song:s3"]);
    expect(auto.get("set:x1")).toEqual(["show:w1"]);
    expect(auto.get("song:s3")).toEqual(["set:x1"]);
    expect(auto.get("member:m2")).toEqual(["song:s3"]);
    // Changed dependencies are never pulled in.
    expect(auto.has("song:s1")).toBe(false);
    expect(plan(p, c).add).toBe(4);
    // Selected items are not "automatic".
    expect(autoIncluded(p, defaultChoices(p)).size).toBe(0);
  });

  it("always add the band of a band that is new in the library", () => {
    const p = newBandPreview();
    const c = setInclude(defaultChoices(p), "band:b2", false);
    expect(autoIncluded(p, c).get("band:b2")).toEqual([]);
    expect(autoIncluded(newBandPreview(), defaultChoices(p)).has("band:b2")).toBe(false);
  });

  it("point out changed dependencies that stay local", () => {
    const p = divergedPreview();
    const c = defaultChoices(p);
    expect(changedDependencies(p, c)).toEqual(new Map([["set:x1", ["song:s1"]]]));
    expect(changedDependencies(p, setResolution(c, "song:s1", "take_incoming")).size).toBe(0);
    expect(labelList(p, ["song:s1", "unknown:x"])).toBe("“Amber Lights”");
  });
});

describe("texts", () => {
  it("localize the change summary codes", () => {
    const p = divergedPreview();
    expect(changeLines("en", at(p.songs.items, 0).changes)).toEqual([
      "Changed: title, tempo, other details",
      "Pages – new: 1, changed: 2",
      "Arrangements – only on this computer: 1",
    ]);
    expect(changeLines("de", at(p.sets.items, 1).changes)).toEqual([
      "Geändert: Name",
      "Songs im Set – Reihenfolge geändert",
    ]);
    expect(changeLines("en", null)).toEqual([]);
    // Unknown codes and prototype names never leak as raw text.
    expect(fieldLabel("fr", "constructor")).toBe("autres détails");
    for (const l of LOCALES) expect(fieldLabel(l, "title")).toBe(t(l, "field.title"));
  });

  it("describe song contents and the plan", () => {
    expect(contentsLine("en", { arrangements: 2, pages: 7, personalContents: 1, assets: 0 })).toBe(
      "Arrangements: 2 · Pages: 7 · Personal notes: 1 · Files: 0",
    );
    expect(planLine("de", { add: 3, replace: 1, copy: 0, keep: 2 })).toBe(
      "Hinzufügen: 3 · Ersetzen: 1 · Als Kopie: 0 · Deine behalten: 2",
    );
  });

  it("summarize the result of an import", () => {
    const report: ImportReport = {
      band: { id: "b1", name: "Synthetic Band", keyNotation: "english" },
      counts: { songs: 4, arrangements: 5, pages: 12, sets: 2, shows: 1, assets: 1 },
      assetFilesCopied: 1,
      assetFilesPresent: 0,
      assetFilesRepaired: 0,
      warnings: [],
      unfitPages: [],
      selection: {
        added: 4,
        replaced: 1,
        keptLocal: 1,
        copied: 0,
        unchanged: 3,
        notSelected: 0,
        autoIncluded: ["member:m2", "song:s3"],
        keptLocalPages: 2,
      },
    };
    expect(outcomeNotice(report, "en")).toEqual({
      kind: "success",
      lines: [
        "Imported from “Synthetic Band”.",
        "Added: 4 · Replaced by the folder’s version: 1 · Kept your version: 1 · Already up to date: 3",
        "Of these, added automatically because selected items need them: 2",
        "Your own pages kept at the end of replaced arrangements: 2",
        "Files: 1 copied, 0 already there, 0 repaired.",
      ],
    });
    const plain = outcomeNotice({ ...report, selection: null, assetFilesCopied: 0 }, "es");
    expect(plain.lines).toEqual(["Importado desde «Synthetic Band»."]);
  });
});

describe("screen state", () => {
  it("has nothing to import when every item is unchanged or local only", () => {
    expect(hasSomethingToImport(nothingPreview())).toBe(false);
    expect(hasSomethingToImport(divergedPreview())).toBe(true);
  });

  it("keeps the choices on a failure and offers a refresh only for a stale preview", () => {
    let s = openScreen(divergedPreview());
    s = { ...s, choices: setResolution(s.choices, "song:s1", "take_incoming") };
    s = screenBusy(s, "import");
    expect(s.busy).toBe("import");
    const refused = screenFailed(s, { code: "refused", message: "x" }, "en");
    expect(refused).toMatchObject({ busy: null, stale: false });
    expect(refused.choices["song:s1"]?.resolution).toBe("take_incoming");
    const stale = screenFailed(s, { code: "stale_preview", message: "x" }, "en");
    expect(stale.stale).toBe(true);
    expect(stale.notice?.kind).toBe("error");
  });

  it("carries choices into a refreshed preview where the item kept its status", () => {
    const before = divergedPreview();
    let s = openScreen(before);
    s = {
      ...s,
      choices: setResolution(setInclude(s.choices, "show:w1", false), "song:s1", "keep_both"),
    };
    const after = divergedPreview();
    after.revision = "rev-2";
    // Set x2 is now identical; a new song appeared.
    after.sets.items[1] = { ...at(after.sets.items, 1), status: "unchanged", changes: null };
    after.songs.items.push({ ...at(after.songs.items, 2), id: "song:s5", label: "Echo" });
    const r = screenRefreshed(s, after, "en");
    expect(r.preview.revision).toBe("rev-2");
    expect(r.stale).toBe(false);
    expect(r.notice?.lines).toEqual(["The preview was updated. Please check your choices."]);
    expect(r.choices["show:w1"]?.include).toBe(false);
    expect(r.choices["song:s1"]?.resolution).toBe("keep_both");
    expect(r.choices["song:s5"]?.include).toBe(true);
    expect(r.choices["set:x2"]).toBeUndefined();
    expect(carryChoices(before, {}, after)["song:s1"]?.resolution).toBe("keep_local");
  });
});
