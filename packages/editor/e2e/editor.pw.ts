// Real-browser behaviour of @cs/editor (Chromium, Edge, WebKit). Synthetic text only.
import { expect, test, type Page } from "@playwright/test";
import { mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { PNG } from "pngjs";
import pixelmatch from "pixelmatch";
import type { Line, PageDocument } from "@cs/contracts";
import { SAMPLES } from "../src/testing/samples.js";

const out = fileURLToPath(new URL("./out", import.meta.url));
mkdirSync(out, { recursive: true });

async function open(page: Page, sample = "basic", extra = "") {
  await page.goto(`/?sample=${sample}${extra}`);
  await page.waitForFunction(() => !!window.__editor);
  await page.evaluate(() => document.fonts.ready);
}
const flow = (d: PageDocument): Line[] =>
  d.blocks.flatMap((b) => (b.type === "lyrics" ? b.lines : []));
const lines = async (page: Page) =>
  flow((await page.evaluate(() => window.__editor?.doc())) as PageDocument);
const text = (l: Line | undefined) => (l?.spans ?? []).map((s) => s.text).join("");
const chords = (l: Line | undefined) => (l?.chords ?? []).map((c) => [c.at, c.symbol]);
const caret = (page: Page, line: number, offset: number) =>
  page.evaluate(([l, o]) => window.__editor?.handle.setCaret(l ?? 0, o ?? 0), [line, offset]);
const proj = () => test.info().project.name;
const problems = (page: Page) => page.locator("#problems").innerText();
const editorText = (page: Page) => page.locator("#editor-pane .ProseMirror");

test.afterEach(async ({ page }) => {
  // Desktop release CSP (style-src 'self', no inline styles): nothing may be blocked.
  expect(await page.evaluate(() => window.__editor?.violations ?? [])).toEqual([]);
});

test.describe("load and save", () => {
  for (const name of Object.keys(SAMPLES)) {
    test(`${name}: opening and saving is lossless`, async ({ page }) => {
      await open(page, name);
      expect(JSON.stringify(await lines(page))).toBe(JSON.stringify(SAMPLES[name]));
    });
  }

  test("an empty page stays empty when the text is typed and deleted again", async ({ page }) => {
    await open(page, "empty");
    await caret(page, 0, 0);
    await page.keyboard.type("ab");
    expect(text((await lines(page))[0])).toBe("ab");
    await page.keyboard.press("Backspace");
    await page.keyboard.press("Backspace");
    expect(await lines(page)).toEqual([]);
  });

  test("a new value from outside replaces content and undo history", async ({ page }) => {
    await open(page);
    await caret(page, 0, 0);
    await page.keyboard.type("xyz");
    await page.evaluate(() => window.__editor?.reset());
    await expect
      .poll(async () => JSON.stringify(await lines(page)))
      .toBe(JSON.stringify(SAMPLES["basic"]));
    await caret(page, 0, 0);
    await page.keyboard.press("ControlOrMeta+z");
    expect(JSON.stringify(await lines(page))).toBe(JSON.stringify(SAMPLES["basic"]));
  });

  test("read-only: no edits, no change events", async ({ page }) => {
    await open(page, "basic", "&readonly");
    await editorText(page).click();
    await page.keyboard.type("abc");
    await page.keyboard.press("ControlOrMeta+k");
    expect(await page.locator(".cs-editor-chord-input").count()).toBe(0);
    expect(await page.evaluate(() => window.__editor?.changes())).toBe(0);
    await expect(page.locator(".cs-editor-toolbar button").first()).toBeDisabled();
  });

  test("an unknown schema version is shown as not editable", async ({ page }) => {
    await open(page, "basic", "&schema=cs.page/9&locale=de");
    await expect(page.locator(".cs-editor-unsupported")).toContainText("cs.page/9");
    expect(await page.locator("#editor-pane .ProseMirror").count()).toBe(0);
  });
});

test.describe("editor attributes and localization", () => {
  test("spellcheck off, labelled textbox, localized toolbar", async ({ page }) => {
    await open(page, "basic", "&locale=de");
    const ed = editorText(page);
    await expect(ed).toHaveAttribute("spellcheck", "false");
    await expect(ed).toHaveAttribute("role", "textbox");
    await expect(ed).toHaveAttribute("aria-label", "Liedtext");
    await expect(page.locator(".cs-editor-toolbar")).toHaveAttribute("aria-label", "Textformat");
    await expect(page.locator(".cs-editor-bold")).toHaveText("F");
    await caret(page, 0, 0);
    await page.keyboard.press("ControlOrMeta+k");
    await expect(page.locator(".cs-editor-chord-input input")).toHaveAttribute(
      "aria-label",
      "Akkordsymbol",
    );
  });
});

test.describe("typing around chords", () => {
  test("typing at a chord's offset pushes the chord along with its character", async ({ page }) => {
    await open(page);
    await caret(page, 0, 0);
    await page.keyboard.type("Oh ");
    const l = (await lines(page))[0];
    expect(text(l)).toBe("Oh Paper boats remember the river");
    expect(chords(l)).toEqual([
      [3, "Dm"],
      [15, "Bb"],
      [33, "F"],
    ]);
  });

  test("text typed at a line start in front of a chord keeps the line's voice", async ({
    page,
  }) => {
    await open(page);
    await caret(page, 1, 0);
    await page.keyboard.type("Oh ");
    const l = (await lines(page))[1];
    expect(l?.spans[0]).toEqual({ text: "Oh Lanterns drift ", voice: "voice-2", bold: false });
    expect(chords(l)[0]).toEqual([3, "Gm"]);
  });

  test("ArrowRight/ArrowLeft cross a zero-width chord in one press each", async ({ page }) => {
    await open(page);
    await caret(page, 0, 0);
    await page.keyboard.press("ArrowRight");
    await page.keyboard.type("X");
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.type("Y");
    const l = (await lines(page))[0];
    expect(text(l)).toBe("YPXaper boats remember the river");
    expect(chords(l)[0]).toEqual([1, "Dm"]);
  });

  test("Enter splits the line; the chord on the first char of the new line moves with it", async ({
    page,
  }) => {
    await open(page);
    await caret(page, 0, 12);
    await page.keyboard.press("Enter");
    const ls = await lines(page);
    expect(text(ls[0])).toBe("Paper boats ");
    expect(chords(ls[0])).toEqual([[0, "Dm"]]);
    expect(text(ls[1])).toBe("remember the river");
    expect(chords(ls[1])).toEqual([
      [0, "Bb"],
      [18, "F"],
    ]);
    await page.keyboard.press("Backspace"); // join again
    expect(JSON.stringify((await lines(page))[0])).toBe(JSON.stringify(SAMPLES["basic"]?.[0]));
  });

  test("Shift+Enter also makes an explicit line (no soft breaks in the model)", async ({
    page,
  }) => {
    await open(page);
    await caret(page, 4, 9);
    await page.keyboard.press("Shift+Enter");
    const ls = await lines(page);
    expect(ls).toHaveLength(6);
    expect(text(ls[4])).toBe("No chords");
  });

  test("Delete in front of a chord removes the character, not the chord", async ({ page }) => {
    await open(page);
    await caret(page, 0, 12);
    await page.keyboard.press("Delete");
    const l = (await lines(page))[0];
    expect(text(l)).toBe("Paper boats emember the river");
    expect(chords(l)).toEqual([
      [0, "Dm"],
      [12, "Bb"],
      [29, "F"],
    ]);
  });

  test("Backspace before a chord removes the previous character, chord stays on its char", async ({
    page,
  }) => {
    await open(page);
    await caret(page, 0, 12);
    await page.keyboard.press("Backspace");
    const l = (await lines(page))[0];
    expect(text(l)).toBe("Paper boatsremember the river");
    expect(chords(l)).toEqual([
      [0, "Dm"],
      [11, "Bb"],
      [29, "F"],
    ]);
  });

  test("undo restores the exact cs.page", async ({ page }) => {
    await open(page);
    await caret(page, 1, 5);
    await page.keyboard.type("abc");
    await page.keyboard.press("ControlOrMeta+z");
    expect(JSON.stringify(await lines(page))).toBe(JSON.stringify(SAMPLES["basic"]));
  });
});

test.describe("chord editing", () => {
  test("Ctrl+K inserts a chord at the caret; the next keystroke reaches the editor", async ({
    page,
  }) => {
    await open(page);
    await caret(page, 0, 6);
    await page.keyboard.press("ControlOrMeta+k");
    await page.locator(".cs-editor-chord-input input").fill("Am7");
    await page.locator(".cs-editor-chord-input input").press("Enter");
    expect(chords((await lines(page))[0])).toEqual([
      [0, "Dm"],
      [6, "Am7"],
      [12, "Bb"],
      [30, "F"],
    ]);
    await page.keyboard.type("x"); // focus is back in the editor, chord stays on "b"
    expect(chords((await lines(page))[0])[1]).toEqual([7, "Am7"]);
    expect(text((await lines(page))[0])).toBe("Paper xboats remember the river");
  });

  test("the chord input refuses spaces and an empty input removes the chord", async ({ page }) => {
    await open(page);
    await caret(page, 0, 12);
    await page.keyboard.press("ControlOrMeta+k");
    const input = page.locator(".cs-editor-chord-input input");
    await expect(input).toHaveValue("Bb");
    await input.fill("B b");
    await input.press("Enter");
    await expect(input).toHaveAttribute("aria-invalid", "true");
    await expect(page.locator(".cs-editor-chord-error")).toBeVisible();
    await input.fill("");
    await input.press("Enter");
    expect(chords((await lines(page))[0])).toEqual([
      [0, "Dm"],
      [30, "F"],
    ]);
  });

  test("ChordPro-style typing: [G] becomes a chord over the next typed character", async ({
    page,
  }) => {
    await open(page);
    await caret(page, 4, 38);
    await page.keyboard.type(" [G]la");
    const l = (await lines(page))[4];
    expect(text(l)).toBe("No chords on this line, just a whisper la");
    expect(chords(l)).toEqual([[39, "G"]]);
    expect(l?.spans).toEqual([
      { text: "No chords on this line, just a whisper la", voice: "voice-5", bold: false },
    ]);
  });

  test("Alt+Arrow moves the chord, Alt+Backspace deletes it", async ({ page }) => {
    await open(page);
    await caret(page, 0, 0);
    await page.keyboard.press("Alt+ArrowRight");
    await page.keyboard.press("Alt+ArrowRight");
    expect(chords((await lines(page))[0])[0]).toEqual([2, "Dm"]);
    await page.keyboard.press("Alt+ArrowLeft");
    expect(chords((await lines(page))[0])[0]).toEqual([1, "Dm"]);
    await page.keyboard.press("Alt+Backspace");
    expect(chords((await lines(page))[0])).toEqual([
      [12, "Bb"],
      [30, "F"],
    ]);
    expect(text((await lines(page))[0])).toBe("Paper boats remember the river");
  });

  test("click selects a chord, Delete removes it", async ({ page }) => {
    await open(page, "basic", "&scale=1");
    await page.locator("#editor-pane .cs-chord", { hasText: "Bb" }).click();
    await page.keyboard.press("Delete");
    expect(chords((await lines(page))[0])).toEqual([
      [0, "Dm"],
      [30, "F"],
    ]);
  });

  test("deleting the text between two chords flags a conflict instead of dropping a chord", async ({
    page,
  }) => {
    await open(page, "edges");
    await caret(page, 0, 1);
    await page.keyboard.press("Delete"); // removes the "W" between D(1) and E(2)
    expect(chords((await lines(page))[0]).slice(0, 3)).toEqual([
      [0, "C"],
      [1, "D"],
      [1, "E"],
    ]);
    await expect(page.locator("#problems")).toContainText("two chords");
    await expect(page.locator("#editor-pane .cs-chord-conflict")).toHaveCount(2);
  });

  test("toolbar: voice and bold apply to the selection", async ({ page }) => {
    await open(page);
    await caret(page, 4, 0);
    await page.keyboard.press("Shift+End");
    await page.locator('.cs-editor-voice[data-voice="voice-6"]').click();
    await page.locator(".cs-editor-bold").click();
    expect((await lines(page))[4]?.spans).toEqual([
      { text: "No chords on this line, just a whisper", voice: "voice-6", bold: true },
    ]);
    await expect(page.locator(".cs-editor-bold")).toHaveAttribute("aria-pressed", "true");
  });
});

test.describe("unicode", () => {
  test("caret moves over surrogate pairs; chord move skips taken offsets", async ({ page }) => {
    await open(page, "unicode");
    await caret(page, 0, 0);
    for (let i = 0; i < 6; i++) await page.keyboard.press("ArrowRight"); // C l e f ␠ 𝄞
    await page.keyboard.type("|");
    expect(text((await lines(page))[0])).toBe("Clef \u{1D11E}| and star ⭐ night \u{1F319}");
    await caret(page, 0, 5);
    // "|" pushed D from 7 to 8. G: 5 -> 7 (after the surrogate pair), then 8 is taken by D -> 9
    await page.keyboard.press("Alt+ArrowRight");
    expect(chords((await lines(page))[0]).slice(0, 2)).toEqual([
      [7, "G"],
      [8, "D"],
    ]);
    await page.keyboard.press("Alt+ArrowRight");
    expect(chords((await lines(page))[0]).slice(0, 2)).toEqual([
      [8, "D"],
      [9, "G"],
    ]);
  });

  test("caret never stops inside a combining sequence or ZWJ emoji", async ({ page }) => {
    await open(page, "unicode");
    await caret(page, 1, 0);
    for (let i = 0; i < 4; i++) await page.keyboard.press("ArrowRight"); // C a f é
    await page.keyboard.type("!");
    expect(text((await lines(page))[1]).startsWith("Café!")).toBe(true);
    await caret(page, 2, 5);
    await page.keyboard.press("ArrowRight"); // over the whole family emoji
    await page.keyboard.type("#");
    expect(text((await lines(page))[2])).toContain("\u{1F467}# on");
    expect(await problems(page)).toBe("ok");
  });

  test("Backspace after a combining sequence deletes the whole cluster in every engine", async ({
    page,
  }) => {
    await open(page, "unicode");
    await caret(page, 1, 5); // after "Café" (F on "é" at 3, Bb on the space at 5)
    await page.keyboard.press("Backspace");
    const l = (await lines(page))[1];
    expect(text(l).startsWith("Caf a")).toBe(true);
    // F lost its letter and meets Bb: both kept and flagged (owner decision)
    expect(chords(l)).toEqual([
      [3, "F"],
      [3, "Bb"],
      [4, "C"],
      [8, "F"],
    ]);
    await expect(page.locator("#problems")).toContainText("two chords");
  });
});

test.describe("clipboard", () => {
  /** Dispatches a synthetic clipboard event; null if the engine cannot construct one. */
  const clipboardEvent = (page: Page, type: "copy" | "paste", data: Record<string, string>) =>
    page.evaluate(
      ([t, d]) => {
        try {
          const dt = new DataTransfer();
          for (const [k, v] of Object.entries(d ?? {})) dt.setData(k, v);
          const ev = new ClipboardEvent(t as string, {
            clipboardData: dt,
            bubbles: true,
            cancelable: true,
          });
          if (!ev.clipboardData) return null;
          document.querySelector("#editor-pane .ProseMirror")?.dispatchEvent(ev);
          return Object.fromEntries(dt.types.map((k) => [k, dt.getData(k)]));
        } catch {
          return null;
        }
      },
      [type, data] as const,
    );

  test("copy gives other programs the text only; paste inside keeps chords", async ({ page }) => {
    await open(page);
    await caret(page, 0, 0);
    await page.keyboard.press("Shift+End");
    // ProseMirror reads a native selection change on `selectionchange` (asynchronous).
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => setTimeout(r, 0))));
    const copied = await clipboardEvent(page, "copy", {});
    test.skip(copied === null, `synthetic clipboard events not supported in ${proj()}`);
    expect(copied?.["text/plain"]).toBe("Paper boats remember the river");
    expect(Object.keys(copied ?? {}).sort()).toEqual([
      "application/x-centerstage-lines+json",
      "text/plain",
    ]);
    // paste with the private type: chords survive
    await caret(page, 2, 0);
    await clipboardEvent(page, "paste", copied ?? {});
    expect(JSON.stringify((await lines(page))[2])).toBe(JSON.stringify(SAMPLES["basic"]?.[0]));
    // private type dropped by the platform: the same text restores the copy from memory
    await caret(page, 4, 0);
    await clipboardEvent(page, "paste", { "text/plain": copied?.["text/plain"] ?? "" });
    expect(chords((await lines(page))[4]).slice(0, 3)).toEqual([
      [0, "Dm"],
      [12, "Bb"],
      [30, "F"],
    ]);
  });

  test("plain text paste keeps blank lines", async ({ page }) => {
    await open(page);
    await caret(page, 2, 0); // the empty line
    const ok = await clipboardEvent(page, "paste", { "text/plain": "alpha\n\ngamma" });
    test.skip(ok === null, `synthetic clipboard events not supported in ${proj()}`);
    expect((await lines(page)).slice(2, 5).map(text)).toEqual(["alpha", "", "gamma"]);
  });
});

