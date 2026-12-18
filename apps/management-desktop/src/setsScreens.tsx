// The "Sets & Shows" area (M3.4b): overview → show detail ⇄ set detail, with the dialogs. State
// and IPC here; views in setsView.tsx, logic in setsModel.ts. Every edit goes through cs-app's
// journal (revision, undo entry offered by the app shell); a change elsewhere (stale) reloads
// and keeps what the user typed.
import { useEffect, useRef, useState } from "react";
import { t, type Locale } from "./i18n.js";
import {
  showCheckOf,
  toCommandError,
  type CommandError,
  type DesktopApi,
  type Edited,
  type KeyNotation,
  type NamedRef,
  type SetDetail,
  type SetEntryDetail,
  type SetRow,
  type ShowCheck,
  type ShowDetail,
  type ShowRow,
  type ShowSlotDetail,
  type SongRow,
  type UndoEntry,
} from "./ipc.js";
import { fieldMessages, groupFieldErrors } from "./editModel.js";
import { movedOrder } from "./pageModel.js";
import {
  EMPTY_SHOW_FORM,
  copyName,
  entryFormFrom,
  entryInput,
  movedTo,
  sameEntryForm,
  sameShowForm,
  showFormFrom,
  showInput,
  type EntryForm,
  type ShowForm,
} from "./setsModel.js";
import {
  AddSongDialog,
  DeleteSetDialog,
  DeleteShowDialog,
  EntryDialog,
  NameDialog,
  NewShowDialog,
  SetDetailView,
  SetsOverviewView,
  ShowDetailView,
  rowControlId,
} from "./setsView.js";
import { errorNotice, type Notice } from "./viewModel.js";
import { openChoice, type OpenChoice } from "./teleprompterModel.js";
import { OpenShowDialog } from "./teleprompterDialogs.js";
import { useMembers } from "./membersScreens.js";
import { memberOptions } from "./personalModel.js";

export interface SetsScreenProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  keyNotation: KeyNotation;
  /** Changes after an undo/restore elsewhere: load again. */
  reloadToken: number;
  /** An edit with its undo entry (the shell offers Undo). */
  onEdited: (entry: UndoEntry | null) => void;
  /** Opens the page list of an arrangement (from the stage check). */
  onOpenPages: (songId: string, arrangementId: string) => void;
  /** Unsaved show details (the shell asks before leaving). */
  onDirtyChange: (dirty: boolean) => void;
}

type Place =
  | { kind: "overview" }
  | { kind: "show"; id: string }
  | { kind: "set"; id: string; fromShow: string | null };

type Arrangements = { id: string; name: string; isDefault: boolean }[];

type Messages = Record<string, string[]>;

interface NameState {
  kind: "newSet" | "renameSet" | "duplicateSet" | "duplicateShow";
  value: string;
  messages: string[];
  busy: boolean;
  notice: Notice | null;
}

interface EntryState {
  entry: SetEntryDetail;
  arrangements: Arrangements | null;
  initial: EntryForm;
  form: EntryForm;
  messages: Messages;
  busy: boolean;
  notice: Notice | null;
}

interface AddState {
  songs: SongRow[] | null;
  query: string;
  songId: string | null;
  arrangements: Arrangements | null;
  arrangementId: string;
  busy: boolean;
  notice: Notice | null;
}

function messagesOf(locale: Locale, err: CommandError, fields: readonly string[]): Messages {
  const grouped = groupFieldErrors(err);
  const out: Messages = {};
  for (const f of fields) {
    const m = fieldMessages(locale, f, grouped[f]);
    if (m.length > 0) out[f] = m;
  }
  return out;
}

function arrangementsOf(detail: {
  defaultArrangementId: string;
  arrangements: { id: string; name: string }[];
}): Arrangements {
  return detail.arrangements.map((a) => ({
    id: a.id,
    name: a.name,
    isDefault: a.id === detail.defaultArrangementId,
  }));
}

