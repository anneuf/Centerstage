import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { LOCALES, type Locale } from "./i18n.js";
import { CreateBandDialog, WelcomeView, type CreateBandDialogProps } from "./bandsView.js";
import { initialBandForm, newBandInput, sameNameExists, undoFailedNotice } from "./bandsModel.js";
import { actionText } from "./editModel.js";
import { undoEntry } from "./editFixtures.js";
import type { AppInfo } from "./ipc.js";
import { Frame, LibraryView, SettingsView } from "./views.js";

const noop = () => undefined;
const LEAK = /\b(welcome|createBand|band|settings|library)\.[a-zA-Z]+|\{[a-z]+\}/;

function dialog(over: Partial<CreateBandDialogProps> = {}, locale: Locale = "en"): string {
  return renderToStaticMarkup(
    <CreateBandDialog
      locale={locale}
      form={initialBandForm(locale)}
      existing={["Synthetic Band"]}
      busy={false}
      nameMessages={[]}
      notice={null}
      onChange={noop}
      onCreate={noop}
      onCancel={noop}
      {...over}
    />,
  );
}

describe("band form (M3.3h)", () => {
  it("starts with the UI language and English notation", () => {
    expect(initialBandForm("fr")).toEqual({ name: "", locale: "fr", keyNotation: "english" });
    expect(newBandInput({ name: " X ", locale: "de", keyNotation: "german" })).toEqual({
      name: " X ",
      locale: "de",
      keyNotation: "german",
    });
  });

  it("hints at a repeated name (trimmed, any case), never for a blank one", () => {
    expect(sameNameExists(" synthetic band ", ["Synthetic Band"])).toBe(true);
    expect(sameNameExists("Other", ["Synthetic Band"])).toBe(false);
    expect(sameNameExists("  ", [" "])).toBe(false);
  });
});

describe("welcome and create dialog (M3.3h)", () => {
  it("offers creating a band and importing band data", () => {
    const html = renderToStaticMarkup(
      <WelcomeView locale="en" importing={false} onCreate={noop} onImport={noop} />,
    );
    expect(html).toContain("Welcome to Centerstage");
    expect(html).toMatch(/<button type="button" class="primary large">Create a band<\/button>/);
    expect(html).toContain("Import band data");
    for (const l of LOCALES) {
      const text = renderToStaticMarkup(
        <WelcomeView locale={l} importing={true} onCreate={noop} onImport={noop} />,
      );
      expect(text, l).not.toMatch(LEAK);
      expect(text, l).toMatch(/class="large" disabled=""/);
    }
  });

  it("asks for name, language (default: the UI language) and notation", () => {
    const html = dialog({}, "de");
    expect(html).toContain('id="create-band-name"');
    expect(html).toContain('aria-required="true"');
    expect(html).toMatch(/<option value="de" lang="de" selected="">Deutsch<\/option>/);
    expect(html).toMatch(/<option value="english" selected="">/);
    expect(html).not.toContain("create-band-name-hint");
    // A repeated name: a hint, not an error.
    const same = dialog({ form: { ...initialBandForm("en"), name: "synthetic band" } });
    expect(same).toContain("Another band on this computer has this name");
    expect(same).not.toContain('aria-invalid="true"');
    // Field errors and busy state.
    const err = dialog({ nameMessages: ["Please fill this in."] });
    expect(err).toContain('aria-invalid="true"');
    expect(err).toContain("Please fill this in.");
    expect(dialog({ busy: true })).toMatch(
      /<button type="submit" class="primary" disabled="">Creating…/,
    );
    for (const l of LOCALES) expect(dialog({}, l), l).not.toMatch(LEAK);
  });

  it("has an undo text for a created band in every locale", () => {
    for (const l of LOCALES) {
      const text = actionText(l, undoEntry({ action: "create_band", bandName: "Synthetic Band" }));
      expect(text, l).toContain("Synthetic Band");
      expect(text, l).not.toMatch(/action\.|\{band\}/);
    }
  });
});

