/// <reference types="vite/client" />
// TEST HELPERS ONLY (imported by *.test.ts/tsx, never by the app): a fake WebSocket, a client rig
// with deterministic IDs, and loopback states built from the synthetic golden snapshot
// (crates/cs-snapshot/tests/golden/small-show-1.json, synthetic fixture data).
import goldenJson from "../../../../crates/cs-snapshot/tests/golden/small-show-1.json?raw";
import type { LiveView, SnapshotBody } from "../model.js";
import { LiveClient, type SocketLike } from "./client.js";
import type { ClientView, LoopbackState } from "./protocol.js";

export const golden = JSON.parse(goldenJson) as SnapshotBody & { snapshot_id: string };
export const GOLDEN_ID = golden.snapshot_id;
export const OTHER_ID = "b".repeat(64);
export const BAND = "d0f2f872-0818-77f1-9455-79a303f627ce";
export const SESSION = "11111111-1111-4111-8111-111111111111";

/** Deterministic UUID-shaped IDs: …-000000000001, …-000000000002, … */
export const testId = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;

export class FakeSocket {
  sent: string[] = [];
  closed = false;
  onopen: SocketLike["onopen"] = null;
  onmessage: SocketLike["onmessage"] = null;
  onclose: SocketLike["onclose"] = null;
  onerror: SocketLike["onerror"] = null;
  constructor(readonly url: string) {}
  send(data: unknown) {
    this.sent.push(String(data));
  }
  close() {
    this.closed = true;
  }
  private get self() {
    return this as unknown as WebSocket;
  }
  open() {
    this.onopen?.call(this.self, new Event("open"));
  }
  receive(msg: Record<string, unknown>) {
    this.onmessage?.call(this.self, { data: JSON.stringify({ v: 1, ...msg }) } as MessageEvent);
  }
  receiveRaw(data: string) {
    this.onmessage?.call(this.self, { data } as MessageEvent);
  }
  drop() {
    this.onclose?.call(this.self, new Event("close") as CloseEvent);
  }
  /** Sent messages parsed. */
  get messages(): Record<string, unknown>[] {
    return this.sent.map((s) => JSON.parse(s) as Record<string, unknown>);
  }
}

/** The cs-live view of `golden` at set `s`, entry `e`, page `p` (phase live unless given). */
export function goldenView(
  s: number,
  e: number,
  p: number,
  over: Partial<LiveView> = {},
): LiveView {
  const set = golden.sets[s];
  const entry = set?.entries[e];
  if (!set || !entry) throw new Error("no such slot");
  return {
    phase: "live",
    blackout: false,
    revision: 1,
    position: { set_index: s, entry_index: e, entry_id: entry.entry_id, page: p },
    set_count: golden.sets.length,
    set_label: set.label,
    entry_index: e,
    entry_count: set.entries.length,
    entry: { entry_id: entry.entry_id, song_id: entry.song_id, page_count: entry.page_ids.length },
    page: p,
    page_count: Math.max(1, entry.page_ids.length),
    empty_page: entry.page_ids.length === 0,
    next: null,
    ...over,
  };
}

/** A `state` body: live on the golden show at (0, 0, 1) unless overridden. */
export function liveState(over: Partial<LoopbackState> = {}): LoopbackState {
  const revision = over.revision ?? 1;
  const view = over.view === undefined ? goldenView(0, 0, 1, { revision }) : over.view;
  return {
    session_id: SESSION,
    phase: "live",
    blackout: false,
    revision,
    position: view?.position ?? null,
    snapshot_id: GOLDEN_ID,
    view,
    recovery: null,
    foot_switch: { attached: false },
    server_time_ms: 1_764_500_000_000,
    ...over,
  };
}

export function idleState(over: Partial<LoopbackState> = {}): LoopbackState {
  return liveState({ phase: "idle", position: null, snapshot_id: null, view: null, ...over });
}

export interface Rig {
  client: LiveClient;
  sockets: FakeSocket[];
  /** The newest socket. */
  ws: () => FakeSocket;
  fetches: string[];
  /** Makes the next fetchSnapshot calls fail. */
  failFetch: (fail: boolean) => void;
  /** open + welcome + state on the newest socket. */
  connect: (state?: LoopbackState) => FakeSocket;
}

/** Needs fake timers (vi.useFakeTimers) active. */
export function clientRig(view: ClientView = "stage", random = 0): Rig {
  const sockets: FakeSocket[] = [];
  const fetches: string[] = [];
  let fail = false;
  let n = 0;
  const client = new LiveClient({
    url: "ws://127.0.0.1:8710/ws",
    view,
    createSocket: (url) => {
      const s = new FakeSocket(url);
      sockets.push(s);
      return s as unknown as SocketLike;
    },
    fetchSnapshot: (id) => {
      fetches.push(id);
      if (fail) return Promise.reject(new Error("offline"));
      return Promise.resolve(id === GOLDEN_ID ? golden : { ...golden, snapshot_id: id });
    },
    random: () => random,
    newId: () => testId(++n),
  });
  const ws = () => {
    const s = sockets.at(-1);
    if (!s) throw new Error("no socket");
    return s;
  };
  return {
    client,
    sockets,
    ws,
    fetches,
    failFetch: (f) => (fail = f),
    connect: (state = liveState()) => {
      const s = ws();
      s.open();
      s.receive({
        type: "welcome",
        server_version: "0.0.0",
        protocol: 1,
        band_id: BAND,
        display_name: "Test stage",
      });
      s.receive({ type: "state", ...state });
      return s;
    },
  };
}
