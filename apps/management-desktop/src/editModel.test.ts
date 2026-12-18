import { describe, expect, it } from "vitest";
import {
  actionText,
  applyStash,
  arrangementDirty,
  arrangementFailed,
  arrangementInputFromForm,
  arrangementReloaded,
  blockerLines,
  setShowLines,
  blocksDelete,
  convertKeyText,
  displayKey,
  discardStash,
  editorDirty,
  editorInvalid,
  editorLoaded,
  editorNotation,
  editorRefreshed,
  editorReloaded,
  editorSaved,
  editorSaveFailed,
  fieldMessages,
  formatDuration,
  formChanged,
  formFieldOf,
  groupFieldErrors,
  isTextField,
  isUndoShortcut,
  loadingEditor,
  newSongEditor,
  newSongForm,
  NEW_SONG_DEFAULTS,
  normalizeBpm,
  openArrangementCreate,
  openArrangementDuplicate,
  openArrangementEdit,
  otherFieldLines,
  parseDuration,
  parseTags,
  setArrangementField,
  setEditorNotation,
  setSongField,
  songDirty,
  songFormFromDetail,
  songInputFromForm,
  stashDiff,
  trashItemText,
  trashLines,
  undoOffer,
  type SongEditorState,
} from "./editModel.js";
import {
  ARR_DEFAULT,
  ARR_LIVE,
  arrangement,
  liveArrangement,
  SONG_ID,
  songDetail,
  undoEntry,
  usage,
} from "./editFixtures.js";
import { LOCALES, MESSAGES, t, type MessageKey } from "./i18n.js";
import type { CommandError, EditAction } from "./ipc.js";

const loaded = (): SongEditorState =>
  editorLoaded(loadingEditor(songDetail().id), songDetail(), "en");

const stale: CommandError = { code: "stale_record", message: "the song was changed" };
const invalid: CommandError = {
  code: "invalid_input",
  message: "invalid input",
  details: {
    fields: [
      { field: "title", code: "empty", problem: "must not be empty" },
      { field: "durationS", code: "out_of_range", problem: "1–7200" },
      { field: "tags[1]", code: "duplicate", problem: "duplicate value encore" },
      { field: "arrangementName", code: "too_long", problem: "at most 200" },
    ],
  },
};

