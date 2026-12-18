// Pure view-model functions of the library screen (tested without a DOM).
import { t, type Locale, type MessageKey } from "./i18n.js";
import type { BandEntry, CommandError, KeyNotation, LibrarySummary, SongRow } from "./ipc.js";
import { displayKey } from "./keyNotation.js";

/** Longest search text accepted (same limit as the backend's `list_songs`). */
export const MAX_QUERY_CHARS = 200;

/** Lower-cased search terms (whitespace-separated, at most `MAX_QUERY_CHARS` characters). */
export function searchTerms(query: string): string[] {
  return query.slice(0, MAX_QUERY_CHARS).toLowerCase().split(/\s+/).filter(Boolean);
}

/**
 * Songs whose title or artist contains every search term (case-insensitive) – the same rule as
 * the backend's `list_songs(query)`. The order of `rows` is kept.
 */
export function filterSongs(rows: readonly SongRow[], query: string): SongRow[] {
  const terms = searchTerms(query);
  if (terms.length === 0) return [...rows];
  return rows.filter((r) => {
    const title = r.title.toLowerCase();
    const artist = (r.artist ?? "").toLowerCase();
    return terms.every((term) => title.includes(term) || artist.includes(term));
  });
}

/** Display values of one song row. */
export interface SongRowView {
  id: string;
  title: string;
  artist: string;
  key: string;
  bpm: string;
  arrangements: string;
}

/** Tempo for display: decimal point in English, decimal comma in de/fr/it/es (`92,5`). */
export function formatBpm(bpm: string, locale: Locale): string {
  return locale === "en" ? bpm : bpm.replace(".", ",");
}

/** Display values of a row; the key in `notation` (the notation in effect, ADR-0018). */
export function songRowView(
  row: SongRow,
  locale: Locale,
  notation: KeyNotation = "english",
): SongRowView {
  const none = t(locale, "songs.none");
  return {
    id: row.id,
    title: row.title,
    // Blank metadata (e.g. an artist of only spaces) shows the same dash as missing metadata.
    artist: row.artist?.trim() ? row.artist : none,
    key: row.key?.trim() ? displayKey(row.key, notation) : none,
    bpm: row.bpm === null ? none : formatBpm(row.bpm, locale),
    arrangements: String(row.arrangements),
  };
}

/** The overview figures in display order. */
export function summaryItems(
  summary: LibrarySummary,
): { key: MessageKey; value: number; id: keyof LibrarySummary }[] {
  const order: [keyof LibrarySummary, MessageKey][] = [
    ["songs", "library.songs"],
    ["arrangements", "library.arrangements"],
    ["pages", "library.pages"],
    ["sets", "library.sets"],
    ["shows", "library.shows"],
    ["assets", "library.assets"],
  ];
  return order.map(([id, key]) => ({ id, key, value: summary[id] }));
}

/** Keeps the selected band if it still exists, else the first band, else `null`. */
export function pickBand(bands: readonly BandEntry[], selected: string | null): string | null {
  if (selected !== null && bands.some((b) => b.id === selected)) return selected;
  return bands[0]?.id ?? null;
}

/** A button in a notice (e.g. "Undo" after an edit). */
export interface NoticeAction {
  label: string;
  /** Accessible name when the visible label alone is ambiguous ("Undo: Song “X” changed"). */
  ariaLabel?: string;
  onClick: () => void;
}

/** A user-facing message: one or more lines, and whether it reports a problem. */
export interface Notice {
  kind: "info" | "success" | "error";
  lines: string[];
  action?: NoticeAction;
}

/** The message for a failed command: headline by code + the backend's detail. */
export function errorNotice(error: CommandError, locale: Locale): Notice {
  const headline = t(locale, `error.${error.code}`);
  return {
    kind: "error",
    lines: [headline, t(locale, "error.detail", { message: error.message })],
  };
}

/** The message when the folder dialog or the preview was closed without importing. */
export function cancelledNotice(locale: Locale): Notice {
  return { kind: "info", lines: [t(locale, "import.cancelled")] };
}
