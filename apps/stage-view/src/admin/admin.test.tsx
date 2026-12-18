import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { LOCALES, type Locale } from "../i18n.js";
import type { ClientState } from "../live/client.js";
import type { LoopbackState, ShowSummary } from "../live/protocol.js";
import type { Phase } from "../model.js";
import {
  GOLDEN_ID,
  SESSION,
  clientRig,
  golden,
  goldenView,
  liveState,
  testId,
} from "../live/testkit.js";
import {
  NAV_ACTIONS,
  adminAction,
  availability,
  gotoAction,
  outcomeText,
  positionInfo,
  startSetAction,
  type AdminActionKind,
} from "./actions.js";
import { AdminView, type ShowList } from "./AdminView.js";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

const cs = (state: LoopbackState | null, over: Partial<ClientState> = {}): ClientState => ({
  connection: "connected",
  stale: false,
  welcome: null,
  state,
  snapshot: golden,
  snapshotId: GOLDEN_ID,
  inFlight: null,
  lastOutcome: null,
  ...over,
});

const inPhase = (phase: Phase, blackout = false) =>
  liveState({ phase, blackout, view: goldenView(0, 0, 1, { phase, blackout }) });

describe("admin action → exact command JSON", () => {
  const head = (rev: number, id: number) =>
    `{"v":1,"type":"command","command_id":"${testId(id)}","session_id":"${SESSION}","expected_revision":${rev},`;
  const cases: [string, ReturnType<typeof adminAction>, string][] = [
    ["start", adminAction("start"), '"action":"next_page"}'],
    ["next_page", adminAction("next_page"), '"action":"next_page"}'],
    ["prev_page", adminAction("prev_page"), '"action":"prev_page"}'],
    ["next_song", adminAction("next_song"), '"action":"next_song"}'],
    ["prev_song", adminAction("prev_song"), '"action":"prev_song"}'],
    ["pause", adminAction("pause"), '"action":"pause"}'],
    ["resume", adminAction("resume"), '"action":"resume"}'],
    ["blackout_on", adminAction("blackout_on"), '"action":"blackout","args":{"on":true}}'],
    ["blackout_off", adminAction("blackout_off"), '"action":"blackout","args":{"on":false}}'],
    ["end_show", adminAction("end_show"), '"action":"end_show"}'],
    [
      "goto",
      gotoAction(1, golden.sets[1]?.entries[2]?.entry_id ?? "?", 2),
      `"action":"goto","args":{"set_index":1,"entry_id":"${golden.sets[1]?.entries[2]?.entry_id}","page":2}}`,
    ],
    [
      "goto empty set",
      gotoAction(2, null, 1),
      '"action":"goto","args":{"set_index":2,"entry_id":null,"page":1}}',
    ],
    ["start_set", startSetAction(2), '"action":"start_set","args":{"set_index":2}}'],
  ];
  for (const [name, action, tail] of cases) {
    it(name, () => {
      const r = clientRig("admin");
      r.client.start();
      const ws = r.connect(liveState({ revision: 41 }));
      expect(r.client.sendCommand(action)).toBe("sent");
      expect(ws.sent.at(-1)).toBe(head(41, 2) + tail);
      r.client.stop();
    });
  }

  it("covers every navigation button", () => {
    const kinds: AdminActionKind[] = [...NAV_ACTIONS, "end_show"];
    expect(new Set(kinds).size).toBe(10);
  });
});

