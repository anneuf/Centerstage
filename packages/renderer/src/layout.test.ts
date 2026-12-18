import { describe, expect, it } from "vitest";
import type { Line, PageStyle } from "@cs/contracts";
import {
  centredTop,
  fitScale,
  fontStack,
  linesHeight,
  naturalLineHeightPx,
  resolveText,
  safeOffset,
  splitLine,
  voiceColor,
} from "./layout.js";
import { ARIMO_METRICS, legacyTheme, legacyVoicePalette } from "./theme.js";

const span = (text: string, voice: string | null = null, bold = false) => ({ text, voice, bold });
const line = (spans: ReturnType<typeof span>[], chords: [number, string][] = []): Line => ({
  spans,
  chords: chords.map(([at, symbol]) => ({ at, symbol })),
});

describe("theme", () => {
  it("matches the legacy layout spec and the cs-domain defaults", () => {
    expect(legacyTheme.fontSizePx).toBe(42);
    expect(legacyTheme.textColor).toBe("#FFFFFF");
    expect(legacyTheme.background).toBe("#000000");
    expect(legacyTheme.chordFontSizeFactor).toBe(0.8);
    expect(legacyTheme.chordRowHeightFactor).toBe(0.8);
    expect(legacyVoicePalette.map((v) => [v.id, v.color])).toEqual([
      ["voice-1", "#FFFFFF"],
      ["voice-2", "#FFFF00"],
      ["voice-1-2", "#88FF88"],
      ["voice-4", "#FF00FF"],
      ["voice-5", "#00FFFF"],
      ["voice-6", "#FF8888"],
      ["voice-7", "#8888FF"],
      ["voice-8", "#888888"],
    ]);
  });

  it("natural line height of Arimo at 42 px is the measured legacy pitch of 48 px", () => {
    expect(naturalLineHeightPx(42, ARIMO_METRICS)).toBe(48);
    expect(naturalLineHeightPx(21, ARIMO_METRICS)).toBe(19 + 4 + 1);
  });

  it("resolves page style over theme defaults", () => {
    const d = resolveText(undefined, legacyTheme);
    expect(d).toMatchObject({ fontSizePx: 42, lineHeightPx: 48, background: "#000000" });
    expect(d.chordFontSizePx).toBeCloseTo(33.6);
    expect(d.chordRowPx).toBeCloseTo(38.4);
    const style: PageStyle = {
      background: "#101010",
      font_family: "My Font",
      font_size_px: 30,
      line_height_px: 40,
    };
    const s = resolveText(style, legacyTheme);
    expect(s).toMatchObject({ fontSizePx: 30, lineHeightPx: 40, background: "#101010" });
    expect(s.fontFamilyCss).toBe('"My Font", Arimo, Arial, "Liberation Sans", sans-serif');
    expect(resolveText({ ...style, line_height_px: null }, legacyTheme).lineHeightPx).toBe(34);
  });

  it("builds a font stack without duplicates", () => {
    expect(fontStack("Arimo", legacyTheme.fallbackFonts)).toBe(
      'Arimo, Arial, "Liberation Sans", sans-serif',
    );
  });
});

describe("vertical layout", () => {
  const t = resolveText(undefined, legacyTheme);

  it("stacks lines without gaps, chord lines get a chord row", () => {
    const lines = [line([span("a")]), line([]), line([span("b")], [[0, "C"]])];
    expect(linesHeight(lines, t)).toBeCloseTo(48 + 48 + 48 * 1.8);
  });

  it("centres content and top-aligns overflowing content", () => {
    expect(centredTop(624, 1080)).toBe(228); // reconstruction: 13 lines, text top at y = 228
    expect(centredTop(0, 1080)).toBe(540);
    expect(centredTop(1200, 1080)).toBe(0);
  });
});

describe("voiceColor", () => {
  it("uses the palette colour, falls back to the default for none or unknown voices", () => {
    expect(voiceColor("voice-2", legacyVoicePalette, "#FFFFFF")).toBe("#FFFF00");
    expect(voiceColor(null, legacyVoicePalette, "#ABCDEF")).toBe("#ABCDEF");
    expect(voiceColor(undefined, legacyVoicePalette, "#ABCDEF")).toBe("#ABCDEF");
    expect(voiceColor("voice-99", legacyVoicePalette, "#ABCDEF")).toBe("#ABCDEF");
  });
});

describe("splitLine (chord anchors at UTF-16 offsets)", () => {
  const texts = (l: Line) =>
    splitLine(l).map((p) => (p.kind === "text" ? p.text : `[${p.symbol}@${p.at}]`));

  it("splits spans at chord offsets independent of span boundaries", () => {
    const l = line(
      [span("Hello ", "voice-2"), span("world", "voice-1-2", true)],
      [
        [0, "C"],
        [3, "F"],
        [6, "G"],
        [11, "Am"],
      ],
    );
    expect(texts(l)).toEqual(["[C@0]", "Hel", "[F@3]", "lo ", "[G@6]", "world", "[Am@11]"]);
    const pieces = splitLine(l);
    expect(pieces[5]).toMatchObject({ kind: "text", bold: true, voice: "voice-1-2", span: 1 });
  });

  it("counts surrogate pairs as two units", () => {
    // "a😀b": 'a' = 0, emoji = 1..2, 'b' = 3
    const l = line(
      [span("a\u{1F600}b")],
      [
        [1, "C"],
        [3, "D"],
      ],
    );
    expect(texts(l)).toEqual(["a", "[C@1]", "\u{1F600}", "[D@3]", "b"]);
  });

  it("never splits a surrogate pair and clamps out-of-range anchors", () => {
    expect(safeOffset("a\u{1F600}b", 2)).toBe(1);
    expect(safeOffset("abc", 9)).toBe(3);
    expect(safeOffset("abc", -1)).toBe(0);
    const l = line([span("a\u{1F600}")], [[2, "C"]]);
    expect(texts(l)).toEqual(["a", "[C@1]", "\u{1F600}"]);
  });

  it("handles empty lines and chords on empty lines", () => {
    expect(splitLine(line([]))).toEqual([]);
    expect(texts(line([span("")], [[0, "N.C."]]))).toEqual(["[N.C.@0]"]);
  });
});

describe("fitScale", () => {
  it("letterboxes the 1500x1080 canvas", () => {
    expect(fitScale({ width: 1500, height: 1080 }, { width: 1920, height: 1080 })).toEqual({
      scale: 1,
      offsetX: 210,
      offsetY: 0,
    });
    expect(fitScale({ width: 1500, height: 1080 }, { width: 750, height: 1000 })).toEqual({
      scale: 0.5,
      offsetX: 0,
      offsetY: 230,
    });
  });
});
