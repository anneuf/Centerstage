import { describe, expect, it } from "vitest";
import { LOCALES } from "./i18n.js";
import type { ShowCheck } from "./ipc.js";
import type { TeleprompterAction, TeleprompterState } from "./teleprompterIpc.js";
import {
  assetProblemLines,
  assetBanner,
  bannerText,
  controlsFor,
  gestureAction,
  gotoAction,
  gotoList,
  libraryBanner,
  startSetAction,
  hasShow,
  hintFor,
  libraryNotice,
  libraryNoticeLines,
  memberRecoveryText,
  newerState as newer,
  openChoice,
  openChoiceText,
  parseSnapshot,
  personalBanner,
  personalNotice,
  recoveryLines,
  reloadedNotice,
  shortVersion,
  statusText,
  StepQueue,
  viewAsText,
} from "./teleprompterModel.js";

const SNAP = "ab".repeat(32);

function state(over: Partial<TeleprompterState> = {}): TeleprompterState {
  return {
    bandId: "b1",
    sessionId: "s1",
    phase: "live",
    blackout: false,
    revision: 4,
    position: null,
    snapshotId: SNAP,
    show: { id: "sh1", name: "Synthetic Summer Show", date: null, venue: null },
    view: {} as TeleprompterState["view"],
    recovery: null,
    positionAdjusted: false,
    ...over,
  };
}

const idle = state({ phase: "idle", snapshotId: null, show: null, view: null });

/** Lets queued promise callbacks run. */
const flush = () => new Promise((r) => setTimeout(r, 0));

describe("teleprompter state", () => {
  it("never replaces a newer revision of the same session", async () => {
    const cur = state({ revision: 5 });
    expect(newer(cur, state({ revision: 4 }))).toBe(cur);
    const next = state({ revision: 6 });
    expect(newer(cur, next)).toBe(next);
    const same = state({ revision: 5 });
    expect(newer(cur, same)).toBe(same);
    // Another session always wins, even with a lower revision.
    const other = state({ sessionId: "s2", revision: 1 });
    expect(newer(cur, other)).toBe(other);
    expect(newer(null, cur)).toBe(cur);
  });

  it("has a show only with a snapshot, a view and no recovery", () => {
    expect(hasShow(state())).toBe(true);
    expect(hasShow(null)).toBe(false);
    expect(hasShow(idle)).toBe(false);
    expect(
      hasShow(state({ recovery: { code: "snapshot_missing", snapshotId: SNAP, message: "m" } })),
    ).toBe(false);
  });

  it("parses snapshot bytes and refuses anything else", () => {
    const bytes = new TextEncoder().encode(JSON.stringify({ sets: [], pages: [] })).buffer;
    expect(parseSnapshot(bytes)).toEqual({ sets: [], pages: [] });
    const bad = new TextEncoder().encode('{"sets": 1}').buffer;
    expect(() => parseSnapshot(bad)).toThrow("not a show snapshot");
    expect(shortVersion(SNAP)).toBe("abababab");
  });

  it("shows name, phase and blackout in the status line", () => {
    expect(statusText("en", null)).toBe("Loading…");
    expect(statusText("en", idle)).toBe("no show open");
    expect(statusText("en", state())).toBe("Synthetic Summer Show · running");
    expect(statusText("en", state({ blackout: true }))).toBe(
      "Synthetic Summer Show · running · Screen dark",
    );
    expect(statusText("de", state({ phase: "paused" }))).toContain("Synthetic Summer Show");
  });
});