describe("availability (disabled states)", () => {
  const phases: Phase[] = ["idle", "prepared", "live", "paused", "ended"];

  it("load show only in idle and ended", () => {
    const allowed = phases.filter((p) => availability(cs(inPhase(p))).loadShow);
    expect(allowed).toEqual(["idle", "ended"]);
  });

  it("follows the cs-live transition table", () => {
    const enabled = (p: Phase, blackout = false) => {
      const a = availability(cs(inPhase(p, blackout)));
      return [
        ...Object.entries(a.actions)
          .filter(([, on]) => on)
          .map(([k]) => k),
        ...(a.goto ? ["goto"] : []),
      ].sort();
    };
    expect(enabled("idle")).toEqual([]);
    expect(enabled("prepared")).toEqual(["goto", "start"]);
    expect(enabled("live")).toEqual(
      [
        "blackout_on",
        "end_show",
        "goto",
        "next_page",
        "next_song",
        "pause",
        "prev_page",
        "prev_song",
      ].sort(),
    );
    expect(enabled("paused")).toEqual(["blackout_on", "end_show", "goto", "resume"].sort());
    expect(enabled("live", true)).toEqual(
      [
        "blackout_off",
        "end_show",
        "next_page",
        "next_song",
        "pause",
        "prev_page",
        "prev_song",
      ].sort(),
    );
    expect(enabled("ended")).toEqual([]);
  });

  it("everything is disabled while disconnected or a request is in flight", () => {
    for (const over of [
      { connection: "disconnected" as const, stale: true },
      { inFlight: { kind: "command" as const, id: "x", action: "next_page" as const } },
    ]) {
      for (const p of phases) {
        const a = availability(cs(inPhase(p), over));
        expect(a.ready).toBe(false);
        expect(a.loadShow).toBe(false);
        expect(a.goto).toBe(false);
        expect(Object.values(a.actions).some(Boolean)).toBe(false);
      }
    }
  });
});

describe("AdminView markup", () => {
  const shows: ShowSummary[] = [
    { id: "show-a", name: "Show 1 Zarn", set_count: 3 },
    { id: "show-b", name: "Show 2 Palundro", set_count: 2 },
  ];
  const render = (c: ClientState, list: ShowList = shows, locale: Locale = "en") =>
    renderToStaticMarkup(
      <AdminView
        locale={locale}
        cs={c}
        shows={list}
        onLoadShow={() => undefined}
        onAction={() => undefined}
        onRefreshShows={() => undefined}
      />,
    );
  const button = (html: string, action: string) =>
    [...html.matchAll(new RegExp(`<button[^>]*data-action="${action}"[^>]*>`, "g"))].map(
      (m) => m[0],
    );

  it("load buttons are enabled in idle and disabled while live", () => {
    const idle = render(cs(liveState({ phase: "idle", view: null, snapshot_id: null })));
    expect(button(idle, "load_show")).toHaveLength(2);
    expect(button(idle, "load_show").every((b) => !b.includes("disabled"))).toBe(true);

    const live = render(cs(inPhase("live")));
    expect(button(live, "load_show").every((b) => b.includes("disabled"))).toBe(true);
    expect(live).toContain("A show can only be loaded before it starts or after it ended.");
    expect(button(live, "next_page")[0]).not.toContain("disabled");
    expect(button(live, "start")[0]).toContain("disabled");
  });

  it("shows status: phase, revision, position, blackout, foot switch, recovery", () => {
    const state = liveState({
      revision: 42,
      view: goldenView(1, 1, 3, { revision: 42 }),
      foot_switch: { attached: true },
      recovery: { snapshot_id: null, reason: "snapshot file missing" },
    });
    const html = render(cs(state));
    expect(html).toContain('data-field="phase">live<');
    expect(html).toContain('data-field="revision">42<');
    expect(html).toContain('data-field="set">Set 2 (2/3)<');
    expect(html).toContain('data-field="song">Synthetic Song 7 (PDF) (2/7)<');
    expect(html).toContain('data-field="page">3 / 5<');
    expect(html).toContain('data-field="blackout">no<');
    expect(html).toContain("attached (browser pedal keys ignored)");
    expect(html).toContain("snapshot file missing");
    expect(html).toContain('data-connection="connected"');
  });

  it("end show needs a confirmation step (first button only opens it)", () => {
    const html = render(cs(inPhase("live")));
    expect(button(html, "end_show")).toHaveLength(1);
    expect(button(html, "end_show_confirm")).toHaveLength(0);
    expect(html).not.toContain("Really end the show?");
  });

  it("goto offers sets, songs and pages from the snapshot; no editing controls", () => {
    const html = render(cs(inPhase("live")));
    expect(html).toContain("1 · Set 1");
    expect(html).toContain("3 · Zugabe");
    expect(html).toContain("1 · Synthetic Song 1 (many pages)");
    expect(html).toContain("12 / 12");
    expect(html).not.toMatch(/<input|<textarea|contenteditable/i);
  });

  it("goto preselects the current position", () => {
    const html = render(cs(liveState({ view: goldenView(1, 1, 3) })));
    expect(html).toMatch(/<option value="1" selected="">2 · Set 2<\/option>/);
    expect(html).toMatch(/<option value="1" selected="">2 · Synthetic Song 7 \(PDF\)<\/option>/);
    expect(html).toMatch(/<option value="3" selected="">3 \/ 5<\/option>/);
  });

  it("is German with locale de", () => {
    const html = render(cs(inPhase("paused")), "error", "de");
    expect(html).toContain("Centerstage – lokale Bedienung");
    expect(html).toContain("Fortsetzen");
    expect(html).toContain("Die Showliste konnte nicht gelesen werden.");
  });

  it("is French, Italian and Spanish with locale fr, it, es", () => {
    for (const [locale, title, resume, failed] of [
      ["fr", "Centerstage – commande locale", "Reprendre", "Impossible de lire la liste"],
      ["it", "Centerstage – comando locale", "Riprendi", "Impossibile leggere l’elenco"],
      ["es", "Centerstage – control local", "Reanudar", "No se ha podido leer la lista"],
    ] as const) {
      const html = render(cs(inPhase("paused")), "error", locale);
      expect(html, locale).toContain(title);
      expect(html, locale).toContain(resume);
      expect(html, locale).toContain(failed);
    }
  });

  it("position info without a matching snapshot has no title", () => {
    const p = positionInfo(cs(inPhase("live"), { snapshot: null, snapshotId: null }));
    expect(p?.songTitle).toBe("");
    expect(p?.page).toBe(1);
  });
});

