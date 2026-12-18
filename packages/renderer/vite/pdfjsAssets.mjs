// Vite plugin for apps that show PDFs with @cs/renderer (M2.9b, M2.9c):
//
// 1. Serves (dev) and emits (build) the pdf.js data folders the renderer's pdfjsEngine expects
//    under `<base>/`: standard_fonts/ (glyphs for the 14 standard PDF fonts, so non-embedded
//    fonts look the same on every device), cmaps/ (CJK character maps), iccs/ (colour profiles),
//    wasm/ (JBIG2 / JPEG 2000 decoders for scanned charts, colour management). Everything is
//    local – offline-first, no CDN. Not shipped: quickjs-eval.* and its licences (PDF scripting
//    engine; the renderer never enables scripting) and Liberation Sans (GPL-2.0 with font
//    exception; owner decision 2026-12-01). Helvetica is drawn with Arimo instead (SIL OFL-1.1):
//    the Fontsource latin subset converted from WOFF to TrueType (pdf.js does not read WOFF), as
//    standard_fonts/Arimo-{Regular,Bold,Italic,BoldItalic}.ttf + LICENSE_ARIMO; the renderer's
//    StageBinaryDataFactory (src/pdf/standardFonts.ts) points pdf.js at them.
// 2. Licence check (M2.9c): every shipped data file must match an entry of DATA_LICENCES (all
//    permissive), and no emitted file may look GPL-licensed (`gplMarker`: file name or licence/
//    font text mentions Liberation or the GNU GPL/LGPL/AGPL). Checked when the plugin is created
//    (data files) and again over every file the build emits; a violation fails the build.
// 3. Eval-free check (ADR-0013): after a build, every emitted .js/.mjs file (app chunks, the
//    lazy pdf.js chunk, the pdf.js worker, the decoder fallbacks) is scanned for the identifier
//    `eval`, `Function(` and `new Function(`; a hit fails the build.
//
// Usage (vite.config.ts): `plugins: [pdfjsAssets()]`.
import { createRequire } from "node:module";
import { readFileSync, readdirSync } from "node:fs";
import { dirname, extname, join } from "node:path";
import { Buffer } from "node:buffer";
import { woffToSfnt } from "./woffToSfnt.mjs";

const require = createRequire(import.meta.url);
const DIRS = ["standard_fonts", "cmaps", "iccs", "wasm"];
/** pdfjs-dist data files never shipped: the scripting engine (+ its licences), Liberation Sans. */
const EXCLUDED = /quickjs|liberation/i;
const TYPES = {
  ".wasm": "application/wasm",
  ".js": "text/javascript; charset=utf-8",
  ".ttf": "font/ttf",
};

/**
 * Arimo files emitted for pdf.js (name → Fontsource WOFF 1.0 file). The names must equal the
 * values of STANDARD_FONT_SUBSTITUTES in src/pdf/standardFonts.ts (tested).
 */
export const ARIMO_FILES = {
  "Arimo-Regular.ttf": "arimo-latin-400-normal.woff",
  "Arimo-Bold.ttf": "arimo-latin-700-normal.woff",
  "Arimo-Italic.ttf": "arimo-latin-400-italic.woff",
  "Arimo-BoldItalic.ttf": "arimo-latin-700-italic.woff",
};

/**
 * Allow-list of shipped pdf.js data files (path below `<base>/`) with their licence (SPDX) and
 * the licence file shipped alongside. A file that matches no entry fails the build, so a
 * pdfjs-dist upgrade that adds data files is reviewed before it ships.
 */
