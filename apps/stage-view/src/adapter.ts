// Pure adapter: cs-snapshot body + cs-live `View` → `StageViewModel`. No navigation logic here;
// the position always comes from cs-live (the stage server is authoritative, ADR-0006).
import type { KeyNotation, MusicalKey } from "@cs/contracts";
import { stageLocale } from "./i18n.js";
import type { LiveView, NextSongModel, SetlistRow, SnapshotBody, StageViewModel } from "./model.js";

/** Rows of the setlist column (legacy layout spec, "Window of 20 titles"). */
export const SETLIST_WINDOW = 20;
/** 1-based row the current song sits on once the list scrolls. */
export const SETLIST_CURRENT_ROW = 10;

/**
 * Legacy windowing rule: with at most 20 titles all are shown. With more, the window scrolls so
 * the current song sits on row 10, clamped at both ends: rows 1–20 while the current song is
 * among the first 10, the last 20 titles once it is within the last 10.
 * Returns the half-open entry range `[start, end)`.
 */
export function setlistWindow(count: number, current: number): { start: number; end: number } {
  if (count <= SETLIST_WINDOW) return { start: 0, end: count };
  const wanted = current - (SETLIST_CURRENT_ROW - 1);
  const start = Math.min(Math.max(wanted, 0), count - SETLIST_WINDOW);
  return { start, end: start + SETLIST_WINDOW };
}

/** The band's key notation from the snapshot (ADR-0018): missing or unknown = English. */
export function snapshotNotation(band: SnapshotBody["band"]): KeyNotation {
  return band.key_notation === "german" ? "german" : "english";
}

/**
 * A canonical (English) tonic in `notation`: German shows B natural as `H` (`H#` for B sharp) and
 * B flat as `B`; every other tonic is the same in both. English returns the tonic unchanged.
 */
export function formatTonic(tonic: string, notation: KeyNotation): string {
  if (notation !== "german" || !tonic.startsWith("B")) return tonic;
  const accidental = tonic.slice(1);
  if (accidental === "b" || accidental === "♭") return "B";
  return "H" + accidental;
}

/**
 * `MusicalKey` display like cs-domain `Display`: tonic + "m" for minor (`Em`, `F#`, `Bbm`), in
 * the band's notation (German: `H`, `Hm`, `B` = B flat, `Bm` = B flat minor).
 */
export function formatKey(key: MusicalKey | null, notation: KeyNotation = "english"): string {
  if (!key) return "";
  return formatTonic(key.tonic, notation) + (key.mode === "minor" ? "m" : "");
}

/** BPM display; unknown = empty (legacy showed `0`, layout requirement 4). */
export function formatBpm(bpm: number | null): string {
  return bpm === null || bpm <= 0 ? "" : String(bpm);
}

export function toStageViewModel(snapshot: SnapshotBody, view: LiveView): StageViewModel {
  const set = snapshot.sets[view.position.set_index];
  const entries = set?.entries ?? [];
  const entryId = view.entry?.entry_id ?? null;
  const entry = entryId === null ? undefined : entries.find((e) => e.entry_id === entryId);
  const currentIndex = entry ? view.entry_index : -1;

  const { start, end } = setlistWindow(entries.length, currentIndex);
  const setlist: SetlistRow[] = entries.slice(start, end).map((e, i) => ({
    index: start + i,
    title: e.title,
    current: start + i === currentIndex,
  }));

  const pageId = view.empty_page ? undefined : entry?.page_ids[view.page - 1];
  const page = pageId === undefined ? undefined : snapshot.pages.find((p) => p.id === pageId);

  let next: NextSongModel | null = null;
  if (view.next) {
    const nextId = view.next.entry?.entry_id;
    const nextEntry = snapshot.sets[view.next.set_index]?.entries.find(
      (e) => e.entry_id === nextId,
    );
    next = {
      title: nextEntry?.title ?? "",
      setLabel: view.next.set_label,
      crossesSet: view.next.crosses_set,
    };
  }

  return {
    locale: stageLocale(snapshot.band.locale),
    phase: view.phase,
    blackout: view.blackout,
    showName: snapshot.show.name,
    setLabel: view.set_label,
    setlist,
    title: entry?.title ?? "",
    key: formatKey(entry?.key ?? null, snapshotNotation(snapshot.band)),
    bpm: formatBpm(entry?.bpm ?? null),
    pageLabel: `${view.page}/${view.page_count}`,
    page: page ? { document: page.document, style: page.style, design: page.design } : null,
    voices: snapshot.band.voice_palette,
    next,
  };
}