describe("form values", () => {
  it("parses and formats durations as m:ss or seconds", () => {
    expect(parseDuration("")).toBeNull();
    expect(parseDuration("  ")).toBeNull();
    expect(parseDuration("3:45")).toBe(225);
    expect(parseDuration(" 225 ")).toBe(225);
    expect(parseDuration("120:00")).toBe(7200);
    expect(parseDuration("0:05")).toBe(5);
    for (const bad of ["3:60", "3:5", "abc", "-1", "3.45", "1:02:03", "1234567"]) {
      expect(parseDuration(bad), bad).toBeUndefined();
    }
    expect(formatDuration(225)).toBe("3:45");
    expect(formatDuration(5)).toBe("0:05");
    expect(formatDuration(7200)).toBe("120:00");
  });

  it("splits tags at commas and converts a decimal comma", () => {
    expect(parseTags(" ballad, encore ,, ")).toEqual(["ballad", "encore"]);
    expect(parseTags("")).toEqual([]);
    expect(normalizeBpm(" 92,5 ")).toBe("92.5");
    expect(normalizeBpm("128")).toBe("128");
  });

  it("loads a song into the form in the UI language", () => {
    expect(songFormFromDetail(songDetail(), "de")).toEqual({
      title: "Synthetic Blue Hour",
      artist: "The Synthetics",
      duration: "3:45",
      key: "F#m",
      keyNotation: "english",
      bpm: "92,5",
      timeSignature: "6/8",
      tags: "ballad, encore",
      notes: "Count in twice.",
      defaultArrangementId: ARR_DEFAULT,
    });
    const blank = songFormFromDetail(
      songDetail({ artist: null, durationS: null, key: null, bpm: null, tags: [], notes: null }),
      "en",
    );
    expect(blank).toMatchObject({ artist: "", duration: "", key: "", bpm: "", tags: "" });
  });

  it("builds the IPC input: trimmed, blanks are unknown, decimal point", () => {
    const form = {
      ...songFormFromDetail(songDetail(), "de"),
      title: "  Synthetic Blue Hour (v2) ",
      artist: "  ",
      key: "H",
      keyNotation: "german" as const,
      notes: "  Keep spaces inside.\n",
    };
    expect(songInputFromForm(form, false)).toEqual({
      input: {
        title: "Synthetic Blue Hour (v2)",
        artist: null,
        durationS: 225,
        key: "H",
        keyNotation: "german",
        bpm: "92.5",
        timeSignature: "6/8",
        tags: ["ballad", "encore"],
        notes: "  Keep spaces inside.\n",
        defaultArrangementId: ARR_DEFAULT,
      },
    });
    // A new song never sends a default arrangement.
    const created = songInputFromForm(form, true);
    expect("input" in created && created.input.defaultArrangementId).toBeNull();
    // A duration that is not understood is reported before anything is sent.
    const bad = songInputFromForm({ ...form, duration: "three minutes" }, false);
    expect(bad).toEqual({
      errors: { duration: [{ field: "durationS", code: "unparsable", problem: "" }] },
    });
  });

  it("builds the arrangement input", () => {
    expect(
      arrangementInputFromForm({
        name: " Acoustic ",
        keyOverride: "",
        keyNotation: "english",
        bpmOverride: "80,25",
        notes: " ",
      }),
    ).toEqual({
      name: "Acoustic",
      keyOverride: null,
      keyNotation: "english",
      bpmOverride: "80.25",
      notes: null,
    });
  });
});

describe("field errors", () => {
  it("groups backend errors by form field", () => {
    expect(formFieldOf("durationS")).toBe("duration");
    expect(formFieldOf("tags[12]")).toBe("tags");
    expect(formFieldOf("keyOverride")).toBe("keyOverride");
    const grouped = groupFieldErrors(invalid);
    expect(Object.keys(grouped).sort()).toEqual(["arrangementName", "duration", "tags", "title"]);
    expect(groupFieldErrors(stale)).toEqual({});
  });

  it("localizes messages per field: the problem, then how to fix it", () => {
    const g = groupFieldErrors(invalid);
    expect(fieldMessages("en", "title", g.title)).toEqual(["Please enter a value."]);
    expect(fieldMessages("en", "duration", g.duration)).toEqual([
      "This value is outside the allowed range.",
      "Use minutes:seconds (e.g. 3:45), from 0:01 to 120:00.",
    ]);
    expect(fieldMessages("de", "tags", g.tags)[0]).toBe("Das kommt mehrfach vor.");
    expect(fieldMessages("en", "notes", undefined)).toEqual([]);
    // Unknown codes fall back to "not valid".
    expect(
      fieldMessages("en", "artist", [{ field: "artist", code: "weird" as "invalid", problem: "" }]),
    ).toEqual(["This value is not valid."]);
    // Errors without an input in the form are listed in the notice.
    expect(otherFieldLines("en", g, ["title", "duration", "tags"])).toEqual([
      "arrangementName: at most 200",
    ]);
  });

  it("has a message for every field error code in every locale", () => {
    for (const code of [
      "empty",
      "too_long",
      "out_of_range",
      "duplicate",
      "unparsable",
      "not_allowed",
      "invalid",
    ]) {
      for (const l of LOCALES) expect(MESSAGES[l][`fieldError.${code}` as MessageKey]).toBeTruthy();
    }
  });
});