describe("teleprompter steps", () => {
  it("maps gestures to cs-live actions", () => {
    expect(gestureAction("next_page")).toEqual({ action: "next_page" });
    expect(gestureAction("prev_song")).toEqual({ action: "prev_song" });
  });

  it("explains rejected steps briefly", () => {
    const accepted = { status: "accepted", revision: 2, changed: true } as const;
    const rejected = (reason: "boundary" | "invalid" | "stale" | "session_mismatch") =>
      ({ status: "rejected", reason, revision: 2 }) as const;
    const next: TeleprompterAction = { action: "next_page" };
    const prevSong: TeleprompterAction = { action: "prev_song" };
    expect(hintFor(next, accepted, "live")).toBeNull();
    expect(hintFor(next, rejected("boundary"), "live")).toBe("tp.hint.lastPage");
    expect(hintFor({ action: "next_song" }, rejected("boundary"), "live")).toBe("tp.hint.lastPage");
    expect(hintFor(prevSong, rejected("boundary"), "live")).toBe("tp.hint.firstPage");
    expect(hintFor({ action: "pause" }, rejected("boundary"), "live")).toBe("tp.hint.invalid");
    expect(hintFor(next, rejected("invalid"), "paused")).toBe("tp.hint.paused");
    expect(hintFor(next, rejected("invalid"), "prepared")).toBe("tp.hint.invalid");
    expect(hintFor(next, rejected("stale"), "live")).toBe("tp.hint.stale");
    expect(hintFor(next, rejected("session_mismatch"), "live")).toBe("tp.hint.stale");
    // M3.7d: jumps during a blackout, anything after the end, a jump while paused.
    const go = gotoAction(0, "e1");
    expect(hintFor(go, rejected("invalid"), "live", true)).toBe("tp.hint.blackout");
    expect(hintFor(startSetAction(1), rejected("invalid"), "paused", true)).toBe(
      "tp.hint.blackout",
    );
    expect(hintFor(go, rejected("invalid"), "ended")).toBe("tp.hint.ended");
    expect(hintFor(next, rejected("invalid"), "ended")).toBe("tp.hint.ended");
    expect(hintFor(go, rejected("invalid"), "paused")).toBe("tp.hint.invalid");
    expect(hintFor(go, rejected("stale"), "live")).toBe("tp.hint.stale");
  });

  it("sends one step at a time, keeps one pending and drops further presses", async () => {
    const sent: string[] = [];
    const answers: ((ok: boolean) => void)[] = [];
    const q = new StepQueue((a) => {
      sent.push(a.action);
      return new Promise<boolean>((r) => answers.push(r));
    });
    expect(q.press({ action: "next_page" })).toBe("sent");
    expect(q.busy()).toBe(true);
    expect(q.press({ action: "next_song" })).toBe("pending");
    expect(q.press({ action: "prev_page" })).toBe("dropped");
    expect(sent).toEqual(["next_page"]);
    answers[0]?.(true);
    await flush();
    // The older pending press runs; the dropped one never does.
    expect(sent).toEqual(["next_page", "next_song"]);
    answers[1]?.(true);
    await flush();
    expect(q.busy()).toBe(false);
    expect(sent).toEqual(["next_page", "next_song"]);
  });

  it("discards the pending step when the step in flight is rejected or fails", async () => {
    const sent: string[] = [];
    let result: Promise<boolean> = Promise.resolve(false);
    const q = new StepQueue((a) => {
      sent.push(a.action);
      return result;
    });
    q.press({ action: "next_page" });
    expect(q.press({ action: "next_page" })).toBe("pending");
    await flush();
    expect(sent).toEqual(["next_page"]);
    expect(q.busy()).toBe(false);

    result = Promise.reject(new Error("ipc down"));
    q.press({ action: "prev_page" });
    q.press({ action: "prev_page" });
    await flush();
    expect(sent).toEqual(["next_page", "prev_page"]);
    expect(q.busy()).toBe(false);
  });

  it("forgets the pending step on request", async () => {
    const sent: string[] = [];
    const q = new StepQueue((a) => {
      sent.push(a.action);
      return Promise.resolve(true);
    });
    q.press({ action: "next_page" });
    q.press({ action: "next_song" });
    q.clearPending();
    await flush();
    expect(sent).toEqual(["next_page"]);
  });

  it("offers the controls that fit the phase", () => {
    expect(controlsFor(null)).toEqual({
      navigate: false,
      pause: null,
      blackout: null,
      jump: false,
      endShow: false,
      close: false,
    });
    expect(controlsFor(idle).close).toBe(false);
    expect(controlsFor(state({ phase: "prepared" }))).toEqual({
      navigate: true,
      pause: null,
      blackout: null,
      jump: true,
      endShow: false,
      close: true,
    });
    expect(controlsFor(state())).toEqual({
      navigate: true,
      pause: "pause",
      blackout: true,
      jump: true,
      endShow: true,
      close: true,
    });
    expect(controlsFor(state({ phase: "paused", blackout: true }))).toEqual({
      navigate: true,
      pause: "resume",
      blackout: false,
      jump: true,
      endShow: true,
      close: true,
    });
    // After END SHOW only closing is left (cs-live refuses every other step).
    expect(controlsFor(state({ phase: "ended" }))).toEqual({
      navigate: false,
      pause: null,
      blackout: null,
      jump: false,
      endShow: false,
      close: true,
    });
  });
});

