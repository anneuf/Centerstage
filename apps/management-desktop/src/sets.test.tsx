// Set and show builder (M3.4b): durations, forms, marks, check texts, undo/trash texts and the
// views (rendered with renderToStaticMarkup). Synthetic data only.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { LOCALES } from "./i18n.js";
import type {
  EditAction,
  SetDetail,
  SetEntryDetail,
  ShowCheck,
  ShowDetail,
  ShowWarning,
} from "./ipc.js";
import { actionText, trashItemText } from "./editModel.js";
import { undoEntry } from "./editFixtures.js";
import {
  checkErrorLines,
  checkHeadline,
  copyName,
  durationText,
  entryFormFrom,
  entryInput,
  entryMarks,
  formatShowDate,
  formatTotal,
  keyBpmText,
  movedTo,
  pickerSongs,
  sameEntryForm,
  sameShowForm,
  showFormFrom,
  showInput,
  slotTitle,
  warningText,
} from "./setsModel.js";
import {
  CheckResult,
  DeleteSetDialog,
  EntryDialog,
  SetDetailView,
  SetsOverviewView,
  ShowDetailView,
} from "./setsView.js";

const noop = () => undefined;

function entry(over: Partial<SetEntryDetail> = {}): SetEntryDetail {
  return {
    id: "e1",
    songId: "s1",
    songTitle: "Synthetic Blue Hour",
    artist: "The Fixtures",
    arrangementId: "a1",
    arrangementName: "Standard",
    followsDefault: true,
    pageCount: 3,
    durationS: 225,
    key: "Bb",
    bpm: "92.5",
    keyOverride: null,
    bpmOverride: null,
    note: null,
    fits: true,
    unfitPages: [],
    draftPages: 0,
    ...over,
  };
}

function setDetail(over: Partial<SetDetail> = {}): SetDetail {
  return {
    id: "set1",
    revision: "r1",
    name: "Synthetic Main Set",
    entries: [
      entry(),
      entry({
        id: "e2",
        songId: "s2",
        songTitle: "Synthetic Night Drive",
        artist: null,
        arrangementId: "a2",
        arrangementName: "Acoustic",
        followsDefault: false,
        durationS: null,
        key: "B",
        bpm: null,
        keyOverride: "B",
        fits: false,
        unfitPages: [2, 4],
        draftPages: 1,
        note: "Capo 2",
      }),
    ],
    duration: { knownS: 225, unknownCount: 1 },
    fits: false,
    shows: [{ id: "show1", name: "Synthetic Summer Show" }],
    ...over,
  };
}

function showDetail(over: Partial<ShowDetail> = {}): ShowDetail {
  return {
    id: "show1",
    revision: "r9",
    name: "Synthetic Summer Show",
    date: "2026-12-31",
    venue: "Synthetic Hall",
    notes: null,
    sets: [
      {
        slotId: "slot1",
        setId: "set1",
        setName: "Synthetic Main Set",
        label: null,
        entryCount: 2,
        duration: { knownS: 225, unknownCount: 1 },
        fits: false,
      },
      {
        slotId: "slot2",
        setId: "set2",
        setName: "Synthetic Encores",
        label: "Encore",
        entryCount: 1,
        duration: { knownS: 3725, unknownCount: 0 },
        fits: true,
      },
    ],
    duration: { knownS: 3950, unknownCount: 1 },
    fits: false,
    ...over,
  };
}

function warning(over: Partial<ShowWarning>): ShowWarning {
  return {
    code: "no_sets",
    slotId: null,
    setId: null,
    setName: null,
    entryId: null,
    songTitle: null,
    arrangementName: null,
    pageId: null,
    pageNumber: null,
    ...over,
  };
}

const blocked: ShowCheck = {
  showId: "show1",
  loadable: false,
  unfitPages: [
    {
      songId: "s2",
      songTitle: "Synthetic Night Drive",
      arrangementId: "a2",
      arrangementName: "Acoustic",
      pageId: "p4",
      pageNumber: 4,
      problems: [{ code: "line_too_wide", path: "blocks[0]", detail: "x" }],
      hasDraft: true,
    },
  ],
  error: null,
  warnings: [warning({ code: "empty_set", setName: "Synthetic Encores", setId: "set2" })],
};

