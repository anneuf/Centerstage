import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PageDocument } from "@cs/contracts";
import { AUTOSAVE_DELAY_MS, DraftSaver } from "./draftSaver.js";
import type { DraftSaved } from "./ipc.js";
import { initialSaveState, type SaveState } from "./pageModel.js";
import { doc, line, lyrics, saved } from "./pageFixtures.js";

const text = (s: string): PageDocument => doc(lyrics(line(s)));

/** A fake `saveDraft`: records documents, answers when told to. */
function fakeBackend() {
  const sent: string[] = [];
  const pending: { resolve: (r: DraftSaved) => void; reject: (e: unknown) => void }[] = [];
  let mode: "auto" | "manual" | "fail" = "auto";
  const save = (d: PageDocument) => {
    const first = d.blocks[0];
    sent.push(first?.type === "lyrics" ? (first.lines[0]?.spans[0]?.text ?? "") : "");
    if (mode === "fail") return Promise.reject({ code: "failed", message: "disk full" });
    if (mode === "auto") return Promise.resolve(saved({ savedAtMs: 1000 + sent.length }));
    return new Promise<DraftSaved>((resolve, reject) => pending.push({ resolve, reject }));
  };
  return {
    sent,
    pending,
    save,
    setMode: (m: typeof mode) => (mode = m),
  };
}

function setup(backend = fakeBackend()) {
  const states: SaveState[] = [];
  const savedDocs: string[] = [];
  const saver = new DraftSaver({
    save: backend.save,
    onState: (s) => states.push(s),
    onSaved: (_r, d) => savedDocs.push(JSON.stringify(d)),
    initial: initialSaveState(null),
    initialDoc: text("start"),
  });
  return { saver, states, savedDocs, backend };
}

/** Lets resolved promises run (fake timers do not advance microtasks by themselves). */
async function settle() {
  for (let i = 0; i < 10; i++) await Promise.resolve();
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("DraftSaver", () => {
  it("saves 500 ms after typing stops, once for a burst of edits", async () => {
    const { saver, backend, states } = setup();
    saver.edit(text("a"));
    vi.advanceTimersByTime(300);
    saver.edit(text("ab"));
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS - 1);
    expect(backend.sent).toEqual([]);
    expect(saver.dirty).toBe(true);
    expect(states.at(-1)?.status).toBe("pending");
    vi.advanceTimersByTime(1);
    await settle();
    expect(backend.sent).toEqual(["ab"]);
    expect(saver.dirty).toBe(false);
    expect(states.at(-1)?.status).toBe("saved");
    expect(saver.current.hasDraft).toBe(true);
  });

  it("does not send a document that is already stored", async () => {
    const { saver, backend } = setup();
    saver.edit(text("start"));
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    await settle();
    expect(backend.sent).toEqual([]);
    expect(saver.dirty).toBe(false);
  });

  it("runs one save at a time and saves text typed meanwhile right after", async () => {
    const backend = fakeBackend();
    backend.setMode("manual");
    const { saver, savedDocs } = setup(backend);
    saver.edit(text("one"));
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    await settle();
    expect(backend.sent).toEqual(["one"]);
    saver.edit(text("two"));
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    await settle();
    // The second save waits for the first.
    expect(backend.sent).toEqual(["one"]);
    backend.pending.shift()?.resolve(saved());
    await settle();
    expect(backend.sent).toEqual(["one", "two"]);
    expect(saver.current.status).toBe("saving");
    backend.pending.shift()?.resolve(saved());
    await settle();
    expect(saver.current.status).toBe("saved");
    expect(savedDocs).toHaveLength(2);
  });

  it("keeps the text after a failed save and retries with a growing pause", async () => {
    const backend = fakeBackend();
    backend.setMode("fail");
    const { saver } = setup(backend);
    saver.edit(text("kept"));
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    await settle();
    expect(saver.current.status).toBe("failed");
    expect(saver.current.error?.message).toBe("disk full");
    expect(saver.dirty).toBe(true);
    vi.advanceTimersByTime(999);
    await settle();
    expect(backend.sent).toEqual(["kept"]);
    vi.advanceTimersByTime(1);
    await settle();
    expect(backend.sent).toEqual(["kept", "kept"]);
    expect(saver.current.failures).toBe(2);
    // Next pause: 2 s. The backend works again.
    backend.setMode("auto");
    vi.advanceTimersByTime(2000);
    await settle();
    expect(backend.sent).toEqual(["kept", "kept", "kept"]);
    expect(saver.current.status).toBe("saved");
    expect(saver.dirty).toBe(false);
  });

  it("retry() saves at once", async () => {
    const backend = fakeBackend();
    backend.setMode("fail");
    const { saver } = setup(backend);
    saver.edit(text("x"));
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    await settle();
    backend.setMode("auto");
    saver.retry();
    await settle();
    expect(backend.sent).toEqual(["x", "x"]);
    expect(saver.current.status).toBe("saved");
  });

  it("flush() saves pending text now and reports whether it is durable", async () => {
    const { saver, backend } = setup();
    saver.edit(text("now"));
    const ok = saver.flush();
    await settle();
    expect(await ok).toBe(true);
    expect(backend.sent).toEqual(["now"]);
    // Nothing pending: true at once.
    expect(await saver.flush()).toBe(true);
    backend.setMode("fail");
    saver.edit(text("lost?"));
    const bad = saver.flush();
    await settle();
    expect(await bad).toBe(false);
    expect(saver.dirty).toBe(true);
  });

  it("reset() drops pending text (discard, reload); dispose() still saves pending text", async () => {
    const { saver, backend } = setup();
    saver.edit(text("discarded"));
    saver.reset(text("library"), initialSaveState(null));
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    await settle();
    expect(backend.sent).toEqual([]);
    expect(saver.dirty).toBe(false);
    saver.edit(text("typed before closing"));
    saver.dispose();
    await settle();
    expect(backend.sent).toEqual(["typed before closing"]);
    // After dispose no more saves are scheduled.
    saver.edit(text("ignored"));
    vi.advanceTimersByTime(AUTOSAVE_DELAY_MS);
    await settle();
    expect(backend.sent).toEqual(["typed before closing"]);
  });
});