export function SetsScreen(p: SetsScreenProps) {
  const { api, locale, bandId } = p;
  const [place, setPlace] = useState<Place>({ kind: "overview" });
  const [shows, setShows] = useState<ShowRow[] | null>(null);
  const [sets, setSets] = useState<SetRow[] | null>(null);
  const [show, setShow] = useState<ShowDetail | null>(null);
  const [set, setSet] = useState<SetDetail | null>(null);
  const [form, setForm] = useState<{ id: string; form: ShowForm; base: ShowForm } | null>(null);
  const [formMessages, setFormMessages] = useState<Messages>({});
  const [check, setCheck] = useState<ShowCheck | null>(null);
  const [checking, setChecking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [announce, setAnnounce] = useState<string | null>(null);
  const [own, setOwn] = useState(0);
  const [nameDialog, setNameDialog] = useState<NameState | null>(null);
  const [newShow, setNewShow] = useState<{
    form: ShowForm;
    messages: Messages;
    busy: boolean;
    notice: Notice | null;
  } | null>(null);
  const [entryDialog, setEntryDialog] = useState<EntryState | null>(null);
  const [add, setAdd] = useState<AddState | null>(null);
  const [delSet, setDelSet] = useState<{
    shows: NamedRef[] | null;
    busy: boolean;
    notice: Notice | null;
  } | null>(null);
  const [delShow, setDelShow] = useState<{ busy: boolean; notice: Notice | null } | null>(null);
  // After a move the focus follows the moved row.
  const focusAfter = useRef<{ id: string; control: "up" | "down" } | null>(null);

  const go = (next: Place) => {
    setNotice(null);
    setAnnounce(null);
    setCheck(null);
    setPlace(next);
  };

  // Loading -----------------------------------------------------------------------------------

  useEffect(() => {
    let alive = true;
    const gone = (e: unknown) => {
      if (!alive) return;
      const err = toCommandError(e);
      if (err.code === "not_found") {
        // Deleted or its creation undone (here or elsewhere): back to the overview.
        setPlace({ kind: "overview" });
        setNotice({ kind: "info", lines: [t(locale, "sets.gone")] });
      } else {
        setNotice(errorNotice(err, locale));
      }
    };
    if (place.kind === "overview") {
      Promise.all([api.showList(bandId), api.setList(bandId)])
        .then(([sh, se]) => {
          if (!alive) return;
          setShows(sh);
          setSets(se);
        })
        .catch(gone);
    } else if (place.kind === "show") {
      Promise.all([api.showDetail(bandId, place.id), api.setList(bandId)])
        .then(([d, se]) => {
          if (!alive) return;
          setShow(d);
          setSets(se);
        })
        .catch(gone);
    } else {
      api
        .setDetail(bandId, place.id)
        .then((d) => alive && setSet(d))
        .catch(gone);
    }
    return () => {
      alive = false;
    };
  }, [api, bandId, place, p.reloadToken, own]);

  // A reload after an undo elsewhere makes an old check result misleading.
  useEffect(() => setCheck(null), [p.reloadToken]);

  // The show form follows the stored show unless the user has typed something.
  useEffect(() => {
    if (show === null) return;
    const stored = showFormFrom(show);
    setForm((f) =>
      f === null || f.id !== show.id || sameShowForm(f.form, f.base)
        ? { id: show.id, form: stored, base: stored }
        : { ...f, base: stored },
    );
  }, [show]);

  const showDirty =
    place.kind === "show" &&
    form !== null &&
    form.id === place.id &&
    !sameShowForm(form.form, form.base);
  useEffect(() => p.onDirtyChange(showDirty), [showDirty]);
  useEffect(() => () => p.onDirtyChange(false), []);

  useEffect(() => {
    const f = focusAfter.current;
    if (f === null) return;
    focusAfter.current = null;
    const other = f.control === "up" ? "down" : "up";
    for (const control of [f.control, other, "open"] as const) {
      const el = document.getElementById(rowControlId(f.id, control));
      if (el instanceof HTMLButtonElement && !el.disabled) {
        el.focus();
        break;
      }
    }
  }, [show, set]);

  // Running edits -----------------------------------------------------------------------------

  /** Runs an edit; a stale or other refusal shows a notice and reloads (typed values stay). */
  const run = async (work: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    setAnnounce(null);
    try {
      await work();
    } catch (e) {
      const err = toCommandError(e);
      setNotice(
        err.code === "stale_record"
          ? { kind: "error", lines: [t(locale, "sets.stale")] }
          : errorNotice(err, locale),
      );
      setOwn((n) => n + 1);
    } finally {
      setBusy(false);
    }
  };

  const showEdited = (r: Edited<ShowDetail>) => {
    setShow(r.value);
    setCheck(null);
    p.onEdited(r.undo);
  };
  const setEdited = (r: Edited<SetDetail>) => {
    setSet(r.value);
    p.onEdited(r.undo);
  };

  // Overview ----------------------------------------------------------------------------------

  const openNewSet = () =>
    setNameDialog({ kind: "newSet", value: "", messages: [], busy: false, notice: null });
  const openNewShow = () =>
    setNewShow({ form: EMPTY_SHOW_FORM, messages: {}, busy: false, notice: null });

  const onCreateShow = async () => {
    if (newShow === null || newShow.busy) return;
    setNewShow({ ...newShow, busy: true, notice: null });
    try {
      const r = await api.createShow(bandId, showInput(newShow.form));
      setNewShow(null);
      p.onEdited(r.undo);
      setShow(r.value);
      go({ kind: "show", id: r.value.id });
    } catch (e) {
      const err = toCommandError(e);
      const messages = messagesOf(locale, err, ["name", "date", "venue"]);
      setNewShow(
        (d) =>
          d && {
            ...d,
            busy: false,
            messages,
            notice: Object.keys(messages).length > 0 ? null : errorNotice(err, locale),
          },
      );
    }
  };

  // Names (new set, rename, duplicate) --------------------------------------------------------

  const onNameSubmit = async () => {
    const d = nameDialog;
    if (d === null || d.busy) return;
    setNameDialog({ ...d, busy: true, notice: null, messages: [] });
    try {
      if (d.kind === "newSet") {
        const r = await api.createSet(bandId, d.value);
        p.onEdited(r.undo);
        setSet(r.value);
        setNameDialog(null);
        go({ kind: "set", id: r.value.id, fromShow: null });
      } else if (d.kind === "renameSet" && set !== null) {
        const r = await api.renameSet(bandId, set.id, set.revision, d.value);
        setNameDialog(null);
        setEdited(r);
      } else if (d.kind === "duplicateSet" && set !== null) {
        const r = await api.duplicateSet(bandId, set.id, d.value);
        p.onEdited(r.undo);
        setSet(r.value);
        setNameDialog(null);
        go({ kind: "set", id: r.value.id, fromShow: null });
      } else if (d.kind === "duplicateShow" && show !== null) {
        const r = await api.duplicateShow(bandId, show.id, d.value);
        p.onEdited(r.undo);
        setShow(r.value);
        setNameDialog(null);
        go({ kind: "show", id: r.value.id });
      }
    } catch (e) {
      const err = toCommandError(e);
      const messages = messagesOf(locale, err, ["name"]).name ?? [];
      if (err.code === "stale_record") setOwn((n) => n + 1);
      setNameDialog(
        (x) =>
          x && {
            ...x,
            busy: false,
            messages,
            notice:
              messages.length > 0
                ? null
                : err.code === "stale_record"
                  ? { kind: "error", lines: [t(locale, "sets.staleDialog")] }
                  : errorNotice(err, locale),
          },
      );
    }
  };

  // Show detail -------------------------------------------------------------------------------

  const onSaveShowForm = () => {
    if (show === null || form === null || form.id !== show.id) return;
    const current = show;
    const typed = form.form;
    setFormMessages({});
    void run(async () => {
      try {
        const r = await api.updateShow(bandId, current.id, current.revision, showInput(typed));
        setForm({ id: r.value.id, form: showFormFrom(r.value), base: showFormFrom(r.value) });
        showEdited(r);
      } catch (e) {
        const err = toCommandError(e);
        if (err.code !== "invalid_input") throw e;
        setFormMessages(messagesOf(locale, err, ["name", "date", "venue", "notes"]));
        setNotice({ kind: "error", lines: [t(locale, "editor.fixFields")] });
      }
    });
  };

  const onAddSet = (setId: string) => {
    if (show === null) return;
    const current = show;
    void run(async () => {
      const r = await api.addShowSet(bandId, current.id, current.revision, setId);
      showEdited(r);
      setAnnounce(t(locale, "shows.setAdded"));
    });
  };

  const onLabel = (slot: ShowSlotDetail, label: string) => {
    if (show === null) return;
    const current = show;
    const value = label.trim() === "" ? null : label;
    void run(async () =>
      showEdited(await api.updateShowSet(bandId, current.id, current.revision, slot.slotId, value)),
    );
  };

  const onRemoveSlot = (slot: ShowSlotDetail) => {
    if (show === null) return;
    const current = show;
    void run(async () =>
      showEdited(await api.removeShowSet(bandId, current.id, current.revision, slot.slotId)),
    );
  };

  const reorderShow = (
    order: string[] | null,
    moved: string,
    to: number,
    control: "up" | "down",
  ) => {
    if (show === null || order === null) return;
    const current = show;
    void run(async () => {
      const r = await api.reorderShowSets(bandId, current.id, current.revision, order);
      focusAfter.current = { id: moved, control };
      showEdited(r);
      setAnnounce(t(locale, "sets.moved", { n: to + 1 }));
    });
  };

  const onCheck = async () => {
    if (show === null || checking) return;
    setChecking(true);
    setCheck(null);
    try {
      setCheck(await api.checkShow(bandId, show.id));
    } catch (e) {
      setNotice(errorNotice(toCommandError(e), locale));
    } finally {
      setChecking(false);
    }
  };

  // Teleprompter (M3.7c) ----------------------------------------------------------------------

  const [starting, setStarting] = useState(false);
  // "as: Band / <member>" (M3.9b): whose view the teleprompter shows.
  const members = useMembers(api, bandId, p.reloadToken);
  const [tpAs, setTpAs] = useState<string | null>(null);
  const asMember = tpAs !== null && (members ?? []).some((m) => m.id === tpAs) ? tpAs : null;
  const [tpDialog, setTpDialog] = useState<{
    showId: string;
    name: string;
    choice: Exclude<OpenChoice, { kind: "open" }>;
  } | null>(null);

  /**
   * Opens the show in the teleprompter (`open`: on its first page, replacing what is open;
   * `continue`: the same show stays where it is) and shows the window. A show the stage would
   * refuse comes back with its stage check, shown below like "Check for stage".
   */
  const startTeleprompter = async (showId: string, name: string, mode: "open" | "continue") => {
    setStarting(true);
    setNotice({ kind: "info", lines: [t(locale, "tp.starting")] });
    try {
      if (mode === "open") await api.teleprompterOpenAs(bandId, showId, asMember);
      await api.openTeleprompterWindow(bandId, locale);
      setTpDialog(null);
      setNotice({
        kind: "success",
        lines: [t(locale, mode === "open" ? "tp.started" : "tp.continued", { show: name })],
      });
    } catch (e) {
      setTpDialog(null);
      const err = toCommandError(e);
      const blocked = showCheckOf(err);
      if (err.code === "personal_not_loadable") {
        setNotice({
          kind: "error",
          lines: [
            t(locale, "tp.personalNotLoadable", { show: name }),
            t(locale, "error.detail", { message: err.message }),
          ],
        });
      } else if (blocked !== null) {
        setCheck(blocked);
        setNotice({ kind: "error", lines: [t(locale, "tp.notLoadable", { show: name })] });
      } else {
        setNotice(errorNotice(err, locale));
      }
    } finally {
      setStarting(false);
    }
  };

  /** "Start teleprompter": asks first while another or the same show is running or paused. */
  const onStartTeleprompter = async () => {
    if (show === null || starting) return;
    const { id, name } = show;
    try {
      const choice = openChoice(await api.teleprompterState(bandId), id, asMember);
      if (choice.kind === "open") await startTeleprompter(id, name, "open");
      else setTpDialog({ showId: id, name, choice });
    } catch (e) {
      setNotice(errorNotice(toCommandError(e), locale));
    }
  };

  const onDeleteShow = async () => {
    if (show === null || delShow === null || delShow.busy) return;
    setDelShow({ busy: true, notice: null });
    try {
      const entry = await api.deleteShow(bandId, show.id, show.revision);
      setDelShow(null);
      p.onDirtyChange(false);
      setForm(null);
      p.onEdited(entry);
      go({ kind: "overview" });
    } catch (e) {
      const err = toCommandError(e);
      if (err.code === "stale_record") setOwn((n) => n + 1);
      setDelShow({ busy: false, notice: errorNotice(err, locale) });
    }
  };

  // Set detail --------------------------------------------------------------------------------

  const reorderSet = (
    order: string[] | null,
    moved: string,
    to: number,
    control: "up" | "down",
  ) => {
    if (set === null || order === null) return;
    const current = set;
    void run(async () => {
      const r = await api.reorderSetEntries(bandId, current.id, current.revision, order);
      focusAfter.current = { id: moved, control };
      setEdited(r);
      setAnnounce(t(locale, "sets.moved", { n: to + 1 }));
    });
  };

  const onRemoveEntry = (e: SetEntryDetail) => {
    if (set === null) return;
    const current = set;
    void run(async () => {
      setEdited(await api.removeSetEntry(bandId, current.id, current.revision, e.id));
      setAnnounce(t(locale, "sets.removed", { song: e.songTitle }));
    });
  };

  const openEntry = (e: SetEntryDetail) => {
    const initial = entryFormFrom(e, p.keyNotation, locale);
    setEntryDialog({
      entry: e,
      arrangements: null,
      initial,
      form: initial,
      messages: {},
      busy: false,
      notice: null,
    });
    api
      .songDetail(bandId, e.songId)
      .then((d) =>
        setEntryDialog((x) =>
          x && x.entry.id === e.id ? { ...x, arrangements: arrangementsOf(d) } : x,
        ),
      )
      .catch((err: unknown) =>
        setEntryDialog((x) => x && { ...x, notice: errorNotice(toCommandError(err), locale) }),
      );
  };

  const onEntrySubmit = async () => {
    const d = entryDialog;
    if (d === null || d.busy || set === null) return;
    if (sameEntryForm(d.form, d.initial)) {
      setEntryDialog(null);
      return;
    }
    const current = set;
    setEntryDialog({ ...d, busy: true, notice: null, messages: {} });
    try {
      const r = await api.updateSetEntry(
        bandId,
        current.id,
        current.revision,
        d.entry.id,
        entryInput(d.form, p.keyNotation),
      );
      setEntryDialog(null);
      setEdited(r);
    } catch (e) {
      const err = toCommandError(e);
      const messages = messagesOf(locale, err, [
        "arrangementId",
        "keyOverride",
        "bpmOverride",
        "note",
      ]);
      if (err.code === "stale_record") setOwn((n) => n + 1);
      setEntryDialog(
        (x) =>
          x && {
            ...x,
            busy: false,
            messages,
            notice:
              Object.keys(messages).length > 0
                ? { kind: "error", lines: [t(locale, "editor.fixFields")] }
                : err.code === "stale_record"
                  ? { kind: "error", lines: [t(locale, "sets.staleDialog")] }
                  : errorNotice(err, locale),
          },
      );
    }
  };

  const openAdd = () => {
    setAdd({
      songs: null,
      query: "",
      songId: null,
      arrangements: null,
      arrangementId: "",
      busy: false,
      notice: null,
    });
    api
      .listSongs(bandId)
      .then((songs) => setAdd((a) => a && { ...a, songs }))
      .catch((e: unknown) =>
        setAdd((a) => a && { ...a, songs: [], notice: errorNotice(toCommandError(e), locale) }),
      );
  };

  const onPickSong = (songId: string) => {
    setAdd((a) => a && { ...a, songId, arrangements: null, arrangementId: "", notice: null });
    api
      .songDetail(bandId, songId)
      .then((d) =>
        setAdd((a) => (a && a.songId === songId ? { ...a, arrangements: arrangementsOf(d) } : a)),
      )
      .catch((e: unknown) =>
        setAdd((a) => a && { ...a, notice: errorNotice(toCommandError(e), locale) }),
      );
  };

  const onAddSubmit = async () => {
    const a = add;
    if (a === null || a.busy || a.songId === null || set === null) return;
    const current = set;
    const songId = a.songId;
    const title = a.songs?.find((s) => s.id === songId)?.title ?? "";
    setAdd({ ...a, busy: true, notice: null });
    try {
      const r = await api.addSetEntry(bandId, current.id, current.revision, songId, {
        arrangementId: a.arrangementId === "" ? null : a.arrangementId,
      });
      setEdited(r);
      // The dialog stays open for the next song.
      setAdd(
        (x) =>
          x && {
            ...x,
            busy: false,
            songId: null,
            arrangements: null,
            arrangementId: "",
            notice: { kind: "success", lines: [t(locale, "addSong.added", { song: title })] },
          },
      );
    } catch (e) {
      const err = toCommandError(e);
      if (err.code === "stale_record") setOwn((n) => n + 1);
      setAdd(
        (x) =>
          x && {
            ...x,
            busy: false,
            notice:
              err.code === "stale_record"
                ? { kind: "error", lines: [t(locale, "sets.staleDialog")] }
                : errorNotice(err, locale),
          },
      );
    }
  };

  const openDeleteSet = () => {
    if (set === null) return;
    setDelSet({ shows: null, busy: false, notice: null });
    api
      .setUsage(bandId, set.id)
      .then((u) => setDelSet((d) => d && { ...d, shows: u.shows }))
      .catch((e: unknown) =>
        setDelSet((d) => d && { ...d, notice: errorNotice(toCommandError(e), locale) }),
      );
  };

  const onDeleteSet = async () => {
    if (set === null || delSet === null || delSet.busy) return;
    const from = place.kind === "set" ? place.fromShow : null;
    setDelSet({ ...delSet, busy: true, notice: null });
    try {
      const entry = await api.deleteSet(bandId, set.id, set.revision);
      setDelSet(null);
      p.onEdited(entry);
      go(from === null ? { kind: "overview" } : { kind: "show", id: from });
    } catch (e) {
      const err = toCommandError(e);
      if (err.code === "stale_record") setOwn((n) => n + 1);
      setDelSet((d) => d && { ...d, busy: false, notice: errorNotice(err, locale) });
    }
  };

  // Rendering ---------------------------------------------------------------------------------

  const nameTexts = (k: NameState["kind"]) => {
    switch (k) {
      case "newSet":
        return { title: t(locale, "sets.newTitle"), submit: t(locale, "sets.create") };
      case "renameSet":
        return { title: t(locale, "sets.renameTitle"), submit: t(locale, "sets.renameSave") };
      case "duplicateSet":
        return { title: t(locale, "sets.duplicateTitle"), submit: t(locale, "sets.duplicateSave") };
      default:
        return {
          title: t(locale, "shows.duplicateTitle"),
          submit: t(locale, "sets.duplicateSave"),
        };
    }
  };

  const currentShow = place.kind === "show" && show?.id === place.id ? show : null;
  const currentSet = place.kind === "set" && set?.id === place.id ? set : null;
  const fromShow = place.kind === "set" ? place.fromShow : null;

  return (
    <>
      {place.kind === "overview" && (
        <SetsOverviewView
          locale={locale}
          shows={shows}
          sets={sets}
          busy={busy}
          notice={notice}
          onOpenShow={(id) => go({ kind: "show", id })}
          onOpenSet={(id) => go({ kind: "set", id, fromShow: null })}
          onNewShow={openNewShow}
          onNewSet={openNewSet}
        />
      )}
      {place.kind === "show" && (
        <ShowDetailView
          locale={locale}
          show={currentShow}
          sets={sets ?? []}
          form={form?.form ?? EMPTY_SHOW_FORM}
          formMessages={formMessages}
          formChanged={showDirty}
          busy={busy}
          notice={notice}
          announce={announce}
          check={check}
          checking={checking}
          onBack={() => go({ kind: "overview" })}
          onForm={(f) => setForm((x) => x && { ...x, form: f })}
          onSaveForm={onSaveShowForm}
          onAddSet={onAddSet}
          onOpenSet={(id) => go({ kind: "set", id, fromShow: place.id })}
          onLabel={onLabel}
          onRemoveSlot={onRemoveSlot}
          onMove={(i, delta) => {
            const ids = currentShow?.sets.map((s) => s.slotId) ?? [];
            const moved = ids[i];
            if (moved !== undefined)
              reorderShow(movedOrder(ids, i, delta), moved, i + delta, delta < 0 ? "up" : "down");
          }}
          onDrop={(from, to) => {
            const ids = currentShow?.sets.map((s) => s.slotId) ?? [];
            const moved = ids[from];
            if (moved !== undefined) reorderShow(movedTo(ids, from, to), moved, to, "up");
          }}
          onCheck={() => void onCheck()}
          onOpenPage={p.onOpenPages}
          onStartTeleprompter={() => void onStartTeleprompter()}
          startingTeleprompter={starting}
          teleprompterAs={
            <label className="tp-as">
              <span>{t(locale, "tp.as")}</span>
              <select
                value={asMember ?? ""}
                disabled={starting || members === null}
                onChange={(e) => setTpAs(e.target.value === "" ? null : e.target.value)}
              >
                {memberOptions(locale, members ?? [], "tp.asBand").map((o) => (
                  <option key={o.value} value={o.value}>
                    {o.label}
                  </option>
                ))}
              </select>
            </label>
          }
          onDuplicate={() =>
            currentShow &&
            setNameDialog({
              kind: "duplicateShow",
              value: copyName(locale, currentShow.name),
              messages: [],
              busy: false,
              notice: null,
            })
          }
          onDelete={() => setDelShow({ busy: false, notice: null })}
        />
      )}
      {place.kind === "set" && (
        <SetDetailView
          locale={locale}
          set={currentSet}
          keyNotation={p.keyNotation}
          busy={busy}
          notice={notice}
          announce={announce}
          backLabel={t(locale, fromShow === null ? "sets.back" : "sets.backToShow")}
          onBack={() =>
            go(fromShow === null ? { kind: "overview" } : { kind: "show", id: fromShow })
          }
          onOpenShow={(id) => go({ kind: "show", id })}
          onAddSong={openAdd}
          onEdit={openEntry}
          onRemove={onRemoveEntry}
          onMove={(i, delta) => {
            const ids = currentSet?.entries.map((e) => e.id) ?? [];
            const moved = ids[i];
            if (moved !== undefined)
              reorderSet(movedOrder(ids, i, delta), moved, i + delta, delta < 0 ? "up" : "down");
          }}
          onDrop={(from, to) => {
            const ids = currentSet?.entries.map((e) => e.id) ?? [];
            const moved = ids[from];
            if (moved !== undefined) reorderSet(movedTo(ids, from, to), moved, to, "up");
          }}
          onRename={() =>
            currentSet &&
            setNameDialog({
              kind: "renameSet",
              value: currentSet.name,
              messages: [],
              busy: false,
              notice: null,
            })
          }
          onDuplicate={() =>
            currentSet &&
            setNameDialog({
              kind: "duplicateSet",
              value: copyName(locale, currentSet.name),
              messages: [],
              busy: false,
              notice: null,
            })
          }
          onDelete={openDeleteSet}
        />
      )}
      {nameDialog !== null && (
        <NameDialog
          locale={locale}
          id="name-dialog"
          {...nameTexts(nameDialog.kind)}
          label={t(locale, nameDialog.kind === "duplicateShow" ? "shows.name" : "sets.name")}
          value={nameDialog.value}
          messages={nameDialog.messages}
          busy={nameDialog.busy}
          notice={nameDialog.notice}
          onChange={(value) => setNameDialog((d) => d && { ...d, value, messages: [] })}
          onSubmit={() => void onNameSubmit()}
          onCancel={() => setNameDialog(null)}
        />
      )}
      {newShow !== null && (
        <NewShowDialog
          locale={locale}
          form={newShow.form}
          messages={newShow.messages}
          busy={newShow.busy}
          notice={newShow.notice}
          onChange={(f) => setNewShow((d) => d && { ...d, form: f })}
          onSubmit={() => void onCreateShow()}
          onCancel={() => setNewShow(null)}
        />
      )}
      {entryDialog !== null && (
        <EntryDialog
          locale={locale}
          entry={entryDialog.entry}
          arrangements={entryDialog.arrangements}
          form={entryDialog.form}
          messages={entryDialog.messages}
          keyNotation={p.keyNotation}
          busy={entryDialog.busy}
          notice={entryDialog.notice}
          onChange={(f) => setEntryDialog((d) => d && { ...d, form: f })}
          onSubmit={() => void onEntrySubmit()}
          onCancel={() => setEntryDialog(null)}
        />
      )}
      {add !== null && (
        <AddSongDialog
          locale={locale}
          songs={add.songs}
          query={add.query}
          songId={add.songId}
          arrangements={add.arrangements}
          arrangementId={add.arrangementId}
          busy={add.busy}
          notice={add.notice}
          onQuery={(query) => setAdd((a) => a && { ...a, query })}
          onSong={onPickSong}
          onArrangement={(arrangementId) => setAdd((a) => a && { ...a, arrangementId })}
          onSubmit={() => void onAddSubmit()}
          onCancel={() => setAdd(null)}
        />
      )}
      {delSet !== null && currentSet !== null && (
        <DeleteSetDialog
          locale={locale}
          name={currentSet.name}
          shows={delSet.shows}
          busy={delSet.busy}
          notice={delSet.notice}
          onConfirm={() => void onDeleteSet()}
          onCancel={() => setDelSet(null)}
        />
      )}
      {delShow !== null && currentShow !== null && (
        <DeleteShowDialog
          locale={locale}
          name={currentShow.name}
          busy={delShow.busy}
          notice={delShow.notice}
          onConfirm={() => void onDeleteShow()}
          onCancel={() => setDelShow(null)}
        />
      )}
      {tpDialog !== null && (
        <OpenShowDialog
          locale={locale}
          choice={tpDialog.choice}
          showName={tpDialog.name}
          busy={starting}
          onOpen={() => void startTeleprompter(tpDialog.showId, tpDialog.name, "open")}
          onContinue={() => void startTeleprompter(tpDialog.showId, tpDialog.name, "continue")}
          onCancel={() => setTpDialog(null)}
        />
      )}
    </>
  );
}