describe("durations (known time + songs without length, never guessed)", () => {
  it("formats totals", () => {
    expect(formatTotal(0)).toBe("0:00");
    expect(formatTotal(225)).toBe("3:45");
    expect(formatTotal(3725)).toBe("1:02:05");
  });

  it("names the songs without a length instead of estimating them", () => {
    expect(durationText("en", { knownS: 2910, unknownCount: 0 })).toBe("48:30");
    expect(durationText("en", { knownS: 2910, unknownCount: 2 })).toBe(
      "48:30 + songs without length: 2",
    );
    expect(durationText("en", { knownS: 0, unknownCount: 3 })).toBe(
      "Unknown (songs without length: 3)",
    );
    expect(durationText("de", { knownS: 2910, unknownCount: 2 })).toBe(
      "48:30 + Songs ohne Länge: 2",
    );
    expect(durationText("fr", { knownS: 60, unknownCount: 1 })).toContain("morceaux");
    for (const l of LOCALES) {
      expect(durationText(l, { knownS: 60, unknownCount: 1 }), l).toMatch(/^1:00 .*1/);
    }
  });
});

describe("set entries", () => {
  it("shows key and BPM in the effective notation", () => {
    expect(keyBpmText("en", entry(), "english")).toBe("Bb · 92.5 BPM");
    expect(keyBpmText("de", entry(), "german")).toBe("B · 92,5 BPM");
    expect(keyBpmText("de", entry({ key: "B" }), "german")).toBe("H · 92,5 BPM");
    expect(keyBpmText("en", entry({ key: null, bpm: null }), "english")).toBe("");
  });

  it("marks unfit pages and drafts with words", () => {
    expect(entryMarks("en", entry())).toEqual([]);
    const marks = entryMarks("en", entry({ fits: false, unfitPages: [2, 4], draftPages: 1 }));
    expect(marks.map((m) => m.text)).toEqual([
      "Does not fit the stage (pages 2, 4)",
      "Pages with a local draft: 1",
    ]);
  });

  it("reads the key override in the effective notation and sends it with that notation", () => {
    const e = entry({ followsDefault: false, keyOverride: "B", bpmOverride: "120.5", note: "N" });
    const form = entryFormFrom(e, "german", "de");
    expect(form).toEqual({ arrangementId: "a1", key: "H", bpm: "120,5", note: "N" });
    expect(entryInput({ ...form, key: "B" }, "german")).toEqual({
      arrangementId: "a1",
      keyOverride: "B",
      keyNotation: "german",
      bpmOverride: "120.5",
      note: "N",
    });
    // Following the default and empty overrides become null.
    expect(entryInput({ arrangementId: "", key: " ", bpm: "", note: "" }, "english")).toEqual({
      arrangementId: null,
      keyOverride: null,
      keyNotation: "english",
      bpmOverride: null,
      note: null,
    });
    expect(entryFormFrom(entry(), "english", "en").arrangementId).toBe("");
    expect(sameEntryForm(form, { ...form, bpm: "120.5" })).toBe(true);
    expect(sameEntryForm(form, { ...form, arrangementId: "" })).toBe(false);
  });

  it("moves rows by drag and drop", () => {
    expect(movedTo(["a", "b", "c"], 0, 2)).toEqual(["b", "c", "a"]);
    expect(movedTo(["a", "b", "c"], 2, 0)).toEqual(["c", "a", "b"]);
    expect(movedTo(["a", "b"], 1, 1)).toBeNull();
    expect(movedTo(["a", "b"], 0, 5)).toBeNull();
  });

  it("finds songs for the picker and keeps the list short", () => {
    const rows = Array.from({ length: 60 }, (_, i) => ({
      id: `s${i}`,
      title: `Synthetic Song ${i}`,
      artist: i === 3 ? "The Fixtures" : null,
    }));
    expect(pickerSongs(rows, "").shown.length).toBe(50);
    expect(pickerSongs(rows, "").more).toBe(10);
    expect(pickerSongs(rows, "fixtures").shown.map((r) => r.id)).toEqual(["s3"]);
    // Every term must match (title or artist, case-insensitive).
    expect(pickerSongs(rows, "SONG 59").shown.map((r) => r.id)).toEqual(["s59"]);
    expect(pickerSongs(rows, "song nope").shown).toEqual([]);
  });
});

