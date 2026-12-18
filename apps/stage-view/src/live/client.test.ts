import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  BACKOFF_CAP_MS,
  IN_FLIGHT_TIMEOUT_MS,
  PING_INTERVAL_MS,
  SILENCE_TIMEOUT_MS,
  SNAPSHOT_RETRY_MS,
  backoffDelay,
  loopbackUrl,
} from "./client.js";
import { encodeClient, parseServer } from "./protocol.js";
import { liveModel } from "./stage.js";
import { uuidV4 } from "./uuid.js";
import {
  BAND,
  GOLDEN_ID,
  OTHER_ID,
  SESSION,
  clientRig,
  goldenView,
  idleState,
  liveState,
  testId,
} from "./testkit.js";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

/** Lets resolved fetch promises run. */
const flush = () => vi.advanceTimersByTimeAsync(0);

describe("protocol helpers", () => {
  it("encodes with the envelope first and parses only v1 server messages", () => {
    expect(encodeClient({ type: "resync" })).toBe('{"v":1,"type":"resync"}');
    expect(parseServer('{"v":1,"type":"pong","t":3,"server_time_ms":1}')).toEqual({
      v: 1,
      type: "pong",
      t: 3,
      server_time_ms: 1,
    });
    expect(parseServer('{"v":2,"type":"pong"}')).toBeNull();
    expect(parseServer('{"v":1,"type":"hello"}')).toBeNull();
    expect(parseServer("[1]")).toBeNull();
    expect(parseServer("not json")).toBeNull();
  });

  it("uuidV4 uses getRandomValues and sets version/variant bits", () => {
    const id = uuidV4((b) => b.fill(0xff));
    expect(id).toBe("ffffffff-ffff-4fff-bfff-ffffffffffff");
    expect(uuidV4()).toMatch(
      /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/,
    );
  });

  it("loopback URL is ws://<host>/ws of the page", () => {
    expect(loopbackUrl({ protocol: "http:", host: "127.0.0.1:8710" })).toBe(
      "ws://127.0.0.1:8710/ws",
    );
    expect(loopbackUrl({ protocol: "https:", host: "box:1" })).toBe("wss://box:1/ws");
  });
});

describe("hello sequence", () => {
  it("sends hello on open, pings only after welcome, is connected on the first state", () => {
    const r = clientRig("stage");
    r.client.start();
    r.client.start(); // idempotent
    expect(r.sockets).toHaveLength(1);
    expect(r.ws().url).toBe("ws://127.0.0.1:8710/ws");
    expect(r.client.getState().connection).toBe("connecting");

    r.ws().open();
    expect(r.ws().sent).toEqual([
      `{"v":1,"type":"hello","client_id":"${testId(1)}","protocol_versions":[1],"view":"stage"}`,
    ]);
    // Nothing but hello before welcome.
    vi.advanceTimersByTime(PING_INTERVAL_MS * 2);
    expect(r.ws().sent).toHaveLength(1);

    r.ws().receive({
      type: "welcome",
      server_version: "0.1.0",
      protocol: 1,
      band_id: BAND,
      display_name: "Stage",
    });
    expect(r.client.getState().welcome?.display_name).toBe("Stage");
    expect(r.client.getState().connection).toBe("connecting");
    vi.advanceTimersByTime(PING_INTERVAL_MS);
    expect(r.ws().sent[1]).toBe('{"v":1,"type":"ping","t":1}');

    r.ws().receive({ type: "state", ...idleState() });
    const s = r.client.getState();
    expect(s.connection).toBe("connected");
    expect(s.stale).toBe(false);
    expect(s.state?.phase).toBe("idle");
    r.client.stop();
  });

  it("admin clients say view admin", () => {
    const r = clientRig("admin");
    r.client.start();
    r.ws().open();
    expect(r.ws().messages[0]).toMatchObject({ type: "hello", view: "admin" });
    r.client.stop();
  });

  it("ignores garbage and messages of an old socket", () => {
    const r = clientRig();
    r.client.start();
    const first = r.connect();
    first.receiveRaw("garbage");
    first.receiveRaw('{"v":9,"type":"state"}');
    expect(r.client.getState().connection).toBe("connected");
    first.drop();
    vi.advanceTimersByTime(250);
    first.receive({ type: "state", ...liveState({ revision: 99 }) });
    expect(r.client.getState().state?.revision).toBe(1);
    r.client.stop();
  });
});

