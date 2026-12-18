// Band sharing (M4.5b, ADR-0019): pure helpers of the sharing views – the sync status texts
// (ADR-0019 §4.3), the share and join steps, stop messages, invite facts and the message to
// forward. No IPC, no React; the texts come from i18nSharing.ts and never use Git terms.
import { t, type Locale, type MessageKey } from "./i18n.js";
import type {
  AutoSyncResult,
  CommandError,
  DesktopApi,
  InviteLink,
  InviteMade,
  JoinPreview,
  OperationView,
  SetupStep,
  SyncStatusView,
  UploadView,
} from "./ipc.js";
import { reviewStatusText } from "./reviewModel.js";
import type { Notice } from "./viewModel.js";

/** Permissions to tick for an access token on a Gitea server (technical names, ADR-0019 §1.3). */
export const TOKEN_PERMISSIONS: readonly string[] = ["write:repository", "write:user"];

/** Redirect address an administrator registers for the app (ADR-0019 §1.2). */
export const REDIRECT_URI = "http://127.0.0.1/callback";

/** The steps of "Share this band", in order (the step reached is recorded by the app). */
export const SHARE_STEPS: readonly SetupStep[] = [
  "signed_in",
  "name_chosen",
  "created",
  "protected",
  "member_ready",
  "uploaded",
  "linked",
];

/** What the join screen says about the host's answer (`preview_join`, M4.9d). */
export interface PreviewNotice {
  kind: "warn" | "info";
  text: string;
}

/**
 * The warnings (and the one explanation) for a join preview: a public library, an owner who is
 * not a known leader of the band, no visible library or an expired invitation warn; a waiting
 * invitation explains that joining accepts it. No Git terms.
 */
export function previewNotices(locale: Locale, p: JoinPreview): PreviewNotice[] {
  const out: PreviewNotice[] = [];
  if (p.private === false) out.push({ kind: "warn", text: t(locale, "join.warn.public") });
  if (p.ownerIsKnownLeader === false) {
    out.push({
      kind: "warn",
      text: t(locale, "join.warn.notLeader", { owner: p.ownerLogin ?? "?" }),
    });
  }
  if (p.access === "not_visible") {
    out.push({ kind: "warn", text: t(locale, "join.warn.notVisible") });
  } else if (p.access === "invitation_expired") {
    out.push({ kind: "warn", text: t(locale, "join.warn.expired") });
  } else if (p.access === "invitation_pending") {
    out.push({ kind: "info", text: t(locale, "join.info.pending") });
  }
  return out;
}

/** The steps of "Join a band". */
export const JOIN_STEPS: readonly SetupStep[] = ["signed_in", "downloaded", "linked"];

export type StepState = "done" | "current" | "todo";

/**
 * Each step's state: steps up to `reached` are done, the next one runs (while `running`),
 * the rest wait. `reached === null`: nothing recorded yet.
 */
export function stepStates(
  steps: readonly SetupStep[],
  reached: SetupStep | null,
  running: boolean,
): StepState[] {
  const at = reached === null ? -1 : steps.indexOf(reached);
  return steps.map((_, i) => (i <= at ? "done" : i === at + 1 && running ? "current" : "todo"));
}

/** Text of a step (share or join). */
export function stepText(locale: Locale, kind: "share" | "join", step: SetupStep): string {
  return t(locale, `${kind}.step.${step}` as MessageKey);
}

/** Megabytes with one decimal below 10 MB (locale number format). */
export function megabytes(locale: Locale, bytes: number): string {
  const mb = bytes / 1_000_000;
  return new Intl.NumberFormat(locale, {
    maximumFractionDigits: mb < 10 ? 1 : 0,
    minimumFractionDigits: 0,
  }).format(mb);
}

/** "Uploading 12 of 80 MB" (or the file count when the bytes are not known yet). */
export function uploadText(locale: Locale, u: UploadView): string {
  if (u.bytesTotal > 0) {
    return t(locale, "sync.uploading", {
      done: megabytes(locale, u.bytesDone),
      total: megabytes(locale, u.bytesTotal),
    });
  }
  return t(locale, "sync.uploadingFiles", { done: u.assetsDone, total: u.assetsTotal });
}