describe("outcome texts", () => {
  it("explain rejections and errors in plain words (all five locales)", () => {
    for (const locale of LOCALES) {
      const texts = [
        outcomeText(locale, {
          kind: "result",
          action: "next_page",
          status: "rejected",
          reason: "boundary",
          revision: 1,
        }),
        outcomeText(locale, {
          kind: "result",
          action: "next_page",
          status: "rejected",
          reason: "stale",
          revision: 1,
        }),
        outcomeText(locale, {
          kind: "result",
          action: "goto",
          status: "rejected",
          reason: "session_mismatch",
          revision: 1,
        }),
        outcomeText(locale, {
          kind: "result",
          action: "goto",
          status: "rejected",
          reason: "invalid",
          revision: 1,
        }),
        outcomeText(locale, { kind: "load_result", ok: false, error: "show is live" }),
        outcomeText(locale, { kind: "error", code: "busy", message: "" }),
        outcomeText(locale, { kind: "error", code: "internal", message: "disk" }),
        outcomeText(locale, { kind: "dropped", request: "command" }),
        outcomeText(locale, { kind: "timeout", request: "load_show" }),
      ];
      expect(texts.every((x) => x.tone === "warn")).toBe(true);
      for (const x of texts) expect(x.text).not.toMatch(/[{}]|reason\.|_/);
      expect(new Set(texts.map((x) => x.text)).size).toBe(texts.length);
    }
    expect(
      outcomeText("en", {
        kind: "result",
        action: "next_page",
        status: "rejected",
        reason: "boundary",
        revision: 1,
      }).text,
    ).toBe("Not possible: already at the start or end of the show. Nothing changed.");
    expect(
      outcomeText("en", {
        kind: "result",
        action: "next_page",
        status: "accepted",
        reason: null,
        revision: 2,
      }),
    ).toEqual({ text: "Done: Next page.", tone: "ok" });
    expect(outcomeText("de", { kind: "load_result", ok: false, error: "x" }).text).toBe(
      "Show konnte nicht geladen werden: x",
    );
  });
});