describe("state → render model and snapshot cache", () => {
  it("renders the golden show once its snapshot is fetched; idle is black", async () => {
    const r = clientRig();
    r.client.start();
    r.connect(liveState({ view: goldenView(1, 1, 3) }));
    expect(r.fetches).toEqual([GOLDEN_ID]);
    expect(liveModel(r.client.getState())).toBeNull(); // not fetched yet
    await flush();
    const m = liveModel(r.client.getState());
    expect(m?.title).toBe("Synthetic Song 7 (PDF)");
    expect(m?.setLabel).toBe("Set 2");
    expect(m?.pageLabel).toBe("3/5");
    expect(m?.locale).toBe("de");

    r.ws().receive({ type: "state", ...idleState({ revision: 2 }) });
    expect(liveModel(r.client.getState())).toBeNull();
    r.client.stop();
  });

  it("fetches each snapshot id once and never renders a view against another show", async () => {
    const r = clientRig();
    r.client.start();
    r.connect();
    await flush();
    r.ws().receive({ type: "state", ...liveState({ revision: 2, view: goldenView(0, 1, 1) }) });
    r.ws().receive({ type: "state", ...liveState({ revision: 3, view: goldenView(0, 2, 1) }) });
    expect(r.fetches).toEqual([GOLDEN_ID]);
    expect(liveModel(r.client.getState())?.title).toBe("Vindoro");

    r.ws().receive({ type: "state", ...liveState({ revision: 4, snapshot_id: OTHER_ID }) });
    expect(r.fetches).toEqual([GOLDEN_ID, OTHER_ID]);
    expect(liveModel(r.client.getState())).toBeNull();
    // Same new id again while fetching: no second request.
    r.ws().receive({ type: "state", ...liveState({ revision: 5, snapshot_id: OTHER_ID }) });
    expect(r.fetches).toHaveLength(2);
    await flush();
    expect(r.client.getState().snapshotId).toBe(OTHER_ID);

    // Back to the first show: served from the cache.
    r.ws().receive({ type: "state", ...liveState({ revision: 6 }) });
    expect(r.fetches).toHaveLength(2);
    expect(liveModel(r.client.getState())?.title).toBe("Synthetic Song 1 (many pages)");
    // Reconnect: the same id is not fetched again.
    r.ws().drop();
    vi.advanceTimersByTime(250);
    r.connect(liveState({ revision: 6 }));
    expect(r.fetches).toHaveLength(2);
    r.client.stop();
  });

  it("retries a failed snapshot fetch while the id is current", async () => {
    const r = clientRig();
    r.failFetch(true);
    r.client.start();
    r.connect();
    await flush();
    expect(r.fetches).toHaveLength(1);
    r.failFetch(false);
    await vi.advanceTimersByTimeAsync(SNAPSHOT_RETRY_MS);
    expect(r.fetches).toHaveLength(2);
    expect(liveModel(r.client.getState())).not.toBeNull();
    r.client.stop();
  });
});

