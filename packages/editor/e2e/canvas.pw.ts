// Real-browser behaviour of <CanvasEditor> (harness `?mode=canvas`). Synthetic content only.
// Initial elements (canvas px, scale 0.5): 0 text box (100,100 700×300 z0), 1 image
// (900,100 400×300 z1), 2 PDF view (900,600 300×400 z2). Grid 20 px, snapping on.
import { expect, test, type Page } from "@playwright/test";
import type { CanvasElement, PageDocument } from "@cs/contracts";

const SCALE = 0.5;

async function open(page: Page, extra = "") {
  await page.goto(`/?mode=canvas${extra}`);
  await page.waitForFunction(() => !!window.__canvas);
  await page.evaluate(() => document.fonts.ready);
}
const root = (page: Page) => page.locator("#editor-pane .cs-canvas-editor");
const box = (page: Page, i: number) => page.locator(`#editor-pane [data-cs-index="${String(i)}"]`);
const els = async (page: Page): Promise<CanvasElement[]> => {
  const d = (await page.evaluate(() => window.__canvas?.doc())) as PageDocument;
  return d.blocks.flatMap((b) => (b.type === "canvas" ? b.elements : []));
};
const rect = (e: CanvasElement | undefined) => (e ? [e.x, e.y, e.w, e.h] : null);
const changes = (page: Page) => page.evaluate(() => window.__canvas?.changes() ?? -1);
const text = (e: CanvasElement | undefined) =>
  e?.kind.type === "text_box"
    ? e.kind.lines.map((l) => l.spans.map((s) => s.text).join("")).join("\n")
    : null;

/** Screen point of a canvas point. */
async function at(page: Page, cx: number, cy: number) {
  const b = await root(page).boundingBox();
  if (!b) throw new Error("no canvas editor");
  return { x: b.x + cx * SCALE, y: b.y + cy * SCALE };
}
/** Presses at a canvas point, moves by screen (dx, dy) in steps, optionally releases. */
async function drag(page: Page, cx: number, cy: number, dx: number, dy: number, release = true) {
  const p = await at(page, cx, cy);
  await page.mouse.move(p.x, p.y);
  await page.mouse.down();
  for (let k = 1; k <= 5; k++) await page.mouse.move(p.x + (dx * k) / 5, p.y + (dy * k) / 5);
  if (release) await page.mouse.up();
}
async function click(page: Page, cx: number, cy: number) {
  const p = await at(page, cx, cy);
  await page.mouse.click(p.x, p.y);
}

test.afterEach(async ({ page }) => {
  expect(await page.evaluate(() => window.__canvas?.violations ?? [])).toEqual([]);
});

test.describe("selection", () => {
  test("click selects, Shift+click adds and removes, Escape clears", async ({ page }) => {
    await open(page);
    await click(page, 1100, 250);
    await expect(box(page, 1)).toHaveAttribute("aria-pressed", "true");
    await expect(box(page, 1)).toBeFocused();
    await page.keyboard.down("Shift");
    await click(page, 1000, 800);
    await page.keyboard.up("Shift");
    await expect(box(page, 2)).toHaveAttribute("aria-pressed", "true");
    await expect(box(page, 1)).toHaveAttribute("aria-pressed", "true");
    await expect(page.locator(".cs-canvas-handle")).toHaveCount(0); // handles: single selection only
    await page.keyboard.down("Shift");
    await click(page, 1100, 250);
    await page.keyboard.up("Shift");
    await expect(box(page, 1)).toHaveAttribute("aria-pressed", "false");
    await page.keyboard.press("Escape");
    await expect(page.locator('#editor-pane [aria-pressed="true"]')).toHaveCount(0);
    await click(page, 1100, 250);
    await click(page, 50, 1050); // empty canvas
    await expect(page.locator('#editor-pane [aria-pressed="true"]')).toHaveCount(0);
    expect(await changes(page)).toBe(0);
  });

  test("Tab reaches every element in stacking order; focus selects", async ({ page }) => {
    await open(page);
    await root(page).focus();
    await page.keyboard.press("Tab");
    await expect(box(page, 0)).toBeFocused();
    await expect(box(page, 0)).toHaveAttribute("aria-pressed", "true");
    await expect(box(page, 0)).toHaveAttribute("aria-label", /^Text box 1: Paper boats/);
    await page.keyboard.press("Tab");
    await expect(box(page, 1)).toBeFocused();
    await expect(box(page, 1)).toHaveAttribute("aria-label", "Image 2");
    await page.keyboard.press("Tab");
    await expect(box(page, 2)).toHaveAttribute("aria-label", "PDF view 3, page 1");
  });
});