describe("shows", () => {
  it("edits name, date, venue and notes", () => {
    const form = showFormFrom(showDetail());
    expect(form).toEqual({
      name: "Synthetic Summer Show",
      date: "2026-12-31",
      venue: "Synthetic Hall",
      notes: "",
    });
    expect(showInput({ ...form, venue: " ", notes: "" })).toEqual({
      name: "Synthetic Summer Show",
      date: "2026-12-31",
      venue: null,
      notes: null,
    });
    expect(sameShowForm(form, { ...form, name: "Synthetic Summer Show " })).toBe(true);
    expect(sameShowForm(form, { ...form, date: "" })).toBe(false);
  });

  it("formats the date without a time zone shift and names slots", () => {
    expect(formatShowDate("en", "2026-12-31")).toContain("2026");
    expect(formatShowDate("de", "2026-01-01")).toContain("1");
    expect(formatShowDate("en", null)).toBe("");
    expect(slotTitle("en", { label: null, setName: "Main" })).toBe("Main");
    expect(slotTitle("en", { label: "Encore", setName: "Main" })).toBe("Encore (Main)");
    expect(copyName("de", "Main")).toBe("Main (Kopie)");
  });

  it("explains the stage check", () => {
    expect(checkHeadline("en", blocked)).toBe("The stage cannot load this show yet.");
    expect(checkHeadline("en", { ...blocked, loadable: true, warnings: [] })).toBe(
      "Ready for the stage.",
    );
    expect(checkHeadline("en", { ...blocked, loadable: true })).toBe(
      "Ready for the stage. Notes: 1.",
    );
    expect(checkErrorLines("en", blocked)).toEqual([]);
    expect(
      checkErrorLines("en", { ...blocked, error: { code: "unknown_voice", message: "v9" } }),
    ).toEqual(["A page uses a voice the band does not have.", "Details: v9"]);
    expect(
      checkErrorLines("de", { ...blocked, error: { code: "surprise", message: "m" } })[0],
    ).toBe("Die Show kann nicht für die Bühne vorbereitet werden.");
    const warnings: ShowWarning[] = [
      warning({ code: "no_sets" }),
      warning({ code: "empty_set", setName: "S" }),
      warning({ code: "empty_arrangement", songTitle: "T", arrangementName: "A", setName: "S" }),
      warning({ code: "page_draft", songTitle: "T", arrangementName: "A", pageNumber: 3 }),
    ];
    for (const l of LOCALES) {
      for (const w of warnings) {
        expect(warningText(l, w), `${l} ${w.code}`).not.toMatch(/[{}]|check\.|null/);
      }
    }
  });
});

