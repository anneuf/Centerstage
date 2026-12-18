// ChordPro export in the desktop (M3.7b): the notice after an export (file name, every warning
// code of cs-app as a localized text, singular forms), the call through the Rust-side save
// dialog (cancelled, written, refused, failed) and the page list's action in five locales.
import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { LOCALES, t } from "./i18n.js";
import type { ChordProExportResult, DesktopApi, ExportWarning, ExportWarningCode } from "./ipc.js";
import { exportChordPro, exportedNotice, exportWarningText } from "./exportModel.js";
import { PageListView } from "./pageView.js";

const noop = () => undefined;
/** No message key (`export.warn.x`, `pages.x` …) or `{placeholder}` leaked into a text. */
const LEAK = /\b(export|pages|error)\.[a-zA-Z_.]+|\{[a-z]+\}/;

const w = (
  code: string,
  page: number | null,
  count: number | null,
  text: string | null = null,
): ExportWarning => ({ code, page, count, text });

/** Every warning code of the cs-app README, with the fields cs-app sets for it. */
const ALL: readonly ExportWarning[] = [
  w("voice_colours_dropped", 2, 5),
  w("bold_dropped", 1, 3),
  w("chord_skipped", 3, 2, "A]m"),
  w("chord_moved", 1, 4),
  w("control_characters_replaced", 4, 2),
  w("canvas_text_exported", 5, 3),
  w("image_skipped", 5, 2),
  w("pdf_view_skipped", 6, 2),
  w("empty_page", 7, null),
  w("draft_not_exported", 2, null),
  w("unlisted_drafts_not_exported", null, 2),
];

const CODES: readonly ExportWarningCode[] = [
  "voice_colours_dropped",
  "bold_dropped",
  "chord_skipped",
  "chord_moved",
  "control_characters_replaced",
  "canvas_text_exported",
  "image_skipped",
  "pdf_view_skipped",
  "empty_page",
  "draft_not_exported",
  "unlisted_drafts_not_exported",
];

describe("export warnings", () => {
  it("cover every cs-app warning code", () => {
    expect(ALL.map((x) => x.code)).toEqual(CODES);
  });

  it("are localized with their page numbers and counts in every locale", () => {
    for (const l of LOCALES) {
      const texts = ALL.map((x) => exportWarningText(l, x));
      for (const [i, text] of texts.entries()) {
        const x = ALL[i];
        expect(text, `${l} ${x?.code}`).not.toMatch(LEAK);
        expect(text, `${l} ${x?.code}`).not.toBe(
          t(l, "export.warn.unknown", { code: x?.code ?? "" }),
        );
        if (x?.page !== null && x?.page !== undefined)
          expect(text, `${l} ${x.code}`).toContain(String(x.page));
        if (x?.count !== null && x?.count !== undefined)
          expect(text, `${l} ${x.code}`).toContain(String(x.count));
      }
      // Each code has its own text.
      expect(new Set(texts).size, l).toBe(ALL.length);
      expect(exportWarningText(l, w("chord_skipped", 3, 2, "A]m")), l).toContain("A]m");
    }
    expect(exportWarningText("en", w("voice_colours_dropped", 2, 5))).toBe(
      "Voice colours are not in the file: 5 lines, the first on page 2.",
    );
    expect(exportWarningText("de", w("draft_not_exported", 3, null))).toBe(
      "Seite 3 hat unfertige Änderungen auf diesem Computer: exportiert wurde die Fassung der Band.",
    );
    expect(exportWarningText("en", w("unlisted_drafts_not_exported", null, 2))).toBe(
      "2 new pages that are only drafts on this computer are not in the file.",
    );
  });

  it("use a singular form for one", () => {
    for (const l of LOCALES) {
      for (const x of ALL) {
        if (x.count === null) continue;
        const one = exportWarningText(l, { ...x, count: 1 });
        expect(one, `${l} ${x.code}`).not.toMatch(LEAK);
        expect(one, `${l} ${x.code}`).not.toBe(exportWarningText(l, x));
      }
    }
    expect(exportWarningText("en", w("image_skipped", 4, 1))).toBe(
      "Page 4: an image is not in the file.",
    );
    expect(exportWarningText("en", w("chord_skipped", 1, 1, "*x"))).toBe(
      "The chord “*x” on page 1 could not be written (ChordPro cannot hold it).",
    );
  });

  it("fall back to a generic text for unknown or incomplete warnings", () => {
    for (const l of LOCALES) {
      const unknown = exportWarningText(l, w("some_new_code", 1, 1));
      expect(unknown, l).toContain("some_new_code");
      expect(unknown, l).not.toMatch(LEAK);
      expect(exportWarningText(l, w("image_skipped", null, 2)), l).toBe(
        t(l, "export.warn.unknown", { code: "image_skipped" }),
      );
      expect(exportWarningText(l, w("bold_dropped", 1, null)), l).toBe(
        t(l, "export.warn.unknown", { code: "bold_dropped" }),
      );
    }
  });
});

