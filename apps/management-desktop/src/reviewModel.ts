// "Review changes" (M4.6, ADR-0019 §4.2/§4.3): pure helpers of the review views – the status
// line text, item titles, field and value texts, the removal counts and the notices after a
// decision. No IPC, no React; the texts come from i18nReview.ts and never use Git terms.
import { t, type Locale, type MessageKey } from "./i18n.js";
import {
  toCommandError,
  type CommandError,
  type DesktopApi,
  type RemovalChoice,
  type RemovalReview,
  type ReviewCounts,
  type TypeCounts,
  type VersionChoice,
  type VersionItem,
  type VersionResolution,
} from "./ipc.js";
import type { Notice } from "./viewModel.js";

/** Whether anything waits for the musician (different versions or a stopped removal). */
export function needsReview(c: ReviewCounts): boolean {
  return c.recordsWithVersions > 0 || c.removalsWaiting;
}

/** Record types with their own status text, in the order they are named. */
const STATUS_TYPES = [
  ["songs", "song"],
  ["arrangements", "arrangement"],
  ["pages", "page"],
  ["sets", "set"],
  ["shows", "show"],
] as const;

/**
 * "2 songs have different versions" (ADR-0019 §4.3): the type's own text when only one kind of
 * record differs, else a general text with the total. `null` when nothing differs.
 */
export function versionsText(locale: Locale, c: ReviewCounts): string | null {
  const n = c.recordsWithVersions;
  if (n <= 0) return null;
  for (const [field, name] of STATUS_TYPES) {
    if (c.versions[field] === n) {
      const key = `sync.review.${name}${n === 1 ? "One" : "Many"}` as MessageKey;
      return t(locale, key, { n });
    }
  }
  return n === 1 ? t(locale, "sync.review.itemsOne") : t(locale, "sync.review.itemsMany", { n });
}

/** The status line of a band with something to review (`null`: nothing to review). */
export function reviewStatusText(locale: Locale, c: ReviewCounts): string | null {
  const parts = [
    versionsText(locale, c),
    c.removalsWaiting ? t(locale, "sync.review.removals") : null,
  ].filter((p): p is string => p !== null);
  return parts.length === 0 ? null : parts.join(" · ");
}

/** The kind of a record ("Song", "Set", …). */
export function recordKind(locale: Locale, recordType: string): string {
  const key = `review.record.${recordType}` as MessageKey;
  return recordType in RECORD_TYPES ? t(locale, key) : recordType;
}

const RECORD_TYPES: Record<string, true> = {
  song: true,
  arrangement: true,
  page: true,
  set: true,
  show: true,
  member: true,
  band: true,
  personal_content: true,
  asset: true,
};

/** The name of the item as the musician knows it ("Song · Arrangement · page 2"). */
export function itemTitle(locale: Locale, item: VersionItem): string {
  const parts: string[] = [];
  switch (item.recordType) {
    case "arrangement":
      if (item.songTitle !== null) parts.push(item.songTitle);
      parts.push(item.arrangementName ?? item.name);
      break;
    case "page":
      if (item.songTitle !== null) parts.push(item.songTitle);
      if (item.arrangementName !== null) parts.push(item.arrangementName);
      if (item.pageNumber !== null)
        parts.push(t(locale, "review.item.page", { n: item.pageNumber }));
      break;
    case "personal_content":
      parts.push(item.name);
      if (item.songTitle !== null) parts.push(item.songTitle);
      if (item.arrangementName !== null) parts.push(item.arrangementName);
      break;
    default:
      parts.push(item.name);
  }
  const text = parts.filter((p) => p !== "").join(" · ");
  return text === "" ? recordKind(locale, item.recordType) : text;
}

/** The plain name used in messages ("“Song”": the item's own name, not the full path). */
export function itemName(locale: Locale, item: VersionItem): string {
  return item.name !== "" ? item.name : itemTitle(locale, item);
}

/** Field names (first path segment, as in the band library files) with their own text. */
const FIELDS: Record<string, MessageKey> = {
  title: "review.field.title",
  artist: "review.field.artist",
  bpm: "review.field.bpm",
  key: "review.field.key",
  notes: "review.field.notes",
  tags: "review.field.tags",
  time_signature: "review.field.timeSignature",
  duration_s: "review.field.duration",
  name: "review.field.name",
  bpm_override: "review.field.bpmOverride",
  key_override: "review.field.keyOverride",
  page_ids: "review.field.order",
  entries: "review.field.order",
  sets: "review.field.order",
};

/** What differs: a known field's name, the raw path otherwise, "the whole item" for none. */
export function fieldText(locale: Locale, path: string): string {
  if (path === "") return t(locale, "review.item.whole");
  const first = path.split("/")[0] ?? path;
  const key = FIELDS[first];
  return key === undefined ? path.split("/").join(" › ") : t(locale, key);
}

const MAX_VALUE_CHARS = 300;

function clip(text: string): string {
  return text.length > MAX_VALUE_CHARS ? `${text.slice(0, MAX_VALUE_CHARS)}…` : text;
}

/** A version's value as text for the comparison (`field === ""`: the whole item). */
export function valueText(locale: Locale, value: unknown, wholeItem = false): string {
  if (value === null || value === undefined) return t(locale, "review.version.removed");
  if (wholeItem) return t(locale, "review.version.kept");
  if (typeof value === "string") {
    return value === "" ? t(locale, "review.version.empty") : clip(value);
  }
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  if (Array.isArray(value)) {
    if (value.length === 0) return t(locale, "review.version.empty");
    const simple = value.every((v) => typeof v === "string" || typeof v === "number");
    return simple && value.length <= 8
      ? clip(value.join(", "))
      : t(locale, "review.version.entries", { n: value.length });
  }
  return clip(JSON.stringify(value));
}

