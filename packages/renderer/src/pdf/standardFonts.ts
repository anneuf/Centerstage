// Standard font substitutes for pdf.js (M2.9c, owner decision 2026-12-01).
//
// A PDF that uses one of the 14 standard fonts without embedding it (Helvetica, Times, Courier,
// …; also Arial and other names pdf.js maps to them) is drawn with font files from
// `standard_fonts/`. pdfjs-dist ships Foxit fonts (BSD-3-Clause) for Times/Courier/Symbol/
// Dingbats and Liberation Sans (GPL-2.0 with font exception) for Helvetica. Liberation Sans is not
// shipped; Helvetica is drawn with **Arimo** instead (SIL OFL-1.1, the stage font, metric-
// compatible with Arial/Helvetica): the build plugin (`@cs/renderer/vite-plugin`) emits the
// Fontsource latin subset of Arimo as TrueType under the names below, and `StageBinaryDataFactory`
// redirects pdf.js's requests for the Liberation file names to them.
//
// pdf.js's worker asks the main thread for these files (`useWorkerFetch: false`) through the
// `BinaryDataFactory` API option; cMaps and wasm decoders go through the same path unchanged.

/** pdf.js standard font file name → the file we ship instead. Keep in sync with the build plugin. */
export const STANDARD_FONT_SUBSTITUTES: Readonly<Record<string, string>> = Object.freeze({
  "LiberationSans-Regular.ttf": "Arimo-Regular.ttf",
  "LiberationSans-Bold.ttf": "Arimo-Bold.ttf",
  "LiberationSans-Italic.ttf": "Arimo-Italic.ttf",
  "LiberationSans-BoldItalic.ttf": "Arimo-BoldItalic.ttf",
});

/** The file actually fetched for a pdf.js standard font file name. */
export function standardFontFile(filename: string): string {
  return STANDARD_FONT_SUBSTITUTES[filename] ?? filename;
}

type BinaryKind = "cMapUrl" | "standardFontDataUrl" | "wasmUrl";

export interface BinaryDataUrls {
  cMapUrl?: string | null;
  standardFontDataUrl?: string | null;
  wasmUrl?: string | null;
}

/** The shape pdf.js expects of its `BinaryDataFactory` option (a class). */
export type BinaryDataFactoryClass = new (urls: BinaryDataUrls) => {
  fetch(request: { kind: BinaryKind; filename: string }): Promise<Uint8Array>;
};

/**
 * A pdf.js `BinaryDataFactory` class (constructed by pdf.js with the data URLs) that fetches the
 * data files from the main thread and applies `STANDARD_FONT_SUBSTITUTES`. `fetchImpl` is
 * injectable for tests.
 */
export function binaryDataFactory(
  fetchImpl: () => typeof fetch = () => fetch,
): BinaryDataFactoryClass {
  return class StageBinaryDataFactory {
    readonly #urls: BinaryDataUrls;
    constructor(urls: BinaryDataUrls) {
      this.#urls = urls;
    }
    async fetch({ kind, filename }: { kind: BinaryKind; filename: string }): Promise<Uint8Array> {
      const base = this.#urls[kind];
      if (!base) throw new Error(`pdf.js data URL "${kind}" not configured`);
      const name = kind === "standardFontDataUrl" ? standardFontFile(filename) : filename;
      const url = `${base}${name}`;
      const res = await fetchImpl()(url);
      if (!res.ok)
        throw new Error(`Unable to load pdf.js data at ${url}: HTTP ${res.status.toString()}`);
      return new Uint8Array(await res.arrayBuffer());
    }
  };
}

export const StageBinaryDataFactory: BinaryDataFactoryClass = binaryDataFactory();