describe("opening a show", () => {
  it("asks only when a show is running or paused", () => {
    expect(openChoice(null, "sh1")).toEqual({ kind: "open" });
    expect(openChoice(idle, "sh1")).toEqual({ kind: "open" });
    expect(openChoice(state({ phase: "prepared" }), "sh2")).toEqual({ kind: "open" });
    expect(openChoice(state({ phase: "ended" }), "sh2")).toEqual({ kind: "open" });
    expect(
      openChoice(
        state({ recovery: { code: "state_invalid", snapshotId: null, message: "m" } }),
        "sh2",
      ),
    ).toEqual({ kind: "open" });
    expect(openChoice(state(), "sh1")).toEqual({ kind: "confirmSame", phase: "live" });
    expect(openChoice(state({ phase: "paused" }), "sh2")).toEqual({
      kind: "confirmOther",
      current: "Synthetic Summer Show",
      phase: "paused",
    });
  });

  it("names both shows in the confirmation", () => {
    const other = openChoiceText(
      "en",
      { kind: "confirmOther", current: "Synthetic Summer Show", phase: "live" },
      "Synthetic Winter Show",
    );
    expect(other).toContain("“Synthetic Summer Show” is running");
    expect(other).toContain("Opening “Synthetic Winter Show”");
    expect(
      openChoiceText("de", { kind: "confirmSame", phase: "paused" }, "Synthetic Summer Show"),
    ).toContain("Synthetic Summer Show");
    expect(openChoiceText("en", { kind: "open" }, "x")).toBe("");
  });
});

describe("the library check", () => {
  const blocked: ShowCheck = {
    showId: "sh1",
    loadable: false,
    unfitPages: [
      {
        songId: "s1",
        songTitle: "Synthetic Blue Hour",
        arrangementId: "a1",
        arrangementName: "Standard",
        pageId: "p1",
        pageNumber: 2,
        problems: [],
        hasDraft: false,
      },
    ],
    error: { code: "weird", message: "synthetic detail" },
    warnings: [],
  };

  it("offers something only for changed, unloadable or deleted shows", () => {
    const base = { snapshotId: SNAP, check: null, assetProblems: [] };
    expect(libraryNotice({ ...base, library: "current" })).toBeNull();
    expect(libraryNotice({ ...base, library: "none" })).toBeNull();
    expect(libraryNotice({ ...base, snapshotId: null, library: "changed" })).toBeNull();
    expect(libraryNotice({ ...base, library: "changed" })).toEqual({
      kind: "changed",
      snapshotId: SNAP,
      check: null,
    });
    expect(libraryNotice({ ...base, library: "show_deleted" })?.kind).toBe("show_deleted");
    expect(libraryNotice({ ...base, library: "not_loadable", check: blocked })).toEqual({
      kind: "not_loadable",
      snapshotId: SNAP,
      check: blocked,
    });
  });

  it("says which version is open and what blocks the new one", () => {
    const name = "Synthetic Summer Show";
    const changed = libraryNoticeLines(
      "en",
      { kind: "changed", snapshotId: SNAP, check: null },
      name,
    );
    expect(changed).toHaveLength(1);
    expect(changed[0]).toContain("(abababab)");
    expect(
      libraryNoticeLines("en", { kind: "show_deleted", snapshotId: SNAP, check: null }, name)[0],
    ).toContain("was deleted from the library");
    const lines = libraryNoticeLines(
      "en",
      { kind: "not_loadable", snapshotId: SNAP, check: blocked },
      name,
    );
    expect(lines[0]).toContain("keeps the version it has open");
    expect(lines).toContain("“Synthetic Blue Hour” – Standard, page 2");
    expect(lines).toContain("Details: synthetic detail");
  });

  it("lists asset problems with short hashes", () => {
    expect(assetProblemLines("en", [])).toEqual([]);
    const lines = assetProblemLines("en", [
      { hash: "c".repeat(64), code: "missing" },
      { hash: "d".repeat(64), code: "damaged" },
    ]);
    expect(lines).toHaveLength(3);
    expect(lines[1]).toBe(`File ${"c".repeat(12)} is missing.`);
    expect(lines[2]).toBe(`File ${"d".repeat(12)} is damaged.`);
  });

  it("explains a failed recovery, also for unknown codes", () => {
    expect(
      recoveryLines("en", { code: "snapshot_missing", snapshotId: SNAP, message: "m" })[0],
    ).toBe("Its saved copy on this computer is missing.");
    expect(recoveryLines("en", { code: "future_code", snapshotId: null, message: "m" })[0]).toBe(
      "It cannot be used (future_code).",
    );
  });

  it("reports what a reload did", () => {
    const opened = { state: state(), changed: true, positionMoved: false, assetProblems: [] };
    expect(reloadedNotice("en", opened)).toEqual({
      kind: "success",
      lines: ["The new version is open."],
    });
    expect(reloadedNotice("en", { ...opened, positionMoved: true }).kind).toBe("info");
    expect(reloadedNotice("en", { ...opened, changed: false })).toEqual({
      kind: "info",
      lines: ["The library has no other version: nothing changed."],
    });
  });
});

