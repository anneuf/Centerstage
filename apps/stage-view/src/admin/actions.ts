// Local admin: operator actions → cs-live action JSON, which actions are available in which
// state, and plain-language outcome texts. Pure functions (tested); the stage server stays
// authoritative – availability only avoids pointless requests, the server decides.
import type { Locale } from "../i18n.js";
import { t, type MessageKey } from "../i18n.js";
import type { ClientState, Outcome } from "../live/client.js";
import type { Action, ActionName } from "../live/protocol.js";

export type AdminActionKind =
  | "start"
  | "prev_page"
  | "next_page"
  | "prev_song"
  | "next_song"
  | "pause"
  | "resume"
  | "blackout_on"
  | "blackout_off"
  | "end_show";

export const NAV_ACTIONS: readonly AdminActionKind[] = [
  "start",
  "prev_page",
  "next_page",
  "prev_song",
  "next_song",
  "pause",
  "resume",
  "blackout_on",
  "blackout_off",
];

/** The cs-live action of an admin button (ADR-0006 actions). */
export function adminAction(kind: AdminActionKind): Action {
  switch (kind) {
    // Prepared → live: the first NEXT starts the show on the current (first) page (ADR-0006).
    case "start":
      return { action: "next_page" };
    case "blackout_on":
      return { action: "blackout", args: { on: true } };
    case "blackout_off":
      return { action: "blackout", args: { on: false } };
    default:
      return { action: kind };
  }
}

/** `goto`: `entryId` `null` addresses the placeholder page of an empty set. */
export function gotoAction(setIndex: number, entryId: string | null, page: number): Action {
  return { action: "goto", args: { set_index: setIndex, entry_id: entryId, page } };
}

export function startSetAction(setIndex: number): Action {
  return { action: "start_set", args: { set_index: setIndex } };
}

export interface Availability {
  /** Connected, a state received, no request in flight. */
  ready: boolean;
  loadShow: boolean;
  actions: Record<AdminActionKind, boolean>;
  /** `goto` / `start_set` (needs the snapshot to pick a target). */
  goto: boolean;
}

/** Which admin controls are enabled (mirrors the cs-live transition table, ADR-0006). */
export function availability(cs: ClientState): Availability {
  const s = cs.state;
  const ready = cs.connection === "connected" && s !== null && cs.inFlight === null;
  const phase = ready ? s.phase : null;
  const blackout = ready && s.blackout;
  const running = phase === "live" || phase === "paused";
  const step = phase === "live" || (running && blackout);
  return {
    ready,
    loadShow: phase === "idle" || phase === "ended",
    actions: {
      start: phase === "prepared",
      prev_page: step,
      next_page: step,
      prev_song: step,
      next_song: step,
      pause: phase === "live",
      resume: phase === "paused",
      blackout_on: running && !blackout,
      blackout_off: blackout,
      end_show: running,
    },
    goto:
      (phase === "prepared" || running) &&
      !blackout &&
      cs.snapshot !== null &&
      cs.snapshotId === s?.snapshot_id,
  };
}

const ACTION_LABEL: Record<ActionName, MessageKey> = {
  next_page: "action.next_page",
  prev_page: "action.prev_page",
  next_song: "action.next_song",
  prev_song: "action.prev_song",
  goto: "action.goto",
  start_set: "action.start_set",
  pause: "action.pause",
  resume: "action.resume",
  end_show: "action.end_show",
  blackout: "status.blackout",
};

/** Label of a cs-live action for outcome messages (without button arrows/ellipsis). */
export function actionLabel(locale: Locale, action: ActionName): string {
  return t(locale, ACTION_LABEL[action]).replace(/[◀▶…]/g, "").trim();
}

export interface OutcomeText {
  text: string;
  /** `ok` = done; `warn` = not done / unclear, the operator should look. */
  tone: "ok" | "warn";
}

/** A plain-language text for the last outcome. */
export function outcomeText(locale: Locale, o: Outcome): OutcomeText {
  switch (o.kind) {
    case "result":
      if (o.status === "rejected") {
        return { text: t(locale, `reason.${o.reason ?? "invalid"}`), tone: "warn" };
      }
      return {
        text: t(locale, o.status === "accepted" ? "outcome.accepted" : "outcome.duplicate", {
          action: actionLabel(locale, o.action),
        }),
        tone: "ok",
      };
    case "load_result":
      return o.ok
        ? { text: t(locale, "load.ok"), tone: "ok" }
        : { text: t(locale, "load.failed", { error: o.error ?? "?" }), tone: "warn" };
    case "error":
      if (o.code === "busy") return { text: t(locale, "error.busy"), tone: "warn" };
      if (o.code === "internal") {
        return { text: t(locale, "error.internal", { message: o.message }), tone: "warn" };
      }
      return { text: t(locale, "error.other", { message: o.message }), tone: "warn" };
    case "dropped":
      return { text: t(locale, "dropped"), tone: "warn" };
    case "timeout":
      return { text: t(locale, "timeout"), tone: "warn" };
  }
}

export interface PositionInfo {
  setLabel: string;
  /** 1-based set number / count. */
  setNumber: number;
  setCount: number;
  songTitle: string;
  /** 1-based slot number / real entries (0 for an empty set). */
  songNumber: number;
  songCount: number;
  page: number;
  pageCount: number;
}

/** The current position in words, from the server view and the snapshot (`null` without a show). */
export function positionInfo(cs: ClientState): PositionInfo | null {
  const v = cs.state?.view;
  if (!v) return null;
  const sameShow = cs.snapshot !== null && cs.snapshotId === cs.state?.snapshot_id;
  const entries = sameShow ? (cs.snapshot?.sets[v.position.set_index]?.entries ?? []) : [];
  const entry = v.entry ? entries.find((e) => e.entry_id === v.entry?.entry_id) : undefined;
  return {
    setLabel: v.set_label,
    setNumber: v.position.set_index + 1,
    setCount: v.set_count,
    songTitle: entry?.title ?? "",
    songNumber: v.entry ? v.entry_index + 1 : 0,
    songCount: v.entry_count,
    page: v.page,
    pageCount: v.page_count,
  };
}
