// Teleprompter logic of the desktop (M3.7c, ADR-0014 M3.7c amendment): which state to show,
// what a step's outcome means for the user, when opening a show needs a confirmation, what the
// library check offers, and the pedal step queue. Pure apart from the queue's send function;
// the navigation rules themselves are cs-live's (in cs-app), never repeated here.
import type { Gesture, LiveView, SnapshotBody } from "@cs/stage-view";
import { t, type Locale, type MessageKey } from "./i18n.js";
import type { ShowCheck } from "./ipc.js";
import { checkErrorLines } from "./setsModel.js";
import type {
  AssetProblem,
  TeleprompterAction,
  TeleprompterCheck,
  TeleprompterOpened,
  TeleprompterOutcome,
  TeleprompterRecovery,
  TeleprompterState,
} from "./teleprompterIpc.js";
import type { Notice } from "./viewModel.js";

// ---------------------------------------------------------------------------------------------
// State

/**
 * The state to show after `incoming` arrived: answers can overtake each other (a poll started
 * before a step can end after it), so an older revision of the same session never replaces a
 * newer one. A different session (a recovery replaced by an open) always wins.
 */
export function newerState(
  current: TeleprompterState | null,
  incoming: TeleprompterState,
): TeleprompterState {
  if (current === null || current.sessionId !== incoming.sessionId) return incoming;
  return incoming.revision >= current.revision ? incoming : current;
}

/** A show is open (something to render and navigate). */
export function hasShow(s: TeleprompterState | null): boolean {
  return s !== null && s.recovery === null && s.snapshotId !== null && s.view !== null;
}

/** Parses the snapshot bytes (`cs-snapshot v1` JSON) for the stage view's adapter. */
export function parseSnapshot(bytes: ArrayBuffer): SnapshotBody {
  const body = JSON.parse(new TextDecoder().decode(bytes)) as unknown;
  if (
    typeof body !== "object" ||
    body === null ||
    !Array.isArray((body as { sets?: unknown }).sets) ||
    !Array.isArray((body as { pages?: unknown }).pages)
  ) {
    throw new Error("not a show snapshot");
  }
  return body as SnapshotBody;
}

/** The first characters of a snapshot ID: enough to tell versions apart on screen. */
export function shortVersion(snapshotId: string): string {
  return snapshotId.slice(0, 8);
}

// ---------------------------------------------------------------------------------------------
// Input

/** The cs-live action of a recognized pedal/keyboard gesture (short = page, long = song). */
export function gestureAction(g: Gesture): TeleprompterAction {
  return { action: g };
}

const FORWARD = new Set(["next_page", "next_song"]);
const BACKWARD = new Set(["prev_page", "prev_song"]);
const JUMPS = new Set(["goto", "start_set"]);

/**
 * The short hint for a step's outcome (`null`: nothing to say). A boundary is the first or
 * last page of the show (no wrap, ADR-0006); `invalid` means, as cs-live decides it: a jump
 * during a blackout (switch the screen on first), anything but END SHOW after the end, a page
 * step while paused (resume first).
 */
export function hintFor(
  action: TeleprompterAction,
  outcome: TeleprompterOutcome,
  phase: TeleprompterState["phase"],
  blackout = false,
): MessageKey | null {
  if (outcome.status === "accepted") return null;
  switch (outcome.reason) {
    case "boundary":
      if (FORWARD.has(action.action)) return "tp.hint.lastPage";
      if (BACKWARD.has(action.action)) return "tp.hint.firstPage";
      return "tp.hint.invalid";
    case "invalid":
      if (blackout && JUMPS.has(action.action)) return "tp.hint.blackout";
      if (phase === "ended") return "tp.hint.ended";
      if (phase === "paused" && (FORWARD.has(action.action) || BACKWARD.has(action.action)))
        return "tp.hint.paused";
      return "tp.hint.invalid";
    case "stale":
    case "session_mismatch":
      return "tp.hint.stale";
    default:
      return "tp.hint.invalid";
  }
}

/** Result of a queued step: `true` when the engine accepted it. */
export type StepSender = (action: TeleprompterAction) => Promise<boolean>;

