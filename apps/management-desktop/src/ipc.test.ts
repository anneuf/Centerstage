import { beforeEach, describe, expect, it, vi } from "vitest";

// A plain fake instead of vi.fn(): a spy's result tracking would report the rejected promise
// of the error test as unhandled although the wrapper awaits it.
const calls: [string, unknown][] = [];
let reply: () => Promise<unknown> = () => Promise.resolve([]);
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => {
    calls.push([cmd, args]);
    return reply();
  },
}));

const {
  candidatesOf,
  fieldErrorsOf,
  fitReportOf,
  hostOf,
  showCheckOf,
  tauriApi,
  toCommandError,
  usageOf,
} = await import("./ipc.js");
const { tauriTeleprompterApi } = await import("./teleprompterIpc.js");

/** The normalized error of a call that must fail. */
async function rejection(p: Promise<unknown>) {
  try {
    await p;
  } catch (e) {
    return toCommandError(e);
  }
  throw new Error("the call did not fail");
}

beforeEach(() => {
  calls.length = 0;
  reply = () => Promise.resolve([]);
});

describe("IPC wrappers", () => {
  it("call exactly the backend commands with camelCase arguments", async () => {
    await tauriApi.appInfo();
    await tauriApi.listBands();
    await tauriApi.librarySummary("b1");
    await tauriApi.listSongs("b1");
    await tauriApi.listSongs("b1", "blue");
    await tauriApi.previewBandImport("de");
    await tauriApi.refreshBandImport();
    await tauriApi.importBandSelected({
      revision: "r1",
      items: [{ id: "song:a" }, { id: "song:b", resolution: "keep_both" }],
      copyTitleSuffix: " (importiert)",
    });
    expect(calls).toEqual([
      ["app_info", undefined],
      ["list_bands", undefined],
      ["library_summary", { bandId: "b1" }],
      ["list_songs", { bandId: "b1" }],
      ["list_songs", { bandId: "b1", query: "blue" }],
      ["preview_band_import", { locale: "de" }],
      ["refresh_band_import", undefined],
      // The selection travels as one typed argument (Rust: `selection: ImportSelection`,
      // camelCase fields); never a path.
      [
        "import_band_selected",
        {
          selection: {
            revision: "r1",
            items: [{ id: "song:a" }, { id: "song:b", resolution: "keep_both" }],
            copyTitleSuffix: " (importiert)",
          },
        },
      ],
    ]);
  });

  it("call the editing commands with typed arguments, never a path", async () => {
    const song = { title: "Synthetic Song", keyNotation: "german" as const, bpm: "92.5" };
    const arrangement = { name: "Acoustic", bpmOverride: null };
    await tauriApi.songDetail("b1", "s1");
    await tauriApi.createSong("b1", song, "Standard");
    await tauriApi.updateSong("b1", "s1", "rev1", song);
    await tauriApi.songUsage("b1", "s1");
    await tauriApi.deleteSong("b1", "s1", "rev1");
    await tauriApi.createArrangement("b1", "s1", arrangement);
    await tauriApi.updateArrangement("b1", "a1", "rev2", arrangement);
    await tauriApi.duplicateArrangement("b1", "a1", "Acoustic (copy)");
    await tauriApi.arrangementUsage("b1", "a1");
    await tauriApi.deleteArrangement("b1", "a1", "rev2");
    await tauriApi.undoHistory("b1");
    await tauriApi.undoHistory("b1", 1);
    await tauriApi.undoEdit("b1", 7);
    await tauriApi.listTrash("b1");
    await tauriApi.purgeTrashItem("b1", 7);
    expect(calls).toEqual([
      ["song_detail", { bandId: "b1", songId: "s1" }],
      ["create_song", { bandId: "b1", song, arrangementName: "Standard" }],
      ["update_song", { bandId: "b1", songId: "s1", revision: "rev1", song }],
      ["song_usage", { bandId: "b1", songId: "s1" }],
      ["delete_song", { bandId: "b1", songId: "s1", revision: "rev1" }],
      ["create_arrangement", { bandId: "b1", songId: "s1", arrangement }],
      ["update_arrangement", { bandId: "b1", arrangementId: "a1", revision: "rev2", arrangement }],
      ["duplicate_arrangement", { bandId: "b1", arrangementId: "a1", name: "Acoustic (copy)" }],
      ["arrangement_usage", { bandId: "b1", arrangementId: "a1" }],
      ["delete_arrangement", { bandId: "b1", arrangementId: "a1", revision: "rev2" }],
      ["undo_history", { bandId: "b1" }],
      ["undo_history", { bandId: "b1", limit: 1 }],
      ["undo_edit", { bandId: "b1", entryId: 7 }],
      ["list_trash", { bandId: "b1" }],
      ["purge_trash_item", { bandId: "b1", entryId: 7 }],
    ]);
  });

  it("call the band settings commands with a typed notation (M3.2e)", async () => {
    await tauriApi.bandSettings("b1");
    await tauriApi.setBandKeyNotation("b1", "rev3", "german");
    expect(calls).toEqual([
      ["band_settings", { bandId: "b1" }],
      ["set_band_key_notation", { bandId: "b1", revision: "rev3", keyNotation: "german" }],
    ]);
    reply = () => Promise.reject({ code: "stale_record", message: "changed" });
    const e = await rejection(tauriApi.setBandKeyNotation("b1", "old", "english"));
    expect(e).toEqual({ code: "stale_record", message: "changed" });
  });

  it("call rename_voice with the band, revision, voice ID and name (M3.3g)", async () => {
    await tauriApi.renameVoice("b1", "rev3", "voice-2", "Synthetic Alto");
    expect(calls).toEqual([
      [
        "rename_voice",
        { bandId: "b1", revision: "rev3", voiceId: "voice-2", name: "Synthetic Alto" },
      ],
    ]);
  });

  it("keeps the structured details of editing errors (pinned like tests/ipc.rs)", async () => {
    const fields = {
      code: "invalid_input",
      message: "invalid input: title: must not be empty",
      details: {
        fields: [{ field: "title", code: "empty", problem: "must not be empty" }],
      },
    };
    reply = () => Promise.reject(fields);
    const e1 = await rejection(tauriApi.updateSong("b", "s", "r", { title: "" }));
    expect(e1).toEqual(fields);
    expect(fieldErrorsOf(e1)).toEqual(fields.details.fields);
    expect(usageOf(e1)).toBeNull();

    const usage = {
      sets: [{ id: "s1", name: "Set 1" }],
      shows: [{ id: "w1", name: "Summer Show" }],
      isDefaultArrangement: false,
      pageDrafts: 0,
      arrangements: 2,
      pages: 7,
      personalContents: 1,
    };
    const inUse = { code: "in_use", message: "the song cannot be deleted", details: { usage } };
    reply = () => Promise.reject(inUse);
    const e2 = await rejection(tauriApi.deleteSong("b", "s", "r"));
    expect(e2).toEqual(inUse);
    expect(usageOf(e2)).toEqual(usage);
    expect(fieldErrorsOf(e2)).toEqual([]);

    // The other editing codes keep the plain shape.
    for (const code of ["not_found", "stale_record", "undo_not_possible"]) {
      reply = () => Promise.reject({ code, message: "m" });
      const e = await rejection(tauriApi.undoEdit("b", 1));
      expect(e).toEqual({ code, message: "m" });
    }
    // Details of an unknown shape are dropped, the code stays.
    expect(toCommandError({ code: "in_use", message: "m", details: { usage: 7 } })).toEqual({
      code: "in_use",
      message: "m",
    });
  });

  it("call the page commands with typed arguments; the document travels as JSON text (M3.3c)", async () => {
    const doc = {
      schema: "cs.page/1",
      blocks: [
        {
          type: "lyrics" as const,
          lines: [{ spans: [{ text: "Synthetic", voice: null, bold: false }], chords: [] }],
        },
      ],
    };
    await tauriApi.pageList("b1", "a1");
    await tauriApi.createPage("b1", "a1");
    await tauriApi.createPage("b1", "a1", 0);
    await tauriApi.duplicatePage("b1", "p1");
    await tauriApi.deletePage("b1", "p1", "rev4");
    await tauriApi.reorderPages("b1", "a1", "rev5", ["p2", "p1"]);
    await tauriApi.pageDetail("b1", "p1");
    await tauriApi.saveDraft("b1", "p1", "rev4", doc);
    await tauriApi.saveDraft("b1", "p9", null, doc);
    await tauriApi.finishPage("b1", "p1", "rev4");
    await tauriApi.finishPage("b1", "p9", null);
    await tauriApi.discardDraft("b1", "p1");
    await tauriApi.pageDrafts("b1");
    expect(calls).toEqual([
      ["page_list", { bandId: "b1", arrangementId: "a1" }],
      ["create_page", { bandId: "b1", arrangementId: "a1" }],
      ["create_page", { bandId: "b1", arrangementId: "a1", position: 0 }],
      ["duplicate_page", { bandId: "b1", pageId: "p1" }],
      ["delete_page", { bandId: "b1", pageId: "p1", revision: "rev4" }],
      [
        "reorder_pages",
        { bandId: "b1", arrangementId: "a1", revision: "rev5", order: ["p2", "p1"] },
      ],
      ["page_detail", { bandId: "b1", pageId: "p1" }],
      [
        "save_draft",
        { bandId: "b1", pageId: "p1", baseRevision: "rev4", document: JSON.stringify(doc) },
      ],
      [
        "save_draft",
        { bandId: "b1", pageId: "p9", baseRevision: null, document: JSON.stringify(doc) },
      ],
      ["finish_page", { bandId: "b1", pageId: "p1", expectedRevision: "rev4" }],
      ["finish_page", { bandId: "b1", pageId: "p9", expectedRevision: null }],
      ["discard_draft", { bandId: "b1", pageId: "p1" }],
      ["page_drafts", { bandId: "b1" }],
    ]);
  });

  it("keeps the fit report of does_not_fit and the drafts of in_use (pinned like tests/ipc.rs)", async () => {
    const fitReport = {
      fits: false,
      problems: [
        {
          code: "line_too_wide",
          path: "page.document.blocks[0].lines[1]",
          block: 0,
          line: 1,
          element: null,
          chord: null,
          otherChord: null,
          excessPx: 12,
          detail: "too wide",
        },
      ],
      missingGlyphs: [],
    };
    const err = { code: "does_not_fit", message: "does not fit", details: { fitReport } };
    reply = () => Promise.reject(err);
    const e = await rejection(tauriApi.finishPage("b", "p", "r"));
    expect(e).toEqual(err);
    expect(fitReportOf(e)).toEqual(fitReport);
    expect(usageOf(e)).toBeNull();
    const drafts = [
      { pageId: "p", arrangementId: "a", arrangementName: "Standard", pageNumber: 2, savedAtMs: 5 },
    ];
    const usage = {
      sets: [],
      shows: [],
      isDefaultArrangement: false,
      pageDrafts: 1,
      drafts,
      arrangements: 0,
      pages: 1,
      personalContents: 0,
    };
    reply = () => Promise.reject({ code: "in_use", message: "m", details: { usage } });
    const e2 = await rejection(tauriApi.deletePage("b", "p", "r"));
    expect(usageOf(e2)?.drafts).toEqual(drafts);
    expect(fitReportOf(e2)).toBeNull();
  });

  it("call the band commands with typed arguments (M3.3h)", async () => {
    await tauriApi.createBand({ name: "Synthetic Band", locale: "de" });
    await tauriApi.createBand({ name: "Synthetic Band", locale: "en", keyNotation: "german" });
    await tauriApi.renameBand("b1", "rev1", "Synthetic Renamed");
    expect(calls).toEqual([
      ["create_band", { band: { name: "Synthetic Band", locale: "de" } }],
      ["create_band", { band: { name: "Synthetic Band", locale: "en", keyNotation: "german" } }],
      ["rename_band", { bandId: "b1", revision: "rev1", name: "Synthetic Renamed" }],
    ]);
  });

  it("call the set and show commands with typed arguments (M3.4b)", async () => {
    const entry = { arrangementId: null, keyOverride: "H", keyNotation: "german" as const };
    await tauriApi.setList("b1");
    await tauriApi.setDetail("b1", "s1");
    await tauriApi.createSet("b1", "Synthetic Set");
    await tauriApi.renameSet("b1", "s1", "r1", "Renamed");
    await tauriApi.duplicateSet("b1", "s1", "Copy");
    await tauriApi.setUsage("b1", "s1");
    await tauriApi.deleteSet("b1", "s1", "r1");
    await tauriApi.addSetEntry("b1", "s1", "r1", "song1", entry);
    await tauriApi.addSetEntry("b1", "s1", "r1", "song1", {}, 0);
    await tauriApi.updateSetEntry("b1", "s1", "r1", "e1", entry);
    await tauriApi.removeSetEntry("b1", "s1", "r1", "e1");
    await tauriApi.reorderSetEntries("b1", "s1", "r1", ["e2", "e1"]);
    await tauriApi.showList("b1");
    await tauriApi.showDetail("b1", "w1");
    await tauriApi.createShow("b1", { name: "Synthetic Show", date: "2026-12-31" });
    await tauriApi.updateShow("b1", "w1", "r2", { name: "Synthetic Show", venue: null });
    await tauriApi.duplicateShow("b1", "w1", "Copy");
    await tauriApi.deleteShow("b1", "w1", "r2");
    await tauriApi.addShowSet("b1", "w1", "r2", "s1");
    await tauriApi.addShowSet("b1", "w1", "r2", "s1", "Encore", 1);
    await tauriApi.updateShowSet("b1", "w1", "r2", "slot1", null);
    await tauriApi.removeShowSet("b1", "w1", "r2", "slot1");
    await tauriApi.reorderShowSets("b1", "w1", "r2", ["slot2", "slot1"]);
    await tauriApi.checkShow("b1", "w1");
    const set = { bandId: "b1", setId: "s1", revision: "r1" };
    const show = { bandId: "b1", showId: "w1", revision: "r2" };
    expect(calls).toEqual([
      ["set_list", { bandId: "b1" }],
      ["set_detail", { bandId: "b1", setId: "s1" }],
      ["create_set", { bandId: "b1", name: "Synthetic Set" }],
      ["rename_set", { ...set, name: "Renamed" }],
      ["duplicate_set", { bandId: "b1", setId: "s1", name: "Copy" }],
      ["set_usage", { bandId: "b1", setId: "s1" }],
      ["delete_set", set],
      ["add_set_entry", { ...set, songId: "song1", entry }],
      ["add_set_entry", { ...set, songId: "song1", entry: {}, position: 0 }],
      ["update_set_entry", { ...set, entryId: "e1", entry }],
      ["remove_set_entry", { ...set, entryId: "e1" }],
      ["reorder_set_entries", { ...set, order: ["e2", "e1"] }],
      ["show_list", { bandId: "b1" }],
      ["show_detail", { bandId: "b1", showId: "w1" }],
      ["create_show", { bandId: "b1", show: { name: "Synthetic Show", date: "2026-12-31" } }],
      ["update_show", { ...show, show: { name: "Synthetic Show", venue: null } }],
      ["duplicate_show", { bandId: "b1", showId: "w1", name: "Copy" }],
      ["delete_show", show],
      ["add_show_set", { ...show, setId: "s1" }],
      ["add_show_set", { ...show, setId: "s1", label: "Encore", position: 1 }],
      ["update_show_set", { ...show, slotId: "slot1", label: null }],
      ["remove_show_set", { ...show, slotId: "slot1" }],
      ["reorder_show_sets", { ...show, order: ["slot2", "slot1"] }],
      ["check_show", { bandId: "b1", showId: "w1" }],
    ]);
  });

  it("call the text import commands with the token and breaks, never lines or bytes (M3.3d)", async () => {
    await tauriApi.proposeTextImport("fr", "auto");
    await tauriApi.reproposeTextImport("text-1", "chordpro");
    await tauriApi.repaginateTextImport("text-2", [4, 9]);
    await tauriApi.importTextPages("b1", "a1", "rev1", "text-2", [4, 9]);
    await tauriApi.importTextPages("b1", "a1", "rev1", "text-2", [], 2);
    expect(calls).toEqual([
      ["propose_text_import", { locale: "fr", format: "auto" }],
      ["repropose_text_import", { token: "text-1", format: "chordpro" }],
      ["repaginate_text_import", { token: "text-2", breaks: [4, 9] }],
      [
        "import_text_pages",
        {
          bandId: "b1",
          arrangementId: "a1",
          expectedRevision: "rev1",
          token: "text-2",
          breaks: [4, 9],
        },
      ],
      [
        "import_text_pages",
        {
          bandId: "b1",
          arrangementId: "a1",
          expectedRevision: "rev1",
          token: "text-2",
          breaks: [],
          position: 2,
        },
      ],
    ]);
    for (const code of [
      "too_large",
      "binary",
      "invalid_encoding",
      "empty",
      "too_many_lines",
      "too_many_pages",
    ]) {
      expect(toCommandError({ code, message: "m" }).code).toBe(code);
    }
  });

  it("call the PDF commands with hashes, never paths or bytes (M3.5b)", async () => {
    const h1 = "a".repeat(64);
    const h2 = "b".repeat(64);
    await tauriApi.addPdf("b1", "it");
    await tauriApi.addPdfPages("b1", "a1", "rev1", { asset: h1 }, null);
    await tauriApi.addPdfPages(
      "b1",
      "a1",
      "rev1",
      { asset: h1, firstPage: 2, lastPage: 3, fit: "width" },
      0,
    );
    const request = { oldAsset: h1, newAsset: h2, mapping: [{ oldPage: 3, newPage: null }] };
    await tauriApi.previewPdfReplacement("b1", request);
    await tauriApi.replacePdf("b1", request, "prev1");
    await tauriApi.assetList("b1");
    await tauriApi.unreferencedAssets("b1");
    await tauriApi.assetBytes("b1", h1);
    const move = { personalContentId: "p1", oldAsset: h1, newAsset: h2 };
    await tauriApi.personalOnReplacedPdfs("b1");
    await tauriApi.previewPersonalPdfMove("b1", move);
    await tauriApi.movePersonalPdf("b1", move, "prev2");
    expect(calls).toEqual([
      ["add_pdf", { bandId: "b1", locale: "it" }],
      [
        "add_pdf_pages",
        { bandId: "b1", arrangementId: "a1", expectedRevision: "rev1", input: { asset: h1 } },
      ],
      [
        "add_pdf_pages",
        {
          bandId: "b1",
          arrangementId: "a1",
          expectedRevision: "rev1",
          input: { asset: h1, firstPage: 2, lastPage: 3, fit: "width" },
          position: 0,
        },
      ],
      ["preview_pdf_replacement", { bandId: "b1", request }],
      ["replace_pdf", { bandId: "b1", request, expectedRevision: "prev1" }],
      ["asset_list", { bandId: "b1" }],
      ["unreferenced_assets", { bandId: "b1" }],
      ["asset_bytes", { bandId: "b1", hash: h1 }],
      ["personal_on_replaced_pdfs", { bandId: "b1" }],
      ["preview_personal_pdf_move", { bandId: "b1", request: move }],
      ["move_personal_pdf", { bandId: "b1", request: move, expectedRevision: "prev2" }],
    ]);
    for (const code of [
      "pdf_empty",
      "pdf_too_large",
      "not_a_pdf",
      "pdf_encrypted",
      "pdf_malformed",
      "pdf_unsupported",
    ]) {
      expect(toCommandError({ code, message: "m" }).code).toBe(code);
    }
  });

  it("create canvas pages and add images with typed arguments only (M3.6c)", async () => {
    await tauriApi.createCanvasPage("b1", "a1");
    await tauriApi.createCanvasPage("b1", "a1", 2);
    await tauriApi.addImage("b1", "fr");
    expect(calls).toEqual([
      ["create_canvas_page", { bandId: "b1", arrangementId: "a1" }],
      ["create_canvas_page", { bandId: "b1", arrangementId: "a1", position: 2 }],
      ["add_image", { bandId: "b1", locale: "fr" }],
    ]);
    for (const code of [
      "image_empty",
      "image_too_large",
      "not_an_image",
      "image_unsupported",
      "image_malformed",
      "image_dimensions_too_large",
    ]) {
      expect(toCommandError({ code, message: "m" }).code).toBe(code);
    }
    // Canvas fit problems keep their element in the `does_not_fit` details.
    const problem = {
      code: "unknown_asset",
      path: "page.document.blocks[0].elements[2].kind.asset",
      block: 0,
      line: null,
      element: 2,
      chord: null,
      otherChord: null,
      excessPx: null,
      detail: "x",
    };
    const err = toCommandError({
      code: "does_not_fit",
      message: "m",
      details: { fitReport: { fits: false, problems: [problem], missingGlyphs: [] } },
    });
    expect(fitReportOf(err)?.problems).toEqual([problem]);
  });

  it("export ChordPro with typed arguments only, never a path (M3.7b)", async () => {
    await tauriApi.exportChordPro("b1", "a1", "es");
    expect(calls).toEqual([
      ["export_chordpro", { bandId: "b1", arrangementId: "a1", locale: "es" }],
    ]);
    expect(toCommandError({ code: "target_in_library", message: "m" }).code).toBe(
      "target_in_library",
    );
  });

  it("drive the teleprompter with typed arguments only (M3.7c)", async () => {
    await tauriApi.teleprompterState("b1");
    await tauriApi.teleprompterOpen("b1", "sh1");
    await tauriApi.openTeleprompterWindow("b1", "it");
    const tp = tauriTeleprompterApi;
    await tp.teleprompterState("b1");
    await tp.teleprompterOpen("b1", "sh1");
    await tp.teleprompterApply("b1", { action: "next_page" }, null);
    await tp.teleprompterApply("b1", { action: "blackout", args: { on: true } }, 7);
    await tp.teleprompterSnapshot("b1", "a".repeat(64));
    await tp.teleprompterAssetBytes("b1", "b".repeat(64));
    await tp.teleprompterCheck("b1");
    await tp.teleprompterReload("b1", "c".repeat(64));
    await tp.teleprompterClose("b1");
    await tp.teleprompterFullscreen(true);
    await tp.showList("b1");
    expect(calls).toEqual([
      ["teleprompter_state", { bandId: "b1" }],
      ["teleprompter_open", { bandId: "b1", showId: "sh1" }],
      ["open_teleprompter_window", { bandId: "b1", locale: "it" }],
      ["teleprompter_state", { bandId: "b1" }],
      ["teleprompter_open", { bandId: "b1", showId: "sh1" }],
      // Pedal/keyboard steps carry no revision; clicks carry the one shown.
      [
        "teleprompter_apply",
        { bandId: "b1", action: { action: "next_page" }, expectedRevision: null },
      ],
      [
        "teleprompter_apply",
        { bandId: "b1", action: { action: "blackout", args: { on: true } }, expectedRevision: 7 },
      ],
      ["teleprompter_snapshot", { bandId: "b1", snapshotId: "a".repeat(64) }],
      ["teleprompter_asset_bytes", { bandId: "b1", hash: "b".repeat(64) }],
      ["teleprompter_check", { bandId: "b1" }],
      ["teleprompter_reload", { bandId: "b1", expectedSnapshotId: "c".repeat(64) }],
      ["teleprompter_close", { bandId: "b1" }],
      ["teleprompter_fullscreen", { on: true }],
      ["show_list", { bandId: "b1" }],
    ]);
  });

  it("call the member and personal content commands with typed arguments (M3.9b)", async () => {
    const member = {
      displayName: "Rao",
      instruments: ["Bass"],
      role: "member" as const,
      active: true,
    };
    const body = { type: "chordpro" as const, content: "[Am]x" };
    const request = {
      memberId: "m1",
      arrangementId: "a1",
      asset: "e".repeat(64),
      pdfPages: [1, 2],
      firstPage: 1,
      lastPage: 2,
      mode: "one_each" as const,
      fit: "page" as const,
    };
    await tauriApi.memberList("b1");
    await tauriApi.createMember("b1", member);
    await tauriApi.updateMember("b1", "m1", "r1", member);
    await tauriApi.memberUsage("b1", "m1");
    await tauriApi.deleteMember("b1", "m1", "r1");
    await tauriApi.memberView("b1", "m1", "a1");
    await tauriApi.personalItems("b1", "m1");
    await tauriApi.personalDetail("b1", "c1");
    await tauriApi.createPersonal("b1", "m1", "a1", { scope: "song" }, body);
    await tauriApi.makeOwnVersion("b1", "m1", "p1");
    await tauriApi.savePersonalDraft("b1", "c1", null, body);
    await tauriApi.finishPersonal("b1", "c1", "r2");
    await tauriApi.discardPersonalDraft("b1", "c1");
    await tauriApi.personalDrafts("b1");
    await tauriApi.deletePersonal("b1", "c1", "r2");
    await tauriApi.retargetPersonal("b1", "c1", "r2", { scope: "page", pageId: "p2" });
    await tauriApi.unreferencedPersonal("b1", null);
    await tauriApi.unreferencedPersonal("b1", "m1");
    await tauriApi.previewPdfAssignment("b1", request);
    await tauriApi.assignPdf("b1", request, "r3");
    await tauriApi.teleprompterOpenAs("b1", "sh1", "m1");
    await tauriApi.teleprompterOpenAs("b1", "sh1", null);
    await tauriTeleprompterApi.teleprompterPersonalLayer("b1", "d".repeat(64));
    // The body travels as JSON text, like page documents.
    const json = JSON.stringify(body);
    expect(calls).toEqual([
      ["member_list", { bandId: "b1" }],
      ["create_member", { bandId: "b1", member }],
      ["update_member", { bandId: "b1", memberId: "m1", revision: "r1", member }],
      ["member_usage", { bandId: "b1", memberId: "m1" }],
      ["delete_member", { bandId: "b1", memberId: "m1", revision: "r1" }],
      ["member_view", { bandId: "b1", memberId: "m1", arrangementId: "a1" }],
      ["personal_items", { bandId: "b1", memberId: "m1" }],
      ["personal_detail", { bandId: "b1", personalContentId: "c1" }],
      [
        "create_personal",
        {
          bandId: "b1",
          memberId: "m1",
          arrangementId: "a1",
          target: { scope: "song" },
          body: json,
        },
      ],
      ["make_own_version", { bandId: "b1", memberId: "m1", pageId: "p1" }],
      [
        "save_personal_draft",
        { bandId: "b1", personalContentId: "c1", baseRevision: null, body: json },
      ],
      ["finish_personal", { bandId: "b1", personalContentId: "c1", expectedRevision: "r2" }],
      ["discard_personal_draft", { bandId: "b1", personalContentId: "c1" }],
      ["personal_drafts", { bandId: "b1" }],
      ["delete_personal", { bandId: "b1", personalContentId: "c1", revision: "r2" }],
      [
        "retarget_personal",
        {
          bandId: "b1",
          personalContentId: "c1",
          revision: "r2",
          target: { scope: "page", pageId: "p2" },
        },
      ],
      ["unreferenced_personal", { bandId: "b1" }],
      ["unreferenced_personal", { bandId: "b1", memberId: "m1" }],
      ["preview_pdf_assignment", { bandId: "b1", request }],
      ["assign_pdf", { bandId: "b1", request, expectedRevision: "r3" }],
      ["teleprompter_open_as", { bandId: "b1", showId: "sh1", memberId: "m1" }],
      ["teleprompter_open_as", { bandId: "b1", showId: "sh1", memberId: null }],
      ["teleprompter_personal_layer", { bandId: "b1", layerId: "d".repeat(64) }],
    ]);
    expect(toCommandError({ code: "personal_not_loadable", message: "m" }).code).toBe(
      "personal_not_loadable",
    );
  });

  it("reads the show check of an unloadable show (M3.7c)", () => {
    const check = { showId: "sh1", loadable: false, unfitPages: [], error: null, warnings: [] };
    const err = toCommandError({
      code: "show_not_loadable",
      message: "m",
      details: { showCheck: check },
    });
    expect(err.code).toBe("show_not_loadable");
    expect(showCheckOf(err)).toEqual(check);
    expect(showCheckOf(toCommandError({ code: "show_not_loadable", message: "m" }))).toBeNull();
  });

  it("call the sharing commands with typed arguments; no token comes back (M4.5b)", async () => {
    await tauriApi.sharingOverview();
    await tauriApi.signIn("https://band-host.example", null, "de");
    await tauriApi.cancelSignIn();
    await tauriApi.signInLink();
    await tauriApi.startDeviceSignIn("github.com");
    await tauriApi.openDevicePage();
    await tauriApi.waitDeviceSignIn();
    await tauriApi.memberInvitations("b1");
    await tauriApi.signInWithToken("https://band-host.example", "client", "t0k");
    await tauriApi.signOut("https://band-host.example", 7);
    await tauriApi.openHostPage({ page: "applications", host: "https://band-host.example" });
    await tauriApi.openHostPage({ page: "library", bandId: "b1" });
    await tauriApi.bandSharing("b1");
    await tauriApi.shareBand("b1", "https://band-host.example", 7);
    await tauriApi.cancelBandSetup("b1");
    await tauriApi.discardBandSetup("b1");
    await tauriApi.readInvite("pasted text");
    await tauriApi.findInviteByCode("ABCDE-FGHJK", "https://band-host.example", 7);
    await tauriApi.previewJoin("pasted text", 7);
    await tauriApi.previewJoin("ABCDE-FGHJK", 7, "https://band-host.example");
    await tauriApi.joinBand("pasted text", 7, null);
    await tauriApi.joinBand("pasted text", 7, "m2");
    await tauriApi.joinBand("ABCDE-FGHJK", 7, null, "https://band-host.example");
    await tauriApi.joinBand("pasted text", 7, null, null, 2048);
    await tauriApi.findHostUser("b1", "sam");
    await tauriApi.inviteMember("b1", "Sam", "sam", null);
    await tauriApi.inviteAgain("b1", "m2");
    await tauriApi.syncNow("b1");
    await tauriApi.autoSync();
    await tauriApi.removeBandMember("b1", "m2", "rev");
    await tauriApi.reviewItems("b1");
    await tauriApi.reviewCounts("b1");
    await tauriApi.resolveVersions("b1", "i1", "keep_mine");
    await tauriApi.resolveVersions("b1", "i1", "keep_both", "Copy");
    await tauriApi.resolveRemovals("b1", "r1", "accept");
    await tauriApi.diagnostics();
    expect(calls).toEqual([
      ["sharing_overview", undefined],
      ["sign_in", { host: "https://band-host.example", clientId: null, locale: "de" }],
      ["cancel_sign_in", undefined],
      ["sign_in_link", undefined],
      ["start_device_sign_in", { host: "github.com" }],
      ["open_device_page", undefined],
      ["wait_device_sign_in", undefined],
      ["member_invitations", { bandId: "b1" }],
      [
        "sign_in_with_token",
        { host: "https://band-host.example", clientId: "client", token: "t0k" },
      ],
      ["sign_out", { host: "https://band-host.example", userId: 7 }],
      ["open_host_page", { target: { page: "applications", host: "https://band-host.example" } }],
      ["open_host_page", { target: { page: "library", bandId: "b1" } }],
      ["band_sharing", { bandId: "b1" }],
      ["share_band", { bandId: "b1", host: "https://band-host.example", userId: 7 }],
      ["cancel_band_setup", { bandId: "b1" }],
      ["discard_band_setup", { bandId: "b1" }],
      ["read_invite", { text: "pasted text" }],
      [
        "find_invite_by_code",
        { text: "ABCDE-FGHJK", host: "https://band-host.example", userId: 7 },
      ],
      ["preview_join", { text: "pasted text", userId: 7 }],
      ["preview_join", { text: "ABCDE-FGHJK", userId: 7, host: "https://band-host.example" }],
      ["join_band", { text: "pasted text", userId: 7, member: null }],
      ["join_band", { text: "pasted text", userId: 7, member: "m2" }],
      [
        "join_band",
        { text: "ABCDE-FGHJK", userId: 7, member: null, host: "https://band-host.example" },
      ],
      ["join_band", { text: "pasted text", userId: 7, member: null, confirmedSizeKib: 2048 }],
      ["find_host_user", { bandId: "b1", login: "sam" }],
      ["invite_member", { bandId: "b1", displayName: "Sam", login: "sam", memberId: null }],
      ["invite_again", { bandId: "b1", memberId: "m2" }],
      ["sync_now", { bandId: "b1" }],
      ["auto_sync", undefined],
      ["remove_band_member", { bandId: "b1", memberId: "m2", revision: "rev" }],
      ["review_items", { bandId: "b1" }],
      ["review_counts", { bandId: "b1" }],
      ["resolve_versions", { bandId: "b1", itemId: "i1", choice: "keep_mine" }],
      ["resolve_versions", { bandId: "b1", itemId: "i1", choice: "keep_both", copyName: "Copy" }],
      ["resolve_removals", { bandId: "b1", reviewId: "r1", choice: "accept" }],
      ["diagnostics", undefined],
    ]);
  });

  it("keeps the member candidates and the host of sharing errors (pinned like tests/sharing.rs)", () => {
    const who = toCommandError({
      code: "who_are_you",
      message: "m",
      details: { members: [{ id: "m2", displayName: "Sam" }] },
    });
    expect(who.code).toBe("who_are_you");
    expect(candidatesOf(who)).toEqual([{ id: "m2", displayName: "Sam" }]);
    const signIn = toCommandError({
      code: "sign_in_required",
      message: "m",
      details: { host: "https://band-host.example" },
    });
    expect(hostOf(signIn)).toBe("https://band-host.example");
    expect(candidatesOf(signIn)).toEqual([]);
    expect(hostOf(toCommandError({ code: "offline", message: "m" }))).toBeNull();
  });

  it("normalizes rejections to command errors", async () => {
    reply = () => Promise.reject({ code: "refused", message: "import refused: x" });
    await expect(tauriApi.previewBandImport("en")).rejects.toEqual({
      code: "refused",
      message: "import refused: x",
    });
    reply = () => Promise.reject({ code: "stale_preview", message: "changed since the preview" });
    await expect(tauriApi.importBandSelected({ revision: "r", items: [] })).rejects.toEqual({
      code: "stale_preview",
      message: "changed since the preview",
    });
    // ACL denials and other failures arrive as plain strings.
    expect(toCommandError("Command list_bands not allowed by ACL")).toEqual({
      code: "failed",
      message: "Command list_bands not allowed by ACL",
    });
    expect(toCommandError({ code: "weird", message: "m" }).code).toBe("failed");
    expect(toCommandError(new Error("boom"))).toEqual({ code: "failed", message: "boom" });
  });
});
