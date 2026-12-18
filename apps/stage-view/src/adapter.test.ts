import { describe, expect, it } from "vitest";
import {
  formatBpm,
  formatKey,
  formatTonic,
  setlistWindow,
  snapshotNotation,
  toStageViewModel,
} from "./adapter.js";
import {
  DEMO_KEY_NAMES,
  DEMO_STATES,
  demoSnapshot,
  demoSnapshotFor,
  demoView,
  reconstructionDocument,
} from "./demo/demoShow.js";
import type { LiveView, SnapshotBody } from "./model.js";

const model = (name: keyof typeof DEMO_STATES) =>
  toStageViewModel(demoSnapshot, demoView(DEMO_STATES[name]));

describe("setlistWindow (legacy 20-row rule, current on row 10)", () => {
  it("shows everything up to 20 titles", () => {
    expect(setlistWindow(0, -1)).toEqual({ start: 0, end: 0 });
    expect(setlistWindow(12, 11)).toEqual({ start: 0, end: 12 });
    expect(setlistWindow(20, 19)).toEqual({ start: 0, end: 20 });
  });
  it("keeps rows 1-20 while the current song is among the first 10", () => {
    for (const c of [0, 5, 9]) expect(setlistWindow(30, c)).toEqual({ start: 0, end: 20 });
  });
  it("puts the current song on row 10 in the middle", () => {
    expect(setlistWindow(30, 10)).toEqual({ start: 1, end: 21 });
    expect(setlistWindow(30, 15)).toEqual({ start: 6, end: 26 });
    expect(15 - setlistWindow(30, 15).start + 1).toBe(10);
  });
  it("shows the last 20 near the end", () => {
    for (const c of [19, 20, 25, 29]) expect(setlistWindow(30, c)).toEqual({ start: 10, end: 30 });
  });
  it("never exceeds 20 rows for long sets", () => {
    for (let c = 0; c < 100; c++) {
      const w = setlistWindow(100, c);
      expect(w.end - w.start).toBe(20);
      expect(c).toBeGreaterThanOrEqual(w.start);
      expect(c).toBeLessThan(w.end);
    }
  });
});

describe("toStageViewModel", () => {
  it("maps the reconstruction state (set 2, Song Delta, page 2/3)", () => {
    const m = model("reconstruction");
    expect(m.showName).toBe("Sample Show");
    expect(m.setLabel).toBe("Set 2");
    expect(m.title).toBe("Song Delta");
    expect(m.key).toBe("Em");
    expect(m.bpm).toBe("128");
    expect(m.pageLabel).toBe("2/3");
    expect(m.page?.document).toBe(reconstructionDocument);
    expect(m.page?.design).toEqual({ width: 1500, height: 1080 });
    expect(m.setlist).toHaveLength(12);
    expect(m.setlist.filter((r) => r.current).map((r) => r.title)).toEqual(["Song Delta"]);
    expect(m.next).toEqual({ title: "Song Echo", setLabel: "Set 2", crossesSet: false });
    expect(m.locale).toBe("en");
    expect(m.phase).toBe("live");
    // The band locale passes through when it is a UI locale (ADR-0016), else English.
    for (const [band, ui] of [
      ["de", "de"],
      ["fr", "fr"],
      ["it", "it"],
      ["es", "es"],
      ["pt", "en"],
    ]) {
      const s = { ...demoSnapshot, band: { ...demoSnapshot.band, locale: band } } as SnapshotBody;
      expect(toStageViewModel(s, demoView(DEMO_STATES.reconstruction)).locale).toBe(ui);
    }
    expect(m.blackout).toBe(false);
  });

  it("windows a set of 25 at its end and points next across the set boundary", () => {
    const m = model("set-end");
    expect(m.setLabel).toBe("Set 1");
    expect(m.setlist.map((r) => r.index)).toEqual(Array.from({ length: 20 }, (_, i) => i + 5));
    expect(m.setlist.at(-1)).toMatchObject({ title: "Opener 25", current: true });
    expect(m.next).toEqual({ title: "Song Alpha", setLabel: "Set 2", crossesSet: true });
  });

  it("switches set label and setlist after crossing the boundary", () => {
    const m = model("set-boundary");
    expect(m.setLabel).toBe("Set 2");
    expect(m.setlist[0]).toMatchObject({ title: "Song Alpha", current: true });
  });

  it("maps an empty arrangement to an empty page with normal status fields", () => {
    const m = model("empty-page");
    expect(m.page).toBeNull();
    expect(m.title).toBe("Opener 13");
    expect(m.pageLabel).toBe("1/1");
    expect(m.key).toBe("A");
    // Current song 13 of 25 sits on row 10.
    expect(m.setlist.findIndex((r) => r.current)).toBe(9);
  });

  it("shows unknown key/BPM as empty and has no next on the last slot", () => {
    expect(model("unknown-key-bpm")).toMatchObject({ key: "", bpm: "", setLabel: "Encore" });
    const last = toStageViewModel(
      demoSnapshot,
      demoView({ index: 10_000, phase: "live", blackout: false }),
    );
    expect(last.title).toBe("Song X-ray"); // last song of the demo show (set 6 "Keys", M3.2e)
    expect(last.next).toBeNull();
  });

  it("handles the placeholder page of an empty set", () => {
    const snap: SnapshotBody = { ...demoSnapshot, sets: [{ label: "Empty", entries: [] }] };
    const view: LiveView = {
      ...demoView({ index: 0, phase: "prepared", blackout: false }, snap),
    };
    const m = toStageViewModel(snap, view);
    expect(m).toMatchObject({ setLabel: "Empty", setlist: [], title: "", page: null });
    expect(m.pageLabel).toBe("1/1");
  });

  it("carries phase and blackout", () => {
    expect(model("pause").phase).toBe("paused");
    expect(model("blackout").blackout).toBe(true);
  });
});

