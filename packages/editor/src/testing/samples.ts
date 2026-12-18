// Synthetic sample lines (invented text only, no real songs) for unit and browser tests. All are
// canonical (no adjacent same-style spans, no empty spans), so load -> save must be byte-identical.
import type { Chord, Line, Span } from "@cs/contracts";

const s = (text: string, voice: string | null = null, bold = false): Span => ({
  text,
  voice,
  bold,
});
const c = (at: number, symbol: string): Chord => ({ at, symbol });
const L = (spans: Span[], chords: Chord[] = []): Line => ({ spans, chords });

export const SAMPLES: Record<string, Line[]> = {
  basic: [
    L([s("Paper boats remember the river")], [c(0, "Dm"), c(12, "Bb"), c(30, "F")]),
    L(
      [
        s("Lanterns drift ", "voice-2"),
        s("over", "voice-2", true),
        s(" the quiet stones", "voice-2"),
      ],
      [c(0, "Gm"), c(15, "C"), c(32, "F/A")],
    ),
    L([]),
    L([s("Echo, ", "voice-1-2"), s("echo", "voice-4", true), s(" – all night long")], [c(6, "A7")]),
    L([s("No chords on this line, just a whisper", "voice-5")]),
  ],
  edges: [
    // chord at line start, at line end, and adjacent chords on consecutive characters
    L([s("WWW iiii llll")], [c(0, "C"), c(1, "D"), c(2, "E"), c(4, "F"), c(13, "G7")]),
    // chords on span boundaries and inside a bold run
    L(
      [s("ab"), s("cd", "voice-6", true), s("ef", "voice-7")],
      [c(2, "Am"), c(3, "B"), c(4, "C#m7b5")],
    ),
    // chord-only line (no text)
    L([], [c(0, "N.C.")]),
  ],
  unicode: [
    // surrogate pairs: musical symbol (U+1D11E) and emoji; chords before and after them
    L(
      [s("Clef \u{1D11E} and star \u{2B50} night \u{1F319}")],
      [c(5, "G"), c(7, "D"), c(17, "Em"), c(25, "C"), c(27, "G")],
    ),
    // combining marks (e + U+0301, a + U+0308 U+0304) and a precomposed letter
    L([s("Café ǟrger été")], [c(3, "F"), c(5, "Bb"), c(6, "C"), c(10, "F")]),
    // ZWJ emoji family and a flag: one grapheme each
    L(
      [s("Band \u{1F468}‍\u{1F469}‍\u{1F467} on \u{1F1E9}\u{1F1EA} tour")],
      [c(5, "A"), c(13, "E"), c(17, "D"), c(22, "A")],
    ),
    // German and accented text, bold, voices
    L(
      [s("Grüße ", "voice-2"), s("über", "voice-2", true), s(" Straßen ño")],
      [c(0, "D"), c(6, "G"), c(17, "A")],
    ),
  ],
  // 24 lines (overflows the 1080 px canvas on purpose: overflow is allowed while editing)
  long: Array.from({ length: 24 }, (_, i) =>
    L(
      [
        s(`Line ${String(i + 1)} lorem vela sinto `, i % 3 === 0 ? "voice-2" : null),
        s("marora dento", "voice-5", i % 4 === 0),
      ],
      i % 2 === 0 ? [c(0, "C"), c(8, "G/B"), c(20, "Am7")] : [],
    ),
  ),
};