/** "10:42" style date and time of a version. */
export function whenText(locale: Locale, ms: number): string {
  return new Intl.DateTimeFormat(locale, {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  }).format(new Date(ms));
}

/** "Alice, Dec 18, 10:42" – who made a version and when (`unknown` if neither is known). */
export function authorText(locale: Locale, by: string | null, atMs: number | null): string {
  if (by === null && atMs === null) return t(locale, "review.version.unknown");
  if (by !== null && atMs !== null) {
    return t(locale, "review.version.byAt", { by, time: whenText(locale, atMs) });
  }
  return by ?? whenText(locale, atMs ?? 0);
}

/** The removed items in total, as named in the removal sentence. */
export function removedTotal(c: TypeCounts): number {
  // Top-level items only: arrangements, pages and personal content follow their song.
  return c.members + c.songs + c.sets + c.shows;
}

const COUNT_ROWS = [
  ["members", "review.types.members"],
  ["songs", "review.types.songs"],
  ["arrangements", "review.types.arrangements"],
  ["pages", "review.types.pages"],
  ["sets", "review.types.sets"],
  ["shows", "review.types.shows"],
  ["personalContents", "review.types.personalContents"],
] as const;

/** "Songs: 3 of 12" rows for the types that would lose records. */
export function removalRows(
  locale: Locale,
  r: RemovalReview,
): { type: string; label: string; text: string }[] {
  return COUNT_ROWS.filter(([f]) => r.removed[f] > 0).map(([f, key]) => ({
    type: f,
    label: t(locale, key),
    text: t(locale, "review.removals.count", { n: r.removed[f], total: r.before[f] }),
  }));
}

/** The sentence that says who removed what and when. */
export function removalText(locale: Locale, r: RemovalReview): string {
  return t(locale, "review.removals.text", {
    by: r.removedBy,
    count: removedTotal(r.removed),
    time: whenText(locale, r.removedAtMs),
  });
}

/** The notice after a decision about different versions. */
export function resolvedNotice(
  locale: Locale,
  item: VersionItem,
  choice: VersionChoice,
  r: VersionResolution,
): Notice {
  const name = itemName(locale, item);
  if (r.alreadyResolved) {
    return { kind: "info", lines: [t(locale, "review.alreadyResolved", { name })] };
  }
  const copy = r.copy?.name ?? name;
  return {
    kind: "success",
    lines: [t(locale, `review.resolved.${choice}` as MessageKey, { name, copy })],
  };
}

/** The notice when a decision was refused: our own text per code, never the technical detail. */
export function resolveErrorNotice(locale: Locale, e: CommandError, name: string): Notice {
  const key: MessageKey =
    e.code === "in_use"
      ? "review.err.in_use"
      : e.code === "not_found"
        ? "review.err.not_found"
        : e.code === "refused"
          ? "review.err.refused"
          : "review.err.other";
  return { kind: "error", lines: [t(locale, key, { name })] };
}

/** The outcome of a decision: the notice to show and whether a record changed. */
export interface Decision {
  notice: Notice;
  /** A decision was recorded: synchronize so it reaches the band. */
  changed: boolean;
}

/** Decides about an item with different versions; a refusal becomes a notice, never a throw. */
export async function decideVersion(
  api: DesktopApi,
  locale: Locale,
  bandId: string,
  item: VersionItem,
  choice: VersionChoice,
  copyName: string,
): Promise<Decision> {
  try {
    const name = choice === "keep_both" ? copyName.trim() : "";
    const r = await api.resolveVersions(bandId, item.id, choice, name === "" ? null : name);
    return { notice: resolvedNotice(locale, item, choice, r), changed: !r.alreadyResolved };
  } catch (e) {
    return {
      notice: resolveErrorNotice(locale, toCommandError(e), itemName(locale, item)),
      changed: false,
    };
  }
}

/** Decides about a sync stopped by many removals (`false` from the app: the stop is gone). */
export async function decideRemovals(
  api: DesktopApi,
  locale: Locale,
  bandId: string,
  review: RemovalReview,
  choice: RemovalChoice,
  bandName: string,
): Promise<Decision> {
  try {
    const recorded = await api.resolveRemovals(bandId, review.id, choice);
    return recorded
      ? { notice: { kind: "success", lines: [t(locale, "review.saved")] }, changed: true }
      : { notice: { kind: "info", lines: [t(locale, "review.removals.gone")] }, changed: false };
  } catch (e) {
    return { notice: resolveErrorNotice(locale, toCommandError(e), bandName), changed: false };
  }
}

/**
 * Runs `task` now; requests made while it runs are merged into one more run afterwards (a
 * decision made during a synchronization is shared by the next run, never lost or doubled).
 * `onState` reports whether a run is in progress; `onDone` follows the last run.
 */
export function createSyncQueue(
  task: () => Promise<void>,
  onState: (running: boolean) => void,
  onDone: () => void,
): () => void {
  const run = { state: "idle" as "idle" | "running" | "queued" };
  const queued = () => run.state === "queued";
  return () => {
    if (run.state !== "idle") {
      run.state = "queued";
      return;
    }
    run.state = "running";
    onState(true);
    void (async () => {
      do {
        run.state = "running";
        try {
          await task();
        } catch {
          // The status line reports a failed synchronization; the decision is kept.
        }
      } while (queued());
      run.state = "idle";
      onState(false);
      onDone();
    })();
  };
}