describe("new song defaults (owner, M3 gate 2026-12-11)", () => {
  it("are 4:00, E minor, 120 BPM and 4/4, the key stored in English", () => {
    expect(NEW_SONG_DEFAULTS).toEqual({
      durationS: 240,
      key: "Em",
      bpm: "120",
      timeSignature: "4/4",
    });
  });

  it("prefill the new-song form; the rest stays blank and nothing counts as unsaved", () => {
    const s = newSongEditor();
    expect(s.form).toEqual({
      title: "",
      artist: "",
      duration: "4:00",
      key: "Em",
      keyNotation: "english",
      bpm: "120",
      timeSignature: "4/4",
      tags: "",
      notes: "",
      defaultArrangementId: "",
    });
    expect(s.base).toEqual(s.form);
    expect(editorDirty(s)).toBe(false);
  });

  it("are sent with the create unless the user changed them", () => {
    const s = setSongField(newSongEditor(), "title", "Synthetic Song");
    const built = songInputFromForm(s.form, true);
    expect(built).toEqual({
      input: {
        title: "Synthetic Song",
        artist: null,
        durationS: 240,
        key: "Em",
        keyNotation: "english",
        bpm: "120",
        timeSignature: "4/4",
        tags: [],
        notes: null,
        defaultArrangementId: null,
      },
    });
    const edited = setSongField(setSongField(s, "bpm", "92,5"), "duration", "3:15");
    const input = songInputFromForm(edited.form, true);
    expect(input).toMatchObject({ input: { bpm: "92.5", durationS: 195, key: "Em" } });
  });

  it("can be cleared one by one: a cleared value is sent as none", () => {
    let s = setSongField(newSongEditor(), "title", "Synthetic Song");
    for (const f of ["duration", "key", "bpm", "timeSignature"] as const) {
      s = setSongField(s, f, "");
      expect(songDirty(s)).toBe(true);
    }
    expect(songInputFromForm(s.form, true)).toMatchObject({
      input: { durationS: null, key: null, bpm: null, timeSignature: null },
    });
    // Clearing only one keeps the others.
    const one = setSongField(newSongEditor(), "key", "");
    expect(songInputFromForm(one.form, true)).toMatchObject({
      input: { durationS: 240, key: null, bpm: "120", timeSignature: "4/4" },
    });
  });

  it("show the key in the notation in effect and send it in that notation", () => {
    for (const notation of ["english", "german"] as const) {
      const s = newSongEditor(notation, "de");
      expect(s.form.key).toBe(displayKey(NEW_SONG_DEFAULTS.key, notation));
      expect(s.form.keyNotation).toBe(notation);
      expect(songDirty(s)).toBe(false);
      // The backend reads the key in the sent notation: E minor either way.
      expect(songInputFromForm(s.form, true)).toMatchObject({
        input: { key: "Em", keyNotation: notation },
      });
    }
    // Switching the notation re-spells the prefilled key and keeps the form clean.
    const switched = setEditorNotation(newSongEditor("english"), "german");
    expect(switched.form).toMatchObject({ key: "Em", keyNotation: "german" });
    expect(songDirty(switched)).toBe(false);
    // The spelling goes through the notation conversion (as for any stored key).
    expect(newSongForm("german").key).toBe(convertKeyText("Em", "english", "german"));
  });

  it("use the locale's decimal sign for the tempo (whole numbers look the same)", () => {
    expect(newSongForm("english", "de").bpm).toBe("120");
    expect(newSongForm("english", "fr").duration).toBe("4:00");
  });

  it("never touch an existing song: loading shows its own (empty) values", () => {
    const s = editorLoaded(
      loadingEditor(SONG_ID),
      songDetail({ durationS: null, key: null, bpm: null, timeSignature: null }),
      "en",
    );
    expect(s.form).toMatchObject({ duration: "", key: "", bpm: "", timeSignature: "" });
  });
});

