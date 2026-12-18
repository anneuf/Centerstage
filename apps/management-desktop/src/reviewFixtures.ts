// Synthetic data of "Review changes" for the tests (M4.6). No real songs.
import type {
  ReviewCounts,
  ReviewList,
  ReviewVersion,
  RemovalReview,
  TypeCounts,
  VersionItem,
} from "./ipc.js";

export const NO_TYPES: TypeCounts = {
  members: 0,
  songs: 0,
  arrangements: 0,
  pages: 0,
  sets: 0,
  shows: 0,
  personalContents: 0,
};

export const NO_REVIEW: ReviewCounts = {
  versions: NO_TYPES,
  recordsWithVersions: 0,
  removalsWaiting: false,
  removalsDecided: false,
};

export function counts(over: Partial<ReviewCounts> = {}, types: Partial<TypeCounts> = {}) {
  return { ...NO_REVIEW, ...over, versions: { ...NO_TYPES, ...types } } satisfies ReviewCounts;
}

const AT = Date.UTC(2026, 11, 17, 10, 42);

export function version(over: Partial<ReviewVersion> = {}): ReviewVersion {
  return { value: "Slow", by: "Alex", atMs: AT, active: false, ...over };
}

export function item(over: Partial<VersionItem> = {}): VersionItem {
  return {
    id: "a".repeat(64),
    recordType: "song",
    recordId: "018f0000-0000-7000-8000-0000000000a1",
    name: "Synthetic Song One",
    songTitle: null,
    arrangementName: null,
    pageNumber: null,
    field: "title",
    difference: "changed",
    mine: version({ value: "Synthetic Song One", by: "Alex", active: true }),
    theirs: version({ value: "Synthetic Song 1", by: "Sam", atMs: AT + 3_600_000 }),
    mineIsOwn: true,
    canKeepBoth: true,
    ...over,
  };
}

export function removal(over: Partial<RemovalReview> = {}): RemovalReview {
  return {
    id: "stop-1",
    removedBy: "Sam",
    removedAtMs: AT,
    removed: { ...NO_TYPES, songs: 3, sets: 1 },
    before: { ...NO_TYPES, songs: 6, sets: 2 },
    records: [
      { recordType: "song", recordId: "s1", name: "Synthetic Song One" },
      { recordType: "song", recordId: "s2", name: "Synthetic Song Two" },
      { recordType: "set", recordId: "t1", name: "Synthetic Set" },
    ],
    decision: null,
    ...over,
  };
}

export function list(over: Partial<ReviewList> = {}): ReviewList {
  return { versions: [item()], removals: null, ...over };
}
