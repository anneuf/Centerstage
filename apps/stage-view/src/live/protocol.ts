// Loopback API message types – `cs-live-proto v1`, loopback profile (M2.7).
//
// HAND-WRITTEN MIRROR of the Rust serde types in crates/cs-protocol/src/lib.rs (envelope,
// `ClientMessage`, `ServerMessage`, `LoopbackState`, `ShowSummary`) and of `Command`/`Action`/
// `Reason` in crates/cs-live/src/engine.rs. Contract: docs/architecture/contracts/loopback-api.md.
// Keep field names and enum spellings identical to the Rust side; a generated version replaces
// this module in a later step.
import type { BandId, SetEntryId, ShowId } from "@cs/contracts";
import type { LiveView, LivePosition, Phase } from "../model.js";

/** `cs_protocol::PROTOCOL_VERSION` (`v` of every message). */
export const PROTOCOL_VERSION = 1;

/** `cs_protocol::ClientView`. */
export type ClientView = "stage" | "admin";

/**
 * `cs_live::Action` (serde `tag = "action", content = "args"`, snake_case). Unit actions carry
 * no `args` on the wire.
 */
export type Action =
  | { action: "next_page" }
  | { action: "prev_page" }
  | { action: "next_song" }
  | { action: "prev_song" }
  | { action: "goto"; args: { set_index: number; entry_id: SetEntryId | null; page: number } }
  | { action: "start_set"; args: { set_index: number } }
  | { action: "pause" }
  | { action: "resume" }
  | { action: "end_show" }
  | { action: "blackout"; args: { on: boolean } };

export type ActionName = Action["action"];

/** `cs_live::Command` (the action is flattened into the command object). */
export type Command = {
  command_id: string;
  session_id: string;
  expected_revision: number;
} & Action;

/** Client → server (`cs_protocol::ClientMessage`), without the envelope `v`. */
export type ClientMessage =
  | { type: "hello"; client_id: string; protocol_versions: number[]; view: ClientView }
  | ({ type: "command" } & Command)
  | { type: "load_show"; request_id: string; show_id: ShowId }
  | { type: "ping"; t: unknown }
  | { type: "resync" };

/** `cs_protocol::Welcome`. */
export interface Welcome {
  server_version: string;
  protocol: number;
  band_id: BandId;
  display_name: string;
}

/** `cs_protocol::Recovery`. */
export interface Recovery {
  snapshot_id: string | null;
  reason: string;
}

/** `cs_protocol::LoopbackState` (optional values are `null`, never omitted). */
export interface LoopbackState {
  session_id: string;
  phase: Phase;
  blackout: boolean;
  revision: number;
  /** `null` only in `idle`. */
  position: LivePosition | null;
  snapshot_id: string | null;
  /** Interim (loopback only): server-computed `cs-live` view; `null` without a show. */
  view: LiveView | null;
  recovery: Recovery | null;
  foot_switch: { attached: boolean };
  server_time_ms: number;
}

/** `cs_live::Reason`. */
export type Reason = "stale" | "session_mismatch" | "boundary" | "invalid";

/** `cs_protocol::ResultStatus`. */
export type ResultStatus = "accepted" | "duplicate" | "rejected";

/** `cs_protocol::CommandResult`. */
export interface CommandResult {
  command_id: string;
  status: ResultStatus;
  reason?: Reason;
  revision: number;
}

/** `cs_protocol::LoadResult`. */
export interface LoadResult {
  request_id: string;
  ok: boolean;
  error?: string;
}

/** `cs_protocol::ErrorCode`. */
export type ErrorCode = "bad_message" | "unsupported_version" | "not_ready" | "busy" | "internal";

/** Server → client (`cs_protocol::ServerMessage`), without the envelope `v`. */
export type ServerMessage =
  | ({ type: "welcome" } & Welcome)
  | ({ type: "state" } & LoopbackState)
  | ({ type: "result" } & CommandResult)
  | ({ type: "load_result" } & LoadResult)
  | { type: "pong"; t: unknown; server_time_ms: number }
  | { type: "error"; code: ErrorCode; message: string };

/** `cs_protocol::ShowSummary` (`GET /api/v1/shows`). */
export interface ShowSummary {
  id: ShowId;
  name: string;
  set_count: number;
}

const SERVER_TYPES = new Set(["welcome", "state", "result", "load_result", "pong", "error"]);

/** One client message as JSON text with the envelope (`v` first, like the Rust envelope). */
export function encodeClient(msg: ClientMessage): string {
  return JSON.stringify({ v: PROTOCOL_VERSION, ...msg });
}

/**
 * Parses one server text message: JSON object, `v` = 1, known `type`. Field contents are trusted
 * (same-origin loopback server); returns `null` for anything else.
 */
export function parseServer(text: string): ServerMessage | null {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const obj = value as Record<string, unknown>;
  if (obj.v !== PROTOCOL_VERSION || typeof obj.type !== "string" || !SERVER_TYPES.has(obj.type)) {
    return null;
  }
  return obj as unknown as ServerMessage;
}