describe("refused undo of a band creation (M3.3h)", () => {
  it("explains why in every locale, with the backend's detail", () => {
    const entry = undoEntry({ action: "create_band", bandName: "Synthetic Band" });
    const err = { code: "undo_not_possible" as const, message: "the band has songs" };
    for (const l of LOCALES) {
      const n = undoFailedNotice(l, entry, err);
      expect(n.kind).toBe("error");
      expect(n.lines[0], l).toContain("Synthetic Band");
      expect(n.lines.join(" "), l).toContain("the band has songs");
      expect(n.lines.join(" "), l).not.toMatch(/undo\.|\{band\}/);
    }
    expect(undoFailedNotice("en", entry, err).lines[0]).toContain("already has data");
    // Other refusals and other actions keep the generic notice.
    const generic = undoFailedNotice("en", undoEntry({ action: "update_song" }), err);
    expect(generic.lines[0]).not.toContain("already has data");
    const other = undoFailedNotice("en", entry, { code: "failed", message: "x" });
    expect(other.lines[0]).not.toContain("already has data");
  });
});

const info: AppInfo = { version: "0", dataDir: "d", libraryError: null, debugBuild: true };

describe("bands in the frame, library and settings (M3.3h)", () => {
  it("offers 'Create a band…' next to the import", () => {
    const frame = (onCreateBand?: () => void) =>
      renderToStaticMarkup(
        <Frame
          locale="en"
          view="library"
          onView={noop}
          bands={[]}
          bandId={null}
          onBand={noop}
          importing={false}
          onImport={noop}
          onCreateBand={onCreateBand}
          notice={null}
        >
          {null}
        </Frame>,
      );
    expect(frame(noop)).toContain(">Create a band…</button>");
    expect(frame()).not.toContain("Create a band…");
  });

  it("explains an empty band (new song, import text)", () => {
    const html = renderToStaticMarkup(
      <LibraryView
        locale="en"
        info={info}
        bands={[{ id: "b", name: "B", keyNotation: "english" }]}
        summary={{ songs: 0, arrangements: 0, pages: 0, sets: 0, shows: 0, assets: 0 }}
        songs={[]}
        query=""
        onQuery={noop}
        importing={false}
        onImport={noop}
        error={null}
        onNewSong={noop}
      />,
    );
    expect(html).toContain("This band has no songs yet");
    expect(html).toContain("“New song”");
    expect(html).toContain("“Import text…”");
  });

  it("makes the band name editable in the settings", () => {
    const band = {
      band: { id: "b", name: "Synthetic Band", keyNotation: "english" as const },
      detail: {
        bandId: "b",
        revision: "r1",
        name: "Synthetic Band",
        locale: "en",
        keyNotation: "english" as const,
        voicePalette: [],
      },
      busy: false,
      error: null,
      onKeyNotation: noop,
      onRenameBand: () => Promise.resolve({ ok: true as const }),
    };
    const html = renderToStaticMarkup(
      <SettingsView
        locale="en"
        info={info}
        onLocale={noop}
        keyNotation="band"
        onKeyNotation={noop}
        band={band}
      />,
    );
    expect(html).toContain('<label for="band-name">Band name</label>');
    expect(html).toMatch(/<input id="band-name" type="text"[^>]*value="Synthetic Band"/);
    const without = renderToStaticMarkup(
      <SettingsView
        locale="en"
        info={info}
        onLocale={noop}
        keyNotation="band"
        onKeyNotation={noop}
        band={{ ...band, onRenameBand: undefined }}
      />,
    );
    expect(without).not.toContain('id="band-name"');
    for (const l of LOCALES) {
      const text = renderToStaticMarkup(
        <SettingsView
          locale={l}
          info={info}
          onLocale={noop}
          keyNotation="band"
          onKeyNotation={noop}
          band={band}
        />,
      );
      expect(text, l).not.toMatch(/settings\.bandName/);
    }
  });
});
