// Synthetic import previews for the tests (no real data). Shapes as `import_band_selected`
// and `preview_band_import` return them (src-tauri/tests/ipc.rs pins the field names).
import type { ImportPreview, ItemStatus, PreviewGroup, PreviewItem, UnfitPage } from "./ipc.js";

export function item(
  id: string,
  label: string,
  status: ItemStatus,
  over: Partial<PreviewItem> = {},
): PreviewItem {
  const kind = id.split(":")[0] as PreviewItem["kind"];
  return {
    id,
    kind,
    label,
    status,
    changes: null,
    needs: [],
    neededBy: [],
    contents:
      kind === "song" ? { arrangements: 1, pages: 3, personalContents: 0, assets: 0 } : null,
    ...over,
  };
}

export function group(items: PreviewItem[]): PreviewGroup {
  const count = (s: ItemStatus) => items.filter((i) => i.status === s).length;
  return {
    items,
    counts: {
      new: count("new"),
      unchanged: count("unchanged"),
      changed: count("changed"),
      localOnly: count("local_only"),
    },
  };
}

/**
 * An existing band: a new show needing a new set, which needs a new song and an existing
 * changed song; a changed song; unchanged and local-only items.
 */
export function divergedPreview(): ImportPreview {
  return {
    band: { id: "b1", name: "Synthetic Band", keyNotation: "english" },
    bandExistsLocally: true,
    revision: "rev-1",
    bandSettings: group([item("band:b1", "Synthetic Band", "unchanged")]),
    members: group([
      item("member:m1", "Alex Example", "unchanged"),
      item("member:m2", "Robin Sample", "new", { neededBy: ["song:s3"] }),
    ]),
    songs: group([
      item("song:s1", "Amber Lights", "changed", {
        changes: {
          fields: ["title", "bpm", "mystery_field"],
          children: [
            { kind: "page", added: 1, changed: 2, localOnly: 0, reordered: false },
            { kind: "arrangement", added: 0, changed: 0, localOnly: 1, reordered: false },
          ],
        },
        neededBy: ["set:x1"],
      }),
      item("song:s2", "Blue Hour", "unchanged"),
      item("song:s3", "Copper Road", "new", {
        needs: ["member:m2"],
        neededBy: ["set:x1"],
        contents: { arrangements: 2, pages: 7, personalContents: 1, assets: 1 },
      }),
      item("song:s4", "Dust Lane", "local_only"),
    ]),
    sets: group([
      item("set:x1", "Main Set", "new", { needs: ["song:s1", "song:s3"], neededBy: ["show:w1"] }),
      item("set:x2", "Acoustic Set", "changed", {
        changes: {
          fields: ["name"],
          children: [{ kind: "set_entry", added: 0, changed: 0, localOnly: 0, reordered: true }],
        },
      }),
    ]),
    shows: group([item("show:w1", "Spring Tour", "new", { needs: ["set:x1"] })]),
    warnings: [],
    unfitPages: [],
  };
}

/** A band that is not in the library yet: everything new. */
export function newBandPreview(): ImportPreview {
  return {
    band: { id: "b2", name: "Fresh Band", keyNotation: "english" },
    bandExistsLocally: false,
    revision: "rev-new",
    bandSettings: group([item("band:b2", "Fresh Band", "new")]),
    members: group([]),
    songs: group([
      item("song:n1", "First Song", "new", { neededBy: ["set:n1"] }),
      item("song:n2", "Second Song", "new"),
    ]),
    sets: group([item("set:n1", "Only Set", "new", { needs: ["song:n1"] })]),
    shows: group([]),
    warnings: ["record x: unknown field ignored"],
    unfitPages: [],
  };
}

/** Everything already in the library. */
export function nothingPreview(): ImportPreview {
  return {
    band: { id: "b1", name: "Synthetic Band", keyNotation: "english" },
    bandExistsLocally: true,
    revision: "rev-same",
    bandSettings: group([item("band:b1", "Synthetic Band", "unchanged")]),
    members: group([]),
    songs: group([
      item("song:s2", "Blue Hour", "unchanged"),
      item("song:s4", "Dust Lane", "local_only"),
    ]),
    sets: group([]),
    shows: group([]),
    warnings: [],
    unfitPages: [],
  };
}

/** A page of the folder that fails the fit gate (M3.3e). */
export function unfitPage(n = 2): UnfitPage {
  return {
    itemId: "song:s1",
    songId: "s1",
    songTitle: "Amber Lights",
    arrangementId: "a1",
    arrangementName: "Standard",
    pageId: `p${n}`,
    pageNumber: n,
    fit: {
      fits: false,
      problems: [
        {
          code: "line_too_wide",
          path: "page.document.blocks[0].lines[2]",
          block: 0,
          line: 2,
          element: null,
          chord: null,
          otherChord: null,
          excessPx: 37,
          detail: "the line is 1534.0 px wide, 1497.0 px are available",
        },
      ],
      missingGlyphs: [],
    },
  };
}
