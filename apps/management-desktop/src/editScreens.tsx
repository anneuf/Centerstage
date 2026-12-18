// Stateful library-editing screens (M3.2c): they call the backend through `DesktopApi` and keep
// their state with the pure transitions of editModel.ts; the markup is in editView.tsx.
import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { t, type Locale } from "./i18n.js";
import {
  toCommandError,
  usageOf,
  type ArrangementDetail,
  type DesktopApi,
  type Edited,
  type KeyNotation,
  type UndoEntry,
  type Usage,
} from "./ipc.js";
import {
  applyStash,
  arrangementFailed,
  arrangementInputFromForm,
  discardStash,
  editorBusy,
  editorDirty,
  editorInvalid,
  editorLoaded,
  editorLoadFailed,
  editorNotation,
  editorRefreshed,
  editorReloaded,
  editorSaved,
  editorSaveFailed,
  loadingEditor,
  newSongEditor,
  openArrangementCreate,
  openArrangementDuplicate,
  openArrangementEdit,
  setArrangementField,
  setEditorNotation,
  setSongField,
  songInputFromForm,
  trashItemText,
  type ArrangementField,
  type ArrangementForm,
  type DeleteDialog,
  type DeleteTarget,
  type SongEditorState,
  type SongField,
  type SongForm,
} from "./editModel.js";
import {
  DeleteDialogView,
  PurgeDialog,
  SongEditorView,
  TrashView,
  type ArrangementCallbacks,
} from "./editView.js";
import type { KeyNotationPreference } from "./keyNotation.js";
import { errorNotice, type Notice } from "./viewModel.js";
import { exportChordPro } from "./exportModel.js";

export interface SongEditorScreenProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  /** `null`: create a new song. */
  songId: string | null;
  /** Changes when the library changed outside the editor (undo, restore): load again. */
  reloadToken: number;
  /**
   * The key notation in effect (personal choice, else the band setting; ADR-0018); the forms
   * start with it and follow its changes.
   */
  keyNotation: KeyNotation;
  /** The stored personal choice and the band's notation (the forms' notation selector). */
  notationChoice: KeyNotationPreference;
  bandNotation: KeyNotation;
  /** The user picked a choice in a form (remembered as the personal choice, as in Settings). */
  onKeyNotation: (choice: KeyNotationPreference) => void;
  /** An edit was saved (with its undo entry, `null` if nothing changed). */
  onEdited: (undo: UndoEntry | null) => void;
  /** The song went to the trash: the editor closes. */
  onDeleted: (entry: UndoEntry) => void;
  onDirtyChange: (dirty: boolean) => void;
  onBack: () => void;
  /** Opens the pages of an arrangement (M3.3c). */
  onOpenPages?: (arrangement: ArrangementDetail) => void;
  /** The "Edit for: Band / <member>" choice (M3.9b), shown above the arrangements. */
  editFor?: ReactNode;
}

