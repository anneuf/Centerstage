// Desktop shell state: app info, band list, the selected band's summary and songs, import
// (folder dialog → preview screen → import of the selection, M3.2b), library editing with
// undo, trash and an unsaved-changes guard (M3.2c); key notation: personal choice or the band
// setting, editable in Settings with undo (M3.2e, ADR-0018); pages of an arrangement with the
// page editor (M3.3c): leaving it (band switch, navigation, import) runs its leave flow first.
// Bands (M3.3h): a welcome screen without bands, "Create a band…", the band name in Settings.
// Sets & Shows (M3.4b): the set and show builder; its stage check opens the page editor.
// Members (M3.9b): "Members" in the navigation; "Edit for: Band / <member>" in the song
// editor and the page list switches the page list to the member's own versions (until M4 the
// desktop user picks the member they edit for).
// Teleprompter (M3.7c): "Teleprompter" in the top bar opens the band's teleprompter window (it
// resumes the stored session); "Start teleprompter" on a show is in the show builder.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { t, type Locale } from "./i18n.js";
import {
  buildSelection,
  openScreen,
  outcomeNotice,
  screenBusy,
  screenFailed,
  screenRefreshed,
  setGroupNew,
  setInclude,
  setResolution,
  type GroupKey,
  type PreviewScreen,
} from "./importModel.js";
import { ImportPreviewView } from "./importView.js";
import {
  actionText,
  fieldMessages,
  isTextField,
  isUndoShortcut,
  type TargetLike,
} from "./editModel.js";
import { SongEditorScreen, TrashScreen } from "./editScreens.js";
import { GuardDialog } from "./editView.js";
import { PagesScreen, type LeaveHandler } from "./pageScreens.js";
import { EditForPicker, MembersScreen, useMembers } from "./membersScreens.js";
import { MemberPagesScreen } from "./memberPages.js";
import { CreateBandDialog, WelcomeView } from "./bandsView.js";
import { SetsScreen } from "./setsScreens.js";
import { PdfAssetsSection } from "./pdfScreens.js";
import {
  AccountsSection,
  DiagnosticsSection,
  JoinDialog,
  useAutoSync,
  ShareSection,
  SyncStatusBar,
} from "./sharingScreens.js";
import { PdfPreviewContext, desktopPdfCache, usePdfPreviewSupport } from "./pdfPreview.js";
import { initialBandForm, newBandInput, undoFailedNotice, type BandForm } from "./bandsModel.js";
import {
  fieldErrorsOf,
  toCommandError,
  type AppInfo,
  type BandEntry,
  type BandSettingsDetail,
  type DesktopApi,
  type KeyNotation,
  type LibrarySummary,
  type Resolution,
  type SongRow,
  type UndoEntry,
} from "./ipc.js";
import { bandNotation, effectiveNotation, type KeyNotationPreference } from "./keyNotation.js";
import { cancelledNotice, errorNotice, pickBand, type Notice } from "./viewModel.js";
import {
  Frame,
  LibraryView,
  PlaceholderView,
  SettingsView,
  type BandRenameResult,
  type View,
  type VoiceRenameResult,
} from "./views.js";

export interface AppProps {
  api: DesktopApi;
  initialLocale: Locale;
  onLocaleChange: (locale: Locale) => void;
  /**
   * Remembered personal key notation choice (`"band"`: follow the current band's setting).
   * Display/input only; stored keys stay English.
   */
  initialKeyNotation: KeyNotationPreference;
  onKeyNotationChange: (preference: KeyNotationPreference) => void;
}

interface BandData {
  bandId: string;
  summary: LibrarySummary;
  songs: SongRow[];
}