describe("song editor state", () => {
  it("starts with the defaults for a new song and loading for an existing one", () => {
    expect(newSongEditor().songId).toBeNull();
    expect(editorDirty(newSongEditor())).toBe(false);
    expect(loadingEditor("s").busy).toBe("load");
    const s = loaded();
    expect(s.revision).toBe("rev-song-1");
    expect(s.busy).toBeNull();
    expect(editorDirty(s)).toBe(false);
  });

  it("tracks unsaved changes and clears a field's errors when it is edited", () => {
    let s = editorSaveFailed(loaded(), invalid, "en");
    expect(s.errors.title).toHaveLength(1);
    s = setSongField(s, "title", "New title");
    expect(s.errors.title).toBeUndefined();
    expect(s.errors.duration).toHaveLength(1);
    expect(songDirty(s)).toBe(true);
    s = setSongField(s, "title", "Synthetic Blue Hour");
    expect(songDirty(s)).toBe(false);
  });

  it("keeps the typed values when a save is refused", () => {
    const typed = setSongField(loaded(), "title", "");
    const bad = editorSaveFailed(typed, invalid, "en");
    expect(bad.form.title).toBe("");
    expect(bad.notice?.lines).toEqual(["Please check the marked fields. Nothing was saved."]);
    expect(bad.stale).toBe(false);
    const st = editorSaveFailed(setSongField(loaded(), "artist", "Mine"), stale, "en");
    expect(st.form.artist).toBe("Mine");
    expect(st.stale).toBe(true);
    expect(st.revision).toBe("rev-song-1");
    expect(st.notice?.kind).toBe("error");
    expect(editorDirty(st)).toBe(true);
    const other = editorSaveFailed(typed, { code: "failed", message: "disk" }, "en");
    expect(other.notice?.lines).toEqual(["Something went wrong.", "Details: disk"]);
    const local = editorInvalid(typed, { duration: [] }, "en");
    expect(local.notice?.kind).toBe("error");
  });

  it("after a stale refusal, reload shows the stored version and keeps the user's changes", () => {
    // The user changed the artist and the BPM; meanwhile someone changed the title and notes.
    let s = setSongField(loaded(), "artist", "My Artist");
    s = setSongField(s, "bpm", "100");
    s = editorSaveFailed(s, stale, "en");
    const newer = songDetail({
      revision: "rev-song-2",
      title: "Synthetic Blue Hour (remaster)",
      notes: "Changed elsewhere.",
    });
    s = editorReloaded(s, newer, "en");
    expect(s.form.title).toBe("Synthetic Blue Hour (remaster)");
    expect(s.form.artist).toBe("The Synthetics");
    expect(s.revision).toBe("rev-song-2");
    expect(s.stale).toBe(false);
    expect(s.stash).toEqual({ artist: "My Artist", bpm: "100" });
    expect(stashDiff(s)).toEqual(["artist", "bpm"]);
    expect(s.notice?.kind).toBe("info");
    // The stash counts as unsaved: leaving asks first.
    expect(editorDirty(s)).toBe(true);
    // Re-applying changes only the user's fields – never reverts the other change.
    const applied = applyStash(s);
    expect(applied.form.title).toBe("Synthetic Blue Hour (remaster)");
    expect(applied.form.notes).toBe("Changed elsewhere.");
    expect(applied.form.artist).toBe("My Artist");
    expect(applied.form.bpm).toBe("100");
    expect(applied.stash).toBeNull();
    expect(songDirty(applied)).toBe(true);
    // Discarding is explicit.
    const dropped = discardStash(s);
    expect(dropped.stash).toBeNull();
    expect(editorDirty(dropped)).toBe(false);
  });

  it("does not stash anything when the user's values equal the stored version", () => {
    let s = setSongField(loaded(), "artist", "Same Elsewhere");
    s = editorSaveFailed(s, stale, "en");
    s = editorReloaded(s, songDetail({ revision: "rev-song-2", artist: "Same Elsewhere" }), "en");
    expect(s.stash).toBeNull();
    expect(editorDirty(s)).toBe(false);
  });

  it("falls back to the stored default arrangement if the stashed one is gone", () => {
    let s = setSongField(loaded(), "defaultArrangementId", ARR_LIVE);
    s = editorSaveFailed(s, stale, "en");
    const withoutLive = songDetail({
      revision: "rev-song-2",
      notes: "x",
      arrangements: [arrangement()],
    });
    s = editorReloaded(s, withoutLive, "en");
    expect(applyStash(s).form.defaultArrangementId).toBe(ARR_DEFAULT);
  });

  it("follows outside changes only while the form has no unsaved changes", () => {
    const newer = songDetail({ revision: "rev-song-3", title: "Undone title" });
    const clean = editorRefreshed(loaded(), newer, "en");
    expect(clean.form.title).toBe("Undone title");
    expect(clean.revision).toBe("rev-song-3");
    const typed = setSongField(loaded(), "title", "Typing…");
    const kept = editorRefreshed(typed, newer, "en");
    expect(kept.form.title).toBe("Typing…");
    // The save is still checked against the version the user started from.
    expect(kept.revision).toBe("rev-song-1");
    expect(kept.detail?.revision).toBe("rev-song-3");
  });

  it("never drops kept values with a save: only a changed form can be saved", () => {
    let s = setSongField(loaded(), "artist", "My Artist");
    s = editorSaveFailed(s, stale, "en");
    s = editorReloaded(s, songDetail({ revision: "rev-song-2", notes: "Elsewhere" }), "en");
    // Only the stash is pending: nothing to save (the button is disabled).
    expect(formChanged(s)).toBe(false);
    expect(editorDirty(s)).toBe(true);
    // The user changes another field and saves without applying the stash: it stays.
    s = setSongField(s, "key", "Am");
    expect(formChanged(s)).toBe(true);
    s = editorSaved(s, songDetail({ revision: "rev-song-3", notes: "Elsewhere", key: "Am" }), "en");
    expect(s.stash).toEqual({ artist: "My Artist" });
    expect(editorDirty(s)).toBe(true);
  });

  it("shows what is stored after a save", () => {
    let s = setSongField(loaded(), "title", "Saved title");
    s = editorSaved(s, songDetail({ revision: "rev-song-2", title: "Saved title" }), "en");
    expect(editorDirty(s)).toBe(false);
    expect(s.revision).toBe("rev-song-2");
    expect(s.notice).toBeNull();
  });
});