describe("undo and trash texts for sets and shows", () => {
  const actions: EditAction[] = [
    "create_set",
    "update_set",
    "duplicate_set",
    "delete_set",
    "add_set_entry",
    "remove_set_entry",
    "reorder_set_entries",
    "update_set_entry",
    "create_show",
    "update_show",
    "duplicate_show",
    "delete_show",
    "add_show_set",
    "remove_show_set",
    "reorder_show_sets",
    "update_show_set",
  ];

  it("describes all 16 actions in every locale with the names of the time", () => {
    expect(actions.length).toBe(16);
    for (const l of LOCALES) {
      for (const action of actions) {
        const e = undoEntry({
          action,
          setName: "Synthetic Main Set",
          showName: action.includes("show") ? "Synthetic Summer Show" : null,
        });
        const text = actionText(l, e);
        expect(text, `${l} ${action}`).not.toMatch(/[{}]|action\.|null|undefined/);
        if (action.includes("show"))
          expect(text, `${l} ${action}`).toContain("Synthetic Summer Show");
        if (!action.endsWith("_show") && action !== "reorder_show_sets") {
          expect(text, `${l} ${action}`).toContain("Synthetic Main Set");
        }
        if (action.endsWith("set_entry"))
          expect(text, `${l} ${action}`).toContain("Synthetic Blue Hour");
      }
    }
    expect(actionText("en", undoEntry({ action: "add_set_entry", setName: "Main" }))).toBe(
      "“Synthetic Blue Hour” added to the set “Main”",
    );
    expect(actionText("de", undoEntry({ action: "reorder_show_sets", showName: "Sommer" }))).toBe(
      "Reihenfolge der Sets in der Show „Sommer“ geändert",
    );
  });

  it("names deleted sets and shows in the trash", () => {
    expect(trashItemText("en", undoEntry({ action: "delete_set", setName: "Main" }))).toBe(
      "Set “Main”",
    );
    expect(trashItemText("fr", undoEntry({ action: "delete_show", showName: "Été" }))).toBe(
      "Concert « Été »",
    );
  });
});

