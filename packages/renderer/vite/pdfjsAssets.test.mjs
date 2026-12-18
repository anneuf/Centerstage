// The eval-free check and the shipped pdf.js data (M2.9b), the licence check (M2.9c: no
// Liberation Sans, nothing GPL, every data file on the allow-list) and the Arimo TrueType files.
// Also pins that the pdfjs-dist build the renderer bundles is eval-free (re-checked here when
// pdfjs-dist is upgraded).
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { Buffer } from "node:buffer";
import { describe, expect, it } from "vitest";
import {
  ARIMO_FILES,
  DATA_LICENCES,
  arimoRoot,
  findEval,
  gplMarker,
  licenceViolations,
  pdfjsAssets,
  pdfjsDataFiles,
  pdfjsRoot,
} from "./pdfjsAssets.mjs";
import { readWoff, sfntChecksum } from "./woffToSfnt.mjs";
import { STANDARD_FONT_SUBSTITUTES } from "../src/pdf/standardFonts.ts";

describe("findEval", () => {
  it("flags eval, Function and new Function calls", () => {
    expect(findEval("const x = eval('1');")).toHaveLength(1);
    expect(findEval("var g = Function('return this')();")).toHaveLength(1);
    expect(findEval("x = new Function('a', 'return a');")).toHaveLength(2);
    expect(findEval("x=(0,eval)('1')")).toHaveLength(1);
    expect(findEval("globalThis.eval(src)")).toHaveLength(1);
  });
  it("ignores look-alikes", () => {
    expect(findEval("new FunctionBasedShading(dict); isEvalSupported(x); evaluate(1);")).toEqual(
      [],
    );
    expect(findEval("const evaluate = (a) => a; evaluate(1); myFunction(2)")).toEqual([]);
  });
  it("pdfjs-dist main and worker builds are eval-free", () => {
    const root = pdfjsRoot();
    for (const f of ["build/pdf.mjs", "build/pdf.min.mjs", "build/pdf.worker.min.mjs"]) {
      expect(findEval(readFileSync(join(root, f), "utf8")), f).toEqual([]);
    }
  });
});

describe("pdfjsDataFiles", () => {
  const files = pdfjsDataFiles();
  const rel = files.map((f) => f.rel);

  it("ships standard fonts, cmaps, ICC profiles and decoders, but not the scripting engine", () => {
    expect(rel).toContain("standard_fonts/FoxitSerif.pfb");
    expect(rel).toContain("standard_fonts/FoxitFixed.pfb");
    expect(rel).toContain("wasm/jbig2.wasm");
    expect(rel).toContain("wasm/openjpeg.wasm");
    expect(rel).toContain("wasm/qcms_bg.wasm");
    expect(rel.some((r) => r.startsWith("cmaps/"))).toBe(true);
    expect(rel.some((r) => r.startsWith("iccs/"))).toBe(true);
    expect(rel.filter((r) => /quickjs/i.test(r))).toEqual([]);
    // licence texts travel with the data
    expect(rel).toContain("standard_fonts/LICENSE_FOXIT");
    expect(rel).toContain("standard_fonts/LICENSE_ARIMO");
    expect(rel).toContain("wasm/LICENSE_OPENJPEG");
  });

  it("does not ship Liberation Sans (GPL-2.0 with font exception, owner decision 2026-12-01)", () => {
    // pdfjs-dist itself still contains the files; they must be filtered out.
    expect(existsSync(join(pdfjsRoot(), "standard_fonts", "LiberationSans-Regular.ttf"))).toBe(
      true,
    );
    expect(rel.filter((r) => /liberation/i.test(r))).toEqual([]);
  });

  it("ships an Arimo TrueType file for every Liberation name pdf.js asks for", () => {
    const shipped = Object.keys(ARIMO_FILES).map((n) => `standard_fonts/${n}`);
    const redirected = Object.values(STANDARD_FONT_SUBSTITUTES).map((n) => `standard_fonts/${n}`);
    expect([...redirected].sort()).toEqual([...shipped].sort());
    for (const r of shipped) expect(rel).toContain(r);
    for (const name of [
      "LiberationSans-Regular.ttf",
      "LiberationSans-Bold.ttf",
      "LiberationSans-Italic.ttf",
      "LiberationSans-BoldItalic.ttf",
    ]) {
      expect(STANDARD_FONT_SUBSTITUTES[name], name).toMatch(/^Arimo-/);
    }
    const licence = files.find((f) => f.rel === "standard_fonts/LICENSE_ARIMO")?.source();
    expect(licence?.toString("utf8")).toContain("SIL OPEN FONT LICENSE Version 1.1");
  });

  it("every shipped file is on the licence allow-list and none looks GPL-licensed", () => {
    expect(licenceViolations(files)).toEqual([]);
    for (const l of DATA_LICENCES) expect(l.licence).not.toMatch(/GPL/i);
  });
});

