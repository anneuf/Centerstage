// WOFF 1.0 → plain sfnt (TrueType/OpenType) conversion, used by the pdf.js data of
// @cs/renderer/vite-plugin (M2.9c): pdf.js only parses TrueType/OpenType/Type 1 for its standard
// font substitutes, while @fontsource/arimo ships WOFF/WOFF2. WOFF 1.0 is the sfnt tables, each
// zlib-compressed, so the conversion is lossless and deterministic: decompress every table, write
// them back in tag order (4-byte aligned) with fresh checksums and a recomputed
// head.checkSumAdjustment. No glyph, metric or name data is changed.
import { inflateSync } from "node:zlib";
import { Buffer } from "node:buffer";

/** Sum of a buffer's big-endian uint32 words (zero-padded), modulo 2^32 (OpenType checksum). */
export function sfntChecksum(buf) {
  let sum = 0;
  const padded = buf.length % 4 ? Buffer.concat([buf, Buffer.alloc(4 - (buf.length % 4))]) : buf;
  for (let i = 0; i < padded.length; i += 4) sum = (sum + padded.readUInt32BE(i)) >>> 0;
  return sum;
}

/** WOFF 1.0 bytes → `{ flavor, tables: [{ tag, data }] }` (tables decompressed, in file order). */
export function readWoff(woff) {
  const b = Buffer.from(woff);
  if (b.toString("latin1", 0, 4) !== "wOFF") throw new Error("not a WOFF 1.0 file");
  const flavor = b.readUInt32BE(4);
  const numTables = b.readUInt16BE(12);
  const tables = [];
  for (let i = 0; i < numTables; i++) {
    const e = 44 + i * 20;
    const tag = b.toString("latin1", e, e + 4);
    const offset = b.readUInt32BE(e + 4);
    const compLength = b.readUInt32BE(e + 8);
    const origLength = b.readUInt32BE(e + 12);
    const raw = b.subarray(offset, offset + compLength);
    const data = compLength < origLength ? inflateSync(raw) : Buffer.from(raw);
    if (data.length !== origLength) throw new Error(`WOFF table ${tag}: length mismatch`);
    tables.push({ tag, data });
  }
  return { flavor, tables };
}

/** WOFF 1.0 bytes → sfnt bytes (Buffer). */
export function woffToSfnt(woff) {
  const { flavor, tables } = readWoff(woff);
  const sorted = [...tables].sort((a, b) => (a.tag < b.tag ? -1 : a.tag > b.tag ? 1 : 0));
  const n = sorted.length;
  const pow2 = 2 ** Math.floor(Math.log2(n));
  const header = Buffer.alloc(12 + 16 * n);
  header.writeUInt32BE(flavor, 0);
  header.writeUInt16BE(n, 4);
  header.writeUInt16BE(pow2 * 16, 6);
  header.writeUInt16BE(Math.log2(pow2), 8);
  header.writeUInt16BE(n * 16 - pow2 * 16, 10);

  const chunks = [header];
  let offset = header.length;
  let headOffset = -1;
  sorted.forEach(({ tag, data }, i) => {
    const table = Buffer.from(data);
    if (tag === "head") {
      table.writeUInt32BE(0, 8); // checkSumAdjustment is computed over the whole file below
      headOffset = offset;
    }
    const r = 12 + i * 16;
    header.write(tag, r, 4, "latin1");
    header.writeUInt32BE(sfntChecksum(table), r + 4);
    header.writeUInt32BE(offset, r + 8);
    header.writeUInt32BE(table.length, r + 12);
    const pad = (4 - (table.length % 4)) % 4;
    chunks.push(table, Buffer.alloc(pad));
    offset += table.length + pad;
  });
  const out = Buffer.concat(chunks);
  if (headOffset >= 0) out.writeUInt32BE((0xb1b0afba - sfntChecksum(out)) >>> 0, headOffset + 8);
  return out;
}