describe("set and show views", () => {
  it("lists shows and sets with date, venue, counts and durations", () => {
    const html = renderToStaticMarkup(
      <SetsOverviewView
        locale="en"
        shows={[
          {
            id: "show1",
            name: "Synthetic Summer Show",
            date: "2026-12-31",
            venue: "Synthetic Hall",
            setCount: 2,
            duration: { knownS: 3950, unknownCount: 1 },
          },
        ]}
        sets={[
          {
            id: "set1",
            name: "Synthetic Main Set",
            entryCount: 2,
            duration: { knownS: 225, unknownCount: 1 },
            showCount: 1,
          },
        ]}
        busy={false}
        notice={null}
        onOpenShow={noop}
        onOpenSet={noop}
        onNewShow={noop}
        onNewSet={noop}
      />,
    );
    expect(html).toContain("Synthetic Summer Show");
    expect(html).toContain("Synthetic Hall");
    expect(html).toContain("1:05:50 + songs without length: 1");
    expect(html).toContain("3:45 + songs without length: 1");
    expect(html).toContain(">New show…</button>");
    expect(html).toContain(">New set…</button>");
  });

  it("shows the set entries with arrangement, notation, marks and reorder controls", () => {
    const html = renderToStaticMarkup(
      <SetDetailView
        locale="de"
        set={setDetail()}
        keyNotation="german"
        busy={false}
        notice={null}
        announce={null}
        backLabel="Zurück"
        onBack={noop}
        onOpenShow={noop}
        onAddSong={noop}
        onEdit={noop}
        onRemove={noop}
        onMove={noop}
        onDrop={noop}
        onRename={noop}
        onDuplicate={noop}
        onDelete={noop}
      />,
    );
    expect(html).toContain("Set „Synthetic Main Set“");
    expect(html).toContain("Standard (Standard des Songs) · B · 92,5 BPM · 3:45");
    expect(html).toContain("Acoustic · H · –");
    expect(html).toContain("Passt nicht auf die Bühne (Seiten 2, 4)");
    expect(html).toContain("Seiten mit lokalem Entwurf: 1");
    expect(html).toContain("Capo 2");
    expect(html).toContain("Gesamt: 3:45 + Songs ohne Länge: 1");
    expect(html).toContain("Synthetic Summer Show");
    // First row cannot move up, last cannot move down; rows are draggable.
    expect(html).toMatch(/id="row-e1-up" disabled=""/);
    expect(html).toMatch(/id="row-e2-down" disabled=""/);
    expect(html).toContain('draggable="true"');
    expect(html).toContain('aria-label="Nach oben: 2. Synthetic Night Drive"');
  });

  it("shows the slots, the metadata form and the check result with page links", () => {
    const html = renderToStaticMarkup(
      <ShowDetailView
        locale="en"
        show={showDetail()}
        sets={[]}
        form={showFormFrom(showDetail())}
        formMessages={{}}
        formChanged={false}
        busy={false}
        notice={null}
        announce={null}
        check={blocked}
        checking={false}
        onBack={noop}
        onForm={noop}
        onSaveForm={noop}
        onAddSet={noop}
        onOpenSet={noop}
        onLabel={noop}
        onRemoveSlot={noop}
        onMove={noop}
        onDrop={noop}
        onCheck={noop}
        onOpenPage={noop}
        onDuplicate={noop}
        onDelete={noop}
      />,
    );
    expect(html).toContain("Show “Synthetic Summer Show”");
    expect(html).toContain("Encore (Synthetic Encores)");
    expect(html).toContain("Songs: 1 · 1:02:05");
    expect(html).toContain("The stage cannot load this show yet.");
    expect(html).toContain("“Synthetic Night Drive” – Acoustic, page 4 (has a local draft)");
    expect(html).toContain('aria-label="Open the pages of “Synthetic Night Drive” – Acoustic"');
    expect(html).toContain("The set “Synthetic Encores” has no songs.");
    expect(html).toContain('type="date"');
    expect(html).toContain('value="2026-12-31"');
    expect(html).toContain("Create a set first");
  });

  it("starts the show in the teleprompter from its detail view (M3.7c)", () => {
    const view = (starting: boolean, withStart = true) =>
      renderToStaticMarkup(
        <ShowDetailView
          locale="en"
          show={showDetail()}
          sets={[]}
          form={showFormFrom(showDetail())}
          formMessages={{}}
          formChanged={false}
          busy={false}
          notice={null}
          announce={null}
          check={null}
          checking={false}
          onBack={noop}
          onForm={noop}
          onSaveForm={noop}
          onAddSet={noop}
          onOpenSet={noop}
          onLabel={noop}
          onRemoveSlot={noop}
          onMove={noop}
          onDrop={noop}
          onCheck={noop}
          onOpenPage={noop}
          onDuplicate={noop}
          onDelete={noop}
          onStartTeleprompter={withStart ? noop : undefined}
          startingTeleprompter={starting}
        />,
      );
    const html = view(false);
    expect(html).toContain(
      '<button type="button" class="primary" aria-label="Start “Synthetic Summer Show” in the teleprompter">Start teleprompter</button>',
    );
    expect(view(true)).toMatch(/disabled=""[^>]*>Opening the teleprompter…<\/button>/);
    expect(view(false, false)).not.toContain("show-teleprompter");
  });

  it("renders the check result alone and the entry and delete dialogs", () => {
    const ok = renderToStaticMarkup(
      <CheckResult
        locale="it"
        check={{ ...blocked, loadable: true, unfitPages: [], warnings: [] }}
        onOpenPage={noop}
      />,
    );
    expect(ok).toContain("Pronto per il palco.");
    const dialog = renderToStaticMarkup(
      <EntryDialog
        locale="de"
        entry={entry()}
        arrangements={[
          { id: "a1", name: "Standard", isDefault: true },
          { id: "a2", name: "Acoustic", isDefault: false },
        ]}
        form={{ arrangementId: "", key: "H", bpm: "", note: "" }}
        messages={{}}
        keyNotation="german"
        busy={false}
        notice={null}
        onChange={noop}
        onSubmit={noop}
        onCancel={noop}
      />,
    );
    expect(dialog).toContain("Standard des Songs verwenden (Standard)");
    expect(dialog).toContain("deutsche Schreibweise");
    expect(dialog).toContain('value="H"');
    const del = renderToStaticMarkup(
      <DeleteSetDialog
        locale="en"
        name="Synthetic Main Set"
        shows={[{ id: "show1", name: "Synthetic Summer Show" }]}
        busy={false}
        notice={null}
        onConfirm={noop}
        onCancel={noop}
      />,
    );
    expect(del).toContain("Delete the set “Synthetic Main Set”?");
    expect(del).toContain("It is removed from these shows:");
    expect(del).toContain("<li>Synthetic Summer Show</li>");
    expect(del).toContain("also into the shows");
  });
});