describe("song list (M3.7d)", () => {
  const entry = (id: string, title: string) => ({
    entry_id: id,
    song_id: `s-${id}`,
    title,
    key: null,
    bpm: null,
    page_ids: [],
  });
  const body = {
    band: { name: "b", voice_palette: [], locale: "en" },
    show: { name: "Synthetic Summer Show" },
    sets: [
      { label: "Set 1", entries: [entry("e1", "Synthetic One"), entry("e2", "Synthetic Two")] },
      { label: "", entries: [] },
      // The same set again (a set may occur twice in a show).
      { label: "Encore", entries: [entry("e1", "Synthetic One"), entry("e2", "Synthetic Two")] },
    ],
    pages: [],
  } as unknown as Parameters<typeof gotoList>[1];
  const view = (set_index: number, entry_index: number, entry_id: string | null) =>
    ({ position: { set_index, entry_index, entry_id, page: 2 } }) as unknown as Parameters<
      typeof gotoList
    >[2];

  it("lists every show slot with its songs and marks only the current one", () => {
    const list = gotoList("en", body, view(2, 1, "e2"));
    expect(list.map((s) => [s.setIndex, s.label, s.current])).toEqual([
      [0, "Set 1", false],
      [1, "Set 2", false],
      [2, "Encore", true],
    ]);
    expect(list[0]?.entries.map((e) => e.current)).toEqual([false, false]);
    expect(list[2]?.entries).toEqual([
      { entryId: "e1", title: "Synthetic One", number: 1, current: false },
      { entryId: "e2", title: "Synthetic Two", number: 2, current: true },
    ]);
    // An empty set has its placeholder page as the target.
    expect(list[1]?.entries).toEqual([
      { entryId: null, title: "No songs (empty page)", number: 1, current: false },
    ]);
    expect(gotoList("de", body, view(1, 0, null))[1]?.entries[0]?.current).toBe(true);
    expect(gotoList("en", body, null).some((s) => s.current)).toBe(false);
  });

  it("builds cs-live's GO TO and START SET actions", () => {
    expect(gotoAction(2, "e2")).toEqual({
      action: "goto",
      args: { set_index: 2, entry_id: "e2", page: 1 },
    });
    expect(gotoAction(1, null)).toEqual({
      action: "goto",
      args: { set_index: 1, entry_id: null, page: 1 },
    });
    expect(startSetAction(1)).toEqual({ action: "start_set", args: { set_index: 1 } });
  });
});