describe("arrangement form", () => {
  const live = liveArrangement();

  it("opens create, edit and duplicate forms", () => {
    expect(openArrangementCreate().form.name).toBe("");
    const edit = openArrangementEdit(live, "de");
    expect(edit.form).toEqual({
      name: "Live (long intro)",
      keyOverride: "Gm",
      keyNotation: "english",
      bpmOverride: "96",
      notes: "",
    });
    expect(edit.revision).toBe("rev-arr-2");
    expect(arrangementDirty(edit)).toBe(false);
    const dup = openArrangementDuplicate(live, "de");
    expect(dup.form.name).toBe("Live (long intro) (Kopie)");
    // The suggested name is not something the user typed.
    expect(arrangementDirty(dup)).toBe(false);
    expect(arrangementDirty(setArrangementField(dup, "name", "Other"))).toBe(true);
  });

  it("counts as unsaved editor changes", () => {
    const s = {
      ...loaded(),
      arrangement: setArrangementField(openArrangementCreate(), "name", "A"),
    };
    expect(songDirty(s)).toBe(false);
    expect(editorDirty(s)).toBe(true);
  });

  it("keeps the typed values on refusal and takes the new revision after a reload", () => {
    let e = setArrangementField(openArrangementEdit(live, "en"), "name", "Live (short)");
    e = arrangementFailed(e, { code: "stale_record", message: "changed" }, "en");
    expect(e.stale).toBe(true);
    expect(e.form.name).toBe("Live (short)");
    const newer = songDetail({
      arrangements: [
        arrangement(),
        { ...live, revision: "rev-arr-9", name: "Live (renamed elsewhere)" },
      ],
    });
    const r = arrangementReloaded(e, newer, "en");
    expect(r.revision).toBe("rev-arr-9");
    expect(r.form.name).toBe("Live (short)");
    expect(r.stale).toBe(false);
    expect(r.notice?.lines[0]).toContain("Live (renamed elsewhere)");
    // The arrangement is gone: the values stay, the form says so.
    const gone = arrangementReloaded(e, songDetail({ arrangements: [arrangement()] }), "en");
    expect(gone.form.name).toBe("Live (short)");
    expect(gone.notice?.lines[0]).toContain("no longer exists");
    const bad = arrangementFailed(e, invalid, "en");
    expect(Object.keys(bad.errors)).toContain("title");
  });
});

