import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { AppInfo, SongRow } from "./ipc.js";
import { Frame, LibraryView, SettingsView, type LibraryViewProps } from "./views.js";
import { LOCALES } from "./i18n.js";

const noop = () => undefined;
const info: AppInfo = {
  version: "0.0.0",
  dataDir: "C:\\Users\\test\\AppData\\Roaming\\de.centerstage.desktop",
  libraryError: null,
  debugBuild: true,
};
const songs: SongRow[] = [
  {
    id: "1",
    title: "Amber Lights",
    artist: "The Synthetics",
    key: "Em",
    bpm: "128",
    arrangements: 1,
  },
  { id: "2", title: "Blue Hour", artist: null, key: null, bpm: "92.5", arrangements: 2 },
];
const base: LibraryViewProps = {
  locale: "en",
  info,
  bands: [{ id: "b", name: "Synthetic Band", keyNotation: "english" }],
  summary: { songs: 2, arrangements: 3, pages: 9, sets: 1, shows: 1, assets: 0 },
  songs,
  query: "",
  onQuery: noop,
  importing: false,
  onImport: noop,
  error: null,
};

describe("library view", () => {
  it("shows the empty state with an import call to action when there is no band", () => {
    const html = renderToStaticMarkup(<LibraryView {...base} bands={[]} />);
    expect(html).toContain("No band data yet");
    expect(html).toContain(
      '<button type="button" class="primary large">Import band data…</button>',
    );
  });

  it("shows summary, search and song table", () => {
    const html = renderToStaticMarkup(<LibraryView {...base} />);
    expect(html).toContain("<dt>Pages</dt><dd>9</dd>");
    expect(html).toContain('<label for="song-search">Search songs</label>');
    expect(html).toContain("2 of 2 songs");
    expect(html).toContain('<th scope="row">Amber Lights</th>');
  });

  it("filters the table by the query and says when nothing matches", () => {
    let html = renderToStaticMarkup(<LibraryView {...base} query="blue" />);
    expect(html).toContain("1 of 2 songs");
    expect(html).not.toContain("Amber Lights");
    html = renderToStaticMarkup(<LibraryView {...base} locale="de" query="xyz" />);
    expect(html).toContain("Kein Song passt zu „xyz“.");
  });

  it("explains an unopenable library instead of offering an import", () => {
    const html = renderToStaticMarkup(
      <LibraryView {...base} info={{ ...info, libraryError: "zero-length file" }} />,
    );
    expect(html).toContain("could not be opened");
    expect(html).toContain("Details: zero-length file");
    expect(html).not.toContain("Import band data");
  });
});

describe("frame", () => {
  it("has labelled navigation with the current page marked, band switcher and import", () => {
    const html = renderToStaticMarkup(
      <Frame
        locale="de"
        view="library"
        onView={noop}
        bands={[{ id: "b", name: "Synthetic Band", keyNotation: "english" }]}
        bandId="b"
        onBand={noop}
        importing={false}
        onImport={noop}
        notice={null}
      >
        <p>x</p>
      </Frame>,
    );
    expect(html).toContain('<nav aria-label="Hauptnavigation"');
    expect(html).toContain('aria-current="page">Bibliothek</button>');
    expect(html).toContain(">Sets &amp; Shows</button>");
    expect(html).toContain(">Einstellungen</button>");
    expect(html).toContain('<option value="b" selected="">Synthetic Band</option>');
    expect(html).toContain("Banddaten importieren…");
    expect(html).toContain('role="status" aria-live="polite"');
    expect(html).not.toContain("topbar-teleprompter");
  });

  it("offers the teleprompter window for the selected band (M3.7c)", () => {
    const frame = (locked: boolean) =>
      renderToStaticMarkup(
        <Frame
          locale="en"
          view="library"
          onView={noop}
          bands={[{ id: "b", name: "Synthetic Band", keyNotation: "english" }]}
          bandId="b"
          onBand={noop}
          importing={false}
          onImport={noop}
          onTeleprompter={noop}
          locked={locked}
          notice={null}
        >
          <p>x</p>
        </Frame>,
      );
    expect(frame(false)).toContain(
      'class="topbar-teleprompter" aria-label="Open the teleprompter window of this band" title="Open the teleprompter window of this band">Teleprompter</button>',
    );
    expect(frame(true)).toMatch(/class="topbar-teleprompter"[^>]*disabled=""/);
  });
});

const settings = {
  info,
  onLocale: noop,
  keyNotation: "english" as const,
  onKeyNotation: noop,
};

