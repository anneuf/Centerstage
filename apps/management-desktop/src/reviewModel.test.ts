// "Review changes" texts (M4.6): status line, titles, fields, values, removal rows, notices.
import { describe, expect, it } from "vitest";
import { LOCALES, MESSAGES, t, type MessageKey } from "./i18n.js";
import { counts, item, removal, version } from "./reviewFixtures.js";
import {
  authorText,
  createSyncQueue,
  decideRemovals,
  decideVersion,
  fieldText,
  itemName,
  itemTitle,
  needsReview,
  removalRows,
  removalText,
  resolveErrorNotice,
  resolvedNotice,
  reviewStatusText,
  valueText,
  versionsText,
} from "./reviewModel.js";
import { syncStatusText } from "./sharingModel.js";

describe("status line", () => {
  it("says what differs, per type, singular and plural (ADR-0019 §4.3)", () => {
    expect(versionsText("en", counts({ recordsWithVersions: 2 }, { songs: 2 }))).toBe(
      "2 songs have different versions",
    );
    expect(versionsText("en", counts({ recordsWithVersions: 1 }, { sets: 1 }))).toBe(
      "1 set has different versions",
    );
    expect(versionsText("en", counts({ recordsWithVersions: 3 }, { songs: 2, pages: 1 }))).toBe(
      "3 items have different versions",
    );
    expect(versionsText("de", counts({ recordsWithVersions: 1 }, { shows: 1 }))).toBe(
      "1 Show hat verschiedene Versionen",
    );
    expect(versionsText("en", counts())).toBeNull();
  });

  it("adds the stopped removals and needs a review for either", () => {
    const c = counts({ recordsWithVersions: 1, removalsWaiting: true }, { songs: 1 });
    expect(reviewStatusText("en", c)).toBe(
      "1 song has different versions · Many removals from the band wait for your decision",
    );
    expect(needsReview(c)).toBe(true);
    expect(needsReview(counts({ removalsWaiting: true }))).toBe(true);
    expect(needsReview(counts({ removalsDecided: true }))).toBe(false);
    expect(reviewStatusText("en", counts())).toBeNull();
  });

  it("is the text of the needs_review state, in every language", () => {
    const status = {
      state: "needs_review" as const,
      reason: null,
      lastSyncMs: null,
      pendingChanges: 0,
      hostName: "band-host.example",
      review: counts({ recordsWithVersions: 2 }, { songs: 2 }),
    };
    for (const l of LOCALES) {
      const r = syncStatusText(l, status, null);
      expect(r.kind).toBe("warn");
      expect(r.text).toContain("2");
    }
  });
});

describe("items", () => {
  it("names an item the way the musician knows it", () => {
    expect(itemTitle("en", item())).toBe("Synthetic Song One");
    expect(
      itemTitle(
        "en",
        item({
          recordType: "page",
          name: "Synthetic Song One",
          songTitle: "Synthetic Song One",
          arrangementName: "Live",
          pageNumber: 2,
        }),
      ),
    ).toBe("Synthetic Song One · Live · page 2");
    expect(
      itemTitle(
        "en",
        item({
          recordType: "arrangement",
          name: "Live",
          songTitle: "Synthetic Song One",
          arrangementName: "Live",
        }),
      ),
    ).toBe("Synthetic Song One · Live");
    expect(itemTitle("en", item({ name: "", recordType: "set" }))).toBe("Set");
    expect(itemName("en", item())).toBe("Synthetic Song One");
  });

  it("shows known fields by name, others by path, and none as the whole item", () => {
    expect(fieldText("en", "bpm")).toBe("tempo");
    expect(fieldText("de", "time_signature")).toBe("Taktart");
    expect(fieldText("en", "key/tonic")).toBe("key");
    expect(fieldText("en", "extra/capo")).toBe("extra › capo");
    expect(fieldText("en", "")).toBe("the whole item");
  });

  it("shows values briefly", () => {
    expect(valueText("en", null)).toBe("(removed)");
    expect(valueText("en", "")).toBe("(empty)");
    expect(valueText("en", 120)).toBe("120");
    expect(valueText("en", ["a", "b"])).toBe("a, b");
    expect(
      valueText(
        "en",
        Array.from({ length: 9 }, (_, i) => i),
      ),
    ).toBe("9 entries");
    expect(valueText("en", { tonic: "A" })).toBe('{"tonic":"A"}');
    expect(valueText("en", { id: "x" }, true)).toBe("(kept, with its changes)");
    expect(valueText("en", "x".repeat(400)).length).toBe(301);
  });

  it("says who made a version and when, or that it is unknown", () => {
    const at = Date.UTC(2026, 11, 17, 10, 42);
    expect(authorText("en", "Alex", at)).toContain("Alex, ");
    expect(authorText("en", "Alex", null)).toBe("Alex");
    expect(authorText("en", null, null)).toBe("Author unknown");
    expect(version().by).toBe("Alex");
  });
});

describe("removals", () => {
  it("lists who removed what with counts", () => {
    const r = removal();
    expect(removalRows("en", r)).toEqual([
      { type: "songs", label: "Songs", text: "3 of 6" },
      { type: "sets", label: "Sets", text: "1 of 2" },
    ]);
    expect(removalText("en", r)).toContain("Sam removed 4 items from the band on ");
  });
});

