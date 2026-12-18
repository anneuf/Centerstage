// Loopback protocol client (contract: docs/architecture/contracts/loopback-api.md, rules of
// ADR-0012). Shared by the kiosk stage view (`view: "stage"`) and the local admin
// (`view: "admin"`). Framework-free: React subscribes via `subscribe`/`getState`.
//
// Connection state machine:
//
//   connecting ──welcome──▶ (still connecting) ──state──▶ connected
//       ▲                                                    │
//       │ backoff timer                                      │ close / error / 12 s silence
//       └──────────────── disconnected ◀─────────────────────┘
//
// - `hello` is sent on socket open; `welcome` starts the app-level `ping` (every 5 s; nothing but
//   `hello` is accepted before `welcome`). Every received message re-arms a 12 s silence timer;
//   when it fires the socket is dropped (the server's WS pings are invisible to browsers, so the
//   `pong`s are what keeps a healthy connection "loud").
// - Reconnect delay: min(250 ms × 2ⁿ, 3 s) minus up to 25 % jitter; n counts attempts since the
//   last received `state` (a `state` resets it to 0).
// - At most one request (`command` or `load_show`) in flight. A new one while in flight is refused
//   locally ("busy", nothing sent). An accepted command that moved the revision stays in flight
//   until the matching `state` arrives, so the next command never carries an outdated
//   `expected_revision`. On disconnect the in-flight request is dropped and reported, never
//   replayed; after 5 s without an answer it is dropped as well (the server may still execute it –
//   the following `state` shows the truth).
// - Pedal presses (`sendPedal`, stage view only; owner decision 2026-12-01): while a command is in
//   flight, ONE further press is kept in a pending slot (a slot, not a queue: a press arriving
//   while the slot is full is dropped, the older pending press wins). The pending press is sent
//   as soon as the in-flight command ends successfully – i.e. when the `state` with its new
//   revision arrives (or at its `result` if it was accepted without moving the revision) – with
//   the revision of that newest state. It is discarded, never sent and never replayed, when the
//   in-flight command ends any other way: rejected (any reason, incl. `boundary`) or duplicate,
//   any server `error`, the 5 s in-flight timeout, a disconnect or `stop()`; and when the newest
//   state says the stage server reads the foot switch itself (`foot_switch.attached`).
//   Admin requests (`sendCommand`, `loadShow`) keep the strict one-in-flight rule.
// - The last `state` and snapshot stay after a disconnect (last content stays visible); `stale`
//   tells the UI it may be outdated.
// - Snapshots are fetched once per `snapshot_id` (immutable by content hash) and cached.
import type { SnapshotBody } from "../model.js";
import {
  encodeClient,
  parseServer,
  type Action,
  type ActionName,
  type ClientMessage,
  type ClientView,
  type ErrorCode,
  type LoopbackState,
  type Reason,
  type ResultStatus,
  type ServerMessage,
  type Welcome,
} from "./protocol.js";
import { uuidV4 } from "./uuid.js";

export const PING_INTERVAL_MS = 5_000;
export const SILENCE_TIMEOUT_MS = 12_000;
export const BACKOFF_BASE_MS = 250;
export const BACKOFF_CAP_MS = 3_000;
export const BACKOFF_JITTER = 0.25;
export const IN_FLIGHT_TIMEOUT_MS = 5_000;
export const SNAPSHOT_RETRY_MS = 1_000;
const SNAPSHOT_CACHE_SIZE = 4;
const SNAPSHOT_ID = /^[0-9a-f]{64}$/;

/** Reconnect delay before attempt `n` (0-based); `random` in [0, 1). */
export function backoffDelay(n: number, random: number): number {
  const base = Math.min(BACKOFF_BASE_MS * 2 ** Math.min(n, 16), BACKOFF_CAP_MS);
  return Math.round(base * (1 - BACKOFF_JITTER * random));
}

/** The subset of the browser WebSocket used here. */
export type SocketLike = Pick<
  WebSocket,
  "send" | "close" | "onopen" | "onmessage" | "onclose" | "onerror"
>;

export type Connection = "connecting" | "connected" | "disconnected";

export type InFlight =
  { kind: "command"; id: string; action: ActionName } | { kind: "load_show"; id: string };

/** What happened to the last request (or a server `error`), for operator feedback. */
export type Outcome =
  | {
      kind: "result";
      action: ActionName;
      status: ResultStatus;
      reason: Reason | null;
      revision: number;
    }
  | { kind: "load_result"; ok: boolean; error: string | null }
  | { kind: "error"; code: ErrorCode; message: string }
  /** In flight when the connection was lost: not confirmed, never replayed. */
  | { kind: "dropped"; request: InFlight["kind"] }
  /** No answer within IN_FLIGHT_TIMEOUT_MS. */
  | { kind: "timeout"; request: InFlight["kind"] };