test.describe("moving", () => {
  test("a drag snaps to the grid, emits once and undoes in one step", async ({ page }) => {
    await open(page);
    // +33/+23 screen px = +66/+46 canvas px -> left 966, top 146 -> grid 960/140
    await drag(page, 1100, 250, 33, 23);
    expect(rect((await els(page))[1])).toEqual([960, 140, 400, 300]);
    expect(await changes(page)).toBe(1);
    await page.keyboard.press("ControlOrMeta+z");
    expect(rect((await els(page))[1])).toEqual([900, 100, 400, 300]);
    await page.keyboard.press("ControlOrMeta+Shift+z");
    expect(rect((await els(page))[1])).toEqual([960, 140, 400, 300]);
    await page.keyboard.press("ControlOrMeta+z");
    await page.keyboard.press("ControlOrMeta+y");
    expect(rect((await els(page))[1])).toEqual([960, 140, 400, 300]);
  });

  test("holding Alt places freely", async ({ page }) => {
    await open(page);
    await page.keyboard.down("Alt");
    await drag(page, 1100, 250, 33, 23);
    await page.keyboard.up("Alt");
    expect(rect((await els(page))[1])).toEqual([966, 146, 400, 300]);
  });

  test("snapping off (toolbar) places freely", async ({ page }) => {
    await open(page);
    await page.getByRole("button", { name: "Snap", exact: true }).click();
    await expect(page.getByRole("button", { name: "Snap", exact: true })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    await drag(page, 1100, 250, 33, 23);
    expect(rect((await els(page))[1])).toEqual([966, 146, 400, 300]);
  });

  test("aligning with another element snaps and shows a guide", async ({ page }) => {
    await open(page);
    // text box right edge 800 + 96 = 896 -> snaps to 900 (left edge of image and PDF view)
    await drag(page, 400, 250, 48, 0, false);
    await expect(page.locator('.cs-canvas-guide[data-guide="x:900"]')).toHaveCount(1);
    await page.mouse.up();
    expect(rect((await els(page))[0])).toEqual([200, 100, 700, 300]);
    await expect(page.locator(".cs-canvas-guide")).toHaveCount(0);
  });

  test("elements stay inside the canvas", async ({ page }) => {
    await open(page);
    await drag(page, 1100, 250, 900, 900);
    expect(rect((await els(page))[1])).toEqual([1100, 780, 400, 300]);
    await drag(page, 1300, 930, -2000, -2000);
    expect(rect((await els(page))[1])).toEqual([0, 0, 400, 300]);
  });

  test("arrow keys move by 1 px, Shift by a grid step; consecutive moves are one undo step", async ({
    page,
  }) => {
    await open(page);
    await click(page, 1100, 250);
    await page.keyboard.press("ArrowRight");
    expect(rect((await els(page))[1])).toEqual([901, 100, 400, 300]);
    await page.keyboard.press("Shift+ArrowDown");
    expect(rect((await els(page))[1])).toEqual([901, 120, 400, 300]);
    await page.keyboard.press("ControlOrMeta+z");
    expect(rect((await els(page))[1])).toEqual([900, 100, 400, 300]);
    // Alt+arrow resizes
    await page.keyboard.press("Alt+ArrowLeft");
    expect(rect((await els(page))[1])).toEqual([900, 100, 399, 300]);
  });

  test("a group moves together", async ({ page }) => {
    await open(page);
    await click(page, 1100, 250);
    await page.keyboard.down("Shift");
    await click(page, 1000, 800);
    await page.keyboard.up("Shift");
    await page.keyboard.press("Shift+ArrowLeft");
    const e = await els(page);
    expect(rect(e[1])).toEqual([880, 100, 400, 300]);
    expect(rect(e[2])).toEqual([880, 600, 300, 400]);
    expect(rect(e[0])).toEqual([100, 100, 700, 300]);
  });
});

test.describe("resizing", () => {
  async function handle(page: Page, h: string) {
    const b = await page.locator(`.cs-canvas-handle-${h}`).boundingBox();
    if (!b) throw new Error(`no handle ${h}`);
    return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
  }
  async function dragHandle(page: Page, h: string, dx: number, dy: number) {
    const p = await handle(page, h);
    await page.mouse.move(p.x, p.y);
    await page.mouse.down();
    for (let k = 1; k <= 5; k++) await page.mouse.move(p.x + (dx * k) / 5, p.y + (dy * k) / 5);
    await page.mouse.up();
  }

  test("8 handles; the opposite edge stays; minimum size 8 px", async ({ page }) => {
    await open(page);
    await click(page, 400, 250);
    await expect(page.locator(".cs-canvas-handle")).toHaveCount(8);
    await page.keyboard.down("Alt");
    await dragHandle(page, "se", 50, 25);
    expect(rect((await els(page))[0])).toEqual([100, 100, 800, 350]);
    await dragHandle(page, "w", -30, 0);
    expect(rect((await els(page))[0])).toEqual([40, 100, 860, 350]);
    await dragHandle(page, "e", -2000, 0);
    expect(rect((await els(page))[0])).toEqual([40, 100, 8, 350]);
    await page.keyboard.up("Alt");
  });

  test("images keep their aspect ratio; Shift resizes freely", async ({ page }) => {
    await open(page);
    await click(page, 1100, 250);
    await page.keyboard.down("Alt");
    await dragHandle(page, "se", -50, 0);
    expect(rect((await els(page))[1])).toEqual([900, 100, 300, 225]);
    await page.keyboard.down("Shift");
    await dragHandle(page, "se", 0, 50);
    await page.keyboard.up("Shift");
    expect(rect((await els(page))[1])).toEqual([900, 100, 300, 325]);
    await page.keyboard.up("Alt");
  });

  test("Shift keeps the aspect ratio of a text box", async ({ page }) => {
    await open(page);
    await click(page, 400, 250);
    await page.keyboard.down("Alt");
    await page.keyboard.down("Shift");
    await dragHandle(page, "se", 35, 0);
    await page.keyboard.up("Shift");
    await page.keyboard.up("Alt");
    expect(rect((await els(page))[0])).toEqual([100, 100, 770, 330]);
  });
});

test.describe("layers, duplicate, delete, clipboard", () => {
  test("bring to front / send to back rewrite z; DOM order follows", async ({ page }) => {
    await open(page);
    await click(page, 400, 250);
    await page.getByRole("button", { name: "Bring to front", exact: true }).click();
    expect((await els(page)).map((e) => e.z)).toEqual([2, 0, 1]);
    await expect(page.locator("#editor-pane .cs-canvas-element").last()).toHaveAttribute(
      "data-cs-index",
      "0",
    );
    await page.getByRole("button", { name: "Send backward", exact: true }).click();
    expect((await els(page)).map((e) => e.z)).toEqual([1, 0, 2]);
    await page.getByRole("button", { name: "Send to back", exact: true }).click();
    expect((await els(page)).map((e) => e.z)).toEqual([0, 1, 2]);
    await page.getByRole("button", { name: "Bring forward", exact: true }).click();
    expect((await els(page)).map((e) => e.z)).toEqual([1, 0, 2]);
    // the editor kept the focus (toolbar clicks do not steal it)
    await expect(box(page, 0)).toBeFocused();
  });

  test("Ctrl+D duplicates by one grid step; Delete removes", async ({ page }) => {
    await open(page);
    await click(page, 1100, 250);
    await page.keyboard.press("ControlOrMeta+d");
    let e = await els(page);
    expect(e).toHaveLength(4);
    expect(rect(e[3])).toEqual([920, 120, 400, 300]);
    expect(e[3]?.z).toBe(3);
    await expect(box(page, 3)).toHaveAttribute("aria-pressed", "true");
    await page.keyboard.press("Delete");
    e = await els(page);
    expect(e).toHaveLength(3);
    await click(page, 1100, 250);
    await page.keyboard.press("Backspace");
    expect(await els(page)).toHaveLength(2);
    await page.keyboard.press("ControlOrMeta+z");
    expect(await els(page)).toHaveLength(3);
  });

  test("copy/paste offsets each paste; cut/paste puts it back in place", async ({ page }) => {
    await open(page);
    await click(page, 1100, 250);
    await page.keyboard.press("ControlOrMeta+c");
    await page.keyboard.press("ControlOrMeta+v");
    await page.keyboard.press("ControlOrMeta+v");
    let e = await els(page);
    expect(e).toHaveLength(5);
    expect(rect(e[3])).toEqual([920, 120, 400, 300]);
    expect(rect(e[4])).toEqual([940, 140, 400, 300]);
    expect(e[4]?.kind).toEqual(e[1]?.kind);
    await click(page, 1000, 800);
    await page.keyboard.press("ControlOrMeta+x");
    e = await els(page);
    expect(e).toHaveLength(4);
    await page.keyboard.press("ControlOrMeta+v");
    e = await els(page);
    expect(e).toHaveLength(5);
    expect(rect(e[4])).toEqual([900, 600, 300, 400]);
    expect(e[4]?.kind.type).toBe("pdf_view");
  });

  test("plain text from another program is pasted as a new text box", async ({
    page,
    context,
    browserName,
  }) => {
    test.skip(browserName !== "chromium", "clipboard permissions: Chromium only");
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    await open(page);
    await page.locator("#outside").focus();
    await page.evaluate(() => navigator.clipboard.writeText("First line\n\nThird line"));
    await root(page).focus();
    await page.keyboard.press("ControlOrMeta+v");
    await expect.poll(async () => (await els(page)).length).toBe(4);
    const e = await els(page);
    expect(text(e[3])).toBe("First line\n\nThird line");
    expect(e[3]?.z).toBe(3);
  });

  test("copied elements carry the private type and only plain text for other programs", async ({
    page,
    context,
    browserName,
  }) => {
    test.skip(browserName !== "chromium", "clipboard permissions: Chromium only");
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    await open(page);
    await click(page, 400, 250);
    await page.keyboard.press("ControlOrMeta+c");
    const plain = await page.evaluate(() => navigator.clipboard.readText());
    expect(plain).toBe("Paper boats remember the river\nLanterns drift over the quiet stones");
  });
});

test.describe("text boxes", () => {
  test("double-click edits with the lyrics editor; Escape ends; one undo step", async ({
    page,
  }) => {
    await open(page);
    const p = await at(page, 400, 250);
    await page.mouse.dblclick(p.x, p.y);
    const pm = page.locator(".cs-canvas-text-edit .ProseMirror");
    await expect(pm).toBeFocused();
    // the page under the editor does not draw the same lines twice
    await expect(
      page.locator("#editor-pane .cs-stage-page .cs-element-text_box .cs-line"),
    ).toHaveCount(0);
    await page.keyboard.type(" again");
    await page.keyboard.press("ControlOrMeta+b");
    await page.keyboard.type("!");
    let e = await els(page);
    expect(text(e[0])).toBe(
      "Paper boats remember the river\nLanterns drift over the quiet stones again!",
    );
    const lastLine = e[0]?.kind.type === "text_box" ? e[0].kind.lines[1] : undefined;
    expect(lastLine?.spans.at(-1)).toEqual({ text: "!", voice: "voice-2", bold: true });
    // Delete inside the text editor edits text, never removes the element
    await page.keyboard.press("Backspace");
    expect(await els(page)).toHaveLength(3);
    await page.keyboard.press("Escape");
    await expect(page.locator(".cs-canvas-text-edit")).toHaveCount(0);
    await expect(box(page, 0)).toBeFocused();
    await page.keyboard.press("ControlOrMeta+z");
    e = await els(page);
    expect(text(e[0])).toBe("Paper boats remember the river\nLanterns drift over the quiet stones");
  });

  test("Enter on a focused text box edits it; clicking outside ends editing", async ({ page }) => {
    await open(page);
    await click(page, 400, 250);
    await page.keyboard.press("Enter");
    await expect(page.locator(".cs-canvas-text-edit .ProseMirror")).toBeFocused();
    // the text formatting toolbar keeps editing alive
    await expect(page.locator(".cs-canvas-toolbar .cs-editor-toolbar")).toHaveCount(1);
    await page.locator(".cs-canvas-toolbar .cs-editor-bold").click();
    await expect(page.locator(".cs-canvas-text-edit")).toHaveCount(1);
    // Escape in the chord input closes only the chord input
    await page.keyboard.press("ControlOrMeta+k");
    await expect(page.locator(".cs-canvas-text-edit .cs-editor-chord-input input")).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(page.locator(".cs-editor-chord-input")).toHaveCount(0);
    await expect(page.locator(".cs-canvas-text-edit .ProseMirror")).toBeFocused();
    await page.locator("#outside").click();
    await expect(page.locator(".cs-canvas-text-edit")).toHaveCount(0);
    await expect(page.locator(".cs-canvas-toolbar .cs-editor-toolbar")).toHaveCount(0);
  });

  test("the text editor sits exactly on the stage text box (lines and chords)", async ({
    page,
  }) => {
    await open(page);
    const p = await at(page, 400, 250);
    await page.mouse.dblclick(p.x, p.y);
    await expect(page.locator(".cs-canvas-text-edit .ProseMirror")).toBeFocused();
    const measure = (sel: string, rootSel: string) =>
      page.evaluate(
        ([s, r]) => {
          const base = document.querySelector(r as string)?.getBoundingClientRect();
          if (!base) return [];
          return [...document.querySelectorAll(s as string)].map((n) => {
            const b = n.getBoundingClientRect();
            return [b.left - base.left, b.top - base.top];
          });
        },
        [sel, rootSel],
      );
    const editorLines = await measure(
      ".cs-canvas-text-edit .cs-line",
      "#editor-pane .cs-canvas-editor",
    );
    const stageLines = await measure(
      "#preview .cs-element-text_box .cs-line",
      "#preview .cs-scaled",
    );
    const editorChords = await measure(
      ".cs-canvas-text-edit .cs-chord",
      "#editor-pane .cs-canvas-editor",
    );
    const stageChords = await measure(
      "#preview .cs-element-text_box .cs-chord",
      "#preview .cs-scaled",
    );
    expect(editorLines).toHaveLength(2);
    expect(editorChords).toHaveLength(6);
    const close = (a: number[][], b: number[][]) => {
      expect(a.length).toBe(b.length);
      a.forEach((v, i) => {
        expect(Math.abs((v[0] ?? 0) - (b[i]?.[0] ?? 0))).toBeLessThan(0.01);
        expect(Math.abs((v[1] ?? 0) - (b[i]?.[1] ?? 0))).toBeLessThan(0.01);
      });
    };
    close(editorLines, stageLines);
    close(editorChords, stageChords);
  });
});

test.describe("adding elements", () => {
  test("text box, image and PDF view from the toolbar", async ({ page }) => {
    await open(page, "&sample=empty");
    await page.getByRole("button", { name: "Text box", exact: true }).click();
    await expect(page.locator(".cs-canvas-text-edit .ProseMirror")).toBeFocused();
    await page.keyboard.type("Hello");
    await page.keyboard.press("Escape");
    let e = await els(page);
    expect(e).toHaveLength(1);
    expect(text(e[0])).toBe("Hello");
    expect(rect(e[0])).toEqual([450, 454, 600, 173]);
    await page.getByRole("button", { name: "Add image…", exact: true }).click();
    await page.getByRole("button", { name: "Add PDF page…", exact: true }).click();
    e = await els(page);
    // The harness image is 400×200 px: natural size, centred (not fitted to the canvas).
    expect(rect(e[1])).toEqual([550, 440, 400, 200]);
    expect(rect(e[2])).toEqual([369, 0, 763, 1080]);
    expect(e[2]?.kind).toMatchObject({ type: "pdf_view", pdf_pages: [2], fit: "page" });
    expect(e.map((x) => x.z)).toEqual([0, 1, 2]);
  });
});

test.describe("controlled value and read-only", () => {
  test("a new value from outside replaces content and undo history", async ({ page }) => {
    await open(page);
    await click(page, 1100, 250);
    await page.keyboard.press("ArrowRight");
    await page.evaluate(() => window.__canvas?.reset());
    await expect.poll(async () => rect((await els(page))[1])).toEqual([900, 100, 400, 300]);
    const n = await changes(page);
    await root(page).focus();
    await page.keyboard.press("ControlOrMeta+z");
    expect(await changes(page)).toBe(n);
    await expect(page.getByRole("button", { name: "Undo", exact: true })).toBeDisabled();
  });

  test("read-only: no handles, no moves, no edits", async ({ page }) => {
    await open(page, "&readonly");
    await click(page, 1100, 250);
    await expect(page.locator(".cs-canvas-handle")).toHaveCount(0);
    await drag(page, 1100, 250, 50, 50);
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("Delete");
    await page.keyboard.press("ControlOrMeta+d");
    const p = await at(page, 400, 250);
    await page.mouse.dblclick(p.x, p.y);
    await expect(page.locator(".cs-canvas-text-edit")).toHaveCount(0);
    expect(await changes(page)).toBe(0);
    await expect(page.getByRole("button", { name: "Text box", exact: true })).toBeDisabled();
  });
});