/** "10:42" today, else the date and time (the UI language's format). */
export function timeText(locale: Locale, ms: number, now: number = Date.now()): string {
  const d = new Date(ms);
  const sameDay = new Date(now).toDateString() === d.toDateString();
  return new Intl.DateTimeFormat(
    locale,
    sameDay
      ? { hour: "2-digit", minute: "2-digit" }
      : { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" },
  ).format(d);
}

/** "3 changes pending" / "1 change pending" / `null` when none. */
export function pendingText(locale: Locale, n: number): string | null {
  if (n <= 0) return null;
  return n === 1 ? t(locale, "sync.pendingOne") : t(locale, "sync.pending", { n });
}

/** Reasons of `needs_attention` with their own text (others: the general text). */
const ATTENTION: readonly string[] = [
  "sign_in_required",
  "access_removed",
  "read_only",
  "needs_review",
  "server_limit",
  "busy",
  "tls",
];

/**
 * The status line of a band (ADR-0019 §4.3), `kind` for its look. `running` is the running
 * operation of this band (upload progress while syncing).
 */
export function syncStatusText(
  locale: Locale,
  s: SyncStatusView,
  running: OperationView | null,
  now: number = Date.now(),
): { text: string; kind: "ok" | "busy" | "warn" | "error" | "plain" } {
  const host = s.hostName ?? "";
  const pending = pendingText(locale, s.pendingChanges);
  switch (s.state) {
    case "not_shared":
      return { text: t(locale, "sync.notShared"), kind: "plain" };
    case "syncing": {
      const up = running?.upload;
      const text =
        up && up.bytesTotal > 0 && up.bytesDone < up.bytesTotal
          ? `${t(locale, "sync.running")} ${uploadText(locale, up)}`
          : t(locale, "sync.running");
      return { text, kind: "busy" };
    }
    case "not_yet":
      return { text: pending ?? t(locale, "sync.notYet"), kind: "plain" };
    case "synced":
      if (pending !== null) return { text: pending, kind: "plain" };
      return {
        text:
          s.lastSyncMs === null
            ? t(locale, "sync.upToDateNow")
            : t(locale, "sync.upToDate", { time: timeText(locale, s.lastSyncMs, now) }),
        kind: "ok",
      };
    case "offline":
      return {
        text:
          s.pendingChanges === 1
            ? t(locale, "sync.offlinePendingOne")
            : s.pendingChanges > 1
              ? t(locale, "sync.offlinePending", { n: s.pendingChanges })
              : t(locale, "sync.offline"),
        kind: "warn",
      };
    case "local_storage":
      return { text: t(locale, "sync.localStorage"), kind: "error" };
    case "needs_review":
      return {
        text: reviewStatusText(locale, s.review) ?? t(locale, "sync.attention.needs_review"),
        kind: "warn",
      };
    case "needs_attention": {
      const reason = s.reason ?? "";
      const key = (
        ATTENTION.includes(reason) ? `sync.attention.${reason}` : "sync.attention.other"
      ) as MessageKey;
      return { text: t(locale, key, { host }), kind: "error" };
    }
  }
}

/** Error codes with their own stop message in the share/join dialogs. */
const STOPS: readonly string[] = [
  "not_private",
  "no_free_name",
  "name_taken",
  "offline",
  "sign_in_required",
  "account_mismatch",
  "host_mismatch",
  "server_limit",
  "local_storage",
  "access_removed",
  "no_access",
  "repository_replaced",
  "already_linked",
  "band_already_local",
  "read_only",
  "needs_review",
  "busy",
  "tls",
  "not_a_host",
  "unsupported_host",
  "invalid_address",
  "client_id_required",
  "invalid_token",
  "sign_in_timed_out",
  "sign_in_denied",
  "scope_conflict",
  "credential_store",
  "browser_failed",
  "invalid_invite",
  "invite_too_new",
  "not_configured",
  "invitation_expired",
  "code_not_found",
  "code_ambiguous",
  "unknown_host_user",
  "host_refused",
  "not_found_on_host",
  "setup_conflict",
  "member_taken",
  "member_inactive",
  "download_too_large",
];

/**
 * A stop message for a sharing error: our own text per code (with the host), never the
 * backend's technical detail (that goes to Diagnostics, ADR-0019 §4.3).
 */
export function stopNotice(
  locale: Locale,
  e: CommandError,
  params: { host?: string; login?: string; actual?: string } = {},
): Notice {
  const vars = { host: params.host ?? "", login: params.login ?? "", actual: params.actual ?? "" };
  if (e.code === "wrong_account") {
    return {
      kind: "error",
      lines: [t(locale, "stop.wrong_account", vars), t(locale, "stop.wrong_account.hint")],
    };
  }
  const key = (STOPS.includes(e.code) ? `stop.${e.code}` : "stop.other") as MessageKey;
  return { kind: "error", lines: [t(locale, key, vars)] };
}

/**
 * The Stop button of a running share or join: asks the app to stop the band's running
 * operation (the app then aborts the transfer itself, M4.8). `false`: the request failed.
 */
export async function requestStop(
  api: Pick<DesktopApi, "cancelBandSetup">,
  bandId: string,
): Promise<boolean> {
  try {
    await api.cancelBandSetup(bandId);
    return true;
  } catch {
    return false;
  }
}

/** The facts of an invitation, as label/value pairs. */
export function inviteFacts(locale: Locale, i: InviteLink): { label: string; value: string }[] {
  const facts = [
    { label: t(locale, "join.fact.band"), value: i.bandName },
    { label: t(locale, "join.fact.from"), value: i.from },
    { label: t(locale, "join.fact.host"), value: i.hostName },
    { label: t(locale, "join.fact.login"), value: i.login },
  ];
  if (i.issued !== null) facts.push({ label: t(locale, "join.fact.issued"), value: i.issued });
  return facts;
}

/** The message the leader forwards (messenger, e-mail): what to do, the link and the code. */
export function inviteMessage(locale: Locale, made: InviteMade, name: string): string {
  return [
    t(locale, "invite.message.hello", { name }),
    t(locale, "invite.message.how", { band: made.bandName }),
    made.link,
    t(locale, "invite.message.code", { code: made.code }),
  ].join("\n");
}

/** How often the automatic sync asks whether a band is due (ms; M4.5c, ADR-0019 §4.1). */
export const AUTO_SYNC_MS = 60_000;

/** Timer and focus hooks of {@link startAutoSync} (the window in the app, fakes in tests). */
export interface AutoSyncHost {
  setInterval: (run: () => void, ms: number) => unknown;
  clearInterval: (id: unknown) => void;
  /** Calls `run` when the window gets the focus; returns the unsubscribe function. */
  onFocus: (run: () => void) => () => void;
}

/**
 * The automatic sync (M4.5c): calls `autoSync` at once, every {@link AUTO_SYNC_MS} and on
 * focus, never while the previous call is still running (the app itself also runs one sync at
 * a time and pauses while a share or join runs); `onSynced` after a call that synchronized a
 * band. Returns the stop function.
 */
export function startAutoSync(
  autoSync: () => Promise<AutoSyncResult>,
  onSynced: () => void,
  host: AutoSyncHost,
  everyMs: number = AUTO_SYNC_MS,
): () => void {
  let alive = true;
  let inFlight = false;
  const run = () => {
    if (!alive || inFlight) return;
    inFlight = true;
    autoSync().then(
      (r) => {
        inFlight = false;
        if (alive && r.synced.length > 0) onSynced();
      },
      () => {
        inFlight = false;
      },
    );
  };
  run();
  const id = host.setInterval(run, everyMs);
  const off = host.onFocus(run);
  return () => {
    alive = false;
    host.clearInterval(id);
    off();
  };
}