describe("export notice", () => {
  it("names the file and lists the warnings after an intro", () => {
    const clean = exportedNotice("en", { fileName: "Amber - Standard.cho", warnings: [] });
    expect(clean).toEqual({ kind: "success", lines: ["“Amber - Standard.cho” was written."] });
    const warned = exportedNotice("de", { fileName: "Amber - Standard.cho", warnings: [...ALL] });
    expect(warned.kind).toBe("success");
    expect(warned.lines[0]).toBe("„Amber - Standard.cho“ wurde geschrieben.");
    expect(warned.lines[1]).toBe("Nicht alles steht in der Datei:");
    expect(warned.lines).toHaveLength(2 + ALL.length);
    for (const l of LOCALES) {
      const n = exportedNotice(l, { fileName: "x.cho", warnings: [...ALL] });
      expect(n.lines[0], l).toContain("x.cho");
      for (const line of n.lines) expect(line, l).not.toMatch(LEAK);
    }
  });
});

describe("export through the Rust-side save dialog", () => {
  const api = (r: () => Promise<ChordProExportResult>) => {
    const calls: unknown[][] = [];
    const fake: Pick<DesktopApi, "exportChordPro"> = {
      exportChordPro: (...args) => {
        calls.push(args);
        return r();
      },
    };
    return { fake, calls };
  };

  it("passes band, arrangement and locale, and reports the written file", async () => {
    const { fake, calls } = api(() =>
      Promise.resolve({
        status: "exported",
        fileName: "Amber - Standard.cho",
        warnings: [w("empty_page", 2, null)],
      }),
    );
    const n = await exportChordPro(fake, "fr", "b1", "a1");
    expect(calls).toEqual([["b1", "a1", "fr"]]);
    expect(n.kind).toBe("success");
    expect(n.lines[0]).toBe("« Amber - Standard.cho » a été écrit.");
    expect(n.lines[2]).toContain("2");
  });

  it("says when the dialog was cancelled", async () => {
    const { fake } = api(() => Promise.resolve({ status: "cancelled" }));
    expect(await exportChordPro(fake, "de", "b1", "a1")).toEqual({
      kind: "info",
      lines: ["Export abgebrochen. Es wurde keine Datei geschrieben."],
    });
  });

  it("explains refusals and failures without throwing", async () => {
    const refused = await exportChordPro(
      api(() => Promise.reject({ code: "target_in_library", message: "m" })).fake,
      "en",
      "b1",
      "a1",
    );
    expect(refused.kind).toBe("error");
    expect(refused.lines[0]).toBe(
      "This folder belongs to the app's library. Choose another folder for the file.",
    );
    const failed = await exportChordPro(
      api(() =>
        Promise.reject({ code: "failed", message: "the chosen file cannot be written: denied" }),
      ).fake,
      "en",
      "b1",
      "a1",
    );
    expect(failed.lines).toEqual([
      "The file could not be written. Nothing in the library was changed.",
      "Details: the chosen file cannot be written: denied",
    ]);
    const missing = await exportChordPro(
      api(() => Promise.reject({ code: "not_found", message: "gone" })).fake,
      "en",
      "b1",
      "a1",
    );
    expect(missing.kind).toBe("error");
    for (const l of LOCALES) {
      const n = await exportChordPro(
        api(() => Promise.reject({ code: "target_in_library", message: "m" })).fake,
        l,
        "b1",
        "a1",
      );
      expect(n.lines[0], l).not.toMatch(LEAK);
      expect(n.lines[0], l).not.toBe(t(l, "error.failed"));
    }
  });
});

describe("page list export action", () => {
  const base = {
    songTitle: "Amber Lights",
    arrangementName: "Standard",
    rows: [],
    unlisted: [],
    busy: false,
    notice: null,
    announce: null,
    onBack: noop,
    onNew: noop,
    onImportText: noop,
    onOpen: noop,
    onDuplicate: noop,
    onDelete: noop,
    onMove: noop,
  } as const;

  it("is offered in every locale and disabled while busy", () => {
    for (const l of LOCALES) {
      const html = renderToStaticMarkup(
        <PageListView {...base} locale={l} onExportChordPro={noop} />,
      );
      expect(html, l).toContain(`>${t(l, "pages.exportChordPro")}</button>`);
      expect(html, l).not.toMatch(LEAK);
    }
    const busy = renderToStaticMarkup(
      <PageListView {...base} locale="en" busy onExportChordPro={noop} />,
    );
    expect(busy).toContain('disabled="">Export as ChordPro…</button>');
    // Without a handler there is no action.
    expect(renderToStaticMarkup(<PageListView {...base} locale="en" />)).not.toContain("ChordPro");
  });
});