export interface ClientState {
  connection: Connection;
  /** Content may be outdated: disconnected after a connection existed or an attempt failed. */
  stale: boolean;
  welcome: Welcome | null;
  /** The last received state (kept while disconnected). */
  state: LoopbackState | null;
  /** The snapshot named by `snapshotId`, once fetched. */
  snapshot: SnapshotBody | null;
  snapshotId: string | null;
  inFlight: InFlight | null;
  /** `seq` increases with every outcome (lets the UI notice repeats). */
  lastOutcome: (Outcome & { seq: number }) | null;
}

export type SendResult = "sent" | "busy" | "offline";

/**
 * `sendPedal`: "pending" = kept in the slot (sent after the in-flight command's state); "busy" =
 * dropped (slot full, or a non-command request is in flight).
 */
export type PedalResult = SendResult | "pending";

export interface LiveClientOptions {
  url: string;
  view: ClientView;
  createSocket: (url: string) => SocketLike;
  fetchSnapshot: (snapshotId: string) => Promise<SnapshotBody>;
  /** Default Math.random (jitter). */
  random?: () => number;
  /** Default uuidV4 (client, command and request IDs). */
  newId?: () => string;
}

const INITIAL: ClientState = {
  connection: "disconnected",
  stale: false,
  welcome: null,
  state: null,
  snapshot: null,
  snapshotId: null,
  inFlight: null,
  lastOutcome: null,
};

export class LiveClient {
  private st: ClientState = INITIAL;
  private readonly listeners = new Set<() => void>();
  private readonly random: () => number;
  private readonly newId: () => string;
  private readonly clientId: string;
  private ws: SocketLike | null = null;
  private started = false;
  private attempt = 0;
  private outcomeSeq = 0;
  private pingSeq = 0;
  private awaitRevision: number | null = null;
  /** The one pending pedal press (see the header). */
  private pending: Action | null = null;
  private reconnectTimer: ReturnType<typeof setTimeout> | undefined;
  private silenceTimer: ReturnType<typeof setTimeout> | undefined;
  private pingTimer: ReturnType<typeof setInterval> | undefined;
  private inFlightTimer: ReturnType<typeof setTimeout> | undefined;
  private snapshotRetry: ReturnType<typeof setTimeout> | undefined;
  private readonly cache = new Map<string, SnapshotBody>();
  private fetching: string | null = null;

  constructor(private readonly opts: LiveClientOptions) {
    this.random = opts.random ?? Math.random;
    this.newId = opts.newId ?? (() => uuidV4());
    this.clientId = this.newId();
  }

  getState = (): ClientState => this.st;

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  /** Opens the connection (idempotent). */
  start(): void {
    if (this.started) return;
    this.started = true;
    this.connect();
  }

  /** Closes the connection and stops all timers (tests, unmount). */
  stop(): void {
    this.started = false;
    this.pending = null;
    clearTimeout(this.reconnectTimer);
    clearTimeout(this.snapshotRetry);
    this.dropSocket();
    this.update({ connection: "disconnected" });
  }

  /** Sends a cs-live command based on the last state (fresh `command_id`). */
  sendCommand(action: Action): SendResult {
    if (this.st.connection !== "connected" || !this.st.state) return "offline";
    if (this.st.inFlight) return "busy";
    return this.sendNow(action);
  }

  /**
   * A pedal press: sent now, or kept as the one pending press while a command is in flight
   * (see the header for when it is sent or discarded).
   */
  sendPedal(action: Action): PedalResult {
    if (this.st.connection !== "connected" || !this.st.state) return "offline";
    const f = this.st.inFlight;
    if (!f) return this.sendNow(action);
    if (f.kind !== "command" || this.pending) return "busy";
    this.pending = action;
    return "pending";
  }

  /** The pending pedal press, if any (diagnostics and tests). */
  pendingPedal(): Action | null {
    return this.pending;
  }

  private sendNow(action: Action): SendResult {
    const s = this.st.state;
    if (!s) return "offline";
    const id = this.newId();
    const sent = this.send({
      type: "command",
      command_id: id,
      session_id: s.session_id,
      expected_revision: s.revision,
      ...action,
    });
    if (!sent) return "offline";
    this.setInFlight({ kind: "command", id, action: action.action });
    return "sent";
  }

