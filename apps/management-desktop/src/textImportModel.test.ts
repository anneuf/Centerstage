import { describe, expect, it } from "vitest";
import { LOCALES } from "./i18n.js";
import { songDetail } from "./editFixtures.js";
import { NEW_SONG_DEFAULTS } from "./editModel.js";
import { LINES, proposal } from "./textImportFixtures.js";
import {
  addedBreak,
  alreadyApplied,
  breakCandidates,
  encodingName,
  importCounts,
  importedNotice,
  movedBreak,
  noteText,
  pageRanges,
  positionArg,
  proposedDoc,
  removedBreak,
  snapHint,
  snappedBreak,
  songInputWith,
  suggestionText,
  currentValue,
  sourceLine,
  summaryText,
  textImportNotice,
  validBreaks,
} from "./textImportModel.js";

/** Element `i`; fails the test if it is missing. */
function at<T>(xs: readonly T[], i: number): T {
  const x = xs[i];
  if (x === undefined) throw new Error(`no element ${i}`);
  return x;
}

const LEAK = /\btextImport\.[a-zA-Z.]+|\{[a-z]+\}/;

describe("page breaks", () => {
  it("splits the lines into page ranges", () => {
    expect(pageRanges([4, 8], 10)).toEqual([
      [0, 4],
      [4, 8],
      [8, 10],
    ]);
    expect(pageRanges([], 3)).toEqual([[0, 3]]);
  });

  it("accepts increasing breaks inside the text that leave text on every page", () => {
    expect(validBreaks(LINES, [4, 8])).toBe(true);
    expect(validBreaks(LINES, [0])).toBe(false);
    expect(validBreaks(LINES, [10])).toBe(false);
    expect(validBreaks(LINES, [8, 4])).toBe(false);
    // Line 3 is blank: a page of only line 3 has no text.
    expect(validBreaks(LINES, [3, 4])).toBe(false);
  });

  it("moves a break by one text line, skipping blank lines", () => {
    // Earlier: the last text line of page 1 (line 2) moves to page 2.
    expect(movedBreak(LINES, [4], 0, -1)).toEqual([2]);
    // Later: the first text line of page 2 (line 4) moves to page 1.
    expect(movedBreak(LINES, [4], 0, 1)).toEqual([5]);
    // From a blank line the next text line counts.
    expect(movedBreak(LINES, [3], 0, 1)).toEqual([5]);
    // Never a page without text.
    expect(movedBreak(LINES, [1], 0, -1)).toBeNull();
    expect(movedBreak(LINES, [9], 0, 1)).toBeNull();
    expect(movedBreak(LINES, [4], 3, 1)).toBeNull();
  });

  it("adds and removes breaks", () => {
    expect(addedBreak(LINES, [4], 8)).toEqual([4, 8]);
    expect(addedBreak(LINES, [4], 1)).toEqual([1, 4]);
    expect(addedBreak(LINES, [4], 4)).toBeNull();
    expect(addedBreak(LINES, [4], 0)).toBeNull();
    expect(removedBreak([4, 8], 0)).toEqual([8]);
    expect(removedBreak([4], 1)).toBeNull();
    // Candidates: text lines of a page but its first.
    expect(breakCandidates(LINES, [4], 4, 10)).toEqual([5, 6, 8, 9]);
    expect(breakCandidates(LINES, [4], 0, 4)).toEqual([1, 2]);
  });

  it("offers the nearest block starts for a break inside a block", () => {
    const p = proposal();
    expect(snapHint(LINES, [4], p.blockStarts, [], 0)).toEqual({
      atBoundary: true,
      earlier: null,
      later: null,
    });
    // Line 3 is blank before the block start 4: also at the boundary.
    expect(snapHint(LINES, [3], p.blockStarts, [], 0)?.atBoundary).toBe(true);
    expect(snapHint(LINES, [6], p.blockStarts, [], 0)).toEqual({
      atBoundary: false,
      earlier: 4,
      later: 8,
    });
    // A break the file asked for counts as a boundary.
    expect(snapHint(LINES, [6], p.blockStarts, [6], 0)?.atBoundary).toBe(true);
    // Not past the neighbouring breaks.
    expect(snapHint(LINES, [5, 8], p.blockStarts, [], 0)).toEqual({
      atBoundary: false,
      earlier: 4,
      later: null,
    });
    expect(snappedBreak(LINES, [6], 0, 8)).toEqual([8]);
    expect(snappedBreak(LINES, [6], 2, 8)).toBeNull();
  });

  it("numbers lines as in the file", () => {
    expect(sourceLine([5, 6, 9], 2)).toBe(9);
    expect(sourceLine([5], 4)).toBe(5);
  });

  it("previews a page as one lyrics block", () => {
    const d = proposedDoc(at(proposal().pages, 0));
    expect(d.schema).toBe("cs.page/1");
    expect(d.blocks).toEqual([{ type: "lyrics", lines: LINES.slice(0, 3) }]);
  });
});