describe("commands: one in flight", () => {
  it("sends the exact command JSON, refuses a second one locally, waits for the state", () => {
    const r = clientRig();
    r.client.start();
    const ws = r.connect(liveState({ revision: 7 }));
    const before = ws.sent.length;

    expect(r.client.sendCommand({ action: "next_page" })).toBe("sent");
    expect(ws.sent[before]).toBe(
      `{"v":1,"type":"command","command_id":"${testId(2)}","session_id":"${SESSION}","expected_revision":7,"action":"next_page"}`,
    );
    expect(r.client.getState().inFlight).toEqual({
      kind: "command",
      id: testId(2),
      action: "next_page",
    });
    expect(r.client.sendCommand({ action: "next_page" })).toBe("busy");
    expect(r.client.loadShow("x")).toBe("busy");
    expect(ws.sent).toHaveLength(before + 1);

    ws.receive({ type: "result", command_id: testId(2), status: "accepted", revision: 8 });
    expect(r.client.getState().lastOutcome).toMatchObject({
      kind: "result",
      action: "next_page",
      status: "accepted",
    });
    // Accepted with a new revision: still in flight until the state of revision 8.
    expect(r.client.sendCommand({ action: "next_page" })).toBe("busy");
    ws.receive({ type: "state", ...liveState({ revision: 8 }) });
    expect(r.client.getState().inFlight).toBeNull();

    expect(r.client.sendCommand({ action: "prev_song" })).toBe("sent");
    expect(ws.messages.at(-1)).toMatchObject({
      command_id: testId(3),
      expected_revision: 8,
      action: "prev_song",
    });
    r.client.stop();
  });

  it("a rejection, a duplicate or an error busy/internal ends the request", () => {
    const r = clientRig();
    r.client.start();
    const ws = r.connect(liveState({ revision: 3 }));
    r.client.sendCommand({ action: "next_page" });
    ws.receive({ type: "result", command_id: "someone-else", status: "accepted", revision: 4 });
    expect(r.client.getState().inFlight).not.toBeNull(); // not ours
    ws.receive({
      type: "result",
      command_id: testId(2),
      status: "rejected",
      reason: "boundary",
      revision: 3,
    });
    expect(r.client.getState().inFlight).toBeNull();
    expect(r.client.getState().lastOutcome).toMatchObject({
      status: "rejected",
      reason: "boundary",
    });

    r.client.sendCommand({ action: "pause" });
    ws.receive({ type: "result", command_id: testId(3), status: "duplicate", revision: 3 });
    expect(r.client.getState().inFlight).toBeNull();

    r.client.sendCommand({ action: "pause" });
    ws.receive({ type: "error", code: "internal", message: "disk full" });
    expect(r.client.getState().inFlight).toBeNull();
    expect(r.client.getState().lastOutcome).toMatchObject({ kind: "error", code: "internal" });

    r.client.loadShow("show-1");
    expect(ws.messages.at(-1)).toEqual({
      v: 1,
      type: "load_show",
      request_id: testId(5),
      show_id: "show-1",
    });
    ws.receive({ type: "load_result", request_id: testId(5), ok: false, error: "show is live" });
    expect(r.client.getState().inFlight).toBeNull();
    expect(r.client.getState().lastOutcome).toMatchObject({
      kind: "load_result",
      ok: false,
      error: "show is live",
    });
    r.client.stop();
  });

  it("drops the request after 5 s without an answer (never resent)", () => {
    const r = clientRig();
    r.client.start();
    const ws = r.connect();
    r.client.sendCommand({ action: "next_page" });
    const n = ws.sent.length;
    vi.advanceTimersByTime(IN_FLIGHT_TIMEOUT_MS);
    expect(r.client.getState().inFlight).toBeNull();
    expect(r.client.getState().lastOutcome).toMatchObject({ kind: "timeout", request: "command" });
    expect(ws.sent.filter((s) => s.includes('"command"'))).toHaveLength(1);
    expect(ws.sent.length).toBeGreaterThanOrEqual(n);
    r.client.stop();
  });

  it("offline: nothing is sent", () => {
    const r = clientRig();
    expect(r.client.sendCommand({ action: "next_page" })).toBe("offline");
    r.client.start();
    r.ws().open();
    expect(r.client.sendCommand({ action: "next_page" })).toBe("offline"); // no state yet
    expect(r.client.loadShow("s")).toBe("offline");
    expect(r.ws().sent).toHaveLength(1); // hello only
    r.client.stop();
  });

  it("drops the pending command on disconnect and never replays it", () => {
    const r = clientRig();
    r.client.start();
    const first = r.connect();
    r.client.sendCommand({ action: "next_page" });
    first.drop();
    const s = r.client.getState();
    expect(s.inFlight).toBeNull();
    expect(s.lastOutcome).toMatchObject({ kind: "dropped", request: "command" });
    expect(s.connection).toBe("disconnected");

    vi.advanceTimersByTime(250);
    const second = r.connect();
    vi.advanceTimersByTime(IN_FLIGHT_TIMEOUT_MS);
    expect(second.messages.map((m) => m.type)).toEqual(["hello", "ping"]);
    r.client.stop();
  });
});

