// Visual check page `?page=pdf-fonts` (M2.9c): a synthetic PDF (pdf-lib, generated in the
// browser) whose text uses NON-embedded standard fonts – Helvetica in four styles (drawn with the
// shipped Arimo files since Liberation Sans is no longer shipped), Times and Courier (Foxit) –
// rendered by <StagePage> through the real pdf.js engine at scale 1. Next to it, a reference
// canvas draws the same Helvetica lines with the Arimo TrueType files loaded directly as
// FontFace, and once more with the browser's generic serif (negative control). The visual script
// compares the three. Synthetic text only.
import { PDFDocument, StandardFonts, type PDFFont } from "pdf-lib";
import type { PageDocument } from "@cs/contracts";

/** PDF page = element box (PDF points = canvas px at fit page, zoom 100 %, scale 1). */
export const PDF_FONTS_BOX = { x: 0, y: 0, w: 1000, h: 520 };
/** The reference canvas sits directly below the PDF box. */
export const PDF_FONTS_REF_TOP = 540;
export const PDF_FONTS_SIZE = 32;
const LEFT = 20;

export interface FontLine {
  font: StandardFonts;
  /** Arimo file that must render it (Helvetica family), or null (Foxit: ink check only). */
  arimo: { file: string; weight: number; style: "normal" | "italic" } | null;
  text: string;
  /** Baseline, canvas px from the top of the box. */
  baseline: number;
}

const SAMPLE = "Hamburg Quiz 0123 ÄÖÜ äöü ß € – Fjord";
export const PDF_FONT_LINES: FontLine[] = [
  {
    font: StandardFonts.Helvetica,
    arimo: { file: "Arimo-Regular.ttf", weight: 400, style: "normal" },
    text: `Helvetica ${SAMPLE}`,
    baseline: 60,
  },
  {
    font: StandardFonts.HelveticaBold,
    arimo: { file: "Arimo-Bold.ttf", weight: 700, style: "normal" },
    text: `Helvetica Bold ${SAMPLE}`,
    baseline: 130,
  },
  {
    font: StandardFonts.HelveticaOblique,
    arimo: { file: "Arimo-Italic.ttf", weight: 400, style: "italic" },
    text: `Helvetica Oblique ${SAMPLE}`,
    baseline: 200,
  },
  {
    font: StandardFonts.HelveticaBoldOblique,
    arimo: { file: "Arimo-BoldItalic.ttf", weight: 700, style: "italic" },
    text: `Helvetica BoldOblique ${SAMPLE}`,
    baseline: 270,
  },
  { font: StandardFonts.TimesRoman, arimo: null, text: `Times ${SAMPLE}`, baseline: 360 },
  { font: StandardFonts.Courier, arimo: null, text: `Courier ${SAMPLE}`, baseline: 440 },
];

export async function pdfFontsBytes(): Promise<Uint8Array> {
  const doc = await PDFDocument.create();
  doc.setTitle("Centerstage standard font check (synthetic)");
  doc.setCreationDate(new Date(Date.UTC(2026, 0, 1)));
  doc.setModificationDate(new Date(Date.UTC(2026, 0, 1)));
  const page = doc.addPage([PDF_FONTS_BOX.w, PDF_FONTS_BOX.h]);
  const fonts = new Map<StandardFonts, PDFFont>();
  for (const line of PDF_FONT_LINES) {
    // pdf-lib's StandardFonts are never embedded: only the name goes into the PDF.
    const font = fonts.get(line.font) ?? (await doc.embedFont(line.font));
    fonts.set(line.font, font);
    page.drawText(line.text, {
      x: LEFT,
      y: PDF_FONTS_BOX.h - line.baseline,
      size: PDF_FONTS_SIZE,
      font,
    });
  }
  return doc.save({ useObjectStreams: false });
}

export const PDF_FONTS_HASH = "f".repeat(64);

export const pdfFontsPage: PageDocument = {
  schema: "cs.page/1",
  blocks: [
    {
      type: "canvas",
      elements: [
        {
          ...PDF_FONTS_BOX,
          z: 0,
          kind: {
            type: "pdf_view",
            asset: PDF_FONTS_HASH,
            pdf_pages: [1],
            rotation: 0,
            fit: "page",
            zoom_percent: 100,
          },
        },
      ],
    },
  ],
};

/**
 * Draws the Helvetica lines on `canvas` (same size as the PDF box): Arimo from the shipped
 * TrueType files (`face = "arimo"`) or the browser's generic serif (`face = "serif"`).
 */
export async function drawReference(canvas: HTMLCanvasElement, face: "arimo" | "serif") {
  canvas.width = PDF_FONTS_BOX.w;
  canvas.height = PDF_FONTS_BOX.h;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("no 2d context");
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "#000";
  ctx.fontKerning = "none";
  for (const line of PDF_FONT_LINES) {
    if (!line.arimo) continue;
    const { file, weight, style } = line.arimo;
    if (face === "arimo") {
      const family = `RefArimo-${weight.toString()}-${style}`;
      const ff = new FontFace(family, `url(pdfjs/standard_fonts/${file})`, { weight: "400" });
      document.fonts.add(await ff.load());
      ctx.font = `${PDF_FONTS_SIZE.toString()}px "${family}"`;
    } else {
      ctx.font = `${style} ${weight.toString()} ${PDF_FONTS_SIZE.toString()}px serif`;
    }
    ctx.fillText(line.text, LEFT, line.baseline);
  }
}
