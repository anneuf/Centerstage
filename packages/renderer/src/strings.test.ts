import { describe, expect, it } from "vitest";
import { RENDERER_MESSAGES, rendererText, type RendererMessageKey } from "./strings.js";

const LOCALES = ["en", "de", "fr", "it", "es"] as const;
const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("renderer strings", () => {
  it("has the five UI locales of ADR-0016", () => {
    expect(Object.keys(RENDERER_MESSAGES).sort()).toEqual([...LOCALES].sort());
  });

  it("every locale has every key, all non-empty, with the same placeholders as en", () => {
    const en = Object.keys(RENDERER_MESSAGES.en).sort() as RendererMessageKey[];
    for (const l of LOCALES) {
      expect(Object.keys(RENDERER_MESSAGES[l]).sort(), l).toEqual(en);
      for (const key of en) {
        expect(RENDERER_MESSAGES[l][key].trim(), `${l} ${key}`).not.toBe("");
        expect(placeholders(RENDERER_MESSAGES[l][key]), `${l} ${key}`).toEqual(
          placeholders(RENDERER_MESSAGES.en[key]),
        );
        if (l !== "en") {
          expect(RENDERER_MESSAGES[l][key], `${l} ${key} translated`).not.toBe(
            RENDERER_MESSAGES.en[key],
          );
        }
      }
    }
  });

  it("picks the locale and fills placeholders", () => {
    expect(rendererText("fr", "pdf.page", { page: 7 })).toBe("La page 7 du PDF n’existe pas");
    expect(rendererText("it", "pdf.page", { page: 7 })).toBe("La pagina 7 del PDF non esiste");
    expect(rendererText("es", "pdf.page", { page: 7 })).toBe("La página 7 del PDF no existe");
    expect(rendererText("es", "pdf.loading")).toBe("Cargando PDF…");
  });

  it("falls back to English for a missing or unknown locale", () => {
    expect(rendererText(undefined, "image.unavailable")).toBe("Image not available");
    expect(rendererText("pt", "image.unavailable")).toBe("Image not available");
    expect(rendererText("toString", "image.unavailable")).toBe("Image not available");
    expect(rendererText("", "pdf.render")).toBe("PDF could not be displayed");
  });
});