/**
 * Pedal and keyboard steps, sent one at a time in the order pressed, like the stage view's live
 * pedal (M2.9c): one step in flight and **one** pending; a further press while both are taken
 * is dropped (the older pending press wins, so what runs is always an in-order prefix of what
 * was pressed). The pending step is discarded when the step in flight is rejected or fails –
 * the position is not what the press was aimed from. Never replayed later.
 */
export class StepQueue {
  private inFlight = false;
  private pending: TeleprompterAction | null = null;

  constructor(private readonly send: StepSender) {}

  /** `sent` now, kept as `pending`, or `dropped`. */
  press(action: TeleprompterAction): "sent" | "pending" | "dropped" {
    if (!this.inFlight) {
      this.run(action);
      return "sent";
    }
    if (this.pending === null) {
      this.pending = action;
      return "pending";
    }
    return "dropped";
  }

  /** Whether a step is in flight (tests, diagnostics). */
  busy(): boolean {
    return this.inFlight;
  }

  /** Forgets the pending step (window hidden, a dialog opened). */
  clearPending(): void {
    this.pending = null;
  }

  private run(action: TeleprompterAction): void {
    this.inFlight = true;
    this.send(action)
      .catch(() => false)
      .then((accepted) => {
        this.inFlight = false;
        const next = this.pending;
        this.pending = null;
        if (accepted && next !== null) this.run(next);
      });
  }
}

/** Which on-screen controls make sense in `state` (the engine still decides every step). */
export interface Controls {
  navigate: boolean;
  /** `pause` while live, `resume` while paused, else `null` (no button). */
  pause: "pause" | "resume" | null;
  /** The blackout button's next value (`null`: not available). */
  blackout: boolean | null;
  /**
   * GO TO / START SET (the song list): ready, running or paused – as cs-live allows them. During
   * a blackout the list opens but its targets are disabled (switch the screen on first).
   */
  jump: boolean;
  /** END SHOW: running or paused; never from the pedal keys (confirmation first). */
  endShow: boolean;
  close: boolean;
}

export function controlsFor(state: TeleprompterState | null): Controls {
  if (!hasShow(state) || state === null) {
    return {
      navigate: false,
      pause: null,
      blackout: null,
      jump: false,
      endShow: false,
      close: false,
    };
  }
  const running = state.phase === "live" || state.phase === "paused";
  return {
    navigate: state.phase === "prepared" || running,
    pause: state.phase === "live" ? "pause" : state.phase === "paused" ? "resume" : null,
    blackout: running ? !state.blackout : null,
    jump: state.phase === "prepared" || running,
    endShow: running,
    close: true,
  };
}

// ---------------------------------------------------------------------------------------------
// Song list (GO TO / START SET)

export interface GotoEntry {
  /** `null`: the placeholder page of an empty set. */
  entryId: string | null;
  title: string;
  /** 1-based number in its set. */
  number: number;
  current: boolean;
}

export interface GotoSet {
  /** The show slot (`set_index` of cs-live: a set may occur twice in a show). */
  setIndex: number;
  label: string;
  current: boolean;
  entries: GotoEntry[];
}

/**
 * The open snapshot's sets and songs for the song list, the current one marked (from the
 * engine's `view`, which belongs to the same snapshot). An empty set has one placeholder row.
 */
export function gotoList(locale: Locale, snapshot: SnapshotBody, view: LiveView | null): GotoSet[] {
  const pos = view?.position ?? null;
  return snapshot.sets.map((set, setIndex) => {
    const inSet = pos !== null && pos.set_index === setIndex;
    const label =
      set.label.trim() !== ""
        ? set.label
        : t(locale, "tp.goto.setFallback", { number: setIndex + 1 });
    const entries: GotoEntry[] =
      set.entries.length === 0
        ? [{ entryId: null, title: t(locale, "tp.goto.emptySet"), number: 1, current: inSet }]
        : set.entries.map((e, i) => ({
            entryId: e.entry_id,
            title: e.title,
            number: i + 1,
            current: inSet && pos.entry_id === e.entry_id && pos.entry_index === i,
          }));
    return { setIndex, label, current: inSet, entries };
  });
}

/** GO TO the first page of a song (or the placeholder page of an empty set). */
export function gotoAction(setIndex: number, entryId: string | null): TeleprompterAction {
  return { action: "goto", args: { set_index: setIndex, entry_id: entryId, page: 1 } };
}

