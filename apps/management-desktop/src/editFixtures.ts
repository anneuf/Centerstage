// Synthetic editing data for the tests (M3.2c). No real songs.
import type { ArrangementDetail, SongDetail, UndoEntry, Usage } from "./ipc.js";

export const SONG_ID = "018f0000-0000-7000-8000-0000000000a1";
export const ARR_DEFAULT = "018f0000-0000-7000-8000-0000000000b1";
export const ARR_LIVE = "018f0000-0000-7000-8000-0000000000b2";

export function arrangement(over: Partial<ArrangementDetail> = {}): ArrangementDetail {
  return {
    id: ARR_DEFAULT,
    songId: SONG_ID,
    revision: "rev-arr-1",
    name: "Standard",
    pageCount: 3,
    keyOverride: null,
    bpmOverride: null,
    notes: null,
    isDefault: true,
    ...over,
  };
}

export function liveArrangement(over: Partial<ArrangementDetail> = {}): ArrangementDetail {
  return arrangement({
    id: ARR_LIVE,
    revision: "rev-arr-2",
    name: "Live (long intro)",
    pageCount: 4,
    keyOverride: "Gm",
    bpmOverride: "96",
    isDefault: false,
    ...over,
  });
}

export function songDetail(over: Partial<SongDetail> = {}): SongDetail {
  return {
    id: SONG_ID,
    revision: "rev-song-1",
    title: "Synthetic Blue Hour",
    artist: "The Synthetics",
    durationS: 225,
    key: "F#m",
    bpm: "92.5",
    timeSignature: "6/8",
    tags: ["ballad", "encore"],
    notes: "Count in twice.",
    extra: {},
    defaultArrangementId: ARR_DEFAULT,
    arrangements: [arrangement(), liveArrangement()],
    ...over,
  };
}

export function undoEntry(over: Partial<UndoEntry> = {}): UndoEntry {
  return {
    id: 7,
    action: "update_song",
    songId: SONG_ID,
    songTitle: "Synthetic Blue Hour",
    arrangementId: null,
    arrangementName: null,
    bandName: null,
    atMs: Date.UTC(2026, 11, 7, 18, 30),
    ...over,
  };
}

export function usage(over: Partial<Usage> = {}): Usage {
  return {
    sets: [],
    shows: [],
    isDefaultArrangement: false,
    pageDrafts: 0,
    arrangements: 2,
    pages: 7,
    personalContents: 0,
    ...over,
  };
}
