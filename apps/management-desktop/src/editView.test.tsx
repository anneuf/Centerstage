import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import {
  editorLoaded,
  editorReloaded,
  editorSaveFailed,
  loadingEditor,
  newSongEditor,
  openArrangementDuplicate,
  openArrangementEdit,
  setSongField,
  type DeleteDialog,
  type SongEditorState,
} from "./editModel.js";
import { arrangement, liveArrangement, songDetail, undoEntry, usage } from "./editFixtures.js";
import {
  DeleteDialogView,
  GuardDialog,
  PurgeDialog,
  SongEditorView,
  TrashView,
  type ArrangementCallbacks,
} from "./editView.js";
import { LOCALES, type Locale } from "./i18n.js";
import type { CommandError } from "./ipc.js";
import { Frame, LibraryView, NoticeBox } from "./views.js";

const noop = () => undefined;
const cb: ArrangementCallbacks = {
  onNew: noop,
  onEdit: noop,
  onDuplicate: noop,
  onDelete: noop,
  onField: noop,
  onSave: noop,
  onCancel: noop,
  onReload: noop,
};

function editor(state: SongEditorState, locale: Locale = "en"): string {
  return renderToStaticMarkup(
    <SongEditorView
      locale={locale}
      state={state}
      onField={noop}
      onSave={noop}
      onBack={noop}
      onDelete={noop}
      onReload={noop}
      onApplyStash={noop}
      onDiscardStash={noop}
      arrangement={cb}
    />,
  );
}

const loaded = () => editorLoaded(loadingEditor(songDetail().id), songDetail(), "en");

/** No `{placeholder}` and no raw message key (`a.b`) leaked into visible text. */
function expectNoLeaks(html: string, what: string) {
  const text = html.replace(/<[^>]+>/g, " ");
  expect(text, what).not.toMatch(/\{\w+\}/);
  expect(text, what).not.toMatch(
    /\b(editor|label|hint|arrangements|delete|trash|purge|undo|stash|fieldError|fieldHint|guard|action)\.\w+/,
  );
}