export function startSetAction(setIndex: number): TeleprompterAction {
  return { action: "start_set", args: { set_index: setIndex } };
}

// ---------------------------------------------------------------------------------------------
// Compact banners

/** A one-line banner: the summary in the line, the rest behind "Details". */
export interface BannerText {
  summary: string;
  details: string[];
}

/** Longer than this, a single-line notice also offers its full text under "Details". */
export const SUMMARY_CHARS = 70;

/** A notice's lines as a compact banner. */
export function bannerText(lines: readonly string[]): BannerText {
  const [first = "", ...rest] = lines;
  if (rest.length > 0) return { summary: first, details: rest };
  return { summary: first, details: first.length > SUMMARY_CHARS ? [first] : [] };
}

/** The library notice as a compact banner. */
export function libraryBanner(locale: Locale, n: LibraryNotice, showName: string): BannerText {
  const details = libraryNoticeLines(locale, n, showName);
  switch (n.kind) {
    case "changed":
      return { summary: t(locale, "tp.changed.summary", { show: showName }), details };
    case "show_deleted":
      return { summary: t(locale, "tp.deleted.summary", { show: showName }), details };
    case "not_loadable":
      return { summary: t(locale, "tp.notLoadable.summary", { show: showName }), details };
  }
}

/** The asset problems as a compact banner (`null`: none). */
export function assetBanner(locale: Locale, problems: readonly AssetProblem[]): BannerText | null {
  if (problems.length === 0) return null;
  return {
    summary:
      problems.length === 1
        ? t(locale, "tp.assets.summaryOne")
        : t(locale, "tp.assets.summary", { count: problems.length }),
    details: assetProblemLines(locale, problems),
  };
}

/** The status line: show name and phase (and "screen dark" during a blackout). */
export function statusText(locale: Locale, state: TeleprompterState | null): string {
  if (state === null) return t(locale, "tp.loading");
  if (state.show === null) return t(locale, "tp.phase.idle");
  const phase = t(locale, `tp.phase.${state.phase}`);
  const line =
    state.member != null
      ? t(locale, "tp.statusMember", { show: state.show.name, phase, member: state.member.name })
      : t(locale, "tp.status", { show: state.show.name, phase });
  return state.blackout ? `${line} · ${t(locale, "tp.blackoutStatus")}` : line;
}

// ---------------------------------------------------------------------------------------------
// Opening a show

/** What opening `showId` needs: nothing, or a confirmation (a show is running or paused). */
export type OpenChoice =
  | { kind: "open" }
  | { kind: "confirmOther"; current: string; phase: "live" | "paused" }
  | { kind: "confirmSame"; phase: "live" | "paused" };

export function openChoice(
  state: TeleprompterState | null,
  showId: string,
  memberId: string | null = null,
): OpenChoice {
  if (state === null || state.show === null || state.recovery !== null) return { kind: "open" };
  if (state.phase !== "live" && state.phase !== "paused") return { kind: "open" };
  // The same show for someone else (M3.9b) replaces it like another show would.
  const sameView = (state.member?.id ?? null) === memberId;
  return state.show.id === showId && sameView
    ? { kind: "confirmSame", phase: state.phase }
    : { kind: "confirmOther", current: state.show.name, phase: state.phase };
}

/** The confirmation's text. */
export function openChoiceText(locale: Locale, choice: OpenChoice, showName: string): string {
  switch (choice.kind) {
    case "confirmOther":
      return t(locale, "tp.confirm.other", {
        current: choice.current,
        show: showName,
        phase: t(locale, `tp.phase.${choice.phase}`),
      });
    case "confirmSame":
      return t(locale, "tp.confirm.same", {
        show: showName,
        phase: t(locale, `tp.phase.${choice.phase}`),
      });
    default:
      return "";
  }
}

// ---------------------------------------------------------------------------------------------
// The library check (never reloads by itself)

/** What the window says about the library's version of the open show. */
export interface LibraryNotice {
  kind: "changed" | "not_loadable" | "show_deleted";
  /** The open version the check compared (sent back by "Load the new version"). */
  snapshotId: string;
  check: ShowCheck | null;
}

