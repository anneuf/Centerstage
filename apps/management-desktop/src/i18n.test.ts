import { describe, expect, it } from "vitest";
import { asLocale, LOCALES, MESSAGES, pickLocale, t, type MessageKey } from "./i18n.js";
import {
  KEY_NOTATION_KEY,
  LOCALE_KEY,
  loadKeyNotationPreference,
  loadLocale,
  saveKeyNotationPreference,
  saveLocale,
  type LocaleStorage,
} from "./localeStore.js";
import { bandNotation, displayKey, effectiveNotation } from "./keyNotation.js";

const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("i18n", () => {
  it("has the five UI locales of ADR-0016", () => {
    expect(LOCALES).toEqual(["en", "de", "fr", "it", "es"]);
    expect(Object.keys(MESSAGES).sort()).toEqual([...LOCALES].sort());
  });

  it("every locale has every key, all non-empty, with the same placeholders as en", () => {
    const en = Object.keys(MESSAGES.en).sort() as MessageKey[];
    for (const l of LOCALES) {
      expect(Object.keys(MESSAGES[l]).sort(), l).toEqual(en);
      for (const key of en) {
        expect(MESSAGES[l][key].trim(), `${l} ${key}`).not.toBe("");
        expect(placeholders(MESSAGES[l][key]), `${l} ${key}`).toEqual(
          placeholders(MESSAGES.en[key]),
        );
      }
    }
  });

  it("fr, it and es are translated, not copies of en (except names and units)", () => {
    const same = new Set<MessageKey>([
      "app.name",
      "songs.bpm",
      "songs.none",
      "locale.en",
      "locale.de",
      "locale.fr",
      "locale.it",
      "locale.es",
      // Identical words in some languages.
      "library.pages",
      "library.sets",
      "library.arrangements",
      "songs.arrangements",
      "settings.version",
      "band.label",
      // Import preview (M3.2b): the same words in some languages.
      "group.sets",
      "field.bpm",
      "field.instruments",
      "field.date",
      "child.arrangement",
      "child.page",
      // Library editing (M3.2c): the same words, units or only placeholders.
      "label.bpm",
      "arrangements.title",
      "arrangements.defaultName",
      "arrangements.bpm",
      "fieldError.other",
      // Page editing (M3.3c): "Pages…" and "Page {n}" are French too.
      "arrangements.openPages",
      "pages.number",
      // Text import (M3.3d): a format name, a placeholder-only note and "Tempo (BPM)".
      "textImport.format.chordpro",
      "textImport.note.other",
      "textImport.meta.tempo",
      // PDFs (M3.5b): "{n} pages", "Page {n}", "File" are the same words in some languages.
      "pdf.pageCount",
      "pdf.pageCountOne",
      "pdf.page",
      "pdf.assets.colFile",
      // Members' notes on old PDFs (M3.5b part 2): "Arrangement", "Page" (fr).
      "pdf.personal.colArrangement",
      "pdf.personal.colPage",
      // Sets and shows (M3.4b): "Set(s)", units, placeholder-only texts.
      "sets.title",
      "sets.col.name",
      "shows.col.sets",
      "sets.bpm",
      "sets.entryWhat",
      "shows.slotLabelled",
      "entry.arrangement",
      "shows.col.date",
      "shows.date",
      "shows.notes",
      "entry.note",
      "sets.total",
      // Canvas pages (M3.6c): "Image n" (fr), "{element}: {problem}" (it, es).
      "canvas.element.image",
      "problem.inElement",
      // Teleprompter (M3.7c): "Page", "Pause" (fr), "Teleprompter" (es), placeholder-only.
      "tp.prevPage",
      "tp.nextPage",
      "tp.pause",
      "tp.menu",
      "tp.title",
      "tp.status",
      "tp.goto.setFallback",
      // Sharing (M4.5b): "Server", "Band", "Link" (it), "Invitation" (fr), a dash.
      "signin.server",
      "signin.fixedHost",
      "join.paste",
      "join.fact.band",
      "join.fact.host",
      "invite.link",
      "diag.col.band",
      "diag.col.host",
      "diag.none",
      // Review changes (M4.6): "page", "Set", "Arrangement", "Band", "File", "tempo", "notes" and
      // placeholder-only texts are the same word in some of fr/it/es.
      "review.item.page",
      "review.version.byAt",
      "review.record.arrangement",
      "review.record.page",
      "review.record.set",
      "review.record.band",
      "review.record.asset",
      "review.field.bpm",
      "review.field.notes",
      "review.types.arrangements",
      "review.types.pages",
      "review.types.sets",
    ]);
    for (const l of ["fr", "it", "es"] as const) {
      for (const key of Object.keys(MESSAGES.en) as MessageKey[]) {
        if (same.has(key)) continue;
        expect(MESSAGES[l][key], `${l} ${key}`).not.toBe(MESSAGES.en[key]);
      }
    }
  });

  it("names every language in its own language, the same in every locale", () => {
    for (const l of LOCALES) {
      expect(t(l, "locale.fr")).toBe("Français");
      expect(t(l, "locale.it")).toBe("Italiano");
      expect(t(l, "locale.es")).toBe("Español");
    }
  });

  it("has a headline for every backend error code", () => {
    for (const code of [
      "invalid_argument",
      "unknown_band",
      "refused",
      "stale_preview",
      "busy",
      "failed",
      "library_unavailable",
      "invalid_input",
      "not_found",
      "stale_record",
      "in_use",
      "undo_not_possible",
    ]) {
      expect(`error.${code}` in MESSAGES.en).toBe(true);
    }
  });

  it("translates the shell's main labels", () => {
    expect(t("de", "nav.library")).toBe("Bibliothek");
    expect(t("de", "nav.settings")).toBe("Einstellungen");
    expect(t("fr", "nav.library")).toBe("Bibliothèque");
    expect(t("it", "nav.settings")).toBe("Impostazioni");
    expect(t("es", "nav.library")).toBe("Biblioteca");
    expect(t("en", "import.button")).toBe("Import band data…");
    expect(t("en", "songs.count", { shown: 2, total: 5 })).toBe("2 of 5 songs");
    expect(t("de", "songs.count", { shown: 2, total: 5 })).toBe("2 von 5 Songs");
    expect(t("fr", "songs.count", { shown: 2, total: 5 })).toBe("2 sur 5 morceaux");
    expect(t("it", "songs.count", { shown: 2, total: 5 })).toBe("2 di 5 brani");
    expect(t("es", "songs.count", { shown: 2, total: 5 })).toBe("2 de 5 canciones");
    expect(t("en", "error.detail")).toBe("Details: {message}");
  });

  it("has a non-blank title suffix for 'keep both' copies, within the backend limit", () => {
    for (const l of LOCALES) {
      const suffix = t(l, "preview.copySuffix");
      expect(suffix.startsWith(" "), l).toBe(true);
      expect(suffix.trim().length, l).toBeGreaterThan(0);
      expect([...suffix].length, l).toBeLessThanOrEqual(40); // MAX_COPY_SUFFIX_CHARS
    }
  });
});

