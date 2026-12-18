// Generates the synthetic demo PDF of the stage view (DEMO ONLY): 3 A4 pages with staff lines,
// note heads, a nonsense title and N red marker blocks on page N (visual page identification).
// Shapes and invented text only – no real music. Deterministic (fixed dates, no object streams):
// the same pdf-lib version always writes the same bytes, so the file can be named by content.
//
// Usage: node apps/stage-view/scripts/gen-demo-pdf.mjs [--check]
// Writes src/demo/demo-chart.pdf and prints its SHA-256 (= DEMO_PDF_HASH in src/demo/demoShow.ts,
// verified by src/demo/demoAssets.test.ts). --check: exit 1 if the committed file differs.
import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { Buffer } from "node:buffer";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import process from "node:process";
import console from "node:console";
import { PDFDocument, StandardFonts, rgb } from "pdf-lib";

const target = join(dirname(fileURLToPath(import.meta.url)), "..", "src", "demo", "demo-chart.pdf");
const PAGES = 3;

const doc = await PDFDocument.create();
doc.setTitle("Centerstage demo chart (synthetic)");
doc.setCreator("cs stage-view gen-demo-pdf.mjs");
doc.setProducer("pdf-lib");
doc.setCreationDate(new Date(Date.UTC(2026, 0, 1)));
doc.setModificationDate(new Date(Date.UTC(2026, 0, 1)));
const font = await doc.embedFont(StandardFonts.Helvetica);
const bold = await doc.embedFont(StandardFonts.HelveticaBold);

for (let p = 1; p <= PAGES; p++) {
  const page = doc.addPage([595, 842]); // A4 portrait, points
  page.drawText(`Glimmer Tide Chart - page ${p} of ${PAGES}`, {
    x: 50,
    y: 790,
    size: 22,
    font: bold,
  });
  page.drawText("Synthetic demo content: shapes and nonsense words only.", {
    x: 50,
    y: 764,
    size: 12,
    font,
    color: rgb(0.3, 0.3, 0.3),
  });
  for (let s = 0; s < 7; s++) {
    const top = 710 - s * 92;
    page.drawText(["Vor", "Plim", "Sorra", "Kweth", "Dalo", "Mira", "Tung"][s] ?? "", {
      x: 50,
      y: top + 10,
      size: 11,
      font,
    });
    for (let l = 0; l < 5; l++) {
      page.drawLine({
        start: { x: 50, y: top - l * 8 },
        end: { x: 545, y: top - l * 8 },
        thickness: 0.8,
      });
    }
    for (let n = 0; n < 12; n++) {
      const y = top - 32 + ((n * 7 + s * 3 + p * 5) % 9) * 4;
      page.drawEllipse({ x: 80 + n * 38, y, xScale: 5, yScale: 3.6, color: rgb(0, 0, 0) });
      page.drawLine({ start: { x: 85, y }, end: { x: 85, y: y + 26 }, thickness: 1 });
    }
  }
  for (let b = 0; b < p; b++) {
    page.drawRectangle({ x: 500 - b * 30, y: 30, width: 20, height: 20, color: rgb(0.8, 0, 0) });
  }
}
const bytes = Buffer.from(await doc.save({ useObjectStreams: false }));
const hash = createHash("sha256").update(bytes).digest("hex");

if (process.argv.includes("--check")) {
  const current = readFileSync(target);
  const same = Buffer.compare(current, bytes) === 0;
  console.log(same ? `demo PDF up to date (${hash})` : "demo PDF differs from the generator");
  process.exitCode = same ? 0 : 1;
} else {
  writeFileSync(target, bytes);
  console.log(`wrote ${target} (${bytes.length} bytes), sha256 ${hash}`);
}
