// Proves that the generated contract types are importable and usable. `tsc -b` type-checks this
// file (it is in the package's `src`), so the `@ts-expect-error` lines are real type assertions:
// the build fails if an invalid document stops being a type error. Synthetic data only.
import { describe, expect, it } from "vitest";

import type { Block, ElementKind, Page, PersonalContent, Rotation, Song } from "./index.js";

const id = (n: number): string => `0193c3f0-0000-7000-8000-${n.toString(16).padStart(12, "0")}`;

const song: Song = {
  id: id(200),
  band_id: id(1),
  title: "Synthetic Song",
  artist: null,
  key: { tonic: "B", mode: "minor" },
  bpm: 92.25,
  time_signature: "7/8",
  tags: ["Rock"],
  default_arrangement_id: id(300),
  extra: { capo: "2" },
};

const page: Page = {
  id: id(401),
  band_id: id(1),
  arrangement_id: id(300),
  layout: "canvas",
  design: { width: 1500, height: 1080 },
  style: { background: "#000000", font_family: "Arimo", font_size_px: 42 },
  document: {
    schema: "cs.page/1",
    blocks: [
      {
        type: "canvas",
        elements: [
          {
            x: 0,
            y: 0,
            w: 100,
            h: 100,
            z: 0,
            kind: {
              type: "pdf_view",
              asset: "a".repeat(64),
              pdf_pages: [1, 2],
              rotation: 90,
              fit: "page",
              zoom_percent: 100,
            },
          },
        ],
      },
    ],
  },
};

const personal: PersonalContent = {
  id: id(900),
  band_id: id(1),
  member_id: id(101),
  arrangement_id: id(300),
  scope: { type: "page", page_id: id(401) },
  body: { type: "chordpro", content: "[C]la" },
};

/** Exhaustive switch over the internally tagged element union. */
function describeKind(kind: ElementKind): string {
  switch (kind.type) {
    case "text_box":
      return `text box with ${kind.lines.length.toString()} lines`;
    case "image":
      return `image ${kind.asset}`;
    case "pdf_view":
      return `PDF pages ${kind.pdf_pages.join(",")} rotated ${kind.rotation.toString()}`;
  }
}

describe("generated contract types", () => {
  it("describe synthetic records", () => {
    expect(song.key?.tonic).toBe("B");
    expect(personal.scope.type).toBe("page");
    const block: Block | undefined = page.document.blocks[0];
    expect(block?.type).toBe("canvas");
    const element = block?.type === "canvas" ? block.elements[0] : undefined;
    expect(element && describeKind(element.kind)).toBe("PDF pages 1,2 rotated 90");
  });

  it("reject invalid documents at compile time", () => {
    // @ts-expect-error 45 is not a Rotation (0, 90, 180, 270).
    const rotation: Rotation = 45;
    // @ts-expect-error unknown block type.
    const block: Block = { type: "video", lines: [] };
    // @ts-expect-error title is required.
    const untitled: Song = { ...song, title: undefined };
    expect([rotation, block.type, untitled.id]).toHaveLength(3);
  });
});