describe("formatting", () => {
  it("formats keys like cs-domain Display", () => {
    expect(formatKey({ tonic: "E", mode: "minor" })).toBe("Em");
    expect(formatKey({ tonic: "F#", mode: "major" })).toBe("F#");
    expect(formatKey({ tonic: "Bb", mode: "minor" })).toBe("Bbm");
    expect(formatKey(null)).toBe("");
    // English is the default and returns the stored spelling unchanged.
    for (const tonic of ["C", "B", "Bb", "B#", "F#", "Eb"])
      for (const mode of ["major", "minor"] as const)
        expect(formatKey({ tonic, mode }, "english")).toBe(formatKey({ tonic, mode }));
  });

  it("formats keys in German notation (ADR-0018): B → H, Bb → B", () => {
    const g = (tonic: string, mode: "major" | "minor") => formatKey({ tonic, mode }, "german");
    expect(g("B", "major")).toBe("H");
    expect(g("B", "minor")).toBe("Hm");
    expect(g("Bb", "major")).toBe("B");
    expect(g("Bb", "minor")).toBe("Bm");
    expect(g("B#", "minor")).toBe("H#m");
    for (const tonic of ["C", "C#", "Db", "E", "Eb", "F#", "G", "Ab", "A"])
      expect(g(tonic, "minor")).toBe(`${tonic}m`);
    expect(formatTonic("B♭", "german")).toBe("B");
    expect(formatKey(null, "german")).toBe("");
  });

  it("takes the notation from the snapshot band, missing or unknown = English", () => {
    expect(snapshotNotation(demoSnapshot.band)).toBe("english");
    expect(snapshotNotation({ ...demoSnapshot.band, key_notation: "german" })).toBe("german");
    expect(snapshotNotation({ ...demoSnapshot.band, key_notation: "english" })).toBe("english");
    expect(snapshotNotation({ ...demoSnapshot.band, key_notation: "solfege" as never })).toBe(
      "english",
    );
    const expected = {
      b: ["B", "H"],
      bb: ["Bb", "B"],
      bm: ["Bm", "Hm"],
      bbm: ["Bbm", "Bm"],
      bism: ["B#m", "H#m"],
    } as const;
    for (const name of DEMO_KEY_NAMES) {
      const en = DEMO_STATES[`keys-${name}`];
      const de = DEMO_STATES[`keys-${name}-german`];
      const m = (s: typeof en | typeof de) => toStageViewModel(demoSnapshotFor(s), demoView(s));
      expect([m(en).key, m(de).key], name).toEqual(expected[name]);
      // Only the key changes; title, BPM and the rest of the model are the same.
      expect({ ...m(de), key: "" }).toEqual({ ...m(en), key: "" });
    }
    // A German band's other keys are unchanged (Em of the reconstruction state).
    const rec = DEMO_STATES.reconstruction;
    const german = { ...demoSnapshot, band: { ...demoSnapshot.band, key_notation: "german" } };
    expect(toStageViewModel(german as typeof demoSnapshot, demoView(rec)).key).toBe("Em");
  });
  it("formats BPM, unknown empty", () => {
    expect(formatBpm(128)).toBe("128");
    expect(formatBpm(null)).toBe("");
    expect(formatBpm(0)).toBe("");
  });
});