export function libraryNotice(check: TeleprompterCheck): LibraryNotice | null {
  if (check.snapshotId === null) return null;
  switch (check.library) {
    case "changed":
    case "not_loadable":
    case "show_deleted":
      return { kind: check.library, snapshotId: check.snapshotId, check: check.check };
    default:
      return null;
  }
}

/** The lines of a library notice for `showName`. */
export function libraryNoticeLines(locale: Locale, n: LibraryNotice, showName: string): string[] {
  switch (n.kind) {
    case "changed":
      return [
        t(locale, "tp.changed.text", { show: showName, version: shortVersion(n.snapshotId) }),
      ];
    case "show_deleted":
      return [t(locale, "tp.deleted", { show: showName })];
    case "not_loadable": {
      const lines = [t(locale, "tp.notLoadableNow", { show: showName })];
      if (n.check !== null) lines.push(...showCheckLines(locale, n.check));
      return lines;
    }
  }
}

/** What blocks a show (unfit pages, the build error), as text lines. */
export function showCheckLines(locale: Locale, check: ShowCheck): string[] {
  const lines: string[] = [];
  if (check.unfitPages.length > 0) {
    lines.push(t(locale, "check.unfitIntro"));
    for (const u of check.unfitPages) {
      lines.push(
        t(locale, "check.unfitPage", {
          song: u.songTitle,
          arrangement: u.arrangementName,
          page: u.pageNumber,
        }),
      );
    }
  }
  lines.push(...checkErrorLines(locale, check));
  return lines;
}

/** The asset files that cannot be shown (`[]` when all are fine). */
export function assetProblemLines(locale: Locale, problems: readonly AssetProblem[]): string[] {
  if (problems.length === 0) return [];
  return [
    t(locale, "tp.assets.intro"),
    ...problems.map((p) =>
      t(locale, `tp.assets.${p.code}` as MessageKey, { hash: p.hash.slice(0, 12) }),
    ),
  ];
}

/** Why the stored session could not be restored. */
export function recoveryLines(locale: Locale, r: TeleprompterRecovery): string[] {
  const known = ["snapshot_missing", "snapshot_invalid", "state_invalid"];
  const why = known.includes(r.code)
    ? t(locale, `tp.recovery.${r.code}` as MessageKey)
    : t(locale, "tp.recovery.other", { code: r.code });
  return [why, t(locale, "tp.recovery.text")];
}

/** The notice after "Load the new version". */
export function reloadedNotice(locale: Locale, opened: TeleprompterOpened): Notice {
  if (!opened.changed) return { kind: "info", lines: [t(locale, "tp.reloadSame")] };
  return {
    kind: opened.positionMoved ? "info" : "success",
    lines: [t(locale, opened.positionMoved ? "tp.reloadedMoved" : "tp.reloaded")],
  };
}

// ---------------------------------------------------------------------------------------------
// Member view (M3.9b)

/** Whose view the window shows: "View: <member>" or "View: Band". */
export function viewAsText(locale: Locale, state: TeleprompterState | null): string {
  return state?.member != null
    ? t(locale, "tp.viewAs.member", { member: state.member.name })
    : t(locale, "tp.viewAs.band");
}

/** Why the member's view is not shown (the show runs with the band's pages). */
export function memberRecoveryText(locale: Locale, r: TeleprompterRecovery): string {
  const known = ["personal_layer_invalid", "member_deleted"];
  return known.includes(r.code)
    ? t(locale, `tp.memberRecovery.${r.code}` as MessageKey)
    : t(locale, "tp.memberRecovery.other", { code: r.code });
}

/** What the check says about the member's own versions (`null`: nothing to say). */
export interface PersonalNotice {
  kind: "changed" | "member_deleted" | "not_loadable";
  snapshotId: string;
}

export function personalNotice(check: TeleprompterCheck): PersonalNotice | null {
  if (check.snapshotId === null) return null;
  // A changed or unloadable show is said by the library notice already.
  if (check.library !== "current") return null;
  switch (check.personal) {
    case "changed":
    case "member_deleted":
    case "not_loadable":
      return { kind: check.personal, snapshotId: check.snapshotId };
    default:
      return null;
  }
}

export function personalBanner(locale: Locale, n: PersonalNotice, member: string): BannerText {
  return bannerText([t(locale, `tp.personal.${n.kind}`, { member })]);
}
