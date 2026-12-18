// Typed wrappers of the teleprompter commands (M3.7c, ADR-0014 M3.7c amendment; Rust:
// src-tauri/src/commands.rs, cs-app `teleprompter`). The teleprompter window talks to the
// backend only through `TeleprompterApi` (its own capability, SECURITY.md); tests pass fakes.
//
// JSON: camelCase at the top level; `position`, `view` and `outcome` keep the snake_case wire
// form of cs-live, so `view` goes into the stage view's adapter (`toStageViewModel`) as is.
import type { LivePosition, LiveView, Phase } from "@cs/stage-view";
import { call, type ShowCheck, type ShowRow } from "./ipc.js";

/** Show metadata of the open snapshot. */
export interface TeleprompterShow {
  id: string;
  name: string;
  /** `YYYY-MM-DD`. */
  date: string | null;
  venue: string | null;
}

/** Why the stored session could not be restored (the window offers to open a show again). */
export interface TeleprompterRecovery {
  /** `snapshot_missing`, `snapshot_invalid`, `state_invalid` (others: shown generically). */
  code: string;
  snapshotId: string | null;
  /** English detail (no paths). */
  message: string;
}

/** The member whose view the teleprompter shows (M3.9b). */
export interface TeleprompterMember {
  id: string;
  /** The name when the personal layer was built. */
  name: string;
  /** Fetch the layer bytes once per ID (`teleprompterPersonalLayer`). */
  layerId: string;
}

export interface TeleprompterState {
  bandId: string;
  sessionId: string;
  phase: Phase;
  blackout: boolean;
  /** Pass back as `expectedRevision` for clicks on what the window showed. */
  revision: number;
  position: LivePosition | null;
  /** The open snapshot; fetch its bytes once per ID. */
  snapshotId: string | null;
  show: TeleprompterShow | null;
  view: LiveView | null;
  recovery: TeleprompterRecovery | null;
  /** The restore after the start moved the position (only after damage). */
  positionAdjusted: boolean;
  /** Whose view is shown (M3.9b); `null` (or absent from older apps): the band's. */
  member?: TeleprompterMember | null;
  /**
   * The member's view could not be kept (`personal_layer_invalid`, `member_deleted`): the show
   * runs with the band's pages. Cleared by the next open or reload.
   */
  memberRecovery?: TeleprompterRecovery | null;
}

/** `cs_live::Reason` of a rejected step. */
export type RejectReason = "boundary" | "invalid" | "stale" | "session_mismatch";

/** `cs_live::Outcome`. */
export type TeleprompterOutcome =
  | { status: "accepted"; revision: number; changed: boolean }
  | { status: "rejected"; reason: RejectReason; revision: number };

export interface TeleprompterStep {
  outcome: TeleprompterOutcome;
  state: TeleprompterState;
}

/** An asset of the open snapshot whose file cannot be used (its page shows a placeholder). */
export interface AssetProblem {
  hash: string;
  code: "missing" | "damaged" | "unreadable";
}

export interface TeleprompterOpened {
  state: TeleprompterState;
  /** Reload only: another version is open now (`false`: the library had the same one). */
  changed: boolean;
  /** Reload only: the position had to move (its song or page is gone). */
  positionMoved: boolean;
  assetProblems: AssetProblem[];
}

/** The open version against what the library builds now. */
export type LibraryVersion = "none" | "current" | "changed" | "not_loadable" | "show_deleted";

/** The member's personal layer against what the library builds now (M3.9b). */
export type PersonalVersion =
  "none" | "current" | "changed" | "member_deleted" | "not_loadable" | "unknown";

export interface TeleprompterCheck {
  snapshotId: string | null;
  library: LibraryVersion;
  /** Set for `not_loadable`. */
  check: ShowCheck | null;
  /** The member's view (M3.9b; absent from older apps = `none`). */
  personal?: PersonalVersion;
  assetProblems: AssetProblem[];
}

/** `cs_live::Action` (`action` + `args` on the wire). */
export type TeleprompterAction =
  | { action: "next_page" }
  | { action: "prev_page" }
  | { action: "next_song" }
  | { action: "prev_song" }
  | { action: "pause" }
  | { action: "resume" }
  | { action: "end_show" }
  | { action: "blackout"; args: { on: boolean } }
  | { action: "start_set"; args: { set_index: number } }
  | { action: "goto"; args: { set_index: number; entry_id: string | null; page: number } };

/** What the teleprompter window may call (capabilities/teleprompter.json). */
export interface TeleprompterApi {
  teleprompterState(bandId: string): Promise<TeleprompterState>;
  teleprompterOpen(bandId: string, showId: string): Promise<TeleprompterOpened>;
  /** `expectedRevision`: `null` for pedal/keyboard steps, the shown revision for clicks. */
  teleprompterApply(
    bandId: string,
    action: TeleprompterAction,
    expectedRevision: number | null,
  ): Promise<TeleprompterStep>;
  /** The open snapshot's `cs-snapshot v1` JSON bytes (raw response). */
  teleprompterSnapshot(bandId: string, snapshotId: string): Promise<ArrayBuffer>;
  /** The open personal layer's `cs-snapshot-personal` JSON bytes (raw response, M3.9b). */
  teleprompterPersonalLayer(bandId: string, layerId: string): Promise<ArrayBuffer>;
  /** Verified bytes of an asset the open snapshot uses (raw response). */
  teleprompterAssetBytes(bandId: string, hash: string): Promise<ArrayBuffer>;
  teleprompterCheck(bandId: string): Promise<TeleprompterCheck>;
  teleprompterReload(bandId: string, expectedSnapshotId: string): Promise<TeleprompterOpened>;
  teleprompterClose(bandId: string): Promise<TeleprompterState>;
  /** Fullscreen on/off for the calling teleprompter window; resolves to the new state. */
  teleprompterFullscreen(on: boolean): Promise<boolean>;
  /** The band's shows (idle and recovery screens). */
  showList(bandId: string): Promise<ShowRow[]>;
}

export const tauriTeleprompterApi: TeleprompterApi = {
  teleprompterState: (bandId) => call("teleprompter_state", { bandId }),
  teleprompterOpen: (bandId, showId) => call("teleprompter_open", { bandId, showId }),
  teleprompterApply: (bandId, action, expectedRevision) =>
    call("teleprompter_apply", { bandId, action, expectedRevision }),
  teleprompterSnapshot: (bandId, snapshotId) =>
    call("teleprompter_snapshot", { bandId, snapshotId }),
  teleprompterPersonalLayer: (bandId, layerId) =>
    call("teleprompter_personal_layer", { bandId, layerId }),
  teleprompterAssetBytes: (bandId, hash) => call("teleprompter_asset_bytes", { bandId, hash }),
  teleprompterCheck: (bandId) => call("teleprompter_check", { bandId }),
  teleprompterReload: (bandId, expectedSnapshotId) =>
    call("teleprompter_reload", { bandId, expectedSnapshotId }),
  teleprompterClose: (bandId) => call("teleprompter_close", { bandId }),
  teleprompterFullscreen: (on) => call("teleprompter_fullscreen", { on }),
  showList: (bandId) => call("show_list", { bandId }),
};
