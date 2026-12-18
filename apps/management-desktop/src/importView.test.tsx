import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { divergedPreview, newBandPreview, nothingPreview, unfitPage } from "./importFixtures.js";
import {
  openScreen,
  screenBusy,
  screenFailed,
  setGroupNew,
  type PreviewScreen,
} from "./importModel.js";
import { ImportPreviewView, type ImportPreviewViewProps } from "./importView.js";
import { LOCALES, type Locale } from "./i18n.js";

const noop = () => undefined;

function render(screen: PreviewScreen, locale: Locale = "en"): string {
  const props: ImportPreviewViewProps = {
    locale,
    screen,
    onInclude: noop,
    onResolution: noop,
    onGroupNew: noop,
    onImport: noop,
    onCancel: noop,
    onRefresh: noop,
  };
  return renderToStaticMarkup(<ImportPreviewView {...props} />);
}

describe("import preview screen", () => {
  it("groups the items with status badges and labelled headings", () => {
    const html = render(openScreen(divergedPreview()));
    expect(html).toContain('<h1 id="preview-title" tabindex="-1">Import “Synthetic Band”</h1>');
    for (const [id, title] of [
      ["group-bandSettings", "Band settings"],
      ["group-members", "Members"],
      ["group-songs", "Songs"],
      ["group-sets", "Sets"],
      ["group-shows", "Shows"],
    ]) {
      expect(html).toContain(`<section class="import-group" aria-labelledby="${id}">`);
      expect(html).toContain(`<h2 id="${id}">${title}</h2>`);
    }
    expect(html).toContain('<span class="badge badge-new">New</span>');
    expect(html).toContain('<span class="badge badge-changed">Changed</span>');
    expect(html).toContain("New: 1 · Changed: 1 · Up to date: 1 · Only on this computer: 1");
    // Unchanged and local-only items are listed, folded away.
    expect(html).toContain("<summary>Up to date or only on this computer: 2</summary>");
    expect(html).toContain('<span class="badge badge-local_only">Only on this computer</span>');
  });

  it("offers a checkbox per new item and a resolution per changed item", () => {
    const html = render(openScreen(divergedPreview()));
    expect(html).toContain(
      '<label class="item-check"><input type="checkbox" checked=""/><span class="item-label">Copper Road</span></label>',
    );
    // Songs: three resolutions, the default "keep mine" checked.
    expect(html).toContain(
      '<input type="radio" name="resolution-song:s1" checked="" value="keep_local"/><span>Keep mine</span>',
    );
    expect(html).toContain('value="take_incoming"/><span>Take the folder’s version</span>');
    expect(html).toContain(
      'value="keep_both"/><span>Keep both (folder’s version as a copy)</span>',
    );
    // Sets: no "keep both".
    expect(html).not.toContain('name="resolution-set:x2" value="keep_both"');
    expect(html).toContain('name="resolution-set:x2" value="take_incoming"');
    // Localized change summary and song contents.
    expect(html).toContain("Changed: title, tempo, other details");
    expect(html).toContain("Pages – new: 1, changed: 2");
    expect(html).toContain("Arrangements: 2 · Pages: 7 · Personal notes: 1 · Files: 1");
    // The changed song the new set uses stays local: pointed out.
    expect(html).toContain("Uses: “Amber Lights” (changed in the folder, your version is kept).");
    expect(html).toContain("To add: 4 · To replace: 0 · As a copy: 0 · Yours kept: 2");
    expect(html).toContain('<button type="button" class="primary">Import selected</button>');
  });

  it("shows new dependencies that come along automatically", () => {
    const p = divergedPreview();
    let s = openScreen(p);
    s = { ...s, choices: setGroupNew(setGroupNew(s.choices, p.sets, false), p.songs, false) };
    const html = render(s);
    // The set is needed by the selected show: checked, not changeable, with the reason.
    expect(html).toContain(
      '<input type="checkbox" disabled="" checked=""/><span class="item-label">Main Set</span>',
    );
    expect(html).toContain("Added automatically – needed by: “Spring Tour”");
    expect(html).toContain("Added automatically – needed by: “Main Set”");
  });

  it("explains a new band and lists the folder's notes", () => {
    const html = render(openScreen(newBandPreview()), "de");
    expect(html).toContain("Diese Band ist noch nicht in deiner Bibliothek.");
    expect(html).toContain(
      "<summary>1 Hinweise zu den Banddaten (sie blockieren den Import nicht):</summary>",
    );
    expect(html).toContain("<li>record x: unknown field ignored</li>");
    expect(html).toContain("Alle neuen auswählen");
  });

  it("disables the import when nothing would be written", () => {
    const p = divergedPreview();
    let s = openScreen(p);
    for (const g of [p.members, p.songs, p.sets, p.shows]) {
      s = { ...s, choices: setGroupNew(s.choices, g, false) };
    }
    const html = render(s);
    expect(html).toContain("Nothing is selected, so the import would not change anything.");
    expect(html).toContain(
      '<button type="button" class="primary" disabled="">Import selected</button>',
    );
  });

  it("has a 'nothing to import' state with a close button", () => {
    const html = render(openScreen(nothingPreview()), "fr");
    expect(html).toContain("Rien à importer");
    expect(html).toContain(
      "Votre bibliothèque contient déjà tout ce qui se trouve dans ce dossier.",
    );
    expect(html).toContain('<button type="button" class="primary">Fermer</button>');
    expect(html).not.toContain("Importer la sélection");
  });

  it("shows a stale preview error with a re-preview action, and the busy states", () => {
    const s = screenFailed(
      openScreen(divergedPreview()),
      { code: "stale_preview", message: "import refused: changed since the preview" },
      "en",
    );
    const html = render(s);
    expect(html).toContain(
      "The library or the band folder changed after the preview. Nothing was imported.",
    );
    expect(html).toContain('<button type="button" class="primary">Check the folder again</button>');
    expect(html).toContain(
      '<button type="button" class="primary" disabled="">Import selected</button>',
    );

    const busy = render(screenBusy(openScreen(divergedPreview()), "import"), "it");
    expect(busy).toContain("Importazione della selezione…");
    expect(busy).toContain('<fieldset class="item-resolution" disabled="">');
    expect(render(screenBusy(s, "refresh"), "es")).toContain("Comprobando la carpeta de nuevo…");
  });

  it("lists the pages that do not fit the stage with a note (M3.3c)", () => {
    const html = render(openScreen({ ...divergedPreview(), unfitPages: [unfitPage(2)] }));
    expect(html).toContain("Pages that don&#x27;t fit the stage: 1");
    expect(html).toContain("“Amber Lights” – “Standard”, page 2: Line 3 is 37 px too wide.");
    expect(render(openScreen(divergedPreview()))).not.toContain("don&#x27;t fit the stage");
    for (const l of LOCALES) {
      const text = render(openScreen({ ...divergedPreview(), unfitPages: [unfitPage(2)] }), l);
      expect(text, l).not.toMatch(/\bunfit\.\w+|\{\w+\}/);
    }
  });

  it("renders in every UI language without leaking message keys", () => {
    for (const locale of LOCALES) {
      const html = render(openScreen(divergedPreview()), locale);
      expect(html, locale).not.toMatch(
        /(preview|status|resolution|field|child|plan|part|group)\.[a-z]/,
      );
    }
  });
});