describe("settings", () => {
  it("offers the key notation next to the language", () => {
    const de = renderToStaticMarkup(<SettingsView {...settings} locale="de" />);
    expect(de).toContain('<label for="keyNotation">Tonart-Schreibweise</label>');
    expect(de).toContain('<option value="english" selected="">International (B, Bb)</option>');
    expect(de).toContain('aria-describedby="keyNotation-hint"');
    const german = renderToStaticMarkup(
      <SettingsView {...settings} locale="en" keyNotation="german" />,
    );
    expect(german).toContain('<option value="german" selected="">German (H, B)</option>');
  });

  it("follows the band by default and names the band's notation (ADR-0018)", () => {
    const band = {
      band: { id: "b", name: "Synthetic Band", keyNotation: "german" as const },
      detail: null,
      busy: false,
      error: null,
      onKeyNotation: noop,
    };
    const html = renderToStaticMarkup(
      <SettingsView {...settings} locale="en" keyNotation="band" band={band} />,
    );
    expect(html).toContain(
      '<option value="band" selected="">Same as the band: German (H, B)</option>',
    );
    expect(html).toContain('<h2 id="settings-device">On this computer</h2>');
    expect(html).toContain('<h2 id="settings-band">Band settings: Synthetic Band</h2>');
    expect(html).toContain("Loading the band settings…");
    const de = renderToStaticMarkup(
      <SettingsView
        {...settings}
        locale="de"
        keyNotation="band"
        band={{ ...band, band: { ...band.band, keyNotation: "english" } }}
      />,
    );
    expect(de).toContain("Wie die Band: International (B, Bb)");
  });

  it("edits the band setting once loaded, disabled while saving", () => {
    const detail = {
      bandId: "b",
      revision: "r1",
      name: "Synthetic Band",
      locale: "de",
      keyNotation: "german" as const,
      voicePalette: [],
    };
    const band = {
      band: { id: "b", name: "Synthetic Band", keyNotation: "german" as const },
      detail,
      busy: false,
      error: null,
      onKeyNotation: noop,
    };
    const html = renderToStaticMarkup(<SettingsView {...settings} locale="en" band={band} />);
    expect(html).toContain('<label for="bandKeyNotation">Key notation of the band</label>');
    expect(html).toContain('aria-describedby="bandKeyNotation-hint"');
    expect(html).toMatch(
      /<select id="bandKeyNotation"[^>]*>.*<option value="german" selected="">German \(H, B\)<\/option>/,
    );
    expect(html).toContain("Used on the stage display");
    expect(html).not.toContain("Loading the band settings");
    const busy = renderToStaticMarkup(
      <SettingsView {...settings} locale="en" band={{ ...band, busy: true }} />,
    );
    expect(busy).toMatch(/<select id="bandKeyNotation" disabled=""/);
    expect(busy).toContain("Saving…");
    // Settings of another band (just switched) are not shown as this band's.
    const other = renderToStaticMarkup(
      <SettingsView
        {...settings}
        locale="en"
        band={{ ...band, band: { ...band.band, id: "c", name: "Other Band" } }}
      />,
    );
    expect(other).not.toContain('id="bandKeyNotation"');
    expect(other).toContain("Loading the band settings…");
  });

  it("lists the band's voices with colour and an editable name (M3.3g)", () => {
    const detail = {
      bandId: "b",
      revision: "r1",
      name: "Synthetic Band",
      locale: "de",
      keyNotation: "german" as const,
      voicePalette: [
        { id: "voice-1", name: "Synthetic Lead", color: "#FFFFFF" },
        { id: "voice-2", name: "Synthetic Alto", color: "#FFFF00" },
      ],
    };
    const band = {
      band: { id: "b", name: "Synthetic Band", keyNotation: "german" as const },
      detail,
      busy: false,
      error: null,
      onKeyNotation: noop,
      onRenameVoice: () => Promise.resolve({ ok: true as const }),
    };
    const html = renderToStaticMarkup(<SettingsView {...settings} locale="en" band={band} />);
    expect(html).toContain("<legend>Voices</legend>");
    expect(html).toContain('<label for="voice-name-voice-2">Voice 2</label>');
    expect(html).toMatch(/<input id="voice-name-voice-2" type="text"[^>]*value="Synthetic Alto"/);
    expect(html).toContain('aria-describedby="voice-name-voice-2-color"');
    expect(html).toContain("Colour #FFFF00");
    expect(html).toContain('class="voice-swatch" style="background:#FFFF00" aria-hidden="true"');
    expect(html).not.toMatch(/voice-name-voice-1"[^>]*readonly/i);
    // Without a rename handler the names are read-only; without voices there is no list.
    const ro = renderToStaticMarkup(
      <SettingsView {...settings} locale="en" band={{ ...band, onRenameVoice: undefined }} />,
    );
    expect(ro).toMatch(/<input id="voice-name-voice-1"[^>]*readOnly=""/i);
    const none = renderToStaticMarkup(
      <SettingsView
        {...settings}
        locale="en"
        band={{ ...band, detail: { ...detail, voicePalette: [] } }}
      />,
    );
    expect(none).not.toContain("voice-list");
    for (const l of LOCALES) {
      const text = renderToStaticMarkup(<SettingsView {...settings} locale={l} band={band} />);
      expect(text, l).not.toMatch(/settings\.voice|\{(n|color)\}/);
    }
  });

  it("explains the band settings without a band and shows a load error", () => {
    const none = renderToStaticMarkup(
      <SettingsView
        {...settings}
        locale="en"
        band={{ band: null, detail: null, busy: false, error: null, onKeyNotation: noop }}
      />,
    );
    expect(none).toContain('<h2 id="settings-band">Band settings</h2>');
    expect(none).toContain("Import a band to see its settings.");
    const failed = renderToStaticMarkup(
      <SettingsView
        {...settings}
        locale="en"
        band={{
          band: { id: "b", name: "Synthetic Band", keyNotation: "english" },
          detail: null,
          busy: false,
          error: { kind: "error", lines: ["Could not load"] },
          onKeyNotation: noop,
        }}
      />,
    );
    expect(failed).toContain("Could not load");
    expect(failed).not.toContain("Loading the band settings");
    // Without a library (band undefined) there is no band section.
    const closed = renderToStaticMarkup(<SettingsView {...settings} locale="en" />);
    expect(closed).not.toContain("settings-band");
  });

  it("shows the language choice and the data folder", () => {
    const html = renderToStaticMarkup(<SettingsView {...settings} locale="en" />);
    expect(html).toContain('<label for="locale">Language</label>');
    expect(html).toContain("Deutsch");
    expect(html).toContain("de.centerstage.desktop");
    expect(html).toContain("(Development build)");
  });

  it("offers the five UI languages, each named in its own language", () => {
    const html = renderToStaticMarkup(<SettingsView {...settings} locale="fr" />);
    expect(html).toContain('<label for="locale">Langue</label>');
    for (const [code, name] of [
      ["en", "English"],
      ["de", "Deutsch"],
      ["fr", "Français"],
      ["it", "Italiano"],
      ["es", "Español"],
    ]) {
      expect(html).toContain(`value="${code}" lang="${code}"`);
      expect(html).toContain(`>${name}</option>`);
    }
    expect(html).toContain('<option value="fr" lang="fr" selected="">Français</option>');
  });
});

describe("key column notation (ADR-0018)", () => {
  it("shows stored English keys in the notation in effect", () => {
    const rows: SongRow[] = [
      { id: "1", title: "Natural", artist: null, key: "Bm", bpm: null, arrangements: 1 },
      { id: "2", title: "Flat", artist: null, key: "Bb", bpm: null, arrangements: 1 },
      { id: "3", title: "Other", artist: null, key: "F#", bpm: null, arrangements: 1 },
    ];
    const german = renderToStaticMarkup(
      <LibraryView {...base} songs={rows} keyNotation="german" />,
    );
    expect(german).toContain("<td>Hm</td>");
    expect(german).toContain("<td>B</td>");
    expect(german).toContain("<td>F#</td>");
    const english = renderToStaticMarkup(<LibraryView {...base} songs={rows} />);
    expect(english).toContain("<td>Bm</td>");
    expect(english).toContain("<td>Bb</td>");
  });
});

describe("library view in fr, it, es", () => {
  it("renders the summary and song table in each language", () => {
    for (const [locale, pages, count, bpm] of [
      ["fr", "<dt>Pages</dt><dd>9</dd>", "2 sur 2 morceaux", "92,5"],
      ["it", "<dt>Pagine</dt><dd>9</dd>", "2 di 2 brani", "92,5"],
      ["es", "<dt>Páginas</dt><dd>9</dd>", "2 de 2 canciones", "92,5"],
    ] as const) {
      const html = renderToStaticMarkup(<LibraryView {...base} locale={locale} />);
      expect(html, locale).toContain(pages);
      expect(html, locale).toContain(count);
      expect(html, locale).toContain(`<td class="num">${bpm}</td>`);
    }
  });
});
