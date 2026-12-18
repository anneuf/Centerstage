// Pure layout helpers of the renderer. All values are canvas px. They mirror the cs-domain fit
// model (crates/cs-domain/src/fit.rs) so that a page that passes `check_fit` renders inside the
// frame.
import type { CanvasSize, Line, PageStyle, Voice, VoiceId } from "@cs/contracts";
import type { FontMetrics, StageTheme } from "./theme.js";

/** Default design canvas (cs-domain `DEFAULT_CANVAS`, legacy main area). */
export const DEFAULT_DESIGN: CanvasSize = { width: 1500, height: 1080 };

/**
 * Natural line height of a font, computed like Chromium's `line-height: normal`: ascent,
 * descent and line gap are each rounded to whole px, then summed. Arimo/Arial at 42 px: 38 + 9 + 1
 * = 48 px (measured on the reconstruction: 48 px line pitch).
 */
export function naturalLineHeightPx(fontSizePx: number, m: FontMetrics): number {
  return (
    Math.round(m.ascent * fontSizePx) +
    Math.round(m.descent * fontSizePx) +
    Math.round(m.lineGap * fontSizePx)
  );
}

/** Effective text settings of a page: page style first, theme defaults otherwise. */
export interface ResolvedText {
  fontFamilyCss: string;
  fontSizePx: number;
  lineHeightPx: number;
  chordFontSizePx: number;
  chordRowPx: number;
  background: string;
}

/** CSS font-family list: the page font, then the theme fallbacks (without duplicates). */
export function fontStack(family: string, fallbacks: readonly string[]): string {
  const names = [family, ...fallbacks.filter((f) => f !== family)];
  return names.map((n) => (/^[a-z-]+$/i.test(n) ? n : `"${n.replace(/"/g, "")}"`)).join(", ");
}

export function resolveText(style: PageStyle | undefined, theme: StageTheme): ResolvedText {
  const fontSizePx = style?.font_size_px ?? theme.fontSizePx;
  const lineHeightPx = style?.line_height_px ?? naturalLineHeightPx(fontSizePx, theme.fontMetrics);
  return {
    fontFamilyCss: fontStack(style?.font_family ?? theme.fontFamily, theme.fallbackFonts),
    fontSizePx,
    lineHeightPx,
    chordFontSizePx: fontSizePx * theme.chordFontSizeFactor,
    chordRowPx: lineHeightPx * theme.chordRowHeightFactor,
    background: style?.background ?? theme.background,
  };
}

/** Height of one line: the line height, plus the chord row if the line has chords (fit.rs). */
export function lineBoxHeight(line: Line, t: ResolvedText): number {
  return line.chords.length > 0 ? t.lineHeightPx + t.chordRowPx : t.lineHeightPx;
}

/** Stacked height of lines without gaps (fit.rs `lines_height`). */
export function linesHeight(lines: readonly Line[], t: ResolvedText): number {
  return lines.reduce((sum, l) => sum + lineBoxHeight(l, t), 0);
}

/**
 * Top of vertically centred content. "Safe" centring: content taller than the area is
 * top-aligned instead of being pushed above the top edge (ADR-0013).
 */
export function centredTop(contentHeight: number, areaHeight: number): number {
  return Math.max(0, (areaHeight - contentHeight) / 2);
}

/** Text colour of a span: its voice's palette colour, else the theme's default text colour. */
export function voiceColor(
  voice: VoiceId | null | undefined,
  palette: readonly Voice[],
  fallback: string,
): string {
  if (voice == null) return fallback;
  return palette.find((v) => v.id === voice)?.color ?? fallback;
}

/** Piece of a rendered line: a run of span text, or a zero-width chord anchor. */
export type LinePiece =
  | { kind: "text"; text: string; span: number; bold: boolean; voice: VoiceId | null }
  | { kind: "chord"; at: number; symbol: string; chord: number };

/**
 * Clamps a UTF-16 offset to the text and moves it off the low half of a surrogate pair (rounds
 * down, like fit.rs `utf16_prefix`). Validation rejects such anchors; this keeps rendering safe.
 */
export function safeOffset(text: string, at: number): number {
  let i = Math.max(0, Math.min(Math.trunc(at), text.length));
  const code = text.charCodeAt(i);
  const prev = text.charCodeAt(i - 1);
  if (
    i > 0 &&
    i < text.length &&
    code >= 0xdc00 &&
    code <= 0xdfff &&
    prev >= 0xd800 &&
    prev <= 0xdbff
  ) {
    i -= 1;
  }
  return i;
}

/**
 * Splits a line's spans at the chord offsets (UTF-16 code units into the concatenated line
 * text). A chord on a span boundary is placed before the following span's text; chords at the
 * line end come last. Empty text pieces are dropped.
 */
export function splitLine(line: Line): LinePiece[] {
  const text = line.spans.map((s) => s.text).join("");
  const chords = line.chords
    .map((c, i) => ({ at: safeOffset(text, c.at), symbol: c.symbol, chord: i }))
    .sort((a, b) => a.at - b.at || a.chord - b.chord);
  const out: LinePiece[] = [];
  let ci = 0;
  let pos = 0;
  line.spans.forEach((span, si) => {
    const end = pos + span.text.length;
    let cursor = pos;
    const pushText = (to: number) => {
      if (to > cursor) {
        out.push({
          kind: "text",
          text: span.text.slice(cursor - pos, to - pos),
          span: si,
          bold: span.bold,
          voice: span.voice ?? null,
        });
      }
      cursor = to;
    };
    for (let c = chords[ci]; c !== undefined && c.at < end; c = chords[++ci]) {
      pushText(c.at);
      out.push({ kind: "chord", ...c });
    }
    pushText(end);
    pos = end;
  });
  for (let c = chords[ci]; c !== undefined; c = chords[++ci]) out.push({ kind: "chord", ...c });
  return out;
}

/** Uniform scale with letterbox: the whole canvas is visible, centred in the container. */
export function fitScale(
  canvas: { width: number; height: number },
  container: { width: number; height: number },
): { scale: number; offsetX: number; offsetY: number } {
  const scale = Math.max(
    0,
    Math.min(container.width / canvas.width, container.height / canvas.height),
  );
  return {
    scale,
    offsetX: (container.width - canvas.width * scale) / 2,
    offsetY: (container.height - canvas.height * scale) / 2,
  };
}