describe("song editor", () => {
  it("creates a new song: labelled fields, required title, no arrangements yet", () => {
    const html = editor(newSongEditor());
    expect(html).toContain('<h1 id="editor-title" tabindex="-1">New song</h1>');
    expect(html).toContain('<label for="song-title">Title<span class="required"> (Required)');
    expect(html).toContain('id="song-title" aria-required="true"');
    expect(html).not.toMatch(/id="song-title"[^>]*maxLength/);
    expect(html).toContain('aria-required="true"');
    expect(html).toContain('aria-describedby="song-duration-hint"');
    expect(html).toContain("Minutes:seconds, e.g. 3:45");
    expect(html).toContain('<select id="song-keyNotation">');
    expect(html).toMatch(/<textarea rows="4" id="song-notes"(?![^>]*maxLength)/);
    expect(html).not.toMatch(/id="song-artist"[^>]*maxLength/);
    expect(html).toContain('<button type="submit" class="primary">Create song</button>');
    expect(html).toContain("starts with one empty arrangement called “Standard”");
    expect(html).not.toContain("Delete song");
    expect(html).not.toContain('id="arrangements-title"');
  });

  it("shows the new-song defaults as editable values, the key in the notation in effect", () => {
    const html = editor(newSongEditor());
    expect(html).toMatch(/id="song-duration"[^>]*value="4:00"|value="4:00"[^>]*id="song-duration"/);
    expect(html).toMatch(/id="song-key"[^>]*value="Em"|value="Em"[^>]*id="song-key"/);
    expect(html).toMatch(/id="song-bpm"[^>]*value="120"|value="120"[^>]*id="song-bpm"/);
    expect(html).toMatch(
      /id="song-timeSignature"[^>]*value="4\/4"|value="4\/4"[^>]*id="song-timeSignature"/,
    );
    expect(html).toMatch(/id="song-title"[^>]*value=""|value=""[^>]*id="song-title"/);
    const de = editor(newSongEditor("german", "de"), "de");
    expect(de).toMatch(/value="Em"[^>]*id="song-key"|id="song-key"[^>]*value="Em"/);
  });

  it("edits a song: values, default arrangement, arrangements with named actions", () => {
    const html = editor(loaded());
    expect(html).toContain("Edit “Synthetic Blue Hour”");
    expect(html).toContain('value="Synthetic Blue Hour"');
    expect(html).toContain('value="3:45"');
    expect(html).toContain('value="ballad, encore"');
    expect(html).toContain('<select id="song-defaultArrangementId">');
    expect(html).toContain("No unsaved changes.");
    // Nothing to save yet.
    expect(html).toContain(
      '<button type="submit" class="primary" disabled="">Save changes</button>',
    );
    expect(html).toContain('<button type="button" class="danger">Delete song…</button>');
    expect(html).toContain('<h2 id="arrangements-title">Arrangements</h2>');
    expect(html).toContain('<span class="badge badge-default">Default</span>');
    expect(html).toContain("Pages: 4 · Key: Gm · Tempo: 96");
    expect(html).toContain('aria-label="Edit arrangement “Live (long intro)”"');
    expect(html).toContain('aria-label="Duplicate arrangement “Live (long intro)”"');
    expect(html).toContain('aria-label="Delete arrangement “Standard”"');
    const dirty = editor(setSongField(loaded(), "title", "Changed"));
    expect(dirty).toContain("Unsaved changes.");
    expect(dirty).toContain('<button type="submit" class="primary">Save changes</button>');
  });

  it("exports an arrangement as ChordPro from its row (M3.7c)", () => {
    const render = (notice: ArrangementCallbacks["exportNotice"]) =>
      renderToStaticMarkup(
        <SongEditorView
          locale="en"
          state={loaded()}
          onField={noop}
          onSave={noop}
          onBack={noop}
          onDelete={noop}
          onReload={noop}
          onApplyStash={noop}
          onDiscardStash={noop}
          arrangement={{ ...cb, onExport: noop, exportNotice: notice }}
        />,
      );
    const html = render(null);
    expect(html).toContain(
      'class="arrangement-export" aria-label="Export “Live (long intro)” as ChordPro…">',
    );
    expect(html).toContain('class="live-region arrangement-notice"');
    expect(render({ kind: "success", lines: ["Synthetic export done"] })).toContain(
      "Synthetic export done",
    );
    // Without the callback (older callers) there is no button.
    expect(editor(loaded())).not.toContain("arrangement-export");
  });

  it("shows arrangement key overrides in the editor's notation (ADR-0018)", () => {
    const detail = songDetail({
      arrangements: [arrangement(), liveArrangement({ keyOverride: "Bbm" })],
    });
    const german = editor(editorLoaded(loadingEditor(detail.id, "german"), detail, "de"), "de");
    expect(german).toContain("Seiten: 4 · Tonart: Bm · Tempo: 96");
    const english = editor(editorLoaded(loadingEditor(detail.id), detail, "en"));
    expect(english).toContain("Pages: 4 · Key: Bbm · Tempo: 96");
  });

  it("marks invalid fields and links the messages", () => {
    const err: CommandError = {
      code: "invalid_input",
      message: "invalid input",
      details: {
        fields: [
          { field: "title", code: "empty", problem: "empty" },
          { field: "bpm", code: "unparsable", problem: "not a tempo" },
          { field: "somethingElse", code: "invalid", problem: "odd" },
        ],
      },
    };
    const html = editor(editorSaveFailed(loaded(), err, "en"));
    expect(html).toContain('aria-invalid="true" aria-describedby="song-title-error"');
    expect(html).toContain(
      '<ul id="song-title-error" class="field-errors"><li>Please enter a value.</li>',
    );
    expect(html).toContain('aria-describedby="song-bpm-hint song-bpm-error"');
    expect(html).toContain("Use a number from 20 to 400 with at most two decimals");
    expect(html).toContain("Please check the marked fields. Nothing was saved.");
    // An error without an input is listed in the notice.
    expect(html).toContain("somethingElse: odd");
  });

  it("keeps the typed values visible after a stale refusal and after the reload", () => {
    const typed = setSongField(loaded(), "artist", "My Artist");
    const st = editorSaveFailed(typed, { code: "stale_record", message: "changed" }, "en");
    let html = editor(st);
    expect(html).toContain("changed elsewhere after you opened it");
    expect(html).toContain('value="My Artist"');
    expect(html).toContain(
      '<button type="button" class="primary">Load the current version</button>',
    );
    const reloaded = editorReloaded(
      st,
      songDetail({ revision: "rev-song-2", title: "Synthetic Blue Hour (remaster)" }),
      "en",
    );
    html = editor(reloaded);
    expect(html).toContain('<h2 id="stash-title">Your values that were not saved</h2>');
    expect(html).toContain("<dt>Artist</dt><dd>My Artist</dd>");
    expect(html).toContain("Apply my values again");
    expect(html).toContain("Discard my values");
    expect(html).toContain('value="Synthetic Blue Hour (remaster)"');
    expect(html).toContain("Unsaved changes.");
    // Saving the loaded version would drop nothing, but it is not offered either.
    expect(html).toContain(
      '<button type="submit" class="primary" disabled="">Save changes</button>',
    );
  });

  it("says when the song is gone", () => {
    const gone = {
      ...loadingEditor("x"),
      busy: null,
      loadError: { code: "not_found", message: "song x is not in this band" } as CommandError,
    };
    const html = editor(gone);
    expect(html).toContain("no longer in the library");
    expect(html).toContain("Back to the song list");
    expect(editor(loadingEditor("x"))).toContain("Loading the song…");
  });

  it("offers “Same as the band” in the song and arrangement notation fields", () => {
    const choices: string[] = [];
    const notation = {
      choice: "band" as const,
      band: "german" as const,
      onChoice: (c: string) => void choices.push(c),
    };
    const state = {
      ...editorLoaded(loadingEditor(songDetail().id, "german"), songDetail(), "de"),
      arrangement: openArrangementEdit(liveArrangement(), "de", "german"),
    };
    for (const l of LOCALES) {
      const html = renderToStaticMarkup(
        <SongEditorView
          locale={l}
          state={state}
          onField={noop}
          onSave={noop}
          onBack={noop}
          onDelete={noop}
          onReload={noop}
          onApplyStash={noop}
          onDiscardStash={noop}
          arrangement={{ ...cb, notation }}
          notation={notation}
        />,
      );
      for (const id of ["song-keyNotation", "arrangement-keyNotation"]) {
        expect(html, `${l} ${id}`).toMatch(
          new RegExp(`<select id="${id}"[^>]*><option value="band" selected="">[^<]+</option>`),
        );
      }
      expectNoLeaks(html, l);
    }
    const de = renderToStaticMarkup(
      <SongEditorView
        locale="de"
        state={state}
        onField={noop}
        onSave={noop}
        onBack={noop}
        onDelete={noop}
        onReload={noop}
        onApplyStash={noop}
        onDiscardStash={noop}
        arrangement={{ ...cb, notation }}
        notation={{ ...notation, choice: "english" }}
      />,
    );
    expect(de).toContain('<option value="band">Wie die Band: Deutsch (H, B)</option>');
    expect(de).toContain('<option value="english" selected="">International (B, Bb)</option>');
    // Without a choice (tests, older callers) the field keeps the two notations only.
    expect(editor(loaded())).not.toContain('value="band"');
  });

  it("opens the pages of an arrangement (M3.3c)", () => {
    const html = renderToStaticMarkup(
      <SongEditorView
        locale="en"
        state={loaded()}
        onField={noop}
        onSave={noop}
        onBack={noop}
        onDelete={noop}
        onReload={noop}
        onApplyStash={noop}
        onDiscardStash={noop}
        arrangement={{ ...cb, onPages: noop }}
      />,
    );
    expect(html).toContain('aria-label="Pages of “Live (long intro)”"');
    expect(html).toContain(">Pages…</button>");
    // Without the callback (no page screen) there is no button.
    expect(editor(loaded())).not.toContain("Pages…");
  });

  it("opens the arrangement forms in place and locks the other actions", () => {
    const live = liveArrangement();
    const html = editor({ ...loaded(), arrangement: openArrangementEdit(live, "en") });
    expect(html).toContain(
      '<h3 id="arrangement-form-title" tabindex="-1">Edit arrangement “Live (long intro)”</h3>',
    );
    expect(html).toContain('id="arrangement-keyOverride"');
    expect(html).toContain("Leave empty to use the song’s value");
    expect(html).not.toContain("starts without pages");
    expect(html).toContain('disabled="" aria-label="Delete arrangement “Standard”"');
    const dup = editor({ ...loaded(), arrangement: openArrangementDuplicate(live, "en") });
    expect(dup).toContain('value="Live (long intro) (copy)"');
    expect(dup).toContain("Members’ personal notes are not copied.");
    expect(dup).not.toContain('id="arrangement-keyOverride"');
    expect(dup).toContain(">Create copy</button>");
  });

  it("renders in every locale without leaked keys or placeholders", () => {
    for (const l of LOCALES) {
      const s = editorLoaded(loadingEditor("s"), songDetail(), l);
      expectNoLeaks(editor(s, l), `${l} edit`);
      expectNoLeaks(editor(newSongEditor(), l), `${l} new`);
      expectNoLeaks(
        editor({ ...s, arrangement: openArrangementDuplicate(liveArrangement(), l) }, l),
        `${l} duplicate`,
      );
    }
    expect(editor(newSongEditor(), "de")).toContain("Neuer Song");
    expect(editor(newSongEditor(), "fr")).toContain("Nouveau morceau");
  });
});