describe("compact banners (M3.7d)", () => {
  it("puts the first line in the banner and the rest behind Details", () => {
    expect(bannerText(["Short."])).toEqual({ summary: "Short.", details: [] });
    expect(bannerText(["One.", "Two.", "Three."])).toEqual({
      summary: "One.",
      details: ["Two.", "Three."],
    });
    const long = "x".repeat(71);
    expect(bannerText([long])).toEqual({ summary: long, details: [long] });
    expect(bannerText([])).toEqual({ summary: "", details: [] });
  });

  it("summarizes the library notice and keeps its full text in the details", () => {
    const changed = libraryBanner(
      "en",
      { kind: "changed", snapshotId: SNAP, check: null },
      "Synthetic Summer Show",
    );
    expect(changed.summary).toBe("A newer version of “Synthetic Summer Show” is in the library.");
    expect(changed.details[0]).toContain("(abababab)");
    for (const kind of ["not_loadable", "show_deleted"] as const) {
      const b = libraryBanner("fr", { kind, snapshotId: SNAP, check: null }, "Synthetic");
      expect(b.summary).toContain("Synthetic");
      expect(b.details.length).toBeGreaterThan(0);
    }
  });

  it("counts the asset problems in the summary", () => {
    expect(assetBanner("en", [])).toBeNull();
    const one = assetBanner("en", [{ hash: "c".repeat(64), code: "missing" }]);
    expect(one?.summary).toBe("1 file of this show cannot be shown.");
    expect(one?.details).toHaveLength(2);
    const three = assetBanner(
      "de",
      ["c", "d", "e"].map((h) => ({ hash: h.repeat(64), code: "damaged" as const })),
    );
    expect(three?.summary).toBe("3 Dateien dieser Show können nicht angezeigt werden.");
    expect(three?.details).toHaveLength(4);
  });
});

describe("member view (M3.9b)", () => {
  const rao = { id: "m1", name: "Synthetic Rao", layerId: "cd".repeat(32) };

  it("names whose view is shown in the status line and the toolbar", () => {
    expect(statusText("en", state({ member: rao }))).toContain("as Synthetic Rao");
    expect(viewAsText("en", state({ member: rao }))).toBe("View: Synthetic Rao");
    expect(viewAsText("en", state())).toBe("View: band");
    expect(viewAsText("de", null)).toBe("Ansicht: Band");
  });

  it("asks before switching a running show to another member's view", () => {
    expect(openChoice(state(), "sh1", null)).toEqual({ kind: "confirmSame", phase: "live" });
    expect(openChoice(state(), "sh1", "m1").kind).toBe("confirmOther");
    expect(openChoice(state({ member: rao }), "sh1", "m1").kind).toBe("confirmSame");
    expect(openChoice(state({ member: rao }), "sh1", null).kind).toBe("confirmOther");
  });

  it("explains why the member's view is not shown, also for unknown codes", () => {
    for (const locale of LOCALES) {
      for (const code of ["personal_layer_invalid", "member_deleted", "weird"]) {
        const text = memberRecoveryText(locale, { code, snapshotId: SNAP, message: "m" });
        expect(text, `${locale} ${code}`).not.toMatch(/\{\w+\}|tp\./);
      }
    }
    expect(memberRecoveryText("en", { code: "weird", snapshotId: SNAP, message: "m" })).toContain(
      "(weird)",
    );
  });

  it("reports a changed member view only while the show itself is current", () => {
    const base = { snapshotId: SNAP, check: null, assetProblems: [] };
    expect(personalNotice({ ...base, library: "current" })).toBeNull();
    expect(personalNotice({ ...base, library: "current", personal: "current" })).toBeNull();
    expect(personalNotice({ ...base, library: "changed", personal: "changed" })).toBeNull();
    expect(
      personalNotice({ ...base, snapshotId: null, library: "current", personal: "changed" }),
    ).toBeNull();
    for (const kind of ["changed", "member_deleted", "not_loadable"] as const) {
      const n = personalNotice({ ...base, library: "current", personal: kind });
      expect(n).toEqual({ kind, snapshotId: SNAP });
      for (const locale of LOCALES) {
        const text = personalBanner(locale, { kind, snapshotId: SNAP }, "Synthetic Rao").summary;
        expect(text).toContain("Synthetic Rao");
        expect(text).not.toMatch(/\{\w+\}|tp\./);
      }
    }
  });
});
