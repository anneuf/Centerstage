/// <reference types="node" />
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { describe, expect, it } from "vitest";
import { DEMO_PDF_HASH, DEMO_PDF_PAGES, DEMO_STATES, demoSnapshot } from "./demoShow.js";

describe("demo PDF asset", () => {
  it("the committed demo chart is the file the demo show references (content hash)", () => {
    const bytes = readFileSync(new URL("./demo-chart.pdf", import.meta.url));
    expect(createHash("sha256").update(bytes).digest("hex")).toBe(DEMO_PDF_HASH);
    expect(bytes.subarray(0, 5).toString("latin1")).toBe("%PDF-");
    // 3 pages (pdf-lib writes one /Type /Page object per page)
    expect(bytes.toString("latin1").match(/\/Type \/Page\b/g)).toHaveLength(DEMO_PDF_PAGES);
  });

  it("PDF demo states point at pdf_view pages", () => {
    const pdfPages = demoSnapshot.pages.filter((p) =>
      p.document.blocks.some(
        (b) => b.type === "canvas" && b.elements.some((e) => e.kind.type === "pdf_view"),
      ),
    );
    expect(pdfPages).toHaveLength(4);
    for (const p of pdfPages) expect(p.layout).toBe("canvas");
    expect(Object.keys(DEMO_STATES)).toEqual(
      expect.arrayContaining(["pdf-page", "pdf-width", "pdf-mixed", "pdf-error"]),
    );
  });
});