describe("licence check", () => {
  it("rejects the pdfjs-dist Liberation files and any GPL licence text", () => {
    const root = pdfjsRoot();
    const liberation = ["LiberationSans-Regular.ttf", "LICENSE_LIBERATION"].map((n) => ({
      rel: `standard_fonts/${n}`,
      source: () => readFileSync(join(root, "standard_fonts", n)),
    }));
    // two files × (not on the allow-list, GPL marker)
    expect(licenceViolations(liberation)).toHaveLength(4);
    // content alone is enough: a renamed Liberation font or a GPL text is caught
    const renamed = readFileSync(join(root, "standard_fonts", "LiberationSans-Regular.ttf"));
    expect(gplMarker("standard_fonts/Arimo-Regular.ttf", renamed)).toMatch(/content.*liberation/i);
    const gplText = Buffer.from("  GNU GENERAL PUBLIC LICENSE\n  Version 2, June 1991\n");
    expect(gplMarker("cmaps/LICENSE", gplText)).toMatch(/^content/);
    expect(gplMarker("x/COPYING-LGPL", Buffer.alloc(0))).toMatch(/^file name/);
    // an unknown file (e.g. added by a pdfjs-dist upgrade) is not on the allow-list
    const unknown = [{ rel: "standard_fonts/NewFont.ttf", source: () => Buffer.alloc(4) }];
    expect(licenceViolations(unknown)).toEqual([
      "standard_fonts/NewFont.ttf: not in DATA_LICENCES",
    ]);
  });

  it("does not scan code or binary data for licence phrases", () => {
    // pdf.js's worker names the Liberation files; that is code, not a shipped font.
    const code = Buffer.from("t.Helvetica = 'LiberationSans-Regular.ttf'");
    expect(gplMarker("assets/pdf.worker.min-abc.mjs", code)).toBeNull();
    expect(
      gplMarker("pdfjs/wasm/jbig2.wasm", Buffer.from(" GNU General Public License ")),
    ).toBeNull();
    expect(gplMarker("pdfjs/standard_fonts/LICENSE_FOXIT", Buffer.from("BSD"))).toBeNull();
  });

  it("the plugin fails the build when a GPL-looking file is emitted", () => {
    const plugin = pdfjsAssets();
    const errors = [];
    const ctx = { error: (m) => errors.push(m) };
    plugin.writeBundle.call(
      ctx,
      {},
      {
        "pdfjs/standard_fonts/LiberationSans-Regular.ttf": {
          type: "asset",
          source: Buffer.alloc(4),
        },
        "assets/LICENSE.txt": { type: "asset", source: "GNU Lesser General Public License" },
        "assets/index.js": { type: "chunk", code: "console.log(1)" },
      },
    );
    expect(errors).toHaveLength(1);
    expect(errors[0]).toMatch(/GPL check failed/);
    expect(errors[0]).toContain("LiberationSans-Regular.ttf");
    expect(errors[0]).toContain("assets/LICENSE.txt");
    errors.length = 0;
    const ok = Object.fromEntries(
      pdfjsDataFiles().map((f) => [`pdfjs/${f.rel}`, { type: "asset", source: f.source() }]),
    );
    plugin.writeBundle.call(ctx, {}, ok);
    expect(errors).toEqual([]);
  });
});

describe("Arimo TrueType conversion (woffToSfnt)", () => {
  const files = pdfjsDataFiles();

  it("is a valid sfnt with the WOFF tables unchanged and correct checksums", () => {
    for (const [name, woffName] of Object.entries(ARIMO_FILES)) {
      const ttf = files.find((f) => f.rel === `standard_fonts/${name}`)?.source();
      if (!ttf) throw new Error(`${name} missing`);
      expect(ttf.readUInt32BE(0), name).toBe(0x00010000); // TrueType outlines
      const woff = readWoff(readFileSync(join(arimoRoot(), "files", woffName)));
      const n = ttf.readUInt16BE(4);
      expect(n).toBe(woff.tables.length);
      const tags = [];
      for (let i = 0; i < n; i++) {
        const r = 12 + i * 16;
        const tag = ttf.toString("latin1", r, r + 4);
        const offset = ttf.readUInt32BE(r + 8);
        const length = ttf.readUInt32BE(r + 12);
        tags.push(tag);
        expect(offset % 4, `${name} ${tag} aligned`).toBe(0);
        const data = Buffer.from(ttf.subarray(offset, offset + length));
        const orig = Buffer.from(woff.tables.find((t) => t.tag === tag)?.data ?? []);
        if (tag === "head") {
          // checkSumAdjustment is recomputed for the new file; everything else is unchanged
          data.writeUInt32BE(0, 8);
          orig.writeUInt32BE(0, 8);
        }
        expect(data.equals(orig), `${name} ${tag}`).toBe(true);
        expect(ttf.readUInt32BE(r + 4), `${name} ${tag} checksum`).toBe(sfntChecksum(data));
      }
      expect(tags).toEqual([...tags].sort());
      expect(sfntChecksum(ttf), name).toBe(0xb1b0afba); // the head checkSumAdjustment rule
      expect(gplMarker(`standard_fonts/${name}`, ttf)).toBeNull();
    }
  });

  it("is deterministic", () => {
    const again = pdfjsDataFiles();
    for (const name of Object.keys(ARIMO_FILES)) {
      const rel = `standard_fonts/${name}`;
      const a = files.find((f) => f.rel === rel)?.source();
      const b = again.find((f) => f.rel === rel)?.source();
      expect(a && b && a.equals(b), name).toBe(true);
    }
  });
});
