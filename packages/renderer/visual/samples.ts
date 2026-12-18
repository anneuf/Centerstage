// Synthetic pages for the visual test. `reconstructionPage` reproduces the main-area content of
// docs/development/legacy-reference/reconstruction.html (synthetic text, same lines, voices and
// bold) as a cs.page/1 document.
import type { Line, PageDocument } from "@cs/contracts";

const l = (text: string, voice: string, bold = false): Line => ({
  spans: [{ text, voice, bold }],
  chords: [],
});
const empty: Line = { spans: [], chords: [] };

export const reconstructionPage: PageDocument = {
  schema: "cs.page/1",
  blocks: [
    {
      type: "lyrics",
      lines: [
        l("Synthetic verse line one for the lead voice", "voice-1"),
        l("another line that the lead voice sings here", "voice-1"),
        empty,
        l("Second voice takes over on this line", "voice-2"),
        l("and carries on with a longer second line of text", "voice-2"),
        empty,
        l("CHORUS SUNG BY BOTH VOICES TOGETHER", "voice-1-2", true),
        l("both voices again on the second chorus line", "voice-1-2"),
        l("and a third chorus line to fill the page", "voice-1-2"),
        empty,
        l("optional fourth voice in magenta", "voice-4"),
        l("optional fifth voice in cyan", "voice-5"),
        l("optional sixth voice in light red", "voice-6"),
      ],
    },
  ],
};

/** Chord geometry probe: anchors at 0, mid-span, span boundaries, narrow glyphs, line end. */
export const chordPage: PageDocument = {
  schema: "cs.page/1",
  blocks: [
    {
      type: "lyrics",
      lines: [
        {
          spans: [
            { text: "Paper boats ", voice: "voice-2", bold: false },
            { text: "remember", voice: "voice-2", bold: true },
            { text: " the river", voice: null, bold: false },
          ],
          chords: [
            { at: 0, symbol: "Dm" },
            { at: 12, symbol: "Bb" },
            { at: 24, symbol: "F/A" },
            { at: 30, symbol: "C" },
          ],
        },
        {
          spans: [{ text: "WWW iiii llll \u{1F3B5} end", voice: "voice-1-2", bold: false }],
          chords: [
            { at: 0, symbol: "G" },
            { at: 4, symbol: "A" },
            { at: 9, symbol: "E" },
            { at: 14, symbol: "D" },
            { at: 17, symbol: "Em" },
          ],
        },
        { spans: [{ text: "no chords on this line", voice: null, bold: false }], chords: [] },
      ],
    },
  ],
};