  /** Asks the server to load a show (operator action; the server checks the phase). */
  loadShow(showId: string): SendResult {
    if (this.st.connection !== "connected") return "offline";
    if (this.st.inFlight) return "busy";
    const id = this.newId();
    if (!this.send({ type: "load_show", request_id: id, show_id: showId })) return "offline";
    this.setInFlight({ kind: "load_show", id });
    return "sent";
  }

  // ---- connection

  private connect(): void {
    if (!this.started) return;
    let ws: SocketLike;
    try {
      ws = this.opts.createSocket(this.opts.url);
    } catch {
      this.update({ connection: "disconnected", stale: true });
      this.scheduleReconnect();
      return;
    }
    this.ws = ws;
    this.update({ connection: "connecting", welcome: null });
    this.armSilence();
    ws.onopen = () => {
      if (this.ws !== ws) return;
      this.send({
        type: "hello",
        client_id: this.clientId,
        protocol_versions: [1],
        view: this.opts.view,
      });
    };
    ws.onmessage = (ev) => {
      if (this.ws !== ws) return;
      this.armSilence();
      const data: unknown = ev.data;
      const msg = typeof data === "string" ? parseServer(data) : null;
      if (msg) this.handle(msg);
    };
    ws.onclose = ws.onerror = () => {
      if (this.ws !== ws) return;
      this.lost();
    };
  }

  private lost(): void {
    this.pending = null;
    this.dropSocket();
    const dropped = this.st.inFlight;
    this.update({ connection: "disconnected", stale: true, inFlight: null });
    if (dropped) this.outcome({ kind: "dropped", request: dropped.kind });
    this.scheduleReconnect();
  }

  private dropSocket(): void {
    clearTimeout(this.silenceTimer);
    clearInterval(this.pingTimer);
    clearTimeout(this.inFlightTimer);
    this.awaitRevision = null;
    const ws = this.ws;
    this.ws = null;
    if (!ws) return;
    ws.onopen = ws.onmessage = ws.onclose = ws.onerror = null;
    try {
      ws.close();
    } catch {
      // already closed
    }
  }

  private scheduleReconnect(): void {
    if (!this.started) return;
    clearTimeout(this.reconnectTimer);
    const delay = backoffDelay(this.attempt, this.random());
    this.attempt += 1;
    this.reconnectTimer = setTimeout(() => this.connect(), delay);
  }

  private armSilence(): void {
    clearTimeout(this.silenceTimer);
    this.silenceTimer = setTimeout(() => this.lost(), SILENCE_TIMEOUT_MS);
  }

  /** False if there is no socket or sending failed (the connection is then dropped). */
  private send(msg: ClientMessage): boolean {
    if (!this.ws) return false;
    try {
      this.ws.send(encodeClient(msg));
      return true;
    } catch {
      this.lost();
      return false;
    }
  }

  // ---- messages

  private handle(msg: ServerMessage): void {
    switch (msg.type) {
      case "welcome": {
        const { type: _t, v: _v, ...welcome } = msg as typeof msg & { v?: number };
        this.update({ welcome });
        clearInterval(this.pingTimer);
        this.pingTimer = setInterval(
          () => this.send({ type: "ping", t: ++this.pingSeq }),
          PING_INTERVAL_MS,
        );
        return;
      }
      case "state": {
        const { type: _t, v: _v, ...state } = msg as typeof msg & { v?: number };
        this.attempt = 0;
        let inFlight = this.st.inFlight;
        let done = false;
        if (this.awaitRevision !== null && state.revision >= this.awaitRevision) {
          this.awaitRevision = null;
          inFlight = null;
          done = true;
          clearTimeout(this.inFlightTimer);
        }
        this.update({ connection: "connected", stale: false, state, inFlight });
        this.ensureSnapshot(state.snapshot_id);
        if (done) this.sendPending();
        return;
      }
      case "result": {
        const f = this.st.inFlight;
        if (f?.kind !== "command" || f.id !== msg.command_id) return;
        const waitForState =
          msg.status === "accepted" && msg.revision > (this.st.state?.revision ?? -1);
        if (waitForState) {
          this.awaitRevision = msg.revision;
        } else {
          this.clearInFlight();
          // Rejected/duplicate: the stage did not move as the musician expected, so a press
          // aimed from the expected position is discarded too (simple rule, never guessed).
          if (msg.status !== "accepted") this.pending = null;
        }
        this.outcome({
          kind: "result",
          action: f.action,
          status: msg.status,
          reason: msg.reason ?? null,
          revision: msg.revision,
        });
        // Accepted without a new revision: nothing more to wait for.
        if (!waitForState) this.sendPending();
        return;
      }
      case "load_result": {
        const f = this.st.inFlight;
        if (f?.kind !== "load_show" || f.id !== msg.request_id) return;
        this.clearInFlight();
        this.outcome({ kind: "load_result", ok: msg.ok, error: msg.error ?? null });
        return;
      }
      case "error": {
        // `busy`/`internal` answer the request in flight (no result follows).
        if (msg.code === "busy" || msg.code === "internal") this.clearInFlight();
        this.pending = null;
        this.outcome({ kind: "error", code: msg.code, message: msg.message });
        return;
      }
      case "pong":
        return;
    }
  }