describe("delete confirmation", () => {
  const dialog = (over: Partial<DeleteDialog>): DeleteDialog => ({
    target: { kind: "song", id: "s", revision: "r", name: "Synthetic Blue Hour" },
    usage: usage(),
    busy: false,
    notice: null,
    ...over,
  });
  const render = (d: DeleteDialog, locale: Locale = "en") =>
    renderToStaticMarkup(
      <DeleteDialogView locale={locale} dialog={d} onConfirm={noop} onCancel={noop} />,
    );

  it("shows what goes to the trash and focuses Cancel", () => {
    const html = render(dialog({ usage: usage({ personalContents: 1 }) }));
    expect(html).toContain(
      '<dialog class="modal" role="alertdialog" aria-labelledby="delete-dialog-title">',
    );
    expect(html).toContain("Delete the song “Synthetic Blue Hour”?");
    expect(html).toContain(
      "<li>Arrangements: 2</li><li>Pages: 7</li><li>Members’ personal notes: 1</li>",
    );
    expect(html).toContain("restore it from the trash");
    expect(html).toContain('<button type="button" autofocus="">Cancel</button>');
    expect(html).toContain('<button type="button" class="danger">Move to trash</button>');
  });

  it("names the sets and shows it is removed from, and still offers the delete (M3.4a)", () => {
    const html = render(
      dialog({
        usage: usage({
          sets: [
            { id: "1", name: "Set 1 (summer)" },
            { id: "2", name: "Encores" },
          ],
          shows: [{ id: "s", name: "Summer Show" }],
          setEntries: 3,
        }),
      }),
    );
    expect(html).toContain("Delete the song “Synthetic Blue Hour”?");
    expect(html).toContain("It is removed from these sets (entries: 3):");
    expect(html).toContain("<li>Set 1 (summer)</li><li>Encores</li>");
    expect(html).toContain("Shows with these sets: Summer Show");
    expect(html).toContain("also into the sets");
    expect(html).toContain('<button type="button" class="danger">Move to trash</button>');
    const de = render(
      dialog({ usage: usage({ sets: [{ id: "1", name: "Set 1" }], setEntries: 1 }) }),
      "de",
    );
    expect(de).toContain("Es wird aus diesen Sets entfernt (Einträge: 1):");
  });

  it("still refuses while drafts exist, even when sets use it", () => {
    const html = render(
      dialog({ usage: usage({ sets: [{ id: "1", name: "Set 1" }], pageDrafts: 1 }) }),
    );
    expect(html).toContain("“Synthetic Blue Hour” cannot be deleted");
    expect(html).not.toContain("Move to trash");
    expect(html).toContain(">Close</button>");
  });

  it("explains the default arrangement and waits while checking", () => {
    const html = render(
      dialog({
        target: { kind: "arrangement", id: "a", revision: "r", name: "Standard" },
        usage: usage({ isDefaultArrangement: true, arrangements: 1 }),
      }),
      "de",
    );
    expect(html).toContain("„Standard“ kann nicht gelöscht werden");
    expect(html).toContain("Standard-Arrangement des Songs");
    const checking = render(dialog({ usage: null }));
    expect(checking).toContain("Checking where it is used…");
    expect(checking).not.toContain("Move to trash");
  });

  it("guards unsaved changes and confirms a purge separately", () => {
    const guard = renderToStaticMarkup(<GuardDialog locale="en" onKeep={noop} onDiscard={noop} />);
    expect(guard).toContain("Discard unsaved changes?");
    expect(guard).toContain(
      '<button type="button" class="primary" autofocus="">Keep editing</button>',
    );
    expect(guard).toContain(">Discard changes</button>");
    const purge = renderToStaticMarkup(
      <PurgeDialog
        locale="en"
        entry={undoEntry({ action: "delete_song" })}
        busy={false}
        onConfirm={noop}
        onCancel={noop}
      />,
    );
    expect(purge).toContain("Delete for good?");
    expect(purge).toContain("Song “Synthetic Blue Hour” and everything that was deleted with it");
    expect(purge).toContain("cannot be undone");
    expect(purge).toContain('<button type="button" autofocus="">Cancel</button>');
  });

  it("renders the dialogs in every locale without leaked keys", () => {
    for (const l of LOCALES) {
      expectNoLeaks(render(dialog({ usage: usage({ personalContents: 2 }) }), l), `${l} delete`);
      expectNoLeaks(
        render(dialog({ usage: usage({ sets: [{ id: "1", name: "S" }], pageDrafts: 1 }) }), l),
        `${l} blocked`,
      );
      expectNoLeaks(
        renderToStaticMarkup(<GuardDialog locale={l} onKeep={noop} onDiscard={noop} />),
        `${l} guard`,
      );
    }
  });
});