export function SongEditorScreen(p: SongEditorScreenProps) {
  const { api, locale, bandId } = p;
  const [state, setState] = useState<SongEditorState>(() =>
    p.songId === null
      ? newSongEditor(p.keyNotation, p.locale)
      : loadingEditor(p.songId, p.keyNotation),
  );
  const [del, setDel] = useState<DeleteDialog | null>(null);
  // ChordPro export of an arrangement (M3.7c UI): its notice sits in the arrangement section.
  const [exportNotice, setExportNotice] = useState<Notice | null>(null);
  const exporting = useRef(false);
  // The latest state for the async handlers (they start from what the user sees now).
  const current = useRef(state);
  current.current = state;

  const dirty = editorDirty(state);
  const { onDirtyChange } = p;
  useEffect(() => onDirtyChange(dirty), [dirty, onDirtyChange]);
  useEffect(() => () => onDirtyChange(false), [onDirtyChange]);

  /** Loads the song again; the form follows only if it has no unsaved changes. */
  const refresh = useCallback(
    async (songId: string) => {
      try {
        const detail = await api.songDetail(bandId, songId);
        setState((s) =>
          s.detail === null ? editorLoaded(s, detail, locale) : editorRefreshed(s, detail, locale),
        );
      } catch (e) {
        const err = toCommandError(e);
        // Never hide typed values: with unsaved changes the form stays and says why.
        setState((s) =>
          s.detail !== null && editorDirty(s)
            ? { ...s, busy: null, notice: errorNotice(err, locale) }
            : editorLoadFailed(s, err),
        );
      }
    },
    [api, bandId, locale],
  );

  // First load, and again whenever the library changed outside the editor.
  useEffect(() => {
    const songId = current.current.songId;
    if (songId !== null) void refresh(songId);
  }, [refresh, p.reloadToken]);

  const onSave = async () => {
    const s = current.current;
    if (s.busy !== null) return;
    const built = songInputFromForm(s.form, s.songId === null);
    if ("errors" in built) {
      setState((x) => editorInvalid(x, built.errors, locale));
      return;
    }
    setState((x) => editorBusy(x, "save"));
    try {
      const result =
        s.songId === null
          ? await api.createSong(bandId, built.input, t(locale, "arrangements.defaultName"))
          : await api.updateSong(bandId, s.songId, s.revision ?? "", built.input);
      setState((x) => editorSaved(x, result.value, locale));
      p.onEdited(result.undo);
    } catch (e) {
      setState((x) => editorSaveFailed(x, toCommandError(e), locale));
    }
  };

  const onReload = async () => {
    const s = current.current;
    if (s.songId === null || s.busy !== null) return;
    setState((x) => editorBusy(x, "load"));
    try {
      const detail = await api.songDetail(bandId, s.songId);
      setState((x) => editorReloaded(x, detail, locale));
    } catch (e) {
      setState((x) => ({ ...x, busy: null, notice: errorNotice(toCommandError(e), locale) }));
    }
  };

  // The preference changed (here or in the settings): re-spell the keys, same meaning.
  useEffect(() => {
    setState((s) => setEditorNotation(s, p.keyNotation));
  }, [p.keyNotation]);

  const onField = <K extends SongField>(field: K, value: SongForm[K]) => {
    if (field === "keyNotation") p.onKeyNotation(value as KeyNotation);
    else setState((s) => setSongField(s, field, value));
  };

  // Arrangements -----------------------------------------------------------------------------

  const onArrangementSave = async () => {
    const s = current.current;
    const edit = s.arrangement;
    if (edit === null || s.busy !== null || s.songId === null) return;
    const songId = s.songId;
    setState((x) => editorBusy(x, "arrangement"));
    let result: Edited<ArrangementDetail>;
    try {
      const input = arrangementInputFromForm(edit.form);
      if (edit.mode === "create") {
        result = await api.createArrangement(bandId, songId, input);
      } else if (edit.mode === "edit") {
        result = await api.updateArrangement(
          bandId,
          edit.targetId ?? "",
          edit.revision ?? "",
          input,
        );
      } else {
        result = await api.duplicateArrangement(bandId, edit.targetId ?? "", input.name);
      }
    } catch (e) {
      setState((x) => ({
        ...x,
        busy: null,
        arrangement: x.arrangement && arrangementFailed(x.arrangement, toCommandError(e), locale),
      }));
      return;
    }
    setState((x) => ({ ...x, arrangement: null }));
    p.onEdited(result.undo);
    await refresh(songId);
  };

  const onExport = async (a: ArrangementDetail) => {
    if (current.current.busy !== null || exporting.current) return;
    exporting.current = true;
    setExportNotice({ kind: "info", lines: [t(locale, "export.busy")] });
    try {
      setExportNotice(await exportChordPro(api, locale, bandId, a.id));
    } finally {
      exporting.current = false;
    }
  };

  // The notation selectors show the personal choice incl. "Same as the band" (owner 2026-12-07).
  const notation = { choice: p.notationChoice, band: p.bandNotation, onChoice: p.onKeyNotation };

  const arrangementCallbacks: ArrangementCallbacks = {
    notation,
    onPages: p.onOpenPages,
    // ChordPro export per arrangement (owner 2026-12-11): the same command and notice as the
    // page list; nothing in the library changes, so the form keeps its state.
    onExport: (a) => void onExport(a),
    exportNotice,
    editFor: p.editFor,
    onNew: () => setState((s) => ({ ...s, arrangement: openArrangementCreate(editorNotation(s)) })),
    onEdit: (a) =>
      setState((s) => ({ ...s, arrangement: openArrangementEdit(a, locale, editorNotation(s)) })),
    onDuplicate: (a) =>
      setState((s) => ({
        ...s,
        arrangement: openArrangementDuplicate(a, locale, editorNotation(s)),
      })),
    onDelete: (a) =>
      openDelete({ kind: "arrangement", id: a.id, revision: a.revision, name: a.name }),
    onField: <K extends ArrangementField>(field: K, value: ArrangementForm[K]) => {
      if (field === "keyNotation") {
        p.onKeyNotation(value as KeyNotation);
        return;
      }
      setState((s) =>
        s.arrangement === null
          ? s
          : { ...s, arrangement: setArrangementField(s.arrangement, field, value) },
      );
    },
    onSave: () => void onArrangementSave(),
    onCancel: () => setState((s) => ({ ...s, arrangement: null })),
    onReload: () => {
      const songId = current.current.songId;
      if (songId !== null) void refresh(songId);
    },
  };

  // Delete -----------------------------------------------------------------------------------

  const openDelete = (target: DeleteTarget) => {
    setDel({ target, usage: null, busy: false, notice: null });
    const usage: Promise<Usage> =
      target.kind === "song"
        ? api.songUsage(bandId, target.id)
        : api.arrangementUsage(bandId, target.id);
    usage
      .then((u) => setDel((d) => d && { ...d, usage: u }))
      .catch((e: unknown) =>
        setDel((d) => d && { ...d, notice: errorNotice(toCommandError(e), locale) }),
      );
  };

  const onDeleteSong = () => {
    const s = current.current;
    if (s.songId === null || s.detail === null) return;
    openDelete({ kind: "song", id: s.songId, revision: s.revision ?? "", name: s.detail.title });
  };

  const onDeleteConfirm = async () => {
    if (del === null || del.busy) return;
    const { target } = del;
    setDel({ ...del, busy: true, notice: null });
    try {
      const entry =
        target.kind === "song"
          ? await api.deleteSong(bandId, target.id, target.revision)
          : await api.deleteArrangement(bandId, target.id, target.revision);
      setDel(null);
      if (target.kind === "song") {
        p.onDeleted(entry);
      } else {
        p.onEdited(entry);
        const songId = current.current.songId;
        if (songId !== null) await refresh(songId);
      }
    } catch (e) {
      const err = toCommandError(e);
      // `in_use` brings the current usage: the dialog then shows what blocks the delete.
      setDel(
        (d) =>
          d && {
            ...d,
            busy: false,
            usage: usageOf(err) ?? d.usage,
            notice: errorNotice(err, locale),
          },
      );
    }
  };

  return (
    <>
      <SongEditorView
        locale={locale}
        state={state}
        onField={onField}
        onSave={() => void onSave()}
        onBack={p.onBack}
        onDelete={onDeleteSong}
        onReload={() => void onReload()}
        onApplyStash={() => setState(applyStash)}
        onDiscardStash={() => setState(discardStash)}
        arrangement={arrangementCallbacks}
        notation={notation}
      />
      {del !== null && (
        <DeleteDialogView
          locale={locale}
          dialog={del}
          onConfirm={() => void onDeleteConfirm()}
          onCancel={() => setDel(null)}
        />
      )}
    </>
  );
}