  private setInFlight(f: InFlight): void {
    this.awaitRevision = null;
    clearTimeout(this.inFlightTimer);
    this.inFlightTimer = setTimeout(() => {
      const timedOut = this.st.inFlight;
      this.pending = null;
      this.clearInFlight();
      if (timedOut) this.outcome({ kind: "timeout", request: timedOut.kind });
    }, IN_FLIGHT_TIMEOUT_MS);
    this.update({ inFlight: f });
  }

  /** Sends the pending pedal press with the newest state's revision (if still allowed). */
  private sendPending(): void {
    const action = this.pending;
    this.pending = null;
    if (!action || this.st.inFlight || this.st.connection !== "connected") return;
    if (this.st.state?.foot_switch.attached) return;
    this.sendNow(action);
  }

  private clearInFlight(): void {
    clearTimeout(this.inFlightTimer);
    this.awaitRevision = null;
    if (this.st.inFlight) this.update({ inFlight: null });
  }

  private outcome(o: Outcome): void {
    this.update({ lastOutcome: { ...o, seq: ++this.outcomeSeq } });
  }

  // ---- snapshots

  private ensureSnapshot(id: string | null): void {
    clearTimeout(this.snapshotRetry);
    if (id === null || !SNAPSHOT_ID.test(id)) {
      if (this.st.snapshotId !== null) this.update({ snapshot: null, snapshotId: null });
      return;
    }
    if (this.st.snapshotId === id) return;
    const cached = this.cache.get(id);
    if (cached) {
      this.update({ snapshot: cached, snapshotId: id });
      return;
    }
    // Never render a view against another show's snapshot.
    if (this.st.snapshotId !== null) this.update({ snapshot: null, snapshotId: null });
    if (this.fetching === id) return;
    this.fetching = id;
    this.opts.fetchSnapshot(id).then(
      (body) => {
        if (this.fetching === id) this.fetching = null;
        this.cache.set(id, body);
        while (this.cache.size > SNAPSHOT_CACHE_SIZE) {
          const oldest = this.cache.keys().next().value;
          if (oldest === undefined) break;
          this.cache.delete(oldest);
        }
        if (this.st.state?.snapshot_id === id) this.update({ snapshot: body, snapshotId: id });
      },
      () => {
        if (this.fetching === id) this.fetching = null;
        if (!this.started) return;
        this.snapshotRetry = setTimeout(() => {
          const current = this.st.state?.snapshot_id ?? null;
          if (current === id) this.ensureSnapshot(id);
        }, SNAPSHOT_RETRY_MS);
      },
    );
  }

  private update(patch: Partial<ClientState>): void {
    this.st = { ...this.st, ...patch };
    for (const l of this.listeners) l();
  }
}

/** Fetches and minimally checks a snapshot file (`GET /api/v1/snapshots/{id}`). */
export async function httpFetchSnapshot(snapshotId: string): Promise<SnapshotBody> {
  const res = await fetch(`/api/v1/snapshots/${snapshotId}`);
  if (!res.ok) throw new Error(`snapshot ${snapshotId}: HTTP ${res.status}`);
  const body = (await res.json()) as Partial<SnapshotBody> & { snapshot_id?: unknown };
  if (body.snapshot_id !== snapshotId || !Array.isArray(body.sets) || !Array.isArray(body.pages)) {
    throw new Error(`snapshot ${snapshotId}: unexpected content`);
  }
  return body as SnapshotBody;
}

/**
 * URL of an asset's bytes on the page's own stage server (`GET /api/v1/assets/{hash}`, M2.9a;
 * immutable, verified by SHA-256 on the server). Same origin, plain HTTP (ADR-0009).
 */
export function liveAssetUrl(hash: string): string {
  return `/api/v1/assets/${encodeURIComponent(hash)}`;
}

/** `ws://<host>/ws` of the page's own server (same origin; plain HTTP on loopback, ADR-0009). */
export function loopbackUrl(loc: { protocol: string; host: string }): string {
  return `${loc.protocol === "https:" ? "wss" : "ws"}://${loc.host}/ws`;
}