export const DATA_LICENCES = [
  {
    match: /^standard_fonts\/(Foxit\w+\.pfb|LICENSE_FOXIT)$/,
    what: "Foxit standard fonts (PDFium): Times, Courier, Symbol, ZapfDingbats",
    licence: "BSD-3-Clause",
    licenceFile: "standard_fonts/LICENSE_FOXIT",
  },
  {
    match: /^standard_fonts\/(Arimo-(Regular|Bold|Italic|BoldItalic)\.ttf|LICENSE_ARIMO)$/,
    what: "Arimo latin subset (@fontsource/arimo) for Helvetica/Arial",
    licence: "OFL-1.1",
    licenceFile: "standard_fonts/LICENSE_ARIMO",
  },
  {
    match: /^cmaps\/([\w.-]+\.bcmap|LICENSE)$/,
    what: "Adobe CMaps (CJK character maps)",
    licence: "BSD-3-Clause",
    licenceFile: "cmaps/LICENSE",
  },
  {
    match: /^iccs\/([\w.-]+\.icc|LICENSE)$/,
    what: "CMYK ICC profile",
    licence: "CC0-1.0",
    licenceFile: "iccs/LICENSE",
  },
  {
    match: /^wasm\/(jbig2\.wasm|jbig2_nowasm_fallback\.js|LICENSE_JBIG2|LICENSE_PDFJS_JBIG2)$/,
    what: "JBIG2 decoder (PDFium code, pdf.js wrapper)",
    licence: "BSD-3-Clause AND Apache-2.0",
    licenceFile: "wasm/LICENSE_JBIG2, wasm/LICENSE_PDFJS_JBIG2",
  },
  {
    match:
      /^wasm\/(openjpeg\.wasm|openjpeg_nowasm_fallback\.js|LICENSE_OPENJPEG|LICENSE_PDFJS_OPENJPEG)$/,
    what: "JPEG 2000 decoder (OpenJPEG, pdf.js wrapper)",
    licence: "BSD-2-Clause",
    licenceFile: "wasm/LICENSE_OPENJPEG, wasm/LICENSE_PDFJS_OPENJPEG",
  },
  {
    match: /^wasm\/(qcms_bg\.wasm|LICENSE_QCMS|LICENSE_PDFJS_QCMS)$/,
    what: "qcms colour management",
    licence: "MIT",
    licenceFile: "wasm/LICENSE_QCMS, wasm/LICENSE_PDFJS_QCMS",
  },
];

/** GPL markers: in file names (also the bare "GPL"), and the longer phrases in file contents. */
const GPL_NAME_RE = /liberation|\b[AL]?GPL(-?v?[23])?\b|General.?Public.?Licen[cs]e/i;
const GPL_TEXT_RE = /liberation|GNU (Lesser |Library |Affero )?General Public Licen[cs]e/i;
/**
 * Extensions whose content is scanned: licence and text files (no extension, .txt, .md, …) and
 * uncompressed fonts (the `name` table carries copyright and licence strings). Compressed or
 * binary data (wasm, bcmap, icc, images, woff/woff2, pdf) and code (checked by name only: pdf.js
 * itself mentions the Liberation file names) are not scanned.
 */
const TEXT_SCAN_EXT = new Set([
  "",
  ".txt",
  ".md",
  ".html",
  ".css",
  ".json",
  ".ttf",
  ".otf",
  ".pfb",
]);

/**
 * GPL marker in a file's name or content (`null` = none). Content is read as Latin-1 with NUL
 * bytes removed, so UTF-16 strings in font `name` tables are found too.
 */
export function gplMarker(rel, source) {
  const inName = rel.split("/").pop()?.match(GPL_NAME_RE);
  if (inName) return `file name contains "${inName[0]}"`;
  if (!TEXT_SCAN_EXT.has(extname(rel).toLowerCase())) return null;
  const inText = Buffer.from(source).toString("latin1").replace(/\0/g, "").match(GPL_TEXT_RE);
  return inText ? `content contains "${inText[0]}"` : null;
}

/** Licence violations of `[{ rel, source() }]` data files (empty = everything may ship). */
export function licenceViolations(files) {
  const bad = [];
  for (const f of files) {
    if (!DATA_LICENCES.some((l) => l.match.test(f.rel))) bad.push(`${f.rel}: not in DATA_LICENCES`);
    const gpl = gplMarker(f.rel, f.source());
    if (gpl) bad.push(`${f.rel}: looks GPL-licensed (${gpl})`);
  }
  return bad;
}