// ---------------------------------------------------------------------------------------------
// Trash

export interface TrashScreenProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  /** Changes when the library changed elsewhere (undo, delete): load again. */
  reloadToken: number;
  /** Something was restored or purged (the library view reloads). */
  onChanged: () => void;
}

export function TrashScreen(p: TrashScreenProps) {
  const { api, locale, bandId } = p;
  const [items, setItems] = useState<UndoEntry[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [purge, setPurge] = useState<UndoEntry | null>(null);
  const [own, setOwn] = useState(0);

  useEffect(() => {
    let alive = true;
    api
      .listTrash(bandId)
      .then((list) => alive && setItems(list))
      .catch((e: unknown) => alive && setNotice(errorNotice(toCommandError(e), locale)));
    return () => {
      alive = false;
    };
  }, [api, bandId, p.reloadToken, own]);

  const onRestore = async (entry: UndoEntry) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      await api.undoEdit(bandId, entry.id);
      setNotice({
        kind: "success",
        lines: [t(locale, "trash.restored", { what: trashItemText(locale, entry) })],
      });
      p.onChanged();
    } catch (e) {
      setNotice(errorNotice(toCommandError(e), locale));
    } finally {
      setBusy(false);
      setOwn((n) => n + 1);
    }
  };

  const onPurgeConfirm = async () => {
    if (purge === null || busy) return;
    const entry = purge;
    setBusy(true);
    setNotice(null);
    try {
      await api.purgeTrashItem(bandId, entry.id);
      setPurge(null);
      setNotice({
        kind: "success",
        lines: [t(locale, "trash.purged", { what: trashItemText(locale, entry) })],
      });
      p.onChanged();
    } catch (e) {
      setPurge(null);
      setNotice(errorNotice(toCommandError(e), locale));
    } finally {
      setBusy(false);
      setOwn((n) => n + 1);
    }
  };

  return (
    <>
      <TrashView
        locale={locale}
        items={items}
        busy={busy}
        notice={notice}
        onRestore={(e) => void onRestore(e)}
        onPurge={setPurge}
      />
      {purge !== null && (
        <PurgeDialog
          locale={locale}
          entry={purge}
          busy={busy}
          onConfirm={() => void onPurgeConfirm()}
          onCancel={() => setPurge(null)}
        />
      )}
    </>
  );
}