describe("notices", () => {
  it("confirms a decision, names the copy, and reports one decided before", () => {
    const i = item();
    const done = { alreadyResolved: false, copy: null, undo: null };
    expect(resolvedNotice("en", i, "keep_mine", done)).toEqual({
      kind: "success",
      lines: ["Kept your version of “Synthetic Song One”."],
    });
    const both = { ...done, copy: { recordType: "song", recordId: "c", name: "Copy One" } };
    expect(resolvedNotice("en", i, "keep_both", both).lines[0]).toBe(
      "Kept both versions of “Synthetic Song One”. The copy is called “Copy One”.",
    );
    expect(resolvedNotice("en", i, "keep_mine", { ...done, alreadyResolved: true }).kind).toBe(
      "info",
    );
  });

  it("has its own text for a choice that is in use, gone or refused", () => {
    const err = (code: string) => ({ code, message: "technical detail" }) as never;
    for (const code of ["in_use", "not_found", "refused", "failed"]) {
      const n = resolveErrorNotice("en", err(code), "Synthetic Song One");
      expect(n.kind).toBe("error");
      expect(n.lines.join(" ")).not.toContain("technical detail");
    }
    expect(resolveErrorNotice("en", err("in_use"), "x").lines[0]).toContain("set or a show");
    expect(resolveErrorNotice("en", err("not_found"), "Song").lines[0]).toContain("“Song”");
  });
});

describe("texts", () => {
  it("every review text exists in every language with the same placeholders", () => {
    const keys = Object.keys(MESSAGES.en).filter((k) => k.includes("review")) as MessageKey[];
    expect(keys.length).toBeGreaterThan(60);
    const holders = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort().join();
    for (const l of LOCALES) {
      for (const k of keys) {
        expect(MESSAGES[l][k], `${l} ${k}`).toBeTruthy();
        expect(holders(MESSAGES[l][k]), `${l} ${k}`).toBe(holders(MESSAGES.en[k]));
      }
    }
    expect(t("en", "review.open")).toBe("Review changes");
  });
});

describe("decisions", () => {
  const api = (over: Record<string, unknown>) => over as never;
  const done = { alreadyResolved: false, copy: null, undo: null };

  it("passes the choice and a trimmed copy name, only for keep both", async () => {
    const calls: unknown[][] = [];
    const a = api({
      resolveVersions: (...args: unknown[]) => {
        calls.push(args);
        return Promise.resolve(done);
      },
    });
    const both = await decideVersion(a, "en", "b1", item(), "keep_both", "  Copy  ");
    expect(both.changed).toBe(true);
    await decideVersion(a, "en", "b1", item(), "keep_mine", "ignored");
    await decideVersion(a, "en", "b1", item(), "keep_both", "   ");
    expect(calls.map((c) => c[3])).toEqual(["Copy", null, null]);
  });

  it("turns a refusal or an already decided item into a notice without a change", async () => {
    const refused = api({
      resolveVersions: () => Promise.reject({ code: "in_use", message: "m" }),
    });
    const d = await decideVersion(refused, "en", "b1", item(), "keep_theirs", "");
    expect(d.changed).toBe(false);
    expect(d.notice.kind).toBe("error");
    const again = api({
      resolveVersions: () => Promise.resolve({ ...done, alreadyResolved: true }),
    });
    const e = await decideVersion(again, "en", "b1", item(), "keep_mine", "");
    expect(e).toMatchObject({ changed: false, notice: { kind: "info" } });
  });

  it("records a removal decision, and says when the stop is gone", async () => {
    const asked: unknown[][] = [];
    const ok = api({
      resolveRemovals: (...a: unknown[]) => {
        asked.push(a);
        return Promise.resolve(true);
      },
    });
    const r = await decideRemovals(ok, "en", "b1", removal(), "accept", "Band");
    expect(r).toMatchObject({ changed: true, notice: { kind: "success" } });
    expect(asked).toEqual([["b1", "stop-1", "accept"]]);
    const gone = api({ resolveRemovals: () => Promise.resolve(false) });
    const g = await decideRemovals(gone, "en", "b1", removal(), "restore", "Band");
    expect(g).toMatchObject({ changed: false, notice: { kind: "info" } });
    const bad = api({ resolveRemovals: () => Promise.reject(new Error("x")) });
    expect((await decideRemovals(bad, "en", "b1", removal(), "restore", "Band")).changed).toBe(
      false,
    );
  });
});

describe("sync queue", () => {
  it("runs once, merges requests made meanwhile into one more run, then reports done", async () => {
    let runs = 0;
    let release: () => void = () => undefined;
    const states: boolean[] = [];
    let done = 0;
    const request = createSyncQueue(
      () => {
        runs += 1;
        return new Promise<void>((r) => {
          release = r;
        });
      },
      (s) => states.push(s),
      () => (done += 1),
    );
    request();
    request();
    request();
    expect(runs).toBe(1);
    release();
    await new Promise((r) => setTimeout(r, 0));
    expect(runs).toBe(2);
    release();
    await new Promise((r) => setTimeout(r, 0));
    expect(runs).toBe(2);
    expect(states).toEqual([true, false]);
    expect(done).toBe(1);
    // A failing synchronization does not stop the queue.
    const failing = createSyncQueue(
      () => Promise.reject(new Error("offline")),
      () => undefined,
      () => (done += 1),
    );
    failing();
    await new Promise((r) => setTimeout(r, 0));
    expect(done).toBe(2);
  });
});