describe("texts", () => {
  it("summarizes library pages and drafts in every locale", () => {
    const c = importCounts(proposal().pages);
    expect(c).toEqual({ pages: 2, library: 1, drafts: 1 });
    for (const l of LOCALES) {
      const all = summaryText(l, { pages: 3, library: 3, drafts: 0 });
      const some = summaryText(l, c);
      expect(all).toContain("3");
      expect(some).toMatch(/2.*1.*1/);
      expect(`${all} ${some}`).not.toMatch(LEAK);
      expect(encodingName(l, "windows1252")).toContain("1252");
      const done = importedNotice(l, "synthetic.cho", c);
      expect(done.kind).toBe("info");
      expect(done.lines).toHaveLength(2);
      expect(done.lines.join(" ")).toContain("synthetic.cho");
      expect(done.lines.join(" ")).not.toMatch(LEAK);
      expect(importedNotice(l, "x.txt", { pages: 1, library: 1, drafts: 0 }).kind).toBe("success");
      // One page, no page, one draft: their own sentences (no "1 pages").
      const one = [
        summaryText(l, { pages: 1, library: 1, drafts: 0 }),
        summaryText(l, { pages: 1, library: 0, drafts: 1 }),
        ...importedNotice(l, "x.txt", { pages: 2, library: 1, drafts: 1 }).lines,
        importedNotice(l, "x.txt", { pages: 1, library: 0, drafts: 1 }).lines[0],
      ];
      expect(new Set(one).size).toBe(one.length);
      expect(one.join(" ")).not.toMatch(LEAK);
    }
  });

  it("localizes every note, with line and text, also unknown codes", () => {
    const notes = proposal().notes;
    for (const l of LOCALES) {
      const [capo, control, other] = notes.map((n) => noteText(l, n));
      expect(capo).toContain("4");
      expect(capo).toContain("{capo: 2}");
      expect(control).toContain("3");
      expect(other).toContain("x_future_note");
      for (const code of [
        "unknown_directive",
        "file_comment",
        "chorus_reference",
        "bracket_kept_as_text",
        "chords_share_position",
        "unclosed_section",
        "chord_line_converted",
        "lyric_line_extended",
      ]) {
        const text = noteText(l, { code, line: 2, text: "[x]", count: 2 });
        expect(text).not.toMatch(/\btextImport\./);
      }
      // Notes keep the file's text verbatim (braces included); only keys must not leak.
      expect(`${capo} ${control}`).not.toMatch(/\btextImport\./);
    }
    // German and English differ (the table is really localized).
    expect(noteText("de", at(notes, 0))).not.toBe(noteText("en", at(notes, 0)));
  });

  it("names replaced imports and changed page lists, else the generic error", () => {
    for (const l of LOCALES) {
      expect(textImportNotice(l, { code: "stale_preview", message: "m" }).lines).toHaveLength(1);
      expect(textImportNotice(l, { code: "stale_record", message: "m" }).lines).toHaveLength(1);
      const tooLarge = textImportNotice(l, { code: "too_large", message: "big" });
      expect(tooLarge.lines[0]).not.toMatch(/^error\./);
      expect(tooLarge.lines.join(" ")).toContain("big");
    }
  });
});