describe("locale detection", () => {
  it("accepts exactly the five locale codes", () => {
    for (const l of LOCALES) expect(asLocale(l)).toBe(l);
    for (const bad of ["pt", "EN", "de-DE", "", null, undefined]) expect(asLocale(bad)).toBeNull();
  });

  it("picks the stored locale, else the OS language if supported, else English", () => {
    expect(pickLocale("de", ["en-US"])).toBe("de");
    expect(pickLocale("en", ["de-DE"])).toBe("en");
    expect(pickLocale("es", ["fr-FR"])).toBe("es");
    expect(pickLocale(null, ["de-CH", "en"])).toBe("de");
    expect(pickLocale(null, ["fr-CA"])).toBe("fr");
    expect(pickLocale(null, ["it"])).toBe("it");
    expect(pickLocale(null, ["es-419"])).toBe("es");
    expect(pickLocale(null, ["ES_es"])).toBe("es");
    // Unsupported OS language → English (not the second language in the list).
    expect(pickLocale(null, ["pt-BR", "de"])).toBe("en");
    expect(pickLocale("pt", ["fr-FR"])).toBe("fr");
    expect(pickLocale(null, [])).toBe("en");
  });
});

describe("language picker persistence", () => {
  function fakeStorage(initial: Record<string, string> = {}) {
    const data = new Map(Object.entries(initial));
    const s: LocaleStorage = {
      getItem: (k) => data.get(k) ?? null,
      setItem: (k, v) => void data.set(k, v),
    };
    return { s, data };
  }

  it("stores the choice under its key and restores it on the next start", () => {
    const { s, data } = fakeStorage();
    expect(loadLocale(s, ["en-US"])).toBe("en");
    expect(saveLocale(s, "it")).toBe(true);
    expect(data.get(LOCALE_KEY)).toBe("it");
    // Next start: the stored choice beats the OS language.
    expect(loadLocale(s, ["de-DE"])).toBe("it");
  });

  it("ignores an unknown stored value and falls back to the OS language", () => {
    const { s } = fakeStorage({ [LOCALE_KEY]: "klingon" });
    expect(loadLocale(s, ["es-ES"])).toBe("es");
  });

  it("survives missing or broken storage", () => {
    const broken: LocaleStorage = {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("quota");
      },
    };
    expect(loadLocale(broken, ["fr-FR"])).toBe("fr");
    expect(saveLocale(broken, "fr")).toBe(false);
    expect(loadLocale(null, ["it-IT"])).toBe("it");
    expect(saveLocale(null, "it")).toBe(false);
  });
});

