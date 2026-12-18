// Set and show builder logic (M3.4b, cs-app `sets`): durations (known time + songs without a
// length, never guessed), entry and show forms, marks, check texts and names. Pure functions;
// the screens are in setsScreens.tsx, the views in setsView.tsx.
import { t, type Locale } from "./i18n.js";
import type {
  DurationTotal,
  KeyNotation,
  SetEntryDetail,
  SetEntryInput,
  ShowCheck,
  ShowDetail,
  ShowInput,
  ShowSlotDetail,
  ShowWarning,
} from "./ipc.js";
import { normalizeBpm } from "./editModel.js";
import { displayKey } from "./keyNotation.js";
import { formatBpm } from "./viewModel.js";

// ---------------------------------------------------------------------------------------------
// Durations

/** `225` → `3:45`, `3725` → `1:02:05`. */
export function formatTotal(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rest = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${rest}` : `${m}:${rest}`;
}

/**
 * The known time, and how many songs have no length (never estimated): "48:30",
 * "48:30 + songs without length: 2", "Unknown (songs without length: 3)"; "0:00" when empty.
 */
export function durationText(locale: Locale, d: DurationTotal): string {
  const time = formatTotal(d.knownS);
  if (d.unknownCount === 0) return time;
  if (d.knownS === 0) return t(locale, "sets.durationUnknownOnly", { n: d.unknownCount });
  return t(locale, "sets.durationPartial", { time, n: d.unknownCount });
}

/** One song's length ("3:45") or "–" when unknown. */
export function entryDurationText(seconds: number | null): string {
  return seconds === null ? "–" : formatTotal(seconds);
}

// ---------------------------------------------------------------------------------------------
// Set entries

/** A mark on a set entry (pages that do not fit the stage, local drafts). */
export interface EntryMark {
  kind: "unfit" | "draft";
  text: string;
}

export function entryMarks(locale: Locale, e: SetEntryDetail): EntryMark[] {
  const marks: EntryMark[] = [];
  if (!e.fits) {
    marks.push({
      kind: "unfit",
      text:
        e.unfitPages.length > 0
          ? t(locale, "sets.mark.unfitPages", { pages: e.unfitPages.join(", ") })
          : t(locale, "sets.mark.unfit"),
    });
  }
  if (e.draftPages > 0) {
    marks.push({ kind: "draft", text: t(locale, "sets.mark.drafts", { n: e.draftPages }) });
  }
  return marks;
}

/** The arrangement played: its name, marked when it follows the song's default. */
export function arrangementText(locale: Locale, e: SetEntryDetail): string {
  return e.followsDefault
    ? t(locale, "sets.followsDefault", { arrangement: e.arrangementName })
    : e.arrangementName;
}

/** Key and BPM as the stage shows them, in the effective notation ("H · 92,5 BPM"). */
export function keyBpmText(
  locale: Locale,
  e: Pick<SetEntryDetail, "key" | "bpm">,
  notation: KeyNotation,
): string {
  const parts: string[] = [];
  if (e.key !== null) parts.push(displayKey(e.key, notation));
  if (e.bpm !== null) parts.push(t(locale, "sets.bpm", { bpm: formatBpm(e.bpm, locale) }));
  return parts.join(" · ");
}

/** The form of one entry's choices; `arrangementId` `""` follows the song's default. */
export interface EntryForm {
  arrangementId: string;
  /** Key override as typed in the effective notation (blank = none). */
  key: string;
  bpm: string;
  note: string;
}

export const EMPTY_ENTRY_FORM: EntryForm = { arrangementId: "", key: "", bpm: "", note: "" };

export function entryFormFrom(e: SetEntryDetail, notation: KeyNotation, locale: Locale): EntryForm {
  return {
    arrangementId: e.followsDefault ? "" : e.arrangementId,
    key: displayKey(e.keyOverride, notation),
    bpm: e.bpmOverride === null ? "" : formatBpm(e.bpmOverride, locale),
    note: e.note ?? "",
  };
}

function orNull(text: string): string | null {
  const v = text.trim();
  return v === "" ? null : v;
}

/** What `add_set_entry` / `update_set_entry` get (the key is read in `notation`). */
export function entryInput(form: EntryForm, notation: KeyNotation): SetEntryInput {
  const bpm = normalizeBpm(form.bpm);
  return {
    arrangementId: form.arrangementId === "" ? null : form.arrangementId,
    keyOverride: orNull(form.key),
    keyNotation: notation,
    bpmOverride: bpm === "" ? null : bpm,
    note: orNull(form.note),
  };
}

export function sameEntryForm(a: EntryForm, b: EntryForm): boolean {
  return (
    a.arrangementId === b.arrangementId &&
    a.key.trim() === b.key.trim() &&
    normalizeBpm(a.bpm) === normalizeBpm(b.bpm) &&
    a.note === b.note
  );
}

// ---------------------------------------------------------------------------------------------
// Shows

export interface ShowForm {
  name: string;
  /** `YYYY-MM-DD` or blank. */
  date: string;
  venue: string;
  notes: string;
}

export const EMPTY_SHOW_FORM: ShowForm = { name: "", date: "", venue: "", notes: "" };

export function showFormFrom(d: ShowDetail): ShowForm {
  return { name: d.name, date: d.date ?? "", venue: d.venue ?? "", notes: d.notes ?? "" };
}

export function showInput(form: ShowForm): ShowInput {
  return {
    name: form.name,
    date: orNull(form.date),
    venue: orNull(form.venue),
    notes: form.notes.trim() === "" ? null : form.notes,
  };
}

export function sameShowForm(a: ShowForm, b: ShowForm): boolean {
  return (
    a.name.trim() === b.name.trim() &&
    a.date.trim() === b.date.trim() &&
    a.venue.trim() === b.venue.trim() &&
    a.notes.trim() === b.notes.trim()
  );
}

/** `2026-12-31` in the UI language (date only, no time zone shift); other text unchanged. */
export function formatShowDate(locale: Locale, date: string | null): string {
  if (date === null) return "";
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  if (m === null) return date;
  const d = new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3])));
  return new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeZone: "UTC" }).format(d);
}

/** A slot as the show lists it: the label with the set's name, or the set's name. */
export function slotTitle(locale: Locale, slot: Pick<ShowSlotDetail, "label" | "setName">): string {
  return slot.label === null
    ? slot.setName
    : t(locale, "shows.slotLabelled", { label: slot.label, set: slot.setName });
}

/** The default name of a copy ("Main set (copy)"). */
export function copyName(locale: Locale, name: string): string {
  return t(locale, "sets.copyName", { name });
}

// ---------------------------------------------------------------------------------------------
// Stage check

/** One warning of a show check, as text. */
export function warningText(locale: Locale, w: ShowWarning): string {
  const set = w.setName ?? "";
  const song = w.songTitle ?? "";
  const arrangement = w.arrangementName ?? "";
  switch (w.code) {
    case "no_sets":
      return t(locale, "check.warn.no_sets");
    case "empty_set":
      return t(locale, "check.warn.empty_set", { set });
    case "empty_arrangement":
      return t(locale, "check.warn.empty_arrangement", { song, arrangement, set });
    case "page_draft":
      return t(locale, "check.warn.page_draft", {
        song,
        arrangement,
        page: w.pageNumber ?? "",
      });
    default:
      return t(locale, "check.warn.other", { code: String(w.code) });
  }
}

/** The headline of a check result. */
export function checkHeadline(locale: Locale, c: ShowCheck): string {
  if (c.loadable) {
    return c.warnings.length === 0
      ? t(locale, "check.ready")
      : t(locale, "check.readyWithWarnings", { n: c.warnings.length });
  }
  return t(locale, "check.blocked");
}

const CHECK_ERRORS = new Set([
  "missing_record",
  "invalid_record",
  "invalid_asset_reference",
  "unknown_voice",
]);

/** The build error of a check (besides unfit pages), localized by code, with the detail. */
export function checkErrorLines(locale: Locale, c: ShowCheck): string[] {
  if (c.error === null) return [];
  const code = CHECK_ERRORS.has(c.error.code) ? c.error.code : "other";
  return [
    t(locale, `check.error.${code}` as "check.error.other"),
    t(locale, "error.detail", { message: c.error.message }),
  ];
}

// ---------------------------------------------------------------------------------------------
// Song picker

/** The songs offered by the picker: matching `query`, at most `limit` (the list stays short). */
export function pickerSongs<T extends { title: string; artist: string | null }>(
  rows: readonly T[],
  query: string,
  limit = 50,
): { shown: T[]; more: number } {
  const terms = query
    .toLowerCase()
    .split(/\s+/)
    .filter((s) => s !== "");
  const hits = rows.filter((r) => {
    const text = `${r.title} ${r.artist ?? ""}`.toLowerCase();
    return terms.every((x) => text.includes(x));
  });
  return { shown: hits.slice(0, limit), more: Math.max(0, hits.length - limit) };
}

// ---------------------------------------------------------------------------------------------
// Order

/** The IDs with the one at `from` moved to `to` (drag and drop); `null` if nothing moves. */
export function movedTo(ids: readonly string[], from: number, to: number): string[] | null {
  if (from === to || from < 0 || to < 0 || from >= ids.length || to >= ids.length) return null;
  const out = [...ids];
  const [moved] = out.splice(from, 1);
  if (moved === undefined) return null;
  out.splice(to, 0, moved);
  return out;
}