describe("delete confirmation", () => {
  it("blocks for the default arrangement and with drafts, not for sets (M3.4a rule)", () => {
    expect(blocksDelete(usage())).toBe(false);
    // Sets do not block: the delete removes those entries in the same undoable step.
    expect(blocksDelete(usage({ sets: [{ id: "s", name: "Set 1" }], setEntries: 2 }))).toBe(false);
    expect(blocksDelete(usage({ isDefaultArrangement: true }))).toBe(true);
    expect(blocksDelete(usage({ pageDrafts: 1 }))).toBe(true);
    const u = usage({
      sets: [{ id: "s", name: "Set 1" }],
      shows: [
        { id: "a", name: "Summer Show" },
        { id: "b", name: "Club Night" },
      ],
      isDefaultArrangement: true,
      pageDrafts: 2,
    });
    expect(blockerLines("en", u)).toEqual([
      "It is the song’s default arrangement. Choose another default arrangement first.",
      "It has unsaved page drafts: 2. Finish or discard them first.",
    ]);
    expect(setShowLines("en", u)).toEqual(["Shows with these sets: Summer Show, Club Night"]);
    expect(setShowLines("en", usage({ sets: [{ id: "s", name: "Set 1" }] }))).toEqual([]);
  });

  it("lists what goes to the trash", () => {
    const song = { kind: "song", id: "s", revision: "r", name: "X" } as const;
    const arr = { kind: "arrangement", id: "a", revision: "r", name: "Y" } as const;
    expect(trashLines("en", song, usage({ personalContents: 2 }))).toEqual([
      "Arrangements: 2",
      "Pages: 7",
      "Members’ personal notes: 2",
    ]);
    expect(trashLines("en", arr, usage({ arrangements: 1, pages: 0 }))).toEqual(["Pages: 0"]);
  });
});

