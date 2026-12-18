// Stage theme: everything the renderer needs that the page model (`cs.page/1` + `PageStyle`) does
// not carry. Values are derived from the approved legacy layout spec
// (docs/development/legacy-stage-layout.md, "LSL" below), its reconstruction
// (docs/development/legacy-reference/reconstruction.html) and the cs-domain fit model
// (crates/cs-domain/src/fit.rs), which the renderer must match exactly.
import type { Voice } from "@cs/contracts";

/** Vertical font metrics as fractions of the font size (hhea / OS/2 win values ÷ unitsPerEm). */
export interface FontMetrics {
  ascent: number;
  descent: number;
  lineGap: number;
}

export interface StageTheme {
  /** Font family used when the page style names none; always followed by `fallbackFonts`. */
  fontFamily: string;
  /** CSS fallbacks appended after the page font (metric-compatible first). */
  fallbackFonts: readonly string[];
  /** Default font size in canvas px when no page style is given. */
  fontSizePx: number;
  /** Metrics of `fontFamily`, used for the natural line height (`line_height_px: null`). */
  fontMetrics: FontMetrics;
  /** Text colour of spans without a voice (`voice: null`) and of unknown voices. */
  textColor: string;
  /** Page background when no page style is given. */
  background: string;
  /** Left inset of flow (lyrics) content in canvas px. */
  flowInsetXPx: number;
  /** Chord label font size relative to the page font size. */
  chordFontSizeFactor: number;
  /** Height of the chord row above a line with chords, relative to the line height. */
  chordRowHeightFactor: number;
  chordColor: string;
  chordBold: boolean;
}

/**
 * Arimo 2.x / Arial: unitsPerEm 2048, ascender 1854, descender 434, line gap 67 (both fonts share
 * the same vertical metrics; ADR-0013 / P4 measured identical ascent/descent 38/9 px at 42 px).
 */
export const ARIMO_METRICS: FontMetrics = {
  ascent: 1854 / 2048,
  descent: 434 / 2048,
  lineGap: 67 / 2048,
};

/** The MK1.5 stage look (layout only, ADR-0003). */
export const legacyTheme: StageTheme = {
  // LSL "Font family Arial throughout"; Mk4 bundles Arimo, metric-identical (ADR-0013).
  fontFamily: "Arimo",
  fallbackFonts: ["Arimo", "Arial", "Liberation Sans", "sans-serif"],
  // LSL region table, Main: 42 px (= cs-domain DEFAULT_FONT_SIZE_PX).
  fontSizePx: 42,
  fontMetrics: ARIMO_METRICS,
  // LSL Main: "white default"; LSL Screen: black background.
  textColor: "#FFFFFF",
  background: "#000000",
  // LSL: "text starts a few pixels from the left edge (table cell padding)"; the reconstruction
  // uses 3 px. Must equal cs-domain fit.rs FLOW_INSET_X_PX (usable flow width = canvas - 3 px).
  flowInsetXPx: 3,
  // cs-domain fit.rs CHORD_FONT_SIZE_FACTOR / CHORD_ROW_HEIGHT_FACTOR; chords are bold there.
  chordFontSizeFactor: 0.8,
  chordRowHeightFactor: 0.8,
  // Legacy pages had no chords (LSL "no chords in brackets"); colour taken from prototype P4.
  // Owner to confirm.
  chordColor: "#FFA040",
  chordBold: true,
};

/**
 * Legacy voice colours (LSL "Voice colours"), same IDs/names as cs-domain
 * `default_voice_palette()`. Bands configure their own palette; this is the default.
 */
export const legacyVoicePalette: readonly Voice[] = [
  { id: "voice-1", name: "Voice 1", color: "#FFFFFF" },
  { id: "voice-2", name: "Voice 2", color: "#FFFF00" },
  { id: "voice-1-2", name: "Voice 1+2", color: "#88FF88" },
  { id: "voice-4", name: "Voice 4", color: "#FF00FF" },
  { id: "voice-5", name: "Voice 5", color: "#00FFFF" },
  { id: "voice-6", name: "Voice 6", color: "#FF8888" },
  { id: "voice-7", name: "Voice 7", color: "#8888FF" },
  { id: "voice-8", name: "Voice 8", color: "#888888" },
];