test.describe("WYSIWYG fidelity: editor vs @cs/renderer", () => {
  const diffPixels = async (page: Page, name: string) => {
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await page.waitForTimeout(300);
    // Playwright's WebKit screenshot injects its own <style> (a CSP report not caused by the
    // editor): reports raised while taking the screenshots are dropped.
    const before = await page.evaluate(() => window.__editor?.violations.length ?? 0);
    const a = PNG.sync.read(
      await page.locator("#editor-pane .cs-editor-canvas").screenshot({ caret: "initial" }),
    );
    const b = PNG.sync.read(
      await page.locator("#preview .cs-scaled-canvas").screenshot({ caret: "initial" }),
    );
    await page.evaluate((n) => window.__editor?.violations.splice(n), before);
    expect([a.width, a.height]).toEqual([b.width, b.height]);
    const diff = new PNG({ width: a.width, height: a.height });
    const n = pixelmatch(a.data, b.data, diff.data, a.width, a.height, { threshold: 0.1 });
    writeFileSync(`${out}/diff-${name}-${proj()}.png`, PNG.sync.write(diff));
    console.log(
      `[pixels] ${proj()} ${name}: ${String(n)} differing pixels of ${String(a.width * a.height)}`,
    );
    return n;
  };

  test("negative control: a 1 px shift is detected", async ({ page }) => {
    await open(page, "basic", "&scale=1&compare&nudge");
    expect(await diffPixels(page, "nudge1-basic")).toBeGreaterThan(1000);
  });

  for (const name of ["basic", "edges", "unicode", "long"]) {
    test(`${name}: editor canvas equals StagePage at scale 1`, async ({ page }) => {
      if (name === "long") {
        // overflowing page: compared with the editor canvas clipped like the stage (unclipped,
        // the spike measured a few hundred antialiasing pixels from the larger layer)
        await open(page, name, "&scale=1&compare&clip");
        expect(await diffPixels(page, `clip-${name}`)).toBe(0);
      } else {
        await open(page, name, "&scale=1&compare");
        expect(await diffPixels(page, name)).toBe(0);
      }
    });
  }

  for (const scale of [0.5, 1]) {
    test(`geometry: chord labels and lines at identical canvas positions (scale ${String(scale)})`, async ({
      page,
    }) => {
      for (const name of Object.keys(SAMPLES)) {
        await open(page, name, `&scale=${String(scale)}`);
        const r = await page.evaluate((s) => {
          // Line boxes: left, top, height (the editor's lines span the flow width for clicking;
          // the renderer's shrink to the text – no visual difference). Chords: full box.
          const rel = (root: Element, sel: string, withWidth: boolean): number[][] => {
            const o = root.getBoundingClientRect();
            return [...root.querySelectorAll(sel)].map((e) => {
              const b = e.getBoundingClientRect();
              const x = (b.left - o.left) / s;
              const y = (b.top - o.top) / s;
              return withWidth ? [x, y, b.width / s, b.height / s] : [x, y, b.height / s];
            });
          };
          const ed = document.querySelector("#editor-pane .cs-editor-canvas");
          const pv = document.querySelector("#preview .cs-scaled-canvas");
          if (!ed || !pv) return { e: [], p: [] };
          return {
            e: [...rel(ed, ".cs-chord", true), ...rel(ed, ".cs-line", false)],
            p: [...rel(pv, ".cs-chord", true), ...rel(pv, ".cs-line", false)],
          };
        }, scale);
        expect(r.e.length).toBe(r.p.length);
        expect(r.e.length).toBeGreaterThan(0);
        let max = 0;
        r.e.forEach((v, i) =>
          v.forEach((x, k) => (max = Math.max(max, Math.abs(x - (r.p[i]?.[k] ?? NaN))))),
        );
        console.log(
          `[geometry] ${proj()} ${name} scale ${String(scale)}: ${String(r.e.length)} boxes, max delta ${max.toFixed(3)} canvas px`,
        );
        expect(max).toBeLessThan(0.01);
      }
    });
  }

  test("after editing (typing, chord, voice, bold) the canvases still match", async ({ page }) => {
    await open(page, "basic", "&scale=1&compare");
    await caret(page, 3, 6);
    await page.keyboard.type("new [Em]words ");
    await page.keyboard.down("Shift");
    for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowLeft");
    await page.keyboard.up("Shift");
    await page.locator('.cs-editor-voice[data-voice="voice-6"]').click();
    await page.keyboard.press("ControlOrMeta+b");
    await page.keyboard.press("End");
    expect(await diffPixels(page, "edited")).toBe(0);
  });
});

