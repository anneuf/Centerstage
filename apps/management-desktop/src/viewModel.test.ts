import { describe, expect, it } from "vitest";
import type { SongRow } from "./ipc.js";
import {
  MAX_QUERY_CHARS,
  cancelledNotice,
  errorNotice,
  filterSongs,
  formatBpm,
  pickBand,
  searchTerms,
  songRowView,
  summaryItems,
} from "./viewModel.js";

const row = (over: Partial<SongRow>): SongRow => ({
  id: "s",
  title: "Title",
  artist: null,
  key: null,
  bpm: null,
  arrangements: 1,
  ...over,
});

// Synthetic song rows (no real data).
const amber = row({
  id: "1",
  title: "Amber Lights",
  artist: "The Synthetics",
  key: "Em",
  bpm: "128",
});
const blue = row({
  id: "2",
  title: "Blue Hour",
  artist: null,
  key: "F#m",
  bpm: "92.5",
  arrangements: 2,
});
const green = row({ id: "3", title: "Grüne Straße", artist: "Lüvora", key: null, bpm: null });
const songs: SongRow[] = [amber, blue, green];

describe("song search filter", () => {
  it("returns all songs for an empty or blank query, keeping the order", () => {
    expect(filterSongs(songs, "")).toEqual(songs);
    expect(filterSongs(songs, "   ")).toEqual(songs);
  });

  it("matches title or artist, case-insensitively, every term", () => {
    expect(filterSongs(songs, "blue").map((s) => s.id)).toEqual(["2"]);
    expect(filterSongs(songs, "SYNTH").map((s) => s.id)).toEqual(["1"]);
    expect(filterSongs(songs, "amber synthetics").map((s) => s.id)).toEqual(["1"]);
    expect(filterSongs(songs, "amber blue")).toEqual([]);
    expect(filterSongs(songs, "straße").map((s) => s.id)).toEqual(["3"]);
    expect(filterSongs(songs, "LÜVORA").map((s) => s.id)).toEqual(["3"]);
  });

  it("splits on any whitespace and caps the query length", () => {
    expect(searchTerms("  a\tb\n c ")).toEqual(["a", "b", "c"]);
    expect(searchTerms("x".repeat(MAX_QUERY_CHARS + 50))[0]).toHaveLength(MAX_QUERY_CHARS);
  });
});

describe("view model", () => {
  it("maps song rows to display values", () => {
    expect(songRowView(blue, "en")).toEqual({
      id: "2",
      title: "Blue Hour",
      artist: "–",
      key: "F#m",
      bpm: "92.5",
      arrangements: "2",
    });
    expect(songRowView(blue, "de").bpm).toBe("92,5");
    // The key in the notation in effect (ADR-0018); blank stays the dash.
    expect(songRowView(row({ key: "B" }), "en", "german").key).toBe("H");
    expect(songRowView(row({ key: "Bbm" }), "de", "german").key).toBe("Bm");
    expect(songRowView(row({ key: "B" }), "de", "english").key).toBe("B");
    expect(songRowView(green, "de", "german").key).toBe("–");
    expect(songRowView(green, "de")).toMatchObject({ key: "–", bpm: "–" });
    expect(formatBpm("128", "de")).toBe("128");
    for (const l of ["fr", "it", "es"] as const) expect(formatBpm("92.5", l)).toBe("92,5");
    expect(songRowView(row({ artist: "  " }), "en").artist).toBe("–");
  });

  it("lists the summary figures in a fixed order", () => {
    const items = summaryItems({
      songs: 5,
      arrangements: 6,
      pages: 7,
      sets: 2,
      shows: 1,
      assets: 3,
    });
    expect(items.map((i) => [i.key, i.value])).toEqual([
      ["library.songs", 5],
      ["library.arrangements", 6],
      ["library.pages", 7],
      ["library.sets", 2],
      ["library.shows", 1],
      ["library.assets", 3],
    ]);
  });

  it("keeps the selected band when it still exists", () => {
    const bands = [
      { id: "a", name: "A", keyNotation: "english" as const },
      { id: "b", name: "B", keyNotation: "german" as const },
    ];
    expect(pickBand(bands, "b")).toBe("b");
    expect(pickBand(bands, "gone")).toBe("a");
    expect(pickBand(bands, null)).toBe("a");
    expect(pickBand([], "a")).toBeNull();
  });

  it("describes a cancelled import and errors", () => {
    expect(cancelledNotice("en")).toEqual({
      kind: "info",
      lines: ["Import cancelled. Nothing was changed."],
    });
    expect(cancelledNotice("de").lines).toEqual(["Import abgebrochen. Es wurde nichts geändert."]);
    expect(errorNotice({ code: "refused", message: "import refused: x" }, "en")).toEqual({
      kind: "error",
      lines: ["The band data was not imported. Nothing was changed.", "Details: import refused: x"],
    });
    expect(errorNotice({ code: "stale_preview", message: "m" }, "en").lines[0]).toBe(
      "The library or the band folder changed after the preview. Nothing was imported.",
    );
  });
});