describe("metadata suggestions", () => {
  const song = songDetail();
  it("apply one field and keep everything else", () => {
    const suggestions = proposal().metadataSuggestions;
    const title = at(suggestions, 0);
    const subtitle = at(suggestions, 1);
    const tempo = at(suggestions, 2);
    expect(songInputWith(song, title)).toEqual({
      title: "Synthetic Song",
      artist: song.artist,
      durationS: song.durationS,
      key: song.key,
      keyNotation: "english",
      bpm: song.bpm,
      timeSignature: song.timeSignature,
      tags: song.tags,
      notes: song.notes,
      defaultArrangementId: song.defaultArrangementId,
    });
    expect(songInputWith(song, tempo)?.bpm).toBe("92.5");
    expect(songInputWith(song, subtitle)).toBeNull();
    expect(songInputWith(song, { field: "key", value: " Em ", line: 1 })?.key).toBe("Em");
    expect(songInputWith(song, { field: "time", value: "3/4", line: 1 })?.timeSignature).toBe(
      "3/4",
    );
    expect(songInputWith(song, { field: "artist", value: "X", line: 1 })?.artist).toBe("X");
  });

  it("send keys in the notation in effect, the other key fields too", () => {
    const de = songInputWith(
      songDetail({ key: "Bm" }),
      { field: "key", value: "Bb", line: 1 },
      "german",
    );
    expect(de?.key).toBe("B");
    expect(de?.keyNotation).toBe("german");
    const other = songInputWith(
      songDetail({ key: "Bm" }),
      { field: "title", value: "T", line: 1 },
      "german",
    );
    expect(other?.key).toBe("Hm");
    expect(other?.keyNotation).toBe("german");
    expect(suggestionText({ field: "key", value: " B ", line: 1 }, "german")).toBe("H");
    expect(suggestionText({ field: "title", value: " B ", line: 1 }, "german")).toBe("B");
    expect(currentValue(songDetail({ key: "Bb" }), "key", "german")).toBe("B");
  });

  it("know when the song has the value already", () => {
    expect(alreadyApplied(song, { field: "tempo", value: "92,5", line: 1 })).toBe(true);
    expect(alreadyApplied(song, { field: "key", value: "f#m", line: 1 })).toBe(true);
    expect(alreadyApplied(song, { field: "title", value: "Other", line: 1 })).toBe(false);
    expect(
      alreadyApplied(songDetail({ artist: null }), { field: "artist", value: "A", line: 1 }),
    ).toBe(false);
    expect(alreadyApplied(song, { field: "subtitle", value: "x", line: 1 })).toBe(false);
  });
});

describe("metadata of a file imported into a new song (defaults, M3 gate 2026-12-11)", () => {
  // A song created with the "New song" form and its defaults (4:00, Em, 120, 4/4), then a file
  // imported into its arrangement: the file's values replace a default per field when applied;
  // fields the file does not have keep the default.
  const fresh = songDetail({
    durationS: NEW_SONG_DEFAULTS.durationS,
    key: NEW_SONG_DEFAULTS.key,
    bpm: NEW_SONG_DEFAULTS.bpm,
    timeSignature: NEW_SONG_DEFAULTS.timeSignature,
  });
  const kept = {
    durationS: 240,
    key: "Em",
    bpm: "120",
    timeSignature: "4/4",
  };

  it("show the default as the song's current value", () => {
    expect(currentValue(fresh, "key")).toBe("Em");
    expect(currentValue(fresh, "tempo")).toBe("120");
    expect(currentValue(fresh, "time")).toBe("4/4");
  });

  it("replace only the applied field; the others keep the defaults", () => {
    expect(songInputWith(fresh, { field: "key", value: "Am", line: 1 })).toMatchObject({
      ...kept,
      key: "Am",
    });
    expect(songInputWith(fresh, { field: "tempo", value: "96", line: 1 })).toMatchObject({
      ...kept,
      bpm: "96",
    });
    expect(songInputWith(fresh, { field: "time", value: "6/8", line: 1 })).toMatchObject({
      ...kept,
      timeSignature: "6/8",
    });
    expect(songInputWith(fresh, { field: "title", value: "T", line: 1 })).toMatchObject(kept);
  });

  it("need no apply when the file has the default value", () => {
    expect(alreadyApplied(fresh, { field: "key", value: "Em", line: 1 })).toBe(true);
    expect(alreadyApplied(fresh, { field: "tempo", value: "120", line: 1 })).toBe(true);
    expect(alreadyApplied(fresh, { field: "time", value: "4/4", line: 1 })).toBe(true);
    expect(alreadyApplied(fresh, { field: "key", value: "Am", line: 1 })).toBe(false);
  });

  it("send the default key in the notation in effect", () => {
    const de = songInputWith(fresh, { field: "tempo", value: "96", line: 1 }, "german");
    expect(de).toMatchObject({ key: "Em", keyNotation: "german", bpm: "96" });
  });
});

describe("position", () => {
  it("is absent at the end, else the 0-based insert index", () => {
    expect(positionArg("end", 3)).toBeUndefined();
    expect(positionArg(0, 3)).toBe(0);
    expect(positionArg(2, 3)).toBe(2);
    expect(positionArg(3, 3)).toBeUndefined();
  });
});
