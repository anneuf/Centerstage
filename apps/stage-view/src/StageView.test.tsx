import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { StageView } from "./StageView.js";
import { toStageViewModel } from "./adapter.js";
import { fixedClock, formatClock } from "./clock.js";
import { t } from "./i18n.js";
import { DEMO_STATES, demoSnapshot, demoSnapshotFor, demoStep, demoView } from "./demo/demoShow.js";
import type { StageViewModel } from "./model.js";

const VIEWPORT = { width: 1920, height: 1080 };
const clock = fixedClock(21, 34, 56);
const model = (name: keyof typeof DEMO_STATES) =>
  toStageViewModel(demoSnapshotFor(DEMO_STATES[name]), demoView(DEMO_STATES[name]));
const render = (m: StageViewModel | null) =>
  renderToStaticMarkup(<StageView model={m} clock={clock} viewport={VIEWPORT} />);
const px = (n: number) => (n === 0 ? "0" : `${n}px`);
const text = (html: string) => html.replace(/<[^>]*>/g, "");

describe("StageView (static markup)", () => {
  it("renders every region as a tile at the spec geometry with lines on inner sides only", () => {
    const html = render(model("reconstruction"));
    const box = (name: string, l: number, tp: number, w: number, h: number, borders: string) =>
      expect(html).toContain(
        `cs-region-${name}" style="position:absolute;left:${px(l)};top:${px(tp)};width:${w}px;height:${h}px;box-sizing:border-box;${borders}overflow:hidden;background:#000000">`,
      );
    const top = "border-top:2px solid #FFFFFF;";
    const left = "border-left:2px solid #FFFFFF;";
    box("main", 0, 0, 1500, 1080, "");
    box("set", 1500, 0, 420, 80, left);
    box("setlist", 1500, 80, 420, 800, top + left);
    box("clock", 1500, 880, 420, 100, top + left);
    box("page", 1500, 980, 100, 100, top + left);
    box("key", 1600, 980, 140, 100, top + left);
    box("bpm", 1740, 980, 180, 100, top + left);
    expect(html).not.toMatch(/cs-region[^"]*" style="[^"]*(border-right|border-bottom|border:)/);
    // Content at the legacy content box (x + 2, y + 2), relative to the tile's padding box.
    const content = (name: string, l: number, tp: number, w: number, h: number) =>
      expect(html).toMatch(
        new RegExp(
          `cs-region-${name}"[^>]*><div class="cs-region-content" style="position:absolute;left:${px(l)};top:${px(tp)};width:${w}px;height:${h}px;`,
        ),
      );
    content("main", 2, 2, 1500, 1080);
    content("set", 0, 2, 420, 80);
    content("clock", 0, 0, 420, 100);
    content("bpm", 0, 0, 180, 100);
    expect(html).toMatch(/cs-region-clock"[^>]*><div[^>]*font-size:72px;color:#00FFFF/);
    expect(html).toMatch(/cs-region-page"[^>]*><div[^>]*font-size:60px;color:#FF00FF/);
    expect(html).toMatch(/cs-region-set"[^>]*><div[^>]*font-size:34px;color:#008000/);
  });

  it("renders status fields, setlist highlight and page content", () => {
    const html = render(model("reconstruction"));
    expect(html).toContain(
      '<div class="cs-set-lines"><div class="cs-show-name" style="white-space:nowrap"><span style="font-size:34px;font-kerning:none;font-variant-ligatures:none">Sample Show</span></div><div class="cs-set-label" style="white-space:nowrap"><span style="font-size:34px;font-kerning:none;font-variant-ligatures:none">Set 2</span></div></div>',
    );
    expect(html).toContain('<div class="cs-clock">21:34:56</div>');
    const field = (cls: string, fontPx: number, value: string) =>
      `<div class="${cls}" style="font-size:${fontPx}px;white-space:nowrap;font-kerning:none;font-variant-ligatures:none">${value}</div>`;
    // Short texts keep the legacy sizes (page 60 px, key and BPM 72 px).
    expect(html).toContain(field("cs-page-label", 60, "2/3"));
    expect(html).toContain(field("cs-key", 72, "Em"));
    expect(html).toContain(field("cs-bpm", 72, "128"));
    expect(html).toContain(
      'class="cs-entry cs-entry-current" data-index="3" style="padding-left:2px;padding-right:2px;color:#FFFF00;background:#FF0000;border:1px solid #FF0000">Song Delta',
    );
    expect(html).toContain(
      'class="cs-entry" data-index="0" style="padding-left:2px;padding-right:2px">Song Alpha',
    );
    expect(html.match(/class="cs-entry[ "]/g)).toHaveLength(12);
    expect(html).toContain("CHORUS SUNG BY BOTH VOICES TOGETHER");
    expect(html).not.toContain("cs-pause-marker");
  });

  it("renders an empty main area for an empty page, status fields stay", () => {
    const html = render(model("empty-page"));
    expect(html).not.toContain("cs-stage-page");
    expect(html).toMatch(/<div class="cs-page-label" style="font-size:60px;[^"]*">1\/1<\/div>/);
    expect(html).toMatch(/<div class="cs-key" style="font-size:72px;[^"]*">A<\/div>/);
    expect(html.match(/class="cs-entry[ "]/g)).toHaveLength(20);
  });

  it("leaves unknown key and BPM empty", () => {
    const html = render(model("unknown-key-bpm"));
    expect(html).toMatch(/<div class="cs-key" style="font-size:72px;[^"]*"><\/div>/);
    expect(html).toMatch(/<div class="cs-bpm" style="font-size:72px;[^"]*"><\/div>/);
  });

  it("shrinks long status fields to fit (4/12, F#m, 119.5), one line, centred", () => {
    const m = model("long-labels");
    expect(m).toMatchObject({ pageLabel: "4/12", key: "F#m", bpm: "119.5" });
    const html = render(m);
    const style = (fontPx: number) =>
      `style="font-size:${fontPx}px;white-space:nowrap;font-kerning:none;font-variant-ligatures:none"`;
    expect(html).toContain(`<div class="cs-page-label" ${style(47)}>4/12</div>`);
    expect(html).toContain(`<div class="cs-key" ${style(66)}>F#m</div>`);
    expect(html).toContain(`<div class="cs-bpm" ${style(68)}>119.5</div>`);
    // Still centred in the legacy content box of the page region.
    expect(html).toMatch(
      /cs-region-page"[^>]*><div class="cs-region-content" style="[^"]*display:flex;align-items:center;justify-content:center;text-align:center"><div class="cs-page-label"/,
    );
  });

  it("shrinks a long show name and set label in the set box, one line each (M2.7d)", () => {
    const m = model("long-names");
    expect(m).toMatchObject({
      showName: "Midsummer Open Air Festival Main Stage",
      setLabel: "Zugabe – Späte Überraschungen",
      title: "Song Night Medley Endless Dreams",
    });
    const html = render(m);
    const line = (cls: string, fontPx: number, value: string) =>
      `<div class="${cls}" style="white-space:nowrap"><span style="font-size:${fontPx}px;font-kerning:none;font-variant-ligatures:none">${value}</span></div>`;
    expect(html).toContain(line("cs-show-name", 22, "Midsummer Open Air Festival Main Stage"));
    expect(html).toContain(line("cs-set-label", 25, "Zugabe – Späte Überraschungen"));
    // The set box region itself keeps the legacy 34 px (line height, vertical layout).
    expect(html).toMatch(/cs-region-set"[^>]*><div[^>]*font-size:34px;color:#008000/);
  });

  it("shortens a show name with an ellipsis only below the minimum size", () => {
    const html = render(model("overlong-names"));
    expect(html).toMatch(
      /<div class="cs-show-name" style="white-space:nowrap"><span style="font-size:16px;[^"]*">Midsummer Open Air Festival Main Stage Late Night D…<\/span>/,
    );
  });

  it("blackout renders nothing but the black canvas", () => {
    const html = render(model("blackout"));
    expect(html).toContain('data-blackout="true"');
    expect(html).not.toContain("cs-region");
    expect(text(html)).toBe("");
    expect(text(render(null))).toBe("");
  });

  it("shows the pause marker in the set box, localized", () => {
    const html = render(model("pause"));
    expect(html).toMatch(/cs-region-set"[^]*cs-pause-marker[^>]*>PAUSED</);
    const de = render({ ...model("pause"), locale: "de" });
    expect(de).toMatch(/cs-pause-marker[^>]*>PAUSE</);
    for (const [locale, word] of [
      ["fr", "PAUSE"],
      ["it", "PAUSA"],
      ["es", "PAUSA"],
    ] as const) {
      expect(render({ ...model("pause"), locale })).toMatch(
        new RegExp(`cs-pause-marker[^>]*>${word}<`),
      );
    }
    // The page stays visible while paused.
    expect(html).toContain("CHORUS SUNG BY BOTH VOICES TOGETHER");
  });

  it("shows the offline marker in the band locale, English without a model", () => {
    const stale = (m: StageViewModel | null) =>
      renderToStaticMarkup(<StageView model={m} clock={clock} viewport={VIEWPORT} stale />);
    for (const [locale, word] of [
      ["en", "OFFLINE"],
      ["de", "OFFLINE"],
      ["fr", "HORS LIGNE"],
      ["it", "OFFLINE"],
      ["es", "SIN CONEXIÓN"],
    ] as const) {
      expect(stale({ ...model("pause"), locale })).toMatch(
        new RegExp(`cs-stale-marker"[^>]*>${word}<`),
      );
    }
    expect(stale(null)).toMatch(/cs-stale-marker"[^>]*>OFFLINE</);
  });

  it("renders PAUSE/OFFLINE in French for a snapshot of a fr band (contract locale, no cast)", () => {
    const state = DEMO_STATES.pause;
    const fr = { ...demoSnapshot, band: { ...demoSnapshot.band, locale: "fr" as const } };
    const m = toStageViewModel(demoSnapshotFor(state, fr), demoView(state));
    expect(m.locale).toBe("fr");
    expect(render(m)).toMatch(/cs-pause-marker[^>]*>PAUSE</);
    const stale = renderToStaticMarkup(
      <StageView model={m} clock={clock} viewport={VIEWPORT} stale />,
    );
    expect(stale).toMatch(/cs-stale-marker"[^>]*>HORS LIGNE</);
  });
});

describe("clock", () => {
  it("formats local time as HH:MM:SS, 24 h, zero-padded", () => {
    expect(formatClock(fixedClock(21, 34, 56)())).toBe("21:34:56");
    expect(formatClock(fixedClock(7, 5, 3)())).toBe("07:05:03");
    expect(formatClock(fixedClock(0, 0, 0)())).toBe("00:00:00");
  });
});

describe("i18n", () => {
  it("has en and de strings", () => {
    expect(t("en", "paused")).toBe("PAUSED");
    expect(t("de", "paused")).toBe("PAUSE");
  });
});

describe("demo stepper (demo only)", () => {
  it("steps across songs and sets, without wrap; blackout and pause gate steps", () => {
    const s0 = DEMO_STATES["set-end"];
    const s1 = demoStep(s0, "PageDown");
    expect(toStageViewModel(demoSnapshot, demoView(s1)).title).toBe("Song Alpha");
    expect(demoStep(s1, "PageUp").index).toBe(s0.index);
    expect(demoStep({ ...s0, index: 0 }, "PageUp").index).toBe(0);
    const dark = demoStep(s0, "b");
    expect(demoStep(dark, "PageDown")).toEqual({ ...s0, blackout: false });
    const paused = demoStep(s0, "p");
    expect(demoStep(paused, "PageDown")).toBe(paused);
  });
});
