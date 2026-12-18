// Generates crates/cs-domain/src/metrics/arimo_data.rs: horizontal advances of the bundled stage
// font Arimo (regular 400, bold 700) for every code point the renderer's @font-face rules map, plus
// the vertical metrics. The Rust fit check (cs-domain `ArimoMetrics`) uses it so that a page that
// passes `check_fit` renders inside the frame (M2.4b).
//
// Source: the Fontsource WOFF 1.0 files (zlib) of @fontsource/arimo. Fontsource splits the font
// into subsets, each declared with a `unicode-range` (unicode.json = the ranges in 400.css /
// 700.css); a code point counts as mapped only if a subset's range contains it AND that subset's
// cmap maps it to a real glyph - exactly what the browser can render with Arimo (control
// characters excluded). Advances of the
// same code point must agree across subsets (checked).
//
// Usage: node packages/renderer/scripts/gen-metrics.mjs           write the Rust module
//        node packages/renderer/scripts/gen-metrics.mjs --check   exit 1 if the committed file differs
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { inflateSync } from "node:zlib";
import { Buffer } from "node:buffer";
import process from "node:process";
import console from "node:console";

const pkg = join(dirname(fileURLToPath(import.meta.url)), "..");
const repo = join(pkg, "..", "..");
const fontsource = join(repo, "node_modules", "@fontsource", "arimo");
const target = join(repo, "crates", "cs-domain", "src", "metrics", "arimo_data.rs");
const WEIGHTS = [
  ["REGULAR", 400],
  ["BOLD", 700],
];

/** WOFF 1.0 → { tag: Buffer } (decompressed tables). */
function readWoff(path) {
  const b = readFileSync(path);
  if (b.toString("latin1", 0, 4) !== "wOFF") throw new Error(`${path}: not WOFF 1.0`);
  const numTables = b.readUInt16BE(12);
  const tables = {};
  for (let i = 0; i < numTables; i++) {
    const e = 44 + i * 20;
    const tag = b.toString("latin1", e, e + 4);
    const offset = b.readUInt32BE(e + 4);
    const compLength = b.readUInt32BE(e + 8);
    const origLength = b.readUInt32BE(e + 12);
    const raw = b.subarray(offset, offset + compLength);
    tables[tag] = compLength < origLength ? inflateSync(raw) : raw;
    if (tables[tag].length !== origLength) throw new Error(`${path}: ${tag} length mismatch`);
  }
  return tables;
}

/** cmap → Map(code point → glyph id), from the best Unicode subtable (format 12, else 4). */
function parseCmap(t) {
  const n = t.readUInt16BE(2);
  const subtables = [];
  for (let i = 0; i < n; i++) {
    const platform = t.readUInt16BE(4 + i * 8);
    const encoding = t.readUInt16BE(6 + i * 8);
    const offset = t.readUInt32BE(8 + i * 8);
    const format = t.readUInt16BE(offset);
    const unicode = platform === 0 || (platform === 3 && (encoding === 1 || encoding === 10));
    if (unicode && (format === 4 || format === 12)) subtables.push({ format, offset });
  }
  const best = subtables.find((s) => s.format === 12) ?? subtables.find((s) => s.format === 4);
  if (!best) throw new Error("no Unicode cmap subtable (format 4/12)");
  const map = new Map();
  const o = best.offset;
  if (best.format === 12) {
    const groups = t.readUInt32BE(o + 12);
    for (let g = 0; g < groups; g++) {
      const start = t.readUInt32BE(o + 16 + g * 12);
      const end = t.readUInt32BE(o + 20 + g * 12);
      const glyph = t.readUInt32BE(o + 24 + g * 12);
      for (let cp = start; cp <= end; cp++) map.set(cp, glyph + cp - start);
    }
  } else {
    const segX2 = t.readUInt16BE(o + 6);
    const ends = o + 14;
    const starts = ends + segX2 + 2;
    const deltas = starts + segX2;
    const ranges = deltas + segX2;
    for (let s = 0; s < segX2 / 2; s++) {
      const end = t.readUInt16BE(ends + s * 2);
      const start = t.readUInt16BE(starts + s * 2);
      const delta = t.readInt16BE(deltas + s * 2);
      const rangeOffset = t.readUInt16BE(ranges + s * 2);
      for (let cp = start; cp <= end && cp !== 0xffff; cp++) {
        let glyph;
        if (rangeOffset === 0) {
          glyph = (cp + delta) & 0xffff;
        } else {
          const at = ranges + s * 2 + rangeOffset + (cp - start) * 2;
          glyph = t.readUInt16BE(at);
          if (glyph !== 0) glyph = (glyph + delta) & 0xffff;
        }
        map.set(cp, glyph);
      }
    }
  }
  return map;
}

