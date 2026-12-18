// Device-local display preferences: the UI language (M3.1b, ADR-0016) and the personal key
// notation choice (M3.2d, ADR-0018). Stored in the webview's `localStorage` of the app's own
// origin – no IPC command, nothing on the Rust side (SECURITY.md). Holds only the codes; a
// missing, unreadable or unknown value falls back to the OS language / the band's notation.
import { pickLocale, type Locale } from "./i18n.js";
import type { KeyNotationPreference } from "./keyNotation.js";

/** `localStorage` key of the chosen UI language. */
export const LOCALE_KEY = "cs.desktop.locale";

/** The part of `Storage` used here (tests pass a fake). */
export type LocaleStorage = Pick<Storage, "getItem" | "setItem">;

/** The UI language to start with: the stored choice, else the OS language, else English. */
export function loadLocale(storage: LocaleStorage | null, languages: readonly string[]): Locale {
  let stored: string | null = null;
  try {
    stored = storage?.getItem(LOCALE_KEY) ?? null;
  } catch {
    // Storage blocked or broken: use the OS language.
  }
  return pickLocale(stored, languages);
}

/** Remembers `locale` on this device; returns false if it could not be stored. */
export function saveLocale(storage: LocaleStorage | null, locale: Locale): boolean {
  try {
    if (!storage) return false;
    storage.setItem(LOCALE_KEY, locale);
    return true;
  } catch {
    // Not persisted (quota, blocked); the choice still applies until the app closes.
    return false;
  }
}

/** `localStorage` key of the personal key notation choice. */
export const KEY_NOTATION_KEY = "cs.desktop.keyNotation";

/**
 * The personal key notation choice to start with (ADR-0018): `"english"` / `"german"` if the user
 * chose one (also values stored by M3.2d, which were only written on an explicit choice), else
 * `"band"` – follow the current band's setting. A missing, unreadable or unknown value is
 * `"band"`.
 */
export function loadKeyNotationPreference(storage: LocaleStorage | null): KeyNotationPreference {
  let stored: string | null = null;
  try {
    stored = storage?.getItem(KEY_NOTATION_KEY) ?? null;
  } catch {
    // Storage blocked or broken: follow the band.
  }
  return stored === "german" || stored === "english" ? stored : "band";
}

/**
 * Remembers `preference` on this device (`"band"` is stored as such, so "follow the band" is a
 * choice too); returns false if it could not be stored.
 */
export function saveKeyNotationPreference(
  storage: LocaleStorage | null,
  preference: KeyNotationPreference,
): boolean {
  try {
    if (!storage) return false;
    storage.setItem(KEY_NOTATION_KEY, preference);
    return true;
  } catch {
    // Not persisted; the choice still applies until the app closes.
    return false;
  }
}