describe("trash", () => {
  const items = [
    undoEntry({ id: 9, action: "delete_song" }),
    undoEntry({
      id: 8,
      action: "delete_arrangement",
      arrangementId: "a",
      arrangementName: "Live",
    }),
  ];

  it("lists deleted items with restore and purge actions", () => {
    const html = renderToStaticMarkup(
      <TrashView
        locale="en"
        items={items}
        busy={false}
        notice={null}
        onRestore={noop}
        onPurge={noop}
      />,
    );
    expect(html).toContain('<h1 id="trash-title">Trash</h1>');
    expect(html).toContain("Song “Synthetic Blue Hour”");
    expect(html).toContain("Arrangement “Live” of “Synthetic Blue Hour”");
    expect(html).toContain("Deleted: ");
    expect(html).toContain('aria-label="Restore: Song “Synthetic Blue Hour”"');
    expect(html).toContain(
      'aria-label="Delete for good: Arrangement “Live” of “Synthetic Blue Hour”"',
    );
  });

  it("says when it is empty or loading, in every locale", () => {
    for (const l of LOCALES) {
      const html = renderToStaticMarkup(
        <TrashView
          locale={l}
          items={[]}
          busy={false}
          notice={null}
          onRestore={noop}
          onPurge={noop}
        />,
      );
      expectNoLeaks(html, l);
      const full = renderToStaticMarkup(
        <TrashView
          locale={l}
          items={items}
          busy={false}
          notice={null}
          onRestore={noop}
          onPurge={noop}
        />,
      );
      expectNoLeaks(full, l);
    }
    expect(
      renderToStaticMarkup(
        <TrashView
          locale="en"
          items={null}
          busy={false}
          notice={null}
          onRestore={noop}
          onPurge={noop}
        />,
      ),
    ).toContain("Loading the trash…");
  });
});