describe("undo texts and shortcut", () => {
  it("describes every action in every locale", () => {
    const actions: EditAction[] = [
      "create_song",
      "update_song",
      "delete_song",
      "create_arrangement",
      "update_arrangement",
      "duplicate_arrangement",
      "delete_arrangement",
    ];
    for (const l of LOCALES) {
      for (const action of actions) {
        const text = actionText(
          l,
          undoEntry({ action, arrangementId: "a", arrangementName: "Acoustic" }),
        );
        expect(text, `${l} ${action}`).toContain("Synthetic Blue Hour");
        expect(text, `${l} ${action}`).not.toMatch(/[{}]/);
        if (action.endsWith("arrangement")) expect(text).toContain("Acoustic");
      }
    }
    expect(actionText("en", undoEntry())).toBe("Song “Synthetic Blue Hour” changed");
    expect(undoOffer("en", null)).toBeNull();
    expect(undoOffer("en", undoEntry())?.text).toBe("Song “Synthetic Blue Hour” changed");
  });

  it("describes a band settings change without a song (M3.2e)", () => {
    const entry = undoEntry({
      action: "update_band_settings",
      songId: null,
      songTitle: null,
      bandName: "Synthetic Band",
    });
    for (const l of LOCALES) {
      const text = actionText(l, entry);
      expect(text, l).toContain("Synthetic Band");
      expect(text, l).not.toMatch(/[{}]|null|undefined/);
    }
    expect(actionText("en", entry)).toBe("Settings of the band “Synthetic Band” changed");
    expect(actionText("de", entry)).toBe("Einstellungen der Band „Synthetic Band“ geändert");
    // A trash text never shows "null" for a missing title.
    expect(trashItemText("en", { ...entry, action: "delete_song" })).toBe("Song “”");
  });

  it("names trash items", () => {
    expect(trashItemText("en", undoEntry({ action: "delete_song" }))).toBe(
      "Song “Synthetic Blue Hour”",
    );
    expect(
      trashItemText(
        "de",
        undoEntry({ action: "delete_arrangement", arrangementId: "a", arrangementName: "Live" }),
      ),
    ).toBe("Arrangement „Live“ von „Synthetic Blue Hour“");
  });

  it("describes page actions and page trash items (M3.3c)", () => {
    const actions: EditAction[] = [
      "create_page",
      "duplicate_page",
      "delete_page",
      "reorder_pages",
      "update_page",
    ];
    for (const l of LOCALES) {
      for (const action of actions) {
        const entry = undoEntry({
          action,
          arrangementId: "a",
          arrangementName: "Acoustic",
          pageId: "p",
          pageNumber: 3,
        });
        const text = actionText(l, entry);
        expect(text, `${l} ${action}`).toContain("Acoustic");
        expect(text, `${l} ${action}`).toContain("Synthetic Blue Hour");
        expect(text, `${l} ${action}`).not.toMatch(/[{}]|null|undefined/);
        if (action !== "reorder_pages") expect(text, `${l} ${action}`).toContain("3");
      }
    }
    const deleted = undoEntry({
      action: "delete_page",
      arrangementId: "a",
      arrangementName: "Acoustic",
      pageId: "p",
      pageNumber: 2,
    });
    expect(actionText("en", deleted)).toBe(
      "Page 2 of “Acoustic” (“Synthetic Blue Hour”) moved to the trash",
    );
    expect(trashItemText("en", deleted)).toBe("Page 2 of “Acoustic” (“Synthetic Blue Hour”)");
  });

  it("recognizes Ctrl+Z / Cmd+Z, not with Shift or Alt", () => {
    const key = { key: "z", ctrlKey: true, metaKey: false, shiftKey: false, altKey: false };
    expect(isUndoShortcut(key)).toBe(true);
    expect(isUndoShortcut({ ...key, key: "Z" })).toBe(true);
    expect(isUndoShortcut({ ...key, ctrlKey: false, metaKey: true })).toBe(true);
    expect(isUndoShortcut({ ...key, shiftKey: true })).toBe(false);
    expect(isUndoShortcut({ ...key, altKey: true })).toBe(false);
    expect(isUndoShortcut({ ...key, ctrlKey: false })).toBe(false);
    expect(isUndoShortcut({ ...key, key: "y" })).toBe(false);
  });

  it("leaves Ctrl+Z to text fields", () => {
    expect(isTextField({ tagName: "INPUT", type: "text" })).toBe(true);
    expect(isTextField({ tagName: "INPUT", type: "search" })).toBe(true);
    expect(isTextField({ tagName: "input" })).toBe(true);
    expect(isTextField({ tagName: "TEXTAREA" })).toBe(true);
    expect(isTextField({ tagName: "SELECT" })).toBe(true);
    expect(isTextField({ tagName: "DIV", isContentEditable: true })).toBe(true);
    expect(isTextField({ tagName: "INPUT", type: "checkbox" })).toBe(false);
    expect(isTextField({ tagName: "INPUT", type: "radio" })).toBe(false);
    expect(isTextField({ tagName: "BUTTON" })).toBe(false);
    expect(isTextField({ tagName: "BODY" })).toBe(false);
    expect(isTextField(null)).toBe(false);
  });

  it("has a non-blank default arrangement name within the backend limit", () => {
    for (const l of LOCALES) {
      const name = t(l, "arrangements.defaultName");
      expect(name.trim().length, l).toBeGreaterThan(0);
      expect([...name].length, l).toBeLessThanOrEqual(200);
    }
  });
});

