import { describe, expect, it } from "vitest";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import type { Line, PageDocument } from "@cs/contracts";
import { csSchema } from "./extensions.js";
import {
  canonicalLine,
  canonicalPage,
  docToLines,
  emittedLines,
  linesToDoc,
  pageLyrics,
  stableJson,
  withPageLyrics,
} from "./model.js";
import { lineProblems } from "./validate.js";
import { SAMPLES } from "./testing/samples.js";

const schema = csSchema();
const roundTrip = (lines: readonly Line[]) => docToLines(linesToDoc(schema, lines));
const span = (text: string, voice: string | null = null, bold = false) => ({ text, voice, bold });

describe("round trip cs.page lines -> ProseMirror -> cs.page lines", () => {
  for (const [name, lines] of Object.entries(SAMPLES)) {
    it(`${name}: valid and byte-identical`, () => {
      expect(lineProblems(lines)).toEqual([]);
      expect(JSON.stringify(roundTrip(lines))).toBe(JSON.stringify(lines));
    });
  }

  it("repository fixtures (tests/fixtures, synthetic): identical after canonicalization", () => {
    const root = resolve(import.meta.dirname, "../../../tests/fixtures/repos");
    const files: string[] = [];
    const walk = (d: string) => {
      for (const f of readdirSync(d)) {
        const p = join(d, f);
        if (statSync(p).isDirectory()) walk(p);
        else if (p.includes("pages") && p.endsWith(".json")) files.push(p);
      }
    };
    walk(root);
    let lines = 0;
    for (const f of files) {
      const page = JSON.parse(readFileSync(f, "utf8")) as { document: PageDocument };
      const groups: Line[][] = page.document.blocks.flatMap((b) =>
        b.type === "lyrics"
          ? [b.lines]
          : b.elements.flatMap((e) => (e.kind.type === "text_box" ? [e.kind.lines] : [])),
      );
      for (const g of groups) {
        if (g.length === 0) continue;
        lines += g.length;
        // Byte-identical (key order too) to the canonical form of the stored lines.
        expect(JSON.stringify(roundTrip(g))).toBe(JSON.stringify(g.map(canonicalLine)));
      }
    }
    expect(files.length).toBeGreaterThan(100);
    expect(lines).toBeGreaterThan(1000);
  });
});

describe("canonical span form (cs-domain Line::canonicalize)", () => {
  it("merges adjacent same-style spans, drops empty spans, keeps chords", () => {
    const l: Line = {
      spans: [
        span("Hel"),
        span(""),
        span("lo"),
        span(" you", "voice-2"),
        span("!", "voice-2", true),
      ],
      chords: [{ at: 3, symbol: "C" }],
    };
    expect(canonicalLine(l)).toEqual({
      spans: [span("Hello"), span(" you", "voice-2"), span("!", "voice-2", true)],
      chords: [{ at: 3, symbol: "C" }],
    });
    expect(canonicalLine(canonicalLine(l))).toEqual(canonicalLine(l));
  });

  it("an empty line has zero spans; a missing voice becomes null", () => {
    expect(canonicalLine({ spans: [span("")], chords: [] })).toEqual({ spans: [], chords: [] });
    expect(canonicalLine({ spans: [{ text: "a", bold: false }], chords: [] }).spans).toEqual([
      span("a"),
    ]);
  });

  it("canonicalPage covers lyrics blocks and text boxes and never adds or removes lines", () => {
    const doc: PageDocument = {
      schema: "cs.page/1",
      blocks: [
        { type: "lyrics", lines: [] },
        {
          type: "canvas",
          elements: [
            {
              x: 0,
              y: 0,
              w: 10,
              h: 10,
              z: 0,
              kind: { type: "text_box", lines: [{ spans: [span("a"), span("b")], chords: [] }] },
            },
          ],
        },
      ],
    };
    const out = canonicalPage(doc);
    expect(out.blocks[0]).toEqual({ type: "lyrics", lines: [] });
    const box = out.blocks[1];
    expect(box?.type === "canvas" && box.elements[0]?.kind).toEqual({
      type: "text_box",
      lines: [{ spans: [span("ab")], chords: [] }],
    });
  });
});

describe("page <-> editor lines", () => {
  const box = {
    type: "canvas" as const,
    elements: [{ x: 0, y: 0, w: 1, h: 1, z: 0, kind: { type: "image" as const, asset: "a" } }],
  };
  it("pageLyrics stacks all lyrics blocks like StagePage; withPageLyrics merges them", () => {
    const a: Line = { spans: [span("a")], chords: [] };
    const b: Line = { spans: [span("b")], chords: [] };
    const doc: PageDocument = {
      schema: "cs.page/1",
      blocks: [box, { type: "lyrics", lines: [a] }, { type: "lyrics", lines: [b] }],
    };
    expect(pageLyrics(doc)).toEqual([a, b]);
    expect(withPageLyrics(doc, [b])).toEqual({
      schema: "cs.page/1",
      blocks: [box, { type: "lyrics", lines: [b] }],
    });
    expect(withPageLyrics({ schema: "cs.page/1", blocks: [box] }, [a]).blocks).toEqual([
      box,
      { type: "lyrics", lines: [a] },
    ]);
  });

  it("an empty block opens as one empty line and is emitted as zero lines again", () => {
    const lines = roundTrip([]);
    expect(lines).toEqual([{ spans: [], chords: [] }]);
    expect(emittedLines(lines, true)).toEqual([]);
    // ... but a page that had one empty line keeps it (canonicalization never removes lines)
    expect(emittedLines(lines, false)).toEqual([{ spans: [], chords: [] }]);
    expect(emittedLines([{ spans: [], chords: [{ at: 0, symbol: "C" }] }], true)).toHaveLength(1);
  });

  it("two chords on one offset are both kept (owner decision)", () => {
    const l: Line = {
      spans: [span("ab")],
      chords: [
        { at: 1, symbol: "C" },
        { at: 1, symbol: "D" },
      ],
    };
    expect(roundTrip([l])).toEqual([l]);
    expect(lineProblems([l]).map((p) => p.kind)).toEqual(["duplicate_chord"]);
  });

  it("stableJson ignores key order", () => {
    expect(stableJson({ b: 1, a: [{ d: 1, c: 2 }] })).toBe(
      stableJson({ a: [{ c: 2, d: 1 }], b: 1 }),
    );
  });
});
