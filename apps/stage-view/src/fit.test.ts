/// <reference types="vite/client" />
import { describe, expect, it } from "vitest";
import {
  ARIMO_REGULAR_ASCII_ADVANCES,
  ELLIPSIS,
  FALLBACK_ADVANCE,
  MIN_FIT_FONT_PX,
  UNITS_PER_EM,
  fitFontPx,
  fitLine,
  textWidthPx,
  textWidthUnits,
} from "./fit.js";
import {
  MIN_SET_FONT_PX,
  REGIONS,
  SETLIST_TITLE_INSET,
  SETLIST_WRAP_PX,
  fieldFontPx,
  regionLayout,
  setLineFit,
  type FitField,
} from "./StageView.js";
import { formatClock } from "./clock.js";
// The generated cs-domain metrics module, read as text (drift guard for the ASCII table).
import arimoData from "../../../crates/cs-domain/src/metrics/arimo_data.rs?raw";

const LEGACY: Record<FitField, number> = { page: 60, key: 72, bpm: 72 };

describe("Arimo advance table", () => {
  it("equals the generated cs-domain data (REGULAR_ADVANCES, first run U+0020…U+007E)", () => {
    const rs = arimoData;
    expect(rs).toMatch(/UNITS_PER_EM: u16 = 2048;/);
    expect(rs).toMatch(/REGULAR_RUNS[^=]*= \[\s*\(0x0020, 95, 0\)/);
    const body = /REGULAR_ADVANCES: \[u16; \d+\] = \[([^\]]*)\]/.exec(rs)?.[1] ?? "";
    const advances = body
      .split(",")
      .map((v) => v.trim())
      .filter(Boolean)
      .map(Number);
    expect(ARIMO_REGULAR_ASCII_ADVANCES).toEqual(advances.slice(0, 95));
    expect(UNITS_PER_EM).toBe(2048);
  });

  it("measures text as the plain sum of advances", () => {
    expect(textWidthUnits("1/2")).toBe(1139 + 569 + 1139);
    expect(textWidthUnits("F#m")).toBe(1251 + 1139 + 1706);
    expect(textWidthUnits("")).toBe(0);
    expect(textWidthPx("0", 2048)).toBe(1139);
  });
});

describe("fitFontPx (status fields)", () => {
  const fits = (name: FitField, text: string, px: number) =>
    textWidthPx(text, px) <= regionLayout(name).fitWidthPx;

  it("keeps the exact legacy size for short texts", () => {
    for (const s of ["1/1", "1/2", "2/3", "3/4", "9/9"]) expect(fieldFontPx("page", s)).toBe(60);
    for (const s of ["E", "Em", "A", "C#", "Bb", "Hm", "F#", "Gm"])
      expect(fieldFontPx("key", s)).toBe(72);
    for (const s of ["", "96", "128", "240", "1000"]) expect(fieldFontPx("bpm", s)).toBe(72);
  });

  it("shrinks the examples just enough to fit on one line", () => {
    const cases: [FitField, string, number][] = [
      ["page", "2/12", 47],
      ["page", "4/12", 47],
      ["page", "12/12", 36],
      ["page", "99/99", 36],
      ["key", "F#m", 66],
      ["key", "Bbm", 64],
      ["key", "C#m", 62],
      ["bpm", "119.5", 68],
    ];
    for (const [name, text, px] of cases) {
      expect(fieldFontPx(name, text), `${name} ${text}`).toBe(px);
      expect(px).toBeLessThan(LEGACY[name]);
      expect(px).toBeGreaterThanOrEqual(MIN_FIT_FONT_PX);
      expect(fits(name, text, px), `${text} fits at ${px}`).toBe(true);
      expect(fits(name, text, px + 1), `${text} would not fit at ${px + 1}`).toBe(false);
    }
  });

  it("is never larger than legacy and never below the minimum", () => {
    const texts = ["", "1", "1/2", "12/12", "999/999", "C#m", "119.5", "x".repeat(40), "€€€€€"];
    for (const name of ["page", "key", "bpm"] as const)
      for (const text of texts) {
        const px = fieldFontPx(name, text);
        expect(px).toBeLessThanOrEqual(REGIONS[name].fontPx);
        expect(px).toBeGreaterThanOrEqual(MIN_FIT_FONT_PX);
        if (px > MIN_FIT_FONT_PX) expect(fits(name, text, px)).toBe(true);
      }
    expect(fitFontPx("x".repeat(40), 60, 92)).toBe(MIN_FIT_FONT_PX);
    expect(fitFontPx("1/2", 60, 92, 10)).toBe(60);
  });

  it("fits German key spellings at least as well as the widest English keys (ADR-0018)", () => {
    // B → H, Bm → Hm stay at the legacy size; B flat gets shorter (Bb → B, Bbm → Bm); B sharp
    // minor (H#m) shrinks exactly like C#m, the widest English key.
    for (const s of ["H", "Hm", "B", "Bm", "H#"]) expect(fieldFontPx("key", s), s).toBe(72);
    expect(fieldFontPx("key", "Bm")).toBeGreaterThan(fieldFontPx("key", "Bbm"));
    expect(fieldFontPx("key", "H#m")).toBe(fieldFontPx("key", "C#m"));
    for (const s of ["H", "Hm", "B", "Bm", "H#", "H#m"])
      expect(fits("key", s, fieldFontPx("key", s)), s).toBe(true);
  });

  it("counts characters outside ASCII conservatively (widest ASCII glyph)", () => {
    expect(textWidthUnits("é")).toBe(2079);
  });
});