describe("reconnect and staleness", () => {
  it("backoff 250 ms × 2ⁿ, cap 3 s, reset by a received state", () => {
    const r = clientRig("stage", 0);
    r.client.start();
    r.connect();
    r.ws().drop();
    const delays: number[] = [];
    for (let i = 0; i < 6; i++) {
      const count = r.sockets.length;
      let waited = 0;
      while (r.sockets.length === count && waited < 10_000) {
        vi.advanceTimersByTime(50);
        waited += 50;
      }
      delays.push(waited);
      r.ws().drop(); // attempt fails (no open)
    }
    expect(delays).toEqual([250, 500, 1000, 2000, 3000, 3000]);

    vi.advanceTimersByTime(BACKOFF_CAP_MS);
    r.connect(); // a state resets the backoff
    r.ws().drop();
    const count = r.sockets.length;
    vi.advanceTimersByTime(249);
    expect(r.sockets).toHaveLength(count);
    vi.advanceTimersByTime(1);
    expect(r.sockets).toHaveLength(count + 1);
    r.client.stop();
  });

  it("jitter only shortens the delay (cap stays 3 s)", () => {
    expect(backoffDelay(0, 0)).toBe(250);
    expect(backoffDelay(3, 0)).toBe(2000);
    expect(backoffDelay(10, 0)).toBe(3000);
    expect(backoffDelay(0, 0.999)).toBe(188);
    expect(backoffDelay(10, 0.999)).toBe(2251);
    expect(backoffDelay(1000, 0.5)).toBe(2625);
  });

  it("reconnects after 12 s of silence; pongs keep the connection", () => {
    const r = clientRig();
    r.client.start();
    const ws = r.connect();
    vi.advanceTimersByTime(SILENCE_TIMEOUT_MS - 1000);
    ws.receive({ type: "pong", t: 1, server_time_ms: 0 });
    vi.advanceTimersByTime(SILENCE_TIMEOUT_MS - 1000);
    expect(r.client.getState().connection).toBe("connected");
    expect(ws.closed).toBe(false);
    vi.advanceTimersByTime(1000);
    expect(ws.closed).toBe(true);
    expect(r.client.getState().connection).toBe("disconnected");
    vi.advanceTimersByTime(250);
    expect(r.sockets).toHaveLength(2);
    r.client.stop();
  });

  it("a socket that never opens is given up after 12 s", () => {
    const r = clientRig();
    r.client.start();
    vi.advanceTimersByTime(SILENCE_TIMEOUT_MS);
    expect(r.sockets[0]?.closed).toBe(true);
    expect(r.client.getState().stale).toBe(true);
    r.client.stop();
  });

  it("keeps the last content while disconnected and marks it stale", async () => {
    const r = clientRig();
    r.client.start();
    expect(r.client.getState().stale).toBe(false); // first attempt still running
    r.connect(liveState({ view: goldenView(0, 2, 4) }));
    await flush();
    r.ws().drop();
    const s = r.client.getState();
    expect(s.stale).toBe(true);
    expect(liveModel(s)?.pageLabel).toBe("4/4");
    r.ws().drop();
    vi.advanceTimersByTime(250);
    r.connect(liveState({ revision: 2, view: goldenView(0, 2, 4) }));
    expect(r.client.getState().stale).toBe(false);
    r.client.stop();
  });

  it("stop closes the socket and stops reconnecting", () => {
    const r = clientRig();
    r.client.start();
    r.connect();
    r.client.stop();
    expect(r.ws().closed).toBe(true);
    vi.advanceTimersByTime(60_000);
    expect(r.sockets).toHaveLength(1);
  });
});

