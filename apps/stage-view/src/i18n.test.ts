import { describe, expect, it } from "vitest";
import {
  asLocale,
  LOCALES,
  MESSAGES,
  pickLocale,
  stageLocale,
  t,
  type MessageKey,
} from "./i18n.js";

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

  it("keeps the stage markers short, upper case and on one line", () => {
    for (const l of LOCALES) {
      for (const key of ["paused", "offline"] as const) {
        const word = MESSAGES[l][key];
        expect(word, `${l} ${key}`).toBe(word.toUpperCase());
        expect(word.length, `${l} ${key}`).toBeLessThanOrEqual(12);
        expect(word, `${l} ${key}`).not.toMatch(/\n/);
      }
    }
  });

  it("contains the keys the live view and admin use", () => {
    for (const k of [
      "paused",
      "offline",
      "admin.title",
      "connection.disconnected",
      "phase.prepared",
      "reason.boundary",
      "reason.stale",
      "action.end_confirm",
      "load.failed",
    ]) {
      for (const l of LOCALES) expect(k in MESSAGES[l], `${l} ${k}`).toBe(true);
    }
  });

  it("replaces placeholders", () => {
    expect(t("en", "status.pageValue", { page: 2, count: 3 })).toBe("2 / 3");
    expect(t("de", "shows.sets", { count: 4 })).toBe("4 Sets");
    expect(t("fr", "shows.sets", { count: 4 })).toBe("4 sets");
    expect(t("it", "load.failed", { error: "x" })).toBe("Impossibile caricare il concerto: x");
    expect(t("es", "outcome.accepted", { action: "Pausa" })).toBe("Hecho: Pausa.");
    expect(t("en", "load.failed")).toBe("Could not load the show: {error}");
  });
});

describe("locale detection", () => {
  it("accepts exactly the five locale codes", () => {
    for (const l of LOCALES) expect(asLocale(l)).toBe(l);
    for (const bad of ["pt", "DE", "fr-FR", "", null, undefined]) expect(asLocale(bad)).toBeNull();
  });

  it("uses the band locale on stage, English for anything else", () => {
    for (const l of LOCALES) expect(stageLocale(l)).toBe(l);
    expect(stageLocale("pt")).toBe("en");
    expect(stageLocale(undefined)).toBe("en");
    expect(stageLocale(null)).toBe("en");
  });

  it("picks the admin locale from ?lang, else the browser language if supported", () => {
    expect(pickLocale("de", ["en-US"])).toBe("de");
    expect(pickLocale("en", ["de-DE"])).toBe("en");
    expect(pickLocale("fr", ["de-DE"])).toBe("fr");
    expect(pickLocale("it", [])).toBe("it");
    expect(pickLocale("es", ["en"])).toBe("es");
    expect(pickLocale(null, ["de-AT", "en"])).toBe("de");
    expect(pickLocale(null, ["fr-CH"])).toBe("fr");
    expect(pickLocale(null, ["it-IT"])).toBe("it");
    expect(pickLocale(null, ["es-MX"])).toBe("es");
    expect(pickLocale("pt", ["es-ES"])).toBe("es");
    expect(pickLocale(null, ["pt-PT", "de"])).toBe("en");
    expect(pickLocale(null, [])).toBe("en");
  });
});