export function App({
  api,
  initialLocale,
  onLocaleChange,
  initialKeyNotation,
  onKeyNotationChange,
}: AppProps) {
  const [locale, setLocale] = useState<Locale>(initialLocale);
  const [notationChoice, setNotationChoice] = useState<KeyNotationPreference>(initialKeyNotation);
  const [view, setView] = useState<View>("library");
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [bands, setBands] = useState<BandEntry[] | null>(null);
  const [bandId, setBandId] = useState<string | null>(null);
  const [data, setData] = useState<BandData | null>(null);
  const [dataError, setDataError] = useState<Notice | null>(null);
  const [query, setQuery] = useState("");
  const [importing, setImporting] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [reload, setReload] = useState(0);
  // PDF previews (M3.5b): one document cache for the app, the asset URLs of the current band.
  const pdfCache = useMemo(() => desktopPdfCache(api), [api]);
  const pdfSupport = usePdfPreviewSupport(pdfCache, bandId);
  const [screen, setScreen] = useState<PreviewScreen | null>(null);
  // Editing (M3.2c): the open song editor (`songId` null = new song; `key` remounts it).
  const [editing, setEditing] = useState<{ key: number; songId: string | null } | null>(null);
  // Pages (M3.3c): the open arrangement's page list / page editor (over the song editor).
  const [pages, setPages] = useState<{ key: number; songId: string; arrangementId: string } | null>(
    null,
  );
  // The page editor's leave flow (save, fit gate); runs before every way out of it.
  const leaveHandler = useRef<LeaveHandler | null>(null);
  const setLeaveHandler = useCallback((h: LeaveHandler | null) => {
    leaveHandler.current = h;
  }, []);
  // Unsaved changes in the editor: a ref for the handlers, state for the guard dialog.
  const dirty = useRef(false);
  const [pendingLeave, setPendingLeave] = useState<(() => void) | null>(null);
  // Bumped after an undo/restore so the editor and the trash load again.
  const [outside, setOutside] = useState(0);
  const undoing = useRef(false);
  // Settings (M3.2e): the current band's settings, a change being saved, a load error.
  const [bandSettings, setBandSettings] = useState<BandSettingsDetail | null>(null);
  const [bandSettingsBusy, setBandSettingsBusy] = useState(false);
  const [bandSettingsError, setBandSettingsError] = useState<Notice | null>(null);
  // Members (M3.9b): whose pages the song editor and the page list edit (`null`: the band's).
  const [editFor, setEditFor] = useState<string | null>(null);
  // Creating a band (M3.3h): the open dialog.
  const [create, setCreate] = useState<{
    form: BandForm;
    busy: boolean;
    nameMessages: string[];
    notice: Notice | null;
  } | null>(null);

  // Joining a band (M4.5b): the open dialog; the pasted text stays for a later try.
  const [joining, setJoining] = useState(false);
  const [joinText, setJoinText] = useState("");
  // Bumped after a sync or a share/join so the sharing views load again.
  const [sharingToken, setSharingToken] = useState(0);

  const loadBands = useCallback(
    async (prefer: string | null) => {
      try {
        const list = await api.listBands();
        setBands(list);
        setBandId((current) => pickBand(list, prefer ?? current));
      } catch (e) {
        setBands([]);
        setNotice(errorNotice(toCommandError(e), locale));
      }
    },
    [api, locale],
  );

  // Start: app info, then the band list (unless the library could not be opened).
  useEffect(() => {
    let alive = true;
    api
      .appInfo()
      .then((i) => {
        if (!alive) return;
        setInfo(i);
        if (i.libraryError === null) void loadBands(null);
      })
      .catch((e: unknown) => alive && setNotice(errorNotice(toCommandError(e), locale)));
    return () => {
      alive = false;
    };
    // Runs once per api; later locale changes do not reload.
  }, [api]);

  // The selected band's summary and songs (again after every import: `reload`).
  useEffect(() => {
    if (bandId === null) {
      setData(null);
      return;
    }
    let alive = true;
    setDataError(null);
    Promise.all([api.librarySummary(bandId), api.listSongs(bandId)])
      .then(([summary, songs]) => alive && setData({ bandId, summary, songs }))
      .catch((e: unknown) => alive && setDataError(errorNotice(toCommandError(e), locale)));
    return () => {
      alive = false;
    };
  }, [api, bandId, reload]);

  // Import step 1: the folder dialog (Rust side) and the preview.
  const onImport = useCallback(async () => {
    if (importing || screen !== null) return;
    setImporting(true);
    setNotice(null);
    try {
      const result = await api.previewBandImport(locale);
      if (result.status === "cancelled") {
        setNotice(cancelledNotice(locale));
      } else {
        const { status: _status, ...preview } = result;
        setScreen(openScreen(preview));
      }
    } catch (e) {
      setNotice(errorNotice(toCommandError(e), locale));
    } finally {
      setImporting(false);
    }
  }, [api, importing, locale, screen]);

  // Import step 2: the selection made on the preview screen.
  const onConfirm = useCallback(async () => {
    if (screen === null || screen.busy !== null) return;
    const selection = buildSelection(
      screen.preview,
      screen.choices,
      t(locale, "preview.copySuffix"),
    );
    setScreen((s) => s && screenBusy(s, "import"));
    try {
      const report = await api.importBandSelected(selection);
      setScreen(null);
      setNotice(outcomeNotice(report, locale));
      setView("library");
      setQuery("");
      await loadBands(report.band.id);
      setReload((n) => n + 1);
    } catch (e) {
      setScreen((s) => s && screenFailed(s, toCommandError(e), locale));
    }
  }, [api, loadBands, locale, screen]);

  // After a stale preview: read the same folder again (no dialog), keep the choices.
  const onRefresh = useCallback(async () => {
    if (screen === null || screen.busy !== null) return;
    setScreen((s) => s && screenBusy(s, "refresh"));
    try {
      const preview = await api.refreshBandImport();
      setScreen((s) => s && screenRefreshed(s, preview, locale));
    } catch (e) {
      setScreen((s) => s && screenFailed(s, toCommandError(e), locale));
    }
  }, [api, locale, screen]);

  const onCancelPreview = () => {
    if (screen?.busy) return;
    setScreen(null);
    setNotice(cancelledNotice(locale));
  };

  const onInclude = (id: string, include: boolean) =>
    setScreen((s) => s && { ...s, choices: setInclude(s.choices, id, include) });
  const onResolution = (id: string, resolution: Resolution) =>
    setScreen((s) => s && { ...s, choices: setResolution(s.choices, id, resolution) });
  const onGroupNew = (group: GroupKey, include: boolean) =>
    setScreen((s) => s && { ...s, choices: setGroupNew(s.choices, s.preview[group], include) });

  // Editing ------------------------------------------------------------------------------------

  /**
   * Runs `leave` now, after the page editor's leave flow (save + fit gate), or after the user
   * confirms discarding unsaved song editor changes.
   */
  const guard = (leave: () => void) => {
    if (leaveHandler.current !== null) leaveHandler.current(leave);
    else if (dirty.current) setPendingLeave(() => leave);
    else leave();
  };

  const onDirtyChange = useCallback((d: boolean) => {
    dirty.current = d;
  }, []);

  /** Undoes `entry` (an edit or a trash item); refused while the editor has unsaved changes. */
  const undoEntry = useCallback(
    async (entry: UndoEntry, band: string | null = bandId) => {
      if (band === null || undoing.current) return;
      if (dirty.current) {
        setNotice({ kind: "info", lines: [t(locale, "undo.saveFirst")] });
        return;
      }
      undoing.current = true;
      setNotice({ kind: "info", lines: [t(locale, "undo.working")] });
      try {
        await api.undoEdit(band, entry.id);
        if (entry.action === "update_band_settings") void loadBands(null);
        if (entry.action === "create_band") {
          // The band is gone: another band, or the welcome screen when it was the only one.
          setEditing(null);
          setPages(null);
          setView("library");
          setQuery("");
          await loadBands(null);
        }
        setNotice({
          kind: "success",
          lines: [t(locale, "undo.done", { what: actionText(locale, entry) })],
        });
        setReload((n) => n + 1);
        setOutside((n) => n + 1);
      } catch (e) {
        setNotice(undoFailedNotice(locale, entry, toCommandError(e)));
        // Refused because something changed since: show the current state everywhere.
        if (entry.action === "update_band_settings" || entry.action === "create_band")
          void loadBands(null);
        setReload((n) => n + 1);
        setOutside((n) => n + 1);
      } finally {
        undoing.current = false;
      }
    },
    [api, bandId, loadBands, locale],
  );

  /** "Saved" notice with an Undo button for the edit's undo entry. */
  const offerUndo = useCallback(
    (entry: UndoEntry | null, band?: string) => {
      setReload((n) => n + 1);
      if (entry === null) return;
      const what = actionText(locale, entry);
      setNotice({
        kind: "success",
        lines: [what],
        action: {
          label: t(locale, "undo.button"),
          ariaLabel: t(locale, "undo.buttonLabel", { what }),
          // The band of the edit (a created band is not the current one yet when offered).
          onClick: () => void undoEntry(entry, band ?? bandId),
        },
      });
    },
    [bandId, locale, undoEntry],
  );

  // Ctrl+Z (Cmd+Z) outside text fields undoes the newest edit of the band.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!isUndoShortcut(e) || e.defaultPrevented) return;
      if (isTextField(e.target as TargetLike | null)) return;
      // Not while a dialog or the import preview is open.
      if (screen !== null || document.querySelector("dialog[open]") !== null) return;
      if (bandId === null || info?.libraryError) return;
      e.preventDefault();
      if (dirty.current) {
        setNotice({ kind: "info", lines: [t(locale, "undo.saveFirst")] });
        return;
      }
      api
        .undoHistory(bandId, 1)
        .then((latest) => {
          const entry = latest[0];
          if (entry === undefined) setNotice({ kind: "info", lines: [t(locale, "undo.nothing")] });
          else void undoEntry(entry);
        })
        .catch((err: unknown) => setNotice(errorNotice(toCommandError(err), locale)));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [api, bandId, info, locale, screen, undoEntry]);

  const openEditor = (songId: string | null) => {
    setNotice(null);
    setEditing((e) => ({ key: (e?.key ?? 0) + 1, songId }));
  };

  const onLocale = (l: Locale) => {
    setLocale(l);
    onLocaleChange(l);
  };

  /** A personal choice (Settings: also "follow the band"; editor: a notation). */
  const onKeyNotation = useCallback(
    (n: KeyNotationPreference) => {
      setNotationChoice(n);
      onKeyNotationChange(n);
    },
    [onKeyNotationChange],
  );

  // Band settings (M3.2e): loaded while the settings view is open, again after edits/undo.
  const showSettings = screen === null && view === "settings";
  useEffect(() => {
    if (!showSettings || bandId === null) return;
    let alive = true;
    setBandSettingsError(null);
    api
      .bandSettings(bandId)
      .then((d) => alive && setBandSettings(d))
      .catch((e: unknown) => {
        if (!alive) return;
        setBandSettings(null);
        setBandSettingsError(errorNotice(toCommandError(e), locale));
      });
    return () => {
      alive = false;
    };
  }, [api, bandId, showSettings, reload]);

  /** Changes the band's key notation (an edit with undo, like song edits). */
  const onBandKeyNotation = async (n: KeyNotation) => {
    const current = bandSettings;
    if (bandId === null || current === null || current.bandId !== bandId || bandSettingsBusy)
      return;
    if (current.keyNotation === n) return;
    setBandSettingsBusy(true);
    setNotice(null);
    try {
      const edited = await api.setBandKeyNotation(bandId, current.revision, n);
      setBandSettings(edited.value);
      setBands(
        (list) =>
          list?.map((b) =>
            b.id === edited.value.bandId ? { ...b, keyNotation: edited.value.keyNotation } : b,
          ) ?? list,
      );
      offerUndo(edited.undo);
    } catch (e) {
      setNotice(errorNotice(toCommandError(e), locale));
      // Changed elsewhere (e.g. by an import): show the current settings and band list.
      void loadBands(null);
      setReload((r) => r + 1);
    } finally {
      setBandSettingsBusy(false);
    }
  };

  /**
   * Renames a voice of the band's palette (M3.3g): an edit with undo like the key notation.
   * A blank name comes back as messages for the field; a stale or other refusal shows a notice
   * and reloads the settings – the typed name stays in its field (never lost).
   */
  const onRenameVoice = async (voiceId: string, name: string): Promise<VoiceRenameResult> => {
    const current = bandSettings;
    if (bandId === null || current === null || current.bandId !== bandId || bandSettingsBusy)
      return { ok: false, lines: [] };
    setBandSettingsBusy(true);
    setNotice(null);
    try {
      const edited = await api.renameVoice(bandId, current.revision, voiceId, name);
      setBandSettings(edited.value);
      offerUndo(edited.undo);
      return { ok: true };
    } catch (e) {
      const err = toCommandError(e);
      if (err.code === "invalid_input") {
        return { ok: false, lines: fieldMessages(locale, "name", fieldErrorsOf(err)) };
      }
      setNotice(
        err.code === "stale_record"
          ? { kind: "error", lines: [t(locale, "settings.voiceStale")] }
          : errorNotice(err, locale),
      );
      setReload((r) => r + 1);
      return { ok: false, lines: [] };
    } finally {
      setBandSettingsBusy(false);
    }
  };

  /** Renames the current band (M3.3h): an edit with undo; refusals as for voice names. */
  const onRenameBand = async (name: string): Promise<BandRenameResult> => {
    const current = bandSettings;
    if (bandId === null || current === null || current.bandId !== bandId || bandSettingsBusy)
      return { ok: false, lines: [] };
    setBandSettingsBusy(true);
    setNotice(null);
    try {
      const edited = await api.renameBand(bandId, current.revision, name);
      setBandSettings(edited.value);
      setBands(
        (list) =>
          list?.map((b) =>
            b.id === edited.value.bandId ? { ...b, name: edited.value.name } : b,
          ) ?? list,
      );
      offerUndo(edited.undo);
      return { ok: true };
    } catch (e) {
      const err = toCommandError(e);
      if (err.code === "invalid_input") {
        return { ok: false, lines: fieldMessages(locale, "name", fieldErrorsOf(err)) };
      }
      setNotice(
        err.code === "stale_record"
          ? { kind: "error", lines: [t(locale, "settings.bandNameStale")] }
          : errorNotice(err, locale),
      );
      void loadBands(null);
      setReload((r) => r + 1);
      return { ok: false, lines: [] };
    } finally {
      setBandSettingsBusy(false);
    }
  };

  // Creating a band (M3.3h) ---------------------------------------------------------------------

  const openCreateBand = () =>
    guard(() => {
      setEditing(null);
      setPages(null);
      setCreate({ form: initialBandForm(locale), busy: false, nameMessages: [], notice: null });
    });

  const onCreateBand = async () => {
    if (create === null || create.busy) return;
    const input = newBandInput(create.form);
    setCreate({ ...create, busy: true, notice: null });
    try {
      const edited = await api.createBand(input);
      const id = edited.value.bandId;
      setCreate(null);
      setView("library");
      setQuery("");
      await loadBands(id);
      setBandId(id);
      offerUndo(edited.undo, id);
    } catch (e) {
      const err = toCommandError(e);
      const fields = fieldErrorsOf(err).filter((f) => f.field === "name");
      setCreate(
        (c) =>
          c && {
            ...c,
            busy: false,
            nameMessages: err.code === "invalid_input" ? fieldMessages(locale, "name", fields) : [],
            notice:
              err.code === "invalid_input" && fields.length > 0 ? null : errorNotice(err, locale),
          },
      );
    }
  };

  const onBand = (id: string) =>
    guard(() => {
      setEditing(null);
      setPages(null);
      setEditFor(null);
      setQuery("");
      setNotice(null);
      setBandId(id);
    });

  const onView = (v: View) =>
    guard(() => {
      setEditing(null);
      setPages(null);
      setView(v);
    });

  /** Opens (or brings to the front) the teleprompter window of the current band. */
  const onTeleprompter = useCallback(async () => {
    if (bandId === null) return;
    try {
      await api.openTeleprompterWindow(bandId, locale);
      setNotice({ kind: "info", lines: [t(locale, "tp.windowOpen")] });
    } catch (e) {
      setNotice(errorNotice(toCommandError(e), locale));
    }
  }, [api, bandId, locale]);

  const members = useMembers(api, bandId, outside + reload);
  // A member who is gone (deleted, other band) is no longer edited for.
  const editForMember =
    editFor !== null && members !== null && members.some((m) => m.id === editFor) ? editFor : null;
  const editForPicker = (
    <EditForPicker
      locale={locale}
      members={members}
      value={editForMember}
      onChange={(id) => guard(() => setEditFor(id))}
    />
  );

  /** A sync brought changes: the views load again (an open editor keeps its unsaved text). */
  const onSynced = () => {
    setReload((n) => n + 1);
    if (!dirty.current) setOutside((n) => n + 1);
    void loadBands(bandId);
  };

  const libraryOpen = info !== null && info.libraryError === null;
  // Automatic sync of the shared bands (M4.5c): every 60 s, at start and on focus.
  useAutoSync(api, libraryOpen, () => {
    setSharingToken((n) => n + 1);
    onSynced();
  });
  const current = data !== null && data.bandId === bandId ? data : null;
  const currentBand = bands?.find((b) => b.id === bandId) ?? null;
  // The notation in effect: the personal choice, else the current band's setting (ADR-0018).
  const keyNotation = effectiveNotation(notationChoice, currentBand);

  return (
    <PdfPreviewContext.Provider value={pdfSupport}>
      <Frame
        locale={locale}
        view={view}
        onView={onView}
        bands={bands ?? []}
        bandId={bandId}
        onBand={onBand}
        importing={importing}
        onCreateBand={info !== null && info.libraryError === null ? openCreateBand : undefined}
        onTeleprompter={
          info !== null && info.libraryError === null && bandId !== null
            ? () => void onTeleprompter()
            : undefined
        }
        onJoinBand={libraryOpen ? () => setJoining(true) : undefined}
        syncStatus={
          libraryOpen && currentBand !== null ? (
            <SyncStatusBar
              key={`sync-${currentBand.id}`}
              api={api}
              locale={locale}
              band={currentBand}
              reloadToken={sharingToken}
              onSynced={onSynced}
            />
          ) : undefined
        }
        onImport={() =>
          guard(() => {
            setEditing(null);
            setPages(null);
            void onImport();
          })
        }
        locked={screen !== null}
        notice={notice}
      >
        {screen !== null && (
          <ImportPreviewView
            locale={locale}
            screen={screen}
            onInclude={onInclude}
            onResolution={onResolution}
            onGroupNew={onGroupNew}
            onImport={() => void onConfirm()}
            onCancel={onCancelPreview}
            onRefresh={() => void onRefresh()}
          />
        )}
        {screen === null && view === "library" && pages !== null && bandId !== null && (
          <PagesScreen
            key={pages.key}
            api={api}
            locale={locale}
            bandId={bandId}
            songId={pages.songId}
            arrangementId={pages.arrangementId}
            reloadToken={outside}
            onEdited={offerUndo}
            onBack={() => guard(() => setPages(null))}
            setLeaveHandler={setLeaveHandler}
            onDirtyChange={onDirtyChange}
            keyNotation={keyNotation}
            editFor={editForPicker}
            member={
              editForMember === null
                ? null
                : {
                    id: editForMember,
                    render: (open) => (
                      <MemberPagesScreen
                        key={editForMember}
                        api={api}
                        locale={locale}
                        bandId={bandId}
                        memberId={editForMember}
                        arrangementId={pages.arrangementId}
                        reloadToken={outside}
                        onEdited={offerUndo}
                        onBack={() => guard(() => setPages(null))}
                        onOpen={open}
                        editFor={editForPicker}
                      />
                    ),
                  }
            }
          />
        )}
        {screen === null &&
          view === "library" &&
          pages === null &&
          editing !== null &&
          bandId !== null && (
            <SongEditorScreen
              key={editing.key}
              api={api}
              locale={locale}
              bandId={bandId}
              songId={editing.songId}
              reloadToken={outside}
              keyNotation={keyNotation}
              notationChoice={notationChoice}
              bandNotation={bandNotation(currentBand)}
              onKeyNotation={onKeyNotation}
              onEdited={offerUndo}
              onDeleted={(entry) => {
                dirty.current = false;
                setEditing(null);
                offerUndo(entry);
              }}
              onDirtyChange={onDirtyChange}
              editFor={editForPicker}
              onBack={() => guard(() => setEditing(null))}
              onOpenPages={(a) =>
                guard(() =>
                  setPages((x) => ({
                    key: (x?.key ?? 0) + 1,
                    songId: a.songId,
                    arrangementId: a.id,
                  })),
                )
              }
            />
          )}
        {screen === null &&
          view === "library" &&
          editing === null &&
          pages === null &&
          info?.libraryError === null &&
          bands !== null &&
          bands.length === 0 && (
            <WelcomeView
              locale={locale}
              importing={importing}
              onCreate={openCreateBand}
              onImport={() => void onImport()}
              onJoin={() => setJoining(true)}
            />
          )}
        {screen === null &&
          view === "library" &&
          editing === null &&
          pages === null &&
          !(info?.libraryError === null && bands !== null && bands.length === 0) && (
            <LibraryView
              locale={locale}
              info={info}
              bands={bands}
              summary={current?.summary ?? null}
              songs={current?.songs ?? null}
              query={query}
              onQuery={setQuery}
              importing={importing}
              onImport={() => void onImport()}
              error={dataError}
              onOpenSong={(id) => openEditor(id)}
              onNewSong={() => openEditor(null)}
              keyNotation={keyNotation}
            />
          )}
        {screen === null && view === "members" && bandId === null && (
          <PlaceholderView locale={locale} />
        )}
        {screen === null && view === "members" && bandId !== null && (
          <MembersScreen
            key={bandId}
            api={api}
            locale={locale}
            bandId={bandId}
            reloadToken={outside}
            onShare={() => onView("settings")}
            onEdited={offerUndo}
          />
        )}
        {screen === null && view === "trash" && bandId !== null && (
          <TrashScreen
            api={api}
            locale={locale}
            bandId={bandId}
            reloadToken={outside + reload}
            onChanged={() => setReload((n) => n + 1)}
          />
        )}
        {screen === null && view === "setsShows" && bandId === null && (
          <PlaceholderView locale={locale} />
        )}
        {screen === null && view === "setsShows" && bandId !== null && (
          <SetsScreen
            key={bandId}
            api={api}
            locale={locale}
            bandId={bandId}
            keyNotation={keyNotation}
            reloadToken={outside}
            onEdited={offerUndo}
            onDirtyChange={onDirtyChange}
            onOpenPages={(songId, arrangementId) =>
              guard(() => {
                dirty.current = false;
                setView("library");
                setEditing((e) => ({ key: (e?.key ?? 0) + 1, songId }));
                setPages((x) => ({ key: (x?.key ?? 0) + 1, songId, arrangementId }));
              })
            }
          />
        )}
        {screen === null && view === "settings" && (
          <SettingsView
            locale={locale}
            info={info}
            onLocale={onLocale}
            keyNotation={notationChoice}
            onKeyNotation={onKeyNotation}
            band={
              info === null || info.libraryError !== null
                ? undefined
                : {
                    band: currentBand,
                    detail: bandSettings,
                    busy: bandSettingsBusy,
                    error: bandSettingsError,
                    onKeyNotation: (n) => void onBandKeyNotation(n),
                    onRenameVoice,
                    onRenameBand,
                    sharing:
                      currentBand === null ? undefined : (
                        <ShareSection
                          key={`share-${currentBand.id}`}
                          api={api}
                          locale={locale}
                          band={currentBand}
                          reloadToken={sharingToken}
                          onOpenMembers={() => onView("members")}
                          onChanged={() => setSharingToken((n) => n + 1)}
                          onJoinBand={() => setJoining(true)}
                        />
                      ),
                    pdfs:
                      bandId === null ? undefined : (
                        <PdfAssetsSection
                          key={`pdfs-${bandId}`}
                          api={api}
                          locale={locale}
                          bandId={bandId}
                          reloadToken={outside}
                          onEdited={offerUndo}
                        />
                      ),
                  }
            }
            device={
              libraryOpen ? (
                <>
                  <AccountsSection
                    api={api}
                    locale={locale}
                    onChanged={() => setSharingToken((n) => n + 1)}
                    onJoinBand={() => setJoining(true)}
                  />
                  <DiagnosticsSection key={`diag-${sharingToken}`} api={api} locale={locale} />
                </>
              ) : undefined
            }
          />
        )}
        {joining && (
          <JoinDialog
            api={api}
            locale={locale}
            text={joinText}
            onText={setJoinText}
            onJoined={(id) =>
              guard(() => {
                setJoining(false);
                setJoinText("");
                setSharingToken((n) => n + 1);
                setEditing(null);
                setPages(null);
                setEditFor(null);
                setView("library");
                void loadBands(id);
              })
            }
            onClose={() => setJoining(false)}
          />
        )}
        {create !== null && (
          <CreateBandDialog
            locale={locale}
            form={create.form}
            existing={(bands ?? []).map((b) => b.name)}
            busy={create.busy}
            nameMessages={create.nameMessages}
            notice={create.notice}
            onChange={(form) => setCreate((c) => c && { ...c, form, nameMessages: [] })}
            onCreate={() => void onCreateBand()}
            onCancel={() => setCreate(null)}
          />
        )}
        {pendingLeave !== null && (
          <GuardDialog
            locale={locale}
            onKeep={() => setPendingLeave(null)}
            onDiscard={() => {
              const leave = pendingLeave;
              setPendingLeave(null);
              dirty.current = false;
              leave();
            }}
          />
        )}
      </Frame>
    </PdfPreviewContext.Provider>
  );
}