describe("shell additions", () => {
  it("offers Undo in the notice with a descriptive name", () => {
    const html = renderToStaticMarkup(
      <NoticeBox
        notice={{
          kind: "success",
          lines: ["Song “X” changed"],
          action: { label: "Undo", ariaLabel: "Undo: Song “X” changed", onClick: noop },
        }}
      />,
    );
    expect(html).toContain(
      '<button type="button" aria-label="Undo: Song “X” changed">Undo</button>',
    );
  });

  it("has the trash in the navigation and opens songs from the list", () => {
    const frame = renderToStaticMarkup(
      <Frame
        locale="en"
        view="trash"
        onView={noop}
        bands={[]}
        bandId={null}
        onBand={noop}
        importing={false}
        onImport={noop}
        notice={null}
      >
        <p>x</p>
      </Frame>,
    );
    expect(frame).toContain('aria-current="page">Trash</button>');
    const list = renderToStaticMarkup(
      <LibraryView
        locale="en"
        info={null}
        bands={[{ id: "b", name: "Synthetic Band", keyNotation: "english" }]}
        summary={null}
        songs={[
          { id: "1", title: "Amber Lights", artist: null, key: null, bpm: null, arrangements: 1 },
        ]}
        query=""
        onQuery={noop}
        importing={false}
        onImport={noop}
        error={null}
        onOpenSong={noop}
        onNewSong={noop}
      />,
    );
    expect(list).toContain('<button type="button" class="primary">New song</button>');
    expect(list).toContain(
      '<th scope="row"><button type="button" class="link-button">Amber Lights</button></th>',
    );
  });
});