describe("pedal presses: one in flight plus one pending", () => {
  const commands = (ws: { messages: Record<string, unknown>[] }) =>
    ws.messages.filter((m) => m.type === "command");

  /** Connected at revision 7 with one pedal command (testId(2), next_page) in flight. */
  function inFlightRig(state = liveState({ revision: 7 })) {
    const r = clientRig();
    r.client.start();
    const ws = r.connect(state);
    expect(r.client.sendPedal({ action: "next_page" })).toBe("sent");
    return { r, ws };
  }

  it("keeps a second press and sends it with the new revision right after the state", () => {
    const { r, ws } = inFlightRig();
    expect(r.client.sendPedal({ action: "next_song" })).toBe("pending");
    expect(r.client.pendingPedal()).toEqual({ action: "next_song" });
    expect(commands(ws)).toHaveLength(1);

    ws.receive({ type: "result", command_id: testId(2), status: "accepted", revision: 8 });
    expect(commands(ws)).toHaveLength(1); // the result alone is not enough
    ws.receive({ type: "state", ...liveState({ revision: 8 }) });
    // Sent synchronously on the state: no timer, nothing else awaited.
    expect(commands(ws)).toHaveLength(2);
    expect(commands(ws)[1]).toEqual({
      v: 1,
      type: "command",
      command_id: testId(3),
      session_id: SESSION,
      expected_revision: 8,
      action: "next_song",
    });
    expect(r.client.pendingPedal()).toBeNull();
    expect(r.client.getState().inFlight).toEqual({
      kind: "command",
      id: testId(3),
      action: "next_song",
    });
    r.client.stop();
  });

  it("is a slot, not a queue: a third press is dropped, the first pending one wins", () => {
    const { r, ws } = inFlightRig();
    expect(r.client.sendPedal({ action: "next_page" })).toBe("pending");
    expect(r.client.sendPedal({ action: "prev_page" })).toBe("busy");
    expect(r.client.pendingPedal()).toEqual({ action: "next_page" });

    ws.receive({ type: "result", command_id: testId(2), status: "accepted", revision: 8 });
    ws.receive({ type: "state", ...liveState({ revision: 8 }) });
    ws.receive({ type: "result", command_id: testId(3), status: "accepted", revision: 9 });
    ws.receive({ type: "state", ...liveState({ revision: 9 }) });
    expect(commands(ws).map((m) => [m.action, m.expected_revision])).toEqual([
      ["next_page", 7],
      ["next_page", 8],
    ]);
    expect(r.client.getState().inFlight).toBeNull();
    r.client.stop();
  });

  it("a state of another change does not release the pending press", () => {
    const { r, ws } = inFlightRig();
    r.client.sendPedal({ action: "next_page" });
    // Someone else's change arrives before our result: still in flight, still pending.
    ws.receive({ type: "state", ...liveState({ revision: 8 }) });
    expect(commands(ws)).toHaveLength(1);
    expect(r.client.pendingPedal()).not.toBeNull();
    r.client.stop();
  });

  it("accepted without a new revision: the pending press goes out at the result", () => {
    const { r, ws } = inFlightRig();
    r.client.sendPedal({ action: "prev_page" });
    ws.receive({ type: "result", command_id: testId(2), status: "accepted", revision: 7 });
    expect(commands(ws).at(-1)).toMatchObject({ action: "prev_page", expected_revision: 7 });
    r.client.stop();
  });

  it("is discarded when the in-flight command is rejected or duplicate", () => {
    for (const status of ["rejected", "duplicate"] as const) {
      const { r, ws } = inFlightRig();
      r.client.sendPedal({ action: "next_page" });
      ws.receive({
        type: "result",
        command_id: testId(2),
        status,
        ...(status === "rejected" ? { reason: "boundary" } : {}),
        revision: 7,
      });
      expect(r.client.pendingPedal()).toBeNull();
      vi.advanceTimersByTime(IN_FLIGHT_TIMEOUT_MS * 2);
      ws.receive({ type: "state", ...liveState({ revision: 8 }) });
      expect(commands(ws)).toHaveLength(1);
      r.client.stop();
    }
  });

  it("is discarded on a server error", () => {
    for (const code of ["internal", "busy", "bad_message"] as const) {
      const { r, ws } = inFlightRig();
      r.client.sendPedal({ action: "next_page" });
      ws.receive({ type: "error", code, message: "x" });
      expect(r.client.pendingPedal()).toBeNull();
      ws.receive({ type: "result", command_id: testId(2), status: "accepted", revision: 8 });
      ws.receive({ type: "state", ...liveState({ revision: 8 }) });
      expect(commands(ws)).toHaveLength(1);
      r.client.stop();
    }
  });

  it("is discarded on the in-flight timeout", () => {
    const { r, ws } = inFlightRig();
    r.client.sendPedal({ action: "next_page" });
    vi.advanceTimersByTime(IN_FLIGHT_TIMEOUT_MS);
    expect(r.client.getState().lastOutcome).toMatchObject({ kind: "timeout" });
    expect(r.client.pendingPedal()).toBeNull();
    ws.receive({ type: "state", ...liveState({ revision: 8 }) });
    expect(commands(ws)).toHaveLength(1);
    r.client.stop();
  });

  it("is discarded on disconnect and never replayed after the reconnect", () => {
    const { r, ws } = inFlightRig();
    r.client.sendPedal({ action: "next_song" });
    ws.drop();
    expect(r.client.pendingPedal()).toBeNull();
    expect(r.client.sendPedal({ action: "next_page" })).toBe("offline");
    vi.advanceTimersByTime(250);
    const second = r.connect(liveState({ revision: 8 }));
    second.receive({ type: "state", ...liveState({ revision: 9 }) });
    vi.advanceTimersByTime(IN_FLIGHT_TIMEOUT_MS);
    expect(commands(second)).toHaveLength(0);
    r.client.stop();
  });

  it("is discarded when the newest state says the foot switch is read by the server", () => {
    const { r, ws } = inFlightRig();
    r.client.sendPedal({ action: "next_page" });
    ws.receive({ type: "result", command_id: testId(2), status: "accepted", revision: 8 });
    ws.receive({ type: "state", ...liveState({ revision: 8, foot_switch: { attached: true } }) });
    expect(commands(ws)).toHaveLength(1);
    expect(r.client.pendingPedal()).toBeNull();
    expect(r.client.getState().inFlight).toBeNull();
    r.client.stop();
  });

  it("only behind a command; admin requests keep the strict one-in-flight rule", () => {
    const r = clientRig();
    r.client.start();
    const ws = r.connect();
    r.client.loadShow("show-1");
    expect(r.client.sendPedal({ action: "next_page" })).toBe("busy"); // behind load_show
    ws.receive({ type: "load_result", request_id: testId(2), ok: true });
    r.client.sendPedal({ action: "next_page" });
    expect(r.client.sendPedal({ action: "next_page" })).toBe("pending");
    expect(r.client.sendCommand({ action: "pause" })).toBe("busy");
    expect(r.client.loadShow("x")).toBe("busy");
    r.client.stop();
    expect(r.client.pendingPedal()).toBeNull();
  });
});