/** Name record `id` (Windows Unicode, else Mac Roman). */
function nameString(t, id) {
  const count = t.readUInt16BE(2);
  const storage = t.readUInt16BE(4);
  for (let i = 0; i < count; i++) {
    const r = 6 + i * 12;
    if (t.readUInt16BE(r + 6) !== id) continue;
    const platform = t.readUInt16BE(r);
    const len = t.readUInt16BE(r + 8);
    const off = storage + t.readUInt16BE(r + 10);
    const raw = t.subarray(off, off + len);
    if (platform === 3) return Buffer.from(raw).swap16().toString("utf16le");
    if (platform === 1) return raw.toString("latin1");
  }
  return "?";
}

function parseFont(path) {
  const tb = readWoff(path);
  const unitsPerEm = tb.head.readUInt16BE(18);
  const hhea = {
    ascender: tb.hhea.readInt16BE(4),
    descender: tb.hhea.readInt16BE(6),
    lineGap: tb.hhea.readInt16BE(8),
  };
  const numberOfHMetrics = tb.hhea.readUInt16BE(34);
  const advance = (glyph) => tb.hmtx.readUInt16BE(Math.min(glyph, numberOfHMetrics - 1) * 4);
  return { unitsPerEm, hhea, advance, cmap: parseCmap(tb.cmap), version: nameString(tb.name, 5) };
}

/** "U+0100-02BA,U+0304" → [[0x100, 0x2ba], [0x304, 0x304]] */
function parseRanges(s) {
  return s.split(",").map((r) => {
    const [a, b] = r.trim().replace(/^U\+/i, "").split("-");
    return [parseInt(a, 16), parseInt(b ?? a, 16)];
  });
}

const fsPkg = JSON.parse(readFileSync(join(fontsource, "package.json"), "utf8"));
const subsets = Object.entries(JSON.parse(readFileSync(join(fontsource, "unicode.json"), "utf8")));
const versions = new Set();
let vertical;
let notdef;
const tables = {};
for (const [name, weight] of WEIGHTS) {
  const adv = new Map();
  for (const [subset, ranges] of subsets) {
    const file = `arimo-${subset}-${weight}-normal.woff`;
    const f = parseFont(join(fontsource, "files", file));
    versions.add(f.version);
    const v = JSON.stringify({ upm: f.unitsPerEm, ...f.hhea });
    if (vertical !== undefined && v !== vertical)
      throw new Error(`${file}: vertical metrics differ`);
    vertical = v;
    const nd = `${weight}:${f.advance(0)}`;
    if (notdef?.[weight] !== undefined && notdef[weight] !== f.advance(0)) {
      throw new Error(`${file}: .notdef advance differs (${nd})`);
    }
    notdef = { ...notdef, [weight]: f.advance(0) };
    for (const [lo, hi] of parseRanges(ranges)) {
      for (let cp = lo; cp <= hi; cp++) {
        // Control characters (C0, DEL, C1) are not drawn as glyphs by the browser (tab: tab stops;
        // LF / CR: line breaks under `white-space: pre`); they stay unmapped.
        if (cp < 0x20 || (cp >= 0x7f && cp <= 0x9f)) continue;
        const glyph = f.cmap.get(cp);
        if (!glyph) continue;
        const a = f.advance(glyph);
        if (adv.has(cp) && adv.get(cp) !== a) {
          throw new Error(`${file}: U+${cp.toString(16)} advance ${a} != ${adv.get(cp)}`);
        }
        adv.set(cp, a);
      }
    }
  }
  tables[name] = adv;
}
const vm = JSON.parse(vertical);