describe("set box lines (shrink to fit, M2.7d)", () => {
  const avail = regionLayout("set").fitWidthPx;
  const fits = (text: string, px: number) => textWidthPx(text, px) <= avail;

  it("uses the set box's usable width (412 px) and the documented minimum (16 px)", () => {
    expect(avail).toBe(412);
    expect(MIN_SET_FONT_PX).toBe(16);
  });

  it("keeps the legacy 34 px for every text that fits (all existing demo names)", () => {
    for (const s of ["Sample Show", "Set 1", "Set 2", "Encore", "", "Show 1 Zarn"])
      expect(setLineFit(s)).toEqual({ fontPx: 34, text: s, truncated: false });
    // Exactly as wide as the usable width still fits at 34 px.
    const edge = "W".repeat(Math.floor((avail * UNITS_PER_EM) / (1933 * 34)));
    expect(fits(edge, 34)).toBe(true);
    expect(setLineFit(edge).fontPx).toBe(34);
  });

  it("shrinks a long name to the largest whole px that fits on one line", () => {
    const cases: [string, number][] = [
      ["Midsummer Open Air Festival Main Stage", 22],
      ["The Extraordinarily Long Song Title", 26],
      ["Sample Show With A Longer Name", 26],
    ];
    for (const [text, px] of cases) {
      const f = setLineFit(text);
      expect(f, text).toEqual({ fontPx: px, text, truncated: false });
      expect(fits(text, px), `${text} fits at ${px}`).toBe(true);
      expect(fits(text, px + 1), `${text} would not fit at ${px + 1}`).toBe(false);
    }
  });

  it("counts umlauts and other non-ASCII conservatively (widest ASCII glyph)", () => {
    expect(textWidthUnits("ü")).toBe(FALLBACK_ADVANCE);
    expect(textWidthUnits("–")).toBe(FALLBACK_ADVANCE);
    // Same length, but the umlaut counts as wide as `@`: the German name may shrink earlier.
    expect(textWidthUnits("München")).toBeGreaterThan(textWidthUnits("Munchen"));
    expect(setLineFit("Sommerfest Gruesse aus Muenchen").fontPx).toBe(25);
    const umlauts = setLineFit("Sommerfest Grüße aus München Nord");
    expect(umlauts).toEqual({
      fontPx: 22,
      text: "Sommerfest Grüße aus München Nord",
      truncated: false,
    });
    expect(fits(umlauts.text, umlauts.fontPx)).toBe(true);
    expect(setLineFit("Zugabe – Späte Überraschungen").fontPx).toBe(25);
    expect(setLineFit("Grüße").fontPx).toBe(34);
  });

  it("very long text: minimum size, shortened with an ellipsis that fits (last resort)", () => {
    const long =
      "Midsummer Open Air Festival Main Stage Late Night Double Headliner Anniversary Special Show 2026";
    const f = setLineFit(long);
    expect(f.fontPx).toBe(MIN_SET_FONT_PX);
    expect(f.truncated).toBe(true);
    expect(f.text).toBe("Midsummer Open Air Festival Main Stage Late Night D" + ELLIPSIS);
    expect(fits(f.text, MIN_SET_FONT_PX)).toBe(true);
    // One more character would not fit: the longest prefix is kept.
    const longer = long.slice(0, f.text.length) + ELLIPSIS;
    expect(fits(longer, MIN_SET_FONT_PX)).toBe(false);
    // No trailing space before the ellipsis.
    expect(
      fitLine("aaaa aaaa", 10, (textWidthUnits("aaaa" + ELLIPSIS) * 10) / UNITS_PER_EM + 0.5, 10),
    ).toEqual({ fontPx: 10, text: "aaaa" + ELLIPSIS, truncated: true });
    // Nothing fits at all: empty text, still flagged.
    expect(fitLine("abc", 34, 1, 34)).toEqual({ fontPx: 34, text: "", truncated: true });
  });
});

describe("setlist wrap width (M2.7d)", () => {
  it("wraps titles 4 px narrower than the legacy 420 px, centre unchanged", () => {
    expect(SETLIST_WRAP_PX).toBe(416);
    expect(REGIONS.setlist.w - SETLIST_WRAP_PX).toBe(4);
    // Symmetric inset: the centre of the wrap box stays the centre of the legacy content box.
    expect(SETLIST_TITLE_INSET.left).toBe(SETLIST_TITLE_INSET.right);
  });

  it("a wrapped line never extends past the right screen edge", () => {
    const g = regionLayout("setlist");
    const centre = g.content.x + g.content.w / 2;
    // Widest line (= wrap width) centred: right end at most at the screen edge.
    expect(centre + SETLIST_WRAP_PX / 2).toBeLessThanOrEqual(g.visible.x + g.visible.w);
    expect(g.visible.x + g.visible.w).toBe(1920);
    // Legacy (420 px) lost 2 px there.
    expect(centre + REGIONS.setlist.w / 2).toBe(1922);
  });
});

describe("other boxes (report, no shrink)", () => {
  it("the clock always fits at 72 px (digits share one advance)", () => {
    const widest = formatClock(new Date(2026, 0, 1, 23, 59, 59));
    expect(widest).toBe("23:59:59");
    expect(textWidthPx("00:00:00", 72)).toBe(textWidthPx("23:59:59", 72));
    expect(textWidthPx(widest, 72)).toBeLessThanOrEqual(regionLayout("clock").fitWidthPx);
  });
});