describe("key notation preference", () => {
  it("spells stored (English) keys in German notation and back, same meaning", () => {
    for (const [en, de] of [
      ["C", "C"],
      ["F#m", "F#m"],
      ["Ebm", "Ebm"],
      ["B", "H"],
      ["Bm", "Hm"],
      ["Bb", "B"],
      ["Bbm", "Bm"],
      ["B#", "H#"],
    ] as const) {
      expect(displayKey(en, "german"), en).toBe(de);
      expect(convertKeyText(de, "german", "english"), de).toBe(en);
    }
    expect(displayKey("Bb", "english")).toBe("Bb");
    expect(displayKey(null, "german")).toBe("");
    expect(convertKeyText("F♯m", "english", "german")).toBe("F#m");
  });

  it("leaves text that is not a key in the source notation unchanged", () => {
    expect(convertKeyText("", "english", "german")).toBe("");
    expect(convertKeyText("H", "english", "german")).toBe("H");
    expect(convertKeyText("Bb", "german", "english")).toBe("Bb");
    expect(convertKeyText("F#maj", "english", "german")).toBe("F#maj");
    expect(convertKeyText("b", "english", "german")).toBe("b");
  });

  it("starts every form with the preference; stored keys are only displayed differently", () => {
    const fresh = newSongEditor("german");
    expect(fresh.form.keyNotation).toBe("german");
    expect(songDirty(fresh)).toBe(false);
    expect(newSongEditor().form.keyNotation).toBe("english");

    const loaded = editorLoaded(loadingEditor(SONG_ID, "german"), songDetail({ key: "Bbm" }), "de");
    expect(editorNotation(loaded)).toBe("german");
    expect(loaded.form).toMatchObject({ key: "Bm", keyNotation: "german" });
    expect(songDirty(loaded)).toBe(false);
    // Saved again unchanged: the backend reads "Bm" as German = B flat minor, as stored.
    const built = songInputFromForm(loaded.form, false);
    expect("input" in built && built.input).toMatchObject({ key: "Bm", keyNotation: "german" });

    expect(openArrangementCreate("german").form.keyNotation).toBe("german");
    const edit = openArrangementEdit(liveArrangement({ keyOverride: "B" }), "en", "german");
    expect(edit.form).toMatchObject({ keyOverride: "H", keyNotation: "german" });
    expect(arrangementDirty(edit)).toBe(false);
    expect(openArrangementDuplicate(liveArrangement(), "en", "german").form.keyNotation).toBe(
      "german",
    );
  });

  it("switching the notation re-spells all keys and is not an unsaved change", () => {
    let s = editorLoaded(loadingEditor(SONG_ID), songDetail({ key: "Bb" }), "en");
    s = { ...s, arrangement: openArrangementEdit(liveArrangement({ keyOverride: "Bm" }), "en") };
    expect(editorDirty(s)).toBe(false);

    const de = setEditorNotation(s, "german");
    expect(de.form).toMatchObject({ key: "B", keyNotation: "german" });
    expect(de.base).toMatchObject({ key: "B", keyNotation: "german" });
    expect(de.arrangement?.form).toMatchObject({ keyOverride: "Hm", keyNotation: "german" });
    expect(editorDirty(de)).toBe(false);
    expect(setEditorNotation(de, "german")).toBe(de);

    // Typed but unsaved values keep their meaning and stay unsaved changes.
    const typed = setSongField(s, "key", "B");
    const typedDe = setEditorNotation(typed, "german");
    expect(typedDe.form.key).toBe("H");
    expect(songDirty(typedDe)).toBe(true);
    expect(setEditorNotation(typedDe, "english").form.key).toBe("B");

    // Kept values after a stale reload are re-spelled as well.
    const stashed = { ...s, stash: { key: "B", title: "Mine" } };
    expect(setEditorNotation(stashed, "german").stash).toEqual({ key: "H", title: "Mine" });
  });
});