describe("key notation preference", () => {
  function fakeStorage(initial: Record<string, string> = {}) {
    const data = new Map(Object.entries(initial));
    const s: LocaleStorage = {
      getItem: (k) => data.get(k) ?? null,
      setItem: (k, v) => void data.set(k, v),
    };
    return { s, data };
  }

  it("follows the band when nothing was chosen, even with a German UI", () => {
    const { s } = fakeStorage({ [LOCALE_KEY]: "de" });
    expect(loadLocale(s, ["de-DE"])).toBe("de");
    expect(loadKeyNotationPreference(s)).toBe("band");
    expect(loadKeyNotationPreference(null)).toBe("band");
  });

  it("keeps an explicit choice stored by M3.2d", () => {
    for (const stored of ["english", "german"] as const) {
      expect(loadKeyNotationPreference(fakeStorage({ [KEY_NOTATION_KEY]: stored }).s)).toBe(stored);
    }
  });

  it("stores the choice under its own key and restores it on the next start", () => {
    const { s, data } = fakeStorage();
    expect(saveKeyNotationPreference(s, "german")).toBe(true);
    expect(data.get(KEY_NOTATION_KEY)).toBe("german");
    expect(data.has(LOCALE_KEY)).toBe(false);
    expect(loadKeyNotationPreference(s)).toBe("german");
    expect(saveKeyNotationPreference(s, "english")).toBe(true);
    expect(loadKeyNotationPreference(s)).toBe("english");
    // "Use the band setting" is a choice too and replaces an explicit notation.
    expect(saveKeyNotationPreference(s, "band")).toBe(true);
    expect(data.get(KEY_NOTATION_KEY)).toBe("band");
    expect(loadKeyNotationPreference(s)).toBe("band");
  });

  it("reads an unknown stored value as following the band", () => {
    for (const bad of ["German", "de", "", "h", "Band"]) {
      expect(loadKeyNotationPreference(fakeStorage({ [KEY_NOTATION_KEY]: bad }).s), bad).toBe(
        "band",
      );
    }
  });

  it("survives missing or broken storage", () => {
    const broken: LocaleStorage = {
      getItem: () => {
        throw new Error("blocked");
      },
      setItem: () => {
        throw new Error("quota");
      },
    };
    expect(loadKeyNotationPreference(broken)).toBe("band");
    expect(saveKeyNotationPreference(broken, "german")).toBe(false);
    expect(saveKeyNotationPreference(null, "german")).toBe(false);
  });
});

describe("effective key notation (ADR-0018)", () => {
  const german = { keyNotation: "german" as const };
  const english = { keyNotation: "english" as const };

  it("uses the band setting unless the user chose a notation", () => {
    expect(effectiveNotation("band", german)).toBe("german");
    expect(effectiveNotation("band", english)).toBe("english");
    expect(effectiveNotation("english", german)).toBe("english");
    expect(effectiveNotation("german", english)).toBe("german");
  });

  it("falls back to English without a band or with an unknown value", () => {
    expect(effectiveNotation("band", null)).toBe("english");
    expect(effectiveNotation("band", undefined)).toBe("english");
    expect(bandNotation({ keyNotation: "solfege" as never })).toBe("english");
    expect(effectiveNotation("german", null)).toBe("german");
  });

  it("shows stored English keys in the notation, keeping their meaning", () => {
    expect(displayKey("B", "german")).toBe("H");
    expect(displayKey("Bb", "german")).toBe("B");
    expect(displayKey("Bm", "german")).toBe("Hm");
    expect(displayKey("Bbm", "german")).toBe("Bm");
    expect(displayKey("F#m", "german")).toBe("F#m");
    expect(displayKey("B", "english")).toBe("B");
    expect(displayKey(null, "german")).toBe("");
    // Not a key (e.g. legacy free text): shown as stored.
    expect(displayKey("open", "german")).toBe("open");
  });
});