/** Sorted runs of consecutive code points: [first, length, index of first advance]. */
function runs(adv) {
  const cps = [...adv.keys()].sort((a, b) => a - b);
  const out = [];
  cps.forEach((cp, i) => {
    const last = out[out.length - 1];
    if (last && last[0] + last[1] === cp && last[1] < 0xffff) last[1]++;
    else out.push([cp, 1, i]);
  });
  return { cps, runs: out };
}

const hex = (n) => `0x${n.toString(16).toUpperCase().padStart(4, "0")}`;
function rows(items, perRow) {
  const lines = [];
  for (let i = 0; i < items.length; i += perRow) {
    lines.push(`    ${items.slice(i, i + perRow).join(", ")},`);
  }
  return lines.join("\n");
}

let rs = `// GENERATED by packages/renderer/scripts/gen-metrics.mjs - do not edit.
// Regenerate: node packages/renderer/scripts/gen-metrics.mjs (drift-checked by scripts/check.mjs).
//
// Font: Arimo ${[...versions].join(" / ")} (SIL OFL-1.1), @fontsource/arimo ${fsPkg.version},
// files node_modules/@fontsource/arimo/files/arimo-{${subsets.map(([s]) => s).join(",")}}-{400,700}-normal.woff.
// A code point is listed if a subset's unicode-range contains it and the subset maps it to a glyph
// (control characters excluded). .notdef advance (not used): ${notdef[400]} regular, ${notdef[700]} bold.

/// Design units per em (head.unitsPerEm).
pub(super) const UNITS_PER_EM: u16 = ${vm.upm};
/// hhea.ascender (font units, positive up).
pub(super) const ASCENDER: i16 = ${vm.ascender};
/// hhea.descender (font units, negative below the baseline).
pub(super) const DESCENDER: i16 = ${vm.descender};
/// hhea.lineGap (font units).
pub(super) const LINE_GAP: i16 = ${vm.lineGap};
`;
const sizes = [];
for (const [name] of WEIGHTS) {
  const adv = tables[name];
  const { cps, runs: r } = runs(adv);
  sizes.push(`${name.toLowerCase()} ${cps.length} code points in ${r.length} runs`);
  rs += `
/// ${name === "REGULAR" ? "Regular (400)" : "Bold (700)"}: runs of consecutive code points (first code point, length, index of its
/// advance in \`${name}_ADVANCES\`), sorted by code point.
pub(super) static ${name}_RUNS: [(u32, u16, u16); ${r.length}] = [
${rows(
  r.map(([cp, len, i]) => `(${hex(cp)}, ${len}, ${i})`),
  6,
)}
];

/// ${name === "REGULAR" ? "Regular" : "Bold"} advances in font units, in code point order.
pub(super) static ${name}_ADVANCES: [u16; ${cps.length}] = [
${rows(
  cps.map((cp) => String(adv.get(cp))),
  16,
)}
];
`;
}

if (process.argv.includes("--check")) {
  let committed = "";
  try {
    committed = readFileSync(target, "utf8").replace(/\r\n/g, "\n");
  } catch {
    // missing file = drift
  }
  if (committed !== rs) {
    console.error(
      `font metrics drift: ${target} differs from the generator output; run node packages/renderer/scripts/gen-metrics.mjs`,
    );
    process.exit(1);
  }
  console.log(`font metrics up to date (${sizes.join("; ")})`);
} else {
  writeFileSync(target, rs);
  console.log(`wrote ${target} (${sizes.join("; ")}; ${rs.length} bytes)`);
}