/** Dynamic code patterns not allowed in shipped JavaScript. */
export const EVAL_PATTERNS = [
  // `eval` as an identifier anywhere (direct, indirect `(0, eval)(…)`, `globalThis.eval`)
  /(?:^|[^\w$])eval(?![\w$])/,
  /(?:^|[^\w$.])Function\s*\(/,
  /\bnew\s+Function\s*\(/,
];

/** Names of the patterns found in `code` (empty = eval-free). */
export function findEval(code) {
  return EVAL_PATTERNS.filter((re) => re.test(code)).map((re) => re.source);
}

/** Absolute path of the pdfjs-dist package used by @cs/renderer. */
export function pdfjsRoot() {
  return dirname(require.resolve("pdfjs-dist/package.json"));
}

/** Absolute path of the @fontsource/arimo package used by @cs/renderer. */
export function arimoRoot() {
  return dirname(require.resolve("@fontsource/arimo/LICENSE"));
}

/**
 * All shipped data files: `[{ rel: "standard_fonts/FoxitSerif.pfb", source: () => Buffer }]` –
 * the pdfjs-dist files without EXCLUDED, plus the generated Arimo TrueType files and their licence.
 */
export function pdfjsDataFiles(root = pdfjsRoot(), arimo = arimoRoot()) {
  const fromPdfjs = DIRS.flatMap((dir) =>
    readdirSync(join(root, dir), { withFileTypes: true })
      .filter((e) => e.isFile() && !EXCLUDED.test(e.name))
      .map((e) => {
        const abs = join(root, dir, e.name);
        return { rel: `${dir}/${e.name}`, source: () => readFileSync(abs) };
      }),
  );
  const fonts = Object.entries(ARIMO_FILES).map(([name, woff]) => {
    let ttf;
    return {
      rel: `standard_fonts/${name}`,
      source: () => (ttf ??= woffToSfnt(readFileSync(join(arimo, "files", woff)))),
    };
  });
  const licence = {
    rel: "standard_fonts/LICENSE_ARIMO",
    source: () => readFileSync(join(arimo, "LICENSE")),
  };
  return [...fromPdfjs, ...fonts, licence];
}

export function pdfjsAssets({ base = "pdfjs" } = {}) {
  const files = pdfjsDataFiles();
  const violations = licenceViolations(files);
  if (violations.length) {
    throw new Error(`pdf.js data licence check failed:\n${violations.join("\n")}`);
  }
  const byRel = new Map(files.map((f) => [f.rel, f]));
  return {
    name: "cs-pdfjs-assets",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const path = decodeURIComponent((req.url ?? "").split("?")[0] ?? "");
        const prefix = `/${base}/`;
        const f = path.startsWith(prefix) ? byRel.get(path.slice(prefix.length)) : undefined;
        if (!f) return next();
        res.setHeader("Content-Type", TYPES[extname(f.rel)] ?? "application/octet-stream");
        res.end(f.source());
      });
    },
    generateBundle() {
      for (const f of files) {
        this.emitFile({ type: "asset", fileName: `${base}/${f.rel}`, source: f.source() });
      }
    },
    writeBundle(_options, bundle) {
      const evalHits = [];
      const gplHits = [];
      for (const [name, item] of Object.entries(bundle)) {
        const bytes = item.type === "chunk" ? Buffer.from(item.code) : Buffer.from(item.source);
        // Every emitted file, not only the pdf.js data: nothing GPL-looking may end up in dist/.
        const marker = gplMarker(name, bytes);
        if (marker) gplHits.push(`${name}: ${marker}`);
        if (/\.m?js$/.test(name)) {
          const found = findEval(bytes.toString("utf8"));
          if (found.length) evalHits.push(`${name}: ${found.join(", ")}`);
        }
      }
      if (gplHits.length) {
        this.error(`GPL check failed (owner decision 2026-12-01):\n${gplHits.join("\n")}`);
      }
      if (evalHits.length) this.error(`eval-free check failed (ADR-0013):\n${evalHits.join("\n")}`);
    },
  };
}
