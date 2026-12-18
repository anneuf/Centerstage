import { afterEach, describe, expect, it } from "vitest";
import type { Line } from "@cs/contracts";
import { EditorState, TextSelection } from "@tiptap/pm/state";
import { csSchema } from "./extensions.js";
import { docToLines, linesToDoc } from "./model.js";
import { docPos } from "./chords.js";
import {
  CLIPBOARD_FORMAT,
  clipFromClipboard,
  clipText,
  clipToSlice,
  forgetCopy,
  parseClip,
  plainTextSlice,
  rememberCopy,
  sliceToClip,
} from "./clipboard.js";

const schema = csSchema();
const line = (
  text: string,
  chords: [number, string][] = [],
  voice: string | null = null,
): Line => ({
  spans: text ? [{ text, voice, bold: false }] : [],
  chords: chords.map(([at, symbol]) => ({ at, symbol })),
});
const lines = [
  line(
    "Paper boats",
    [
      [0, "Dm"],
      [6, "Bb"],
    ],
    "voice-2",
  ),
  line(""),
  line("river", [[5, "F"]]),
];
const doc = linesToDoc(schema, lines);
const select = (fromLine: number, fromOff: number, toLine: number, toOff: number) =>
  EditorState.create({
    doc,
    selection: TextSelection.create(
      doc,
      docPos(doc, fromLine, fromOff),
      docPos(doc, toLine, toOff, false),
    ),
  });

afterEach(() => forgetCopy());

describe("copy", () => {
  it("other programs get the text only (no chords), one line per line", () => {
    const clip = sliceToClip(select(0, 0, 2, 5).selection.content());
    expect(clipText(clip)).toBe("Paper boats\n\nriver");
    expect(JSON.stringify(clip)).toContain('"symbol":"Bb"');
  });

  it("copy/paste inside the editor keeps chords and voices", () => {
    const clip = sliceToClip(select(0, 6, 0, 11).selection.content());
    expect(clip).toEqual({
      format: CLIPBOARD_FORMAT,
      lines: [line("boats", [[0, "Bb"]], "voice-2")],
      openStart: 1,
      openEnd: 1,
    });
    const parsed = parseClip(JSON.stringify(clip));
    expect(parsed).toEqual(clip);
    // paste at the start of the last line
    const s = EditorState.create({
      doc,
      selection: TextSelection.create(doc, docPos(doc, 2, 0)),
    });
    const after = s.apply(
      s.tr.replaceSelection(clipToSlice(schema, clip as NonNullable<typeof parsed>)),
    );
    expect(docToLines(after.doc)[2]).toEqual({
      spans: [
        { text: "boats", voice: "voice-2", bold: false },
        { text: "river", voice: null, bold: false },
      ],
      chords: [
        { at: 0, symbol: "Bb" },
        { at: 10, symbol: "F" },
      ],
    });
  });

  it("whole lines copied across lines paste as lines", () => {
    const clip = sliceToClip(select(0, 0, 2, 5).selection.content());
    expect(clip.lines).toEqual(lines);
  });
});

describe("paste", () => {
  it("rejects malformed private data (then plain text is pasted)", () => {
    for (const bad of [
      "",
      "{",
      "null",
      JSON.stringify({ format: "other", lines: [], openStart: 0, openEnd: 0 }),
      JSON.stringify({
        format: CLIPBOARD_FORMAT,
        lines: [{ spans: [], chords: [{ at: 5, symbol: "C" }] }],
        openStart: 0,
        openEnd: 0,
      }),
      JSON.stringify({
        format: CLIPBOARD_FORMAT,
        lines: [{ spans: [{ text: "a b", voice: "Bad Id", bold: false }], chords: [] }],
        openStart: 0,
        openEnd: 0,
      }),
      JSON.stringify({
        format: CLIPBOARD_FORMAT,
        lines: [{ spans: [], chords: [{ at: 0, symbol: "C m" }] }],
        openStart: 0,
        openEnd: 0,
      }),
      JSON.stringify({ format: CLIPBOARD_FORMAT, lines: [], openStart: 2, openEnd: 0 }),
    ])
      expect(parseClip(bad)).toBeNull();
  });

  it("falls back to the remembered copy when the private type was dropped", () => {
    const clip = sliceToClip(select(0, 0, 0, 11).selection.content());
    const text = rememberCopy(clip);
    expect(clipFromClipboard("", text)).toEqual(clip);
    expect(clipFromClipboard("", text.replace(/\n/g, "\r\n"))).toEqual(clip);
    expect(clipFromClipboard("", "something else")).toBeNull();
  });

  it("plain text keeps blank lines and takes the given marks", () => {
    const voice = schema.marks["voice"]?.create({ id: "voice-5" });
    const slice = plainTextSlice(schema, "alpha\r\n\r\ngamma", voice ? [voice] : []);
    expect(docToLines(slice.content)).toEqual([
      line("alpha", [], "voice-5"),
      line(""),
      line("gamma", [], "voice-5"),
    ]);
  });
});
