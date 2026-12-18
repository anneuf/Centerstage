import { describe, expect, it } from "vitest";
import { EDITOR_LOCALES, EDITOR_MESSAGES, editorLocale, editorText } from "./i18n.js";
import { problemText, type LineProblemKind } from "./validate.js";

const placeholders = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();

describe("editor i18n (ADR-0016)", () => {
  it("every locale has every key, non-empty, with the same placeholders as English", () => {
    const keys = Object.keys(EDITOR_MESSAGES.en);
    for (const l of EDITOR_LOCALES) {
      const table = EDITOR_MESSAGES[l];
      expect(Object.keys(table).sort()).toEqual([...keys].sort());
      for (const k of keys) {
        const text = table[k as keyof typeof table];
        expect(text.trim(), `${l} ${k}`).not.toBe("");
        expect(placeholders(text), `${l} ${k}`).toEqual(
          placeholders(EDITOR_MESSAGES.en[k as keyof typeof table]),
        );
      }
    }
  });

  it("falls back to English and fills parameters", () => {
    expect(editorLocale("pt")).toBe("en");
    expect(editorLocale(undefined)).toBe("en");
    expect(editorText("de", "toolbar.bold")).toBe("Fett");
    expect(editorText("xx", "toolbar.boldHint", { shortcut: "Ctrl+B" })).toBe("Bold (Ctrl+B)");
  });

  it("the canvas add buttons that open a dialog say so with an ellipsis (owner, 2026-12-11)", () => {
    expect(editorText("en", "canvasToolbar.addImage")).toBe("Add image…");
    expect(editorText("en", "canvasToolbar.addPdf")).toBe("Add PDF page…");
    expect(editorText("de", "canvasToolbar.addImage")).toBe("Bild hinzufügen…");
    for (const l of EDITOR_LOCALES) {
      expect(editorText(l, "canvasToolbar.addImage")).toMatch(/…$/);
      expect(editorText(l, "canvasToolbar.addPdf")).toMatch(/…$/);
      expect(editorText(l, "canvasToolbar.addText")).not.toMatch(/…$/); // no dialog
    }
  });

  it("every problem kind has a localized text with a 1-based line number", () => {
    const kinds: LineProblemKind[] = [
      "line_break",
      "empty_symbol",
      "whitespace_symbol",
      "anchor_out_of_range",
      "anchor_splits_character",
      "chords_not_sorted",
      "duplicate_chord",
    ];
    for (const l of EDITOR_LOCALES)
      for (const kind of kinds) expect(problemText(l, { kind, line: 2 })).toContain("3");
  });
});
