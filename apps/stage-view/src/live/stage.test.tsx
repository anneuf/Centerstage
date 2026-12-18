import { afterEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { fixedClock } from "../clock.js";
import { REGIONS, STALE_MARKER } from "../StageView.js";
import type { ClientState } from "./client.js";
import { LiveStage } from "./LiveStage.js";
import type { Action, LoopbackState } from "./protocol.js";
import { attachLivePedal, liveModel, pedalAction } from "./stage.js";
import { GOLDEN_ID, clientRig, golden, goldenView, liveState, testId } from "./testkit.js";

afterEach(() => vi.useRealTimers());

const baseState: ClientState = {
  connection: "connected",
  stale: false,
  welcome: null,
  state: liveState({ view: goldenView(0, 2, 2) }),
  snapshot: golden,
  snapshotId: GOLDEN_ID,
  inFlight: null,
  lastOutcome: null,
};

function pedalRig(state: LoopbackState) {
  vi.useFakeTimers();
  let t = 0;
  const target = new EventTarget();
  const sent: Action[] = [];
  const client = {
    getState: () => ({ ...baseState, state }),
    sendPedal: (a: Action) => {
      sent.push(a);
      return "sent" as const;
    },
  };
  const detach = attachLivePedal(target, client, { now: () => t });
  const key = (type: "keydown" | "keyup", k: string) =>
    target.dispatchEvent(Object.assign(new Event(type), { key: k, repeat: false }));
  const press = (k: string, ms: number) => {
    key("keydown", k);
    t += ms;
    vi.advanceTimersByTime(ms);
    key("keyup", k);
    t += 100;
    vi.advanceTimersByTime(100);
  };
  return { sent, press, detach };
}

describe("pedal keys in live mode", () => {
  it("map the four gestures to cs-live actions", () => {
    const s = liveState();
    expect(pedalAction(s, "next_page")).toEqual({ action: "next_page" });
    expect(pedalAction(s, "prev_page")).toEqual({ action: "prev_page" });
    expect(pedalAction(s, "next_song")).toEqual({ action: "next_song" });
    expect(pedalAction(s, "prev_song")).toEqual({ action: "prev_song" });
    expect(pedalAction(null, "next_page")).toBeNull();
  });

  it("send commands: short press = page, long press = song", () => {
    const r = pedalRig(liveState());
    r.press("PageDown", 80);
    r.press("PageUp", 80);
    r.press("PageDown", 700);
    r.press("ArrowLeft", 700);
    expect(r.sent).toEqual([
      { action: "next_page" },
      { action: "prev_page" },
      { action: "next_song" },
      { action: "prev_song" },
    ]);
    r.detach();
  });

  it("are ignored while the stage server reads the foot switch itself (no double count)", () => {
    const r = pedalRig(liveState({ foot_switch: { attached: true } }));
    r.press("PageDown", 80);
    r.press("PageUp", 80);
    r.press("PageDown", 700);
    expect(r.sent).toEqual([]);
    r.detach();
  });

  it("no other key does anything (no editing, no hidden controls)", () => {
    const r = pedalRig(liveState());
    for (const k of ["p", "P", "b", "B", "Enter", " ", "Escape", "Delete", "Backspace", "e"]) {
      r.press(k, 80);
      r.press(k, 900);
    }
    expect(r.sent).toEqual([]);
    r.detach();
  });
});

describe("pedal keys through a real LiveClient", () => {
  function rig(state = liveState({ revision: 4 })) {
    vi.useFakeTimers();
    let t = 0;
    const r = clientRig();
    r.client.start();
    const ws = r.connect(state);
    const target = new EventTarget();
    const detach = attachLivePedal(target, r.client, { now: () => t });
    const tap = (k: string) => {
      for (const type of ["keydown", "keyup"]) {
        target.dispatchEvent(Object.assign(new Event(type), { key: k, repeat: false }));
        t += 40;
        vi.advanceTimersByTime(40);
      }
      t += 60; // past the 50 ms debounce of the same key
      vi.advanceTimersByTime(60);
    };
    const commands = () => ws.messages.filter((m) => m.type === "command");
    return { r, ws, tap, commands, detach };
  }

  it("a fast second press is kept and sent after the first command's state", () => {
    const { r, ws, tap, commands, detach } = rig();
    tap("PageDown");
    tap("PageDown"); // about 100 ms later, first command still in flight
    tap("PageDown"); // slot full: dropped
    expect(commands()).toHaveLength(1);
    ws.receive({ type: "result", command_id: testId(2), status: "accepted", revision: 5 });
    ws.receive({ type: "state", ...liveState({ revision: 5 }) });
    ws.receive({ type: "result", command_id: testId(3), status: "accepted", revision: 6 });
    ws.receive({ type: "state", ...liveState({ revision: 6 }) });
    expect(commands().map((m) => [m.action, m.expected_revision])).toEqual([
      ["next_page", 4],
      ["next_page", 5],
    ]);
    detach();
    r.client.stop();
  });

  it("sends and keeps nothing while the server reads the foot switch", () => {
    const { r, tap, commands, detach } = rig(liveState({ foot_switch: { attached: true } }));
    tap("PageDown");
    tap("PageDown");
    expect(commands()).toHaveLength(0);
    expect(r.client.pendingPedal()).toBeNull();
    detach();
    r.client.stop();
  });
});

describe("live performance view", () => {
  const render = (cs: ClientState) =>
    renderToStaticMarkup(
      <LiveStage
        client={{ getState: () => cs, subscribe: () => () => undefined }}
        clock={fixedClock(21, 34, 56)}
        viewport={{ width: 1920, height: 1080 }}
      />,
    );

  it("renders the server position and has no controls or editable content", () => {
    const html = render(baseState);
    expect(html).toMatch(/<div class="cs-page-label" style="[^"]*">2\/4<\/div>/);
    expect(html).toContain("cs-entry-current");
    expect(html).toContain(">Vindoro</div>");
    for (const forbidden of [
      "<button",
      "<input",
      "<select",
      "<textarea",
      "<a ",
      "<form",
      "contenteditable",
      "tabindex",
    ]) {
      expect(html.toLowerCase()).not.toContain(forbidden);
    }
    expect(html).not.toContain("cs-stale-marker");
  });

  it("keeps the last content with the stale marker while disconnected", () => {
    const html = render({ ...baseState, connection: "disconnected", stale: true });
    expect(html).toMatch(/<div class="cs-page-label" style="[^"]*">2\/4<\/div>/);
    expect(html).toContain('data-stale="true"');
    // Band locale de; the marker sits in the clock box, outside the main (lyrics) area.
    expect(html).toMatch(
      new RegExp(
        `class="cs-stale-marker" style="position:absolute;left:${STALE_MARKER.x}px;top:${STALE_MARKER.y}px;`,
      ),
    );
    expect(html).toMatch(/cs-stale-marker"[^>]*>OFFLINE</);
    expect(STALE_MARKER.x).toBeGreaterThanOrEqual(REGIONS.main.x + REGIONS.main.w + 4);
    expect(STALE_MARKER.y).toBeGreaterThanOrEqual(REGIONS.clock.y);
  });

  it("is black without a show or before the snapshot arrived (marker still shown when stale)", () => {
    const idle = render({ ...baseState, state: liveState({ view: null, phase: "idle" }) });
    expect(idle).not.toContain("cs-region");
    const loading = render({ ...baseState, snapshot: null, snapshotId: null });
    expect(loading).not.toContain("cs-region");
    expect(liveModel({ ...baseState, snapshotId: "c".repeat(64) })).toBeNull();
    const offline = render({ ...baseState, state: null, stale: true, connection: "connecting" });
    expect(offline).not.toContain("cs-region");
    expect(offline).toContain("cs-stale-marker");
  });
});