test.describe("line marks", () => {
  test("marks are drawn on lines and can change without resetting the editor", async ({ page }) => {
    await open(page, "basic", "&marks=1,3,99");
    const marked = page.locator("#editor-pane .cs-line.cs-line-problem");
    await expect(marked).toHaveCount(2);
    await expect(marked.first()).toHaveAttribute("title", "problem 1");
    await expect(marked.first()).toHaveAttribute("data-problem-label", "problem 1");
    await caret(page, 0, 5);
    await page.keyboard.type("ab");
    await page.evaluate(() => window.__editor?.setMarks([0]));
    await expect(marked).toHaveCount(1);
    await page.keyboard.type("c"); // selection kept: typing continues where it was
    expect(text((await lines(page))[0])).toBe("Paperabc boats remember the river");
    await page.keyboard.press("ControlOrMeta+z"); // history kept: undo still works
    await expect
      .poll(async () => JSON.stringify(await lines(page)))
      .toBe(JSON.stringify(SAMPLES["basic"]));
    // a new line above a marked line: the mark moves with its line
    await page.evaluate(() => window.__editor?.setMarks([3]));
    await expect(page.locator("#editor-pane .cs-line").nth(3)).toHaveClass(/cs-line-problem/);
    await caret(page, 0, 5);
    await page.keyboard.press("Enter");
    await expect(page.locator("#editor-pane .cs-line").nth(4)).toHaveClass(/cs-line-problem/);
    await expect(marked).toHaveCount(1);
  });

  test("with a mark, only the marked line differs from StagePage", async ({ page }) => {
    await open(page, "basic", "&scale=1&compare&marks=3");
    await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
    await page.waitForTimeout(300);
    const before = await page.evaluate(() => window.__editor?.violations.length ?? 0);
    const a = PNG.sync.read(
      await page.locator("#editor-pane .cs-editor-canvas").screenshot({ caret: "initial" }),
    );
    const b = PNG.sync.read(
      await page.locator("#preview .cs-scaled-canvas").screenshot({ caret: "initial" }),
    );
    await page.evaluate((n) => window.__editor?.violations.splice(n), before);
    const box = await page.evaluate(() => {
      const c = document.querySelector("#editor-pane .cs-editor-canvas")?.getBoundingClientRect();
      const l = document.querySelector("#editor-pane .cs-line-problem")?.getBoundingClientRect();
      return c && l
        ? { x0: l.left - c.left - 3, x1: l.right - c.left, y0: l.top - c.top, y1: l.bottom - c.top }
        : null;
    });
    expect(box).not.toBeNull();
    let inside = 0;
    let outside = 0;
    for (let y = 0; y < a.height; y++)
      for (let x = 0; x < a.width; x++) {
        const i = (y * a.width + x) * 4;
        const same = [0, 1, 2, 3].every((k) => a.data[i + k] === b.data[i + k]);
        if (same) continue;
        const inBox =
          !!box && x >= box.x0 - 1 && x <= box.x1 + 1 && y >= box.y0 - 1 && y <= box.y1 + 1;
        if (inBox) inside++;
        else outside++;
      }
    console.log(
      `[marks] ${proj()}: ${String(inside)} px differ inside the marked line, ${String(outside)} outside`,
    );
    expect(inside).toBeGreaterThan(1000);
    expect(outside).toBe(0);
  });
});
