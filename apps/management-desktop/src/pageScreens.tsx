// Stateful page-editing screens (M3.3c, ADR-0013): the page list of an arrangement and the page
// editor with autosave (DraftSaver) and the fit gate on leaving. They call the backend through
// `DesktopApi`; markup in pageView.tsx, pure logic in pageModel.ts.
//
// Leaving the editor (Finish, back, previous/next page, and – through the leave handler the
// App calls – band switch, navigation, import) always runs the same flow: save pending text
// (never leave with text that is not durable), then `finish_page`; a page that does not fit
// opens the fit dialog (fix now / keep as draft / discard), a stale draft the stale dialog.
// Canvas pages (M3.6c) use the same flow with the canvas editor; its toolbar adds images (file
// dialog on the Rust side) and PDF views (a dialog choosing one of the band's PDFs and a page).
// The page list also exports the arrangement as ChordPro (M3.7b; save dialog on the Rust side).
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { Page, PageDocument, Voice } from "@cs/contracts";
import type { CanvasEditorHandle, LyricsEditorHandle, NewPdfView } from "@cs/editor";
import { legacyVoicePalette } from "@cs/renderer";
import { DraftSaver } from "./draftSaver.js";
import { exportChordPro } from "./exportModel.js";
import { useCanvasAssets } from "./canvasAssets.js";
import { firstProblemElement } from "./canvasModel.js";
import { AddPdfViewDialog, pickImage } from "./canvasScreens.js";
import { t, type Locale } from "./i18n.js";
import {
  fitReportOf,
  toCommandError,
  usageOf,
  type CommandError,
  type DesktopApi,
  type KeyNotation,
  type DraftSaved,
  type DraftSummary,
  type Edited,
  type FitReport,
  type PageList,
  type TextProposal,
  type UndoEntry,
} from "./ipc.js";
import {
  editorPalette,
  editorScale,
  firstTarget,
  fitProblemTexts,
  hasUnsavedText,
  initialSaveState,
  movedOrder,
  pageRows,
  unlistedDrafts,
  type CaretTarget,
  type PageRow,
  type SaveState,
} from "./pageModel.js";
import {
  DiscardDialog,
  EditorWordingContext,
  FitDialog,
  KeepMineDialog,
  PageDeleteDialogView,
  PageEditorView,
  PageListView,
  StaleDialog,
  pageControlId,
  type EditorPage,
  type EditorWording,
  type PageDeleteDialog,
} from "./pageView.js";
import { pagesAddedText, pdfAssets, pdfRowText, pdfViewsOf } from "./pdfModel.js";
import { AddPdfPagesDialog, ReplacePdfScreen } from "./pdfScreens.js";
import { PersonalOnOldPdfs } from "./personalPdfScreens.js";
import { importedNotice } from "./textImportModel.js";
import { TextImportScreen } from "./textImportScreen.js";
import { errorNotice, type Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

/** Called by the App before it leaves the screen: runs the editor's leave flow, then `leave`. */
export type LeaveHandler = (leave: () => void) => void;

export interface PagesScreenProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  songId: string;
  arrangementId: string;
  /** Changes when the library changed outside (undo, restore): load again. */
  reloadToken: number;
  /** An edit was saved (with its undo entry, `null` if nothing changed). */
  onEdited: (undo: UndoEntry | null) => void;
  /** Back to the song editor. */
  onBack: () => void;
  /** The page editor registers its leave flow here (`null`: nothing to check). */
  setLeaveHandler: (handler: LeaveHandler | null) => void;
  /** Typed text that is not durable yet (the App's undo waits for it). */
  onDirtyChange: (dirty: boolean) => void;
  /** The key notation in effect (ADR-0018; the text import's metadata keys). */
  keyNotation: KeyNotation;
  /** The "Edit for: Band / <member>" choice (M3.9b), shown in the list's head. */
  editFor?: ReactNode;
  /**
   * The member the list is edited for (M3.9b); set: the member-mode list (`memberPages`)
   * replaces the band's page list.
   */
  member?: { id: string; render: (open: (source: EditorSource) => void) => ReactNode } | null;
}

type Mode =
  | { kind: "list"; notice?: Notice }
  | { kind: "editor"; pageId: string; key: number }
  // A member's own version (M3.9b) in the same editor.
  | { kind: "personal"; source: EditorSource; key: number }
  | { kind: "textImport"; proposal: TextProposal }
  | { kind: "replacePdf"; asset: string }
  // Right after a band replacement: members' notes still on the old PDF (M3.5b part 2).
  | { kind: "personalOnOld"; asset: string; newAsset: string };

export function PagesScreen(p: PagesScreenProps) {
  const { api, locale, bandId, songId, arrangementId, setLeaveHandler } = p;
  const [names, setNames] = useState({ song: "", arrangement: "" });
  const [palette, setPalette] = useState<readonly Voice[]>(legacyVoicePalette);
  const [mode, setMode] = useState<Mode>({ kind: "list" });
  const [order, setOrder] = useState<string[]>([]);

  // Song and arrangement names (headings) and the band's voice palette (editor colours).
  useEffect(() => {
    let alive = true;
    api
      .songDetail(bandId, songId)
      .then((d) => {
        if (!alive) return;
        const a = d.arrangements.find((x) => x.id === arrangementId);
        setNames({ song: d.title, arrangement: a?.name ?? "" });
      })
      .catch(() => undefined);
    api
      .bandSettings(bandId)
      .then((s) => alive && setPalette(editorPalette(s)))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [api, bandId, songId, arrangementId, p.reloadToken]);

  // The list has nothing to check before leaving (the editor and the text import register
  // their own flows).
  useEffect(() => {
    if (mode.kind === "list") setLeaveHandler(null);
  }, [mode.kind, setLeaveHandler]);

  const open = useCallback(
    (pageId: string) =>
      setMode((m) => ({ kind: "editor", pageId, key: ("key" in m ? m.key : 0) + 1 })),
    [],
  );
  const backToList = useCallback(() => setMode({ kind: "list" }), []);

  if (mode.kind === "personal") {
    return (
      <EditorWordingContext.Provider value={mode.source.wording ?? {}}>
        <PageEditorScreen
          key={mode.key}
          api={api}
          locale={locale}
          bandId={bandId}
          source={mode.source}
          songTitle={names.song}
          arrangementName={names.arrangement}
          palette={palette}
          order={[]}
          reloadToken={p.reloadToken}
          onEdited={p.onEdited}
          onExit={() => setMode({ kind: "list" })}
          setLeaveHandler={setLeaveHandler}
          onDirtyChange={p.onDirtyChange}
        />
      </EditorWordingContext.Provider>
    );
  }
  if (mode.kind === "editor") {
    return (
      <PageEditorScreen
        key={mode.key}
        api={api}
        locale={locale}
        bandId={bandId}
        pageId={mode.pageId}
        songTitle={names.song}
        arrangementName={names.arrangement}
        palette={palette}
        order={order}
        reloadToken={p.reloadToken}
        onEdited={p.onEdited}
        onExit={(target) => (target === null ? setMode({ kind: "list" }) : open(target))}
        setLeaveHandler={setLeaveHandler}
        onDirtyChange={p.onDirtyChange}
      />
    );
  }
  if (mode.kind === "replacePdf") {
    return (
      <ReplacePdfScreen
        api={api}
        locale={locale}
        bandId={bandId}
        oldAsset={mode.asset}
        arrangement={{ id: arrangementId, name: names.arrangement }}
        onEdited={p.onEdited}
        onClose={(newAsset) =>
          setMode(
            newAsset === null
              ? { kind: "list" }
              : { kind: "personalOnOld", asset: mode.asset, newAsset },
          )
        }
      />
    );
  }
  if (mode.kind === "personalOnOld") {
    return (
      <PersonalOnOldPdfs
        api={api}
        locale={locale}
        bandId={bandId}
        reloadToken={p.reloadToken}
        onlyAsset={mode.asset}
        preferAsset={mode.newAsset}
        onEdited={p.onEdited}
        onDone={backToList}
      />
    );
  }
  if (mode.kind === "textImport") {
    return (
      <TextImportScreen
        api={api}
        locale={locale}
        bandId={bandId}
        songId={songId}
        arrangementId={arrangementId}
        arrangementName={names.arrangement}
        palette={palette}
        proposal={mode.proposal}
        keyNotation={p.keyNotation}
        setLeaveHandler={setLeaveHandler}
        onEdited={p.onEdited}
        onClose={(done) =>
          setMode(
            done === null
              ? { kind: "list" }
              : { kind: "list", notice: importedNotice(locale, done.file, done.counts) },
          )
        }
      />
    );
  }
  if (p.member) {
    return (
      <>
        {p.member.render((source) =>
          setMode((m) => ({ kind: "personal", source, key: ("key" in m ? m.key : 0) + 1 })),
        )}
      </>
    );
  }
  return (
    <PageListScreen
      editFor={p.editFor}
      api={api}
      locale={locale}
      bandId={bandId}
      arrangementId={arrangementId}
      songTitle={names.song}
      arrangementName={names.arrangement}
      reloadToken={p.reloadToken}
      onEdited={p.onEdited}
      onBack={p.onBack}
      onOpen={open}
      onOrder={setOrder}
      initialNotice={mode.notice ?? null}
      onTextProposal={(proposal) => setMode({ kind: "textImport", proposal })}
      onReplacePdf={(asset) => setMode({ kind: "replacePdf", asset })}
    />
  );
}

// ---------------------------------------------------------------------------------------------
// Page list

interface PageListScreenProps {
  editFor?: ReactNode;
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  arrangementId: string;
  songTitle: string;
  arrangementName: string;
  reloadToken: number;
  onEdited: (undo: UndoEntry | null) => void;
  onBack: () => void;
  onOpen: (pageId: string) => void;
  /** The page IDs in order (previous/next in the editor). */
  onOrder: (ids: string[]) => void;
  /** Shown when the list opens (the result of a text import). */
  initialNotice: Notice | null;
  /** A text file was chosen and read: open the import screen. */
  onTextProposal: (proposal: TextProposal) => void;
  /** Opens the replacement of a PDF shown by a page (M3.5b). */
  onReplacePdf: (asset: string) => void;
}

function PageListScreen(p: PageListScreenProps) {
  const { api, locale, bandId, arrangementId, onOrder } = p;
  const [list, setList] = useState<PageList | null>(null);
  const [drafts, setDrafts] = useState<DraftSummary[]>([]);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(p.initialNotice);
  const [announce, setAnnounce] = useState<string | null>(null);
  const [del, setDel] = useState<PageDeleteDialog | null>(null);
  const [own, setOwn] = useState(0);
  const [addingPdf, setAddingPdf] = useState(false);
  const [pdfs, setPdfs] = useState<ReadonlyMap<string, { asset: string; text: string }>>(new Map());
  // After a move the focus follows the moved page.
  const focusAfter = useRef<{ pageId: string; control: "up" | "down" } | null>(null);

  useEffect(() => {
    let alive = true;
    Promise.all([api.pageList(bandId, arrangementId), api.pageDrafts(bandId)])
      .then(([l, d]) => {
        if (!alive) return;
        setList(l);
        setDrafts(d);
        onOrder(l.pages.map((x) => x.id));
      })
      .catch((e: unknown) => alive && setNotice(errorNotice(toCommandError(e), locale)));
    return () => {
      alive = false;
    };
  }, [api, bandId, arrangementId, p.reloadToken, own]);

  useEffect(() => {
    const f = focusAfter.current;
    if (f === null || list === null) return;
    focusAfter.current = null;
    const other = f.control === "up" ? "down" : "up";
    for (const control of [f.control, other, "open"] as const) {
      const el = document.getElementById(pageControlId(f.pageId, control));
      if (el instanceof HTMLButtonElement && !el.disabled) {
        el.focus();
        break;
      }
    }
  }, [list]);

  // PDF pages (M3.5b): which PDF each canvas page shows (names from the band's PDF list).
  useEffect(() => {
    if (list === null) return;
    const canvas = list.pages.filter((x) => x.layout === "canvas");
    if (canvas.length === 0) {
      setPdfs(new Map());
      return;
    }
    let alive = true;
    void Promise.all([
      api.assetList(bandId),
      ...canvas.map((x) => api.pageDetail(bandId, x.id)),
    ] as const)
      .then(([assets, ...details]) => {
        if (!alive) return;
        const names = new Map(pdfAssets(assets).map((a) => [a.hash, a.originalName]));
        const next = new Map<string, { asset: string; text: string }>();
        for (const d of details) {
          const ref = d.library === null ? undefined : pdfViewsOf(d.library.document)[0];
          if (ref) next.set(d.pageId, { asset: ref.asset, text: pdfRowText(locale, ref, names) });
        }
        setPdfs(next);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [api, bandId, list, locale]);

  const rows = list === null ? null : pageRows(list, drafts);

  const run = async (work: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    setAnnounce(null);
    try {
      await work();
    } catch (e) {
      setNotice(errorNotice(toCommandError(e), locale));
      setOwn((n) => n + 1);
    } finally {
      setBusy(false);
    }
  };

  const onNew = () =>
    void run(async () => {
      const created = await api.createPage(bandId, arrangementId);
      p.onEdited(created.undo);
      p.onOpen(created.value.pageId);
    });

  const onNewCanvas = () =>
    void run(async () => {
      const created = await api.createCanvasPage(bandId, arrangementId);
      p.onEdited(created.undo);
      p.onOpen(created.value.pageId);
    });

  const onImportText = () =>
    void run(async () => {
      const result = await api.proposeTextImport(locale, "auto");
      if (result.status === "cancelled") {
        setNotice({ kind: "info", lines: [t(locale, "textImport.cancelled")] });
        return;
      }
      const { status: _status, ...proposal } = result;
      p.onTextProposal(proposal);
    });

  // ChordPro export (M3.7b): the save dialog opens on the Rust side; the notice names the file
  // and what it does not carry. Nothing in the library changes (no undo).
  const onExportChordPro = () =>
    void run(async () => {
      setNotice({ kind: "info", lines: [t(locale, "export.busy")] });
      setNotice(await exportChordPro(api, locale, bandId, arrangementId));
    });

  const onDuplicate = (row: PageRow) =>
    void run(async () => {
      const created = await api.duplicatePage(bandId, row.id);
      p.onEdited(created.undo);
      setList(created.value.list);
      onOrder(created.value.list.pages.map((x) => x.id));
      setOwn((n) => n + 1);
    });

  const onMove = (index: number, delta: -1 | 1) => {
    if (list === null) return;
    const ids = list.pages.map((x) => x.id);
    const order = movedOrder(ids, index, delta);
    const moved = ids[index];
    if (order === null || moved === undefined) return;
    void run(async () => {
      const result = await api.reorderPages(bandId, arrangementId, list.arrangementRevision, order);
      focusAfter.current = { pageId: moved, control: delta < 0 ? "up" : "down" };
      setList(result.value);
      onOrder(result.value.pages.map((x) => x.id));
      setAnnounce(t(locale, "pages.moved", { n: index + delta + 1 }));
      p.onEdited(result.undo);
    });
  };

  const onDelete = (row: PageRow) =>
    setDel({
      row,
      blockedByDraft: row.hasDraft ? { savedAtMs: row.draftSavedAtMs } : null,
      busy: false,
      notice: null,
    });

  const onDeleteConfirm = async () => {
    if (del === null || del.busy || del.blockedByDraft) return;
    const { row } = del;
    setDel({ ...del, busy: true, notice: null });
    try {
      const entry = await api.deletePage(bandId, row.id, row.revision);
      setDel(null);
      p.onEdited(entry);
      setOwn((n) => n + 1);
    } catch (e) {
      const err = toCommandError(e);
      const draft = usageOf(err)?.drafts?.[0];
      setDel(
        (d) =>
          d && {
            ...d,
            busy: false,
            blockedByDraft:
              err.code === "in_use" ? { savedAtMs: draft?.savedAtMs ?? null } : d.blockedByDraft,
            notice: err.code === "in_use" ? null : errorNotice(err, locale),
          },
      );
      setOwn((n) => n + 1);
    }
  };

  return (
    <>
      <PageListView
        editFor={p.editFor}
        locale={locale}
        songTitle={p.songTitle}
        arrangementName={p.arrangementName}
        rows={rows}
        unlisted={list === null ? [] : unlistedDrafts(list, drafts)}
        busy={busy}
        notice={notice}
        announce={announce}
        onBack={p.onBack}
        onNew={onNew}
        onNewCanvas={onNewCanvas}
        onImportText={onImportText}
        onOpen={p.onOpen}
        onDuplicate={onDuplicate}
        onDelete={onDelete}
        onMove={onMove}
        onAddPdf={() => {
          setNotice(null);
          setAddingPdf(true);
        }}
        onExportChordPro={onExportChordPro}
        pdfs={pdfs}
        onReplacePdf={p.onReplacePdf}
      />
      {addingPdf && list !== null && (
        <AddPdfPagesDialog
          api={api}
          locale={locale}
          bandId={bandId}
          list={list}
          onEdited={p.onEdited}
          onStale={() => setOwn((n) => n + 1)}
          onCancel={() => setAddingPdf(false)}
          onDone={(added) => {
            setAddingPdf(false);
            setList(added.value.list);
            onOrder(added.value.list.pages.map((x) => x.id));
            p.onEdited(added.undo);
            setNotice({
              kind: "success",
              lines: [pagesAddedText(locale, added.value.pageIds.length)],
            });
            setOwn((n) => n + 1);
          }}
        />
      )}
      {del !== null && (
        <PageDeleteDialogView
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
// Page editor

/**
 * What the page editor edits (M3.9b): a band page or a member's own version. Both have a
 * library version, a device-local draft, the fit gate and stale protection (cs-app).
 */
export interface EditorDetail {
  /** 1-based page number for the title (`null`: none, e.g. draft-only or song-wide). */
  number: number | null;
  /** Library revision (`null`: draft only). */
  revision: string | null;
  /** The library version as a page (`null`: not in the library). */
  library: Page | null;
  libraryFit: FitReport | null;
  draft: {
    page: Page;
    baseRevision: string | null;
    stale: boolean;
    savedAtMs: number;
    fit: FitReport;
  } | null;
}

export interface EditorSource {
  load(): Promise<EditorDetail>;
  /** Autosave of `doc` (shown with `layout`). */
  save(baseRevision: string | null, doc: PageDocument, layout: Page["layout"]): Promise<DraftSaved>;
  finish(expectedRevision: string | null): Promise<Edited<EditorDetail>>;
  discard(): Promise<boolean>;
  /** The editor's heading for what was loaded (`null` while loading). */
  title(locale: Locale, detail: EditorDetail | null): string;
  /** Texts that differ from a band page's (a member's own version, M3.9b). */
  wording?: EditorWording;
}

/** A band page as an editor source. */
export function pageSource(
  api: DesktopApi,
  bandId: string,
  pageId: string,
  arrangementName: string,
): EditorSource {
  return {
    load: () => api.pageDetail(bandId, pageId),
    save: (base, doc) => api.saveDraft(bandId, pageId, base, doc),
    finish: (expected) => api.finishPage(bandId, pageId, expected),
    discard: () => api.discardDraft(bandId, pageId),
    title: (locale, d) =>
      d !== null && d.number !== null
        ? t(locale, "pageEditor.title", { n: d.number, arrangement: arrangementName })
        : t(locale, "pageEditor.titleDraftOnly", { arrangement: arrangementName }),
  };
}

type PageEditorScreenProps = {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  songTitle: string;
  arrangementName: string;
  palette: readonly Voice[];
  /** Page IDs of the arrangement in order (previous/next). */
  order: readonly string[];
  reloadToken: number;
  onEdited: (undo: UndoEntry | null) => void;
  /** Leave the editor (after the leave flow): to the list (`null`) or to another page. */
  onExit: (pageId: string | null) => void;
  setLeaveHandler: (handler: LeaveHandler | null) => void;
  onDirtyChange: (dirty: boolean) => void;
} & ({ pageId: string; source?: undefined } | { source: EditorSource; pageId?: undefined });

type Then = () => void;

type Dialog =
  | { kind: "fit"; report: FitReport; doc: PageDocument; then: Then | null }
  | { kind: "discard"; then: Then | null }
  | { kind: "stale"; then: Then }
  | { kind: "keepMine"; then: Then | null };

/** Display scale of the design canvas for the available width (readable, never wider). */
function PageEditorScreen(p: PageEditorScreenProps) {
  const { api, locale, bandId, setLeaveHandler, onDirtyChange } = p;
  const pageId = p.pageId ?? null;
  const given = p.source;
  const arrangementName = p.arrangementName;
  const src = useMemo(
    () => given ?? pageSource(api, bandId, pageId ?? "", arrangementName),
    [given, api, bandId, pageId, arrangementName],
  );
  const [detail, setDetail] = useState<EditorDetail | null>(null);
  const [loadError, setLoadError] = useState<CommandError | null>(null);
  const [doc, setDoc] = useState<PageDocument | null>(null);
  const [page, setPage] = useState<EditorPage | null>(null);
  const [fit, setFit] = useState<{ report: FitReport; doc: PageDocument } | null>(null);
  const [save, setSave] = useState<SaveState>(initialSaveState(null));
  const [stale, setStale] = useState(false);
  const [busy, setBusy] = useState<"finish" | "discard" | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [handle, setHandle] = useState<LyricsEditorHandle | null>(null);
  const [canvasHandle, setCanvasHandle] = useState<CanvasEditorHandle | null>(null);
  const [pdfPicker, setPdfPicker] = useState(false);
  const [addingImage, setAddingImage] = useState(false);
  const renderAsset = useCanvasAssets(api, bandId, locale);
  const [box, setBox] = useState<HTMLDivElement | null>(null);
  const [scrollBox, setScrollBox] = useState<HTMLDivElement | null>(null);
  const [scale, setScale] = useState(0.5);

  // Latest values for the async flows.
  const saver = useRef<DraftSaver | null>(null);
  const detailRef = useRef<EditorDetail | null>(null);
  const layoutRef = useRef<Page["layout"]>("flow");
  const docRef = useRef<PageDocument | null>(null);
  const staleRef = useRef(false);
  const busyRef = useRef(false);
  /** Library revision the editor text started from (the gate refuses a newer one). */
  const baseRevision = useRef<string | null>(null);
  detailRef.current = detail;
  staleRef.current = stale;
  busyRef.current = busy !== null;

  const showDoc = (d: PageDocument) => {
    docRef.current = d;
    setDoc(d);
  };

  /** Loads the page; at the start (or `replace`) the editor shows the draft or library version. */
  const load = useCallback(
    async (replace: boolean): Promise<EditorDetail | null> => {
      let d: EditorDetail;
      try {
        d = await src.load();
      } catch (e) {
        const err = toCommandError(e);
        if (saver.current === null) setLoadError(err);
        else setNotice(errorNotice(err, locale));
        return null;
      }
      setDetail(d);
      detailRef.current = d;
      setStale(d.draft?.stale ?? false);
      const s = saver.current;
      // An outside change (undo, import) replaces the text only when nothing is local.
      const follow = !replace && s !== null && d.draft === null && !s.dirty && d.library !== null;
      if (s === null || replace || follow) {
        const source = d.draft?.page ?? d.library;
        if (source === null) {
          setLoadError({ code: "not_found", message: "" });
          return d;
        }
        showDoc(source.document);
        layoutRef.current = source.layout;
        setPage({ layout: source.layout, design: source.design, style: source.style });
        const report = d.draft?.fit ?? d.libraryFit;
        setFit(report ? { report, doc: source.document } : null);
        baseRevision.current = d.draft !== null ? d.draft.baseRevision : d.revision;
        const state = initialSaveState(d.draft?.savedAtMs ?? null);
        if (s === null) {
          saver.current = new DraftSaver({
            initial: state,
            initialDoc: source.document,
            save: (x) => src.save(baseRevision.current, x, layoutRef.current),
            onState: setSave,
            onSaved: onSaved,
          });
          setSave(state);
        } else {
          s.reset(source.document, state);
        }
      }
      return d;
    },
    // `onSaved` only uses refs and setters.
    [src, locale],
  );

  /** After each autosave: the fit report of what was stored, and the stale state. */
  const onSaved = (result: DraftSaved, saved: PageDocument) => {
    setFit({ report: result.fit, doc: saved });
    if (result.savedAtMs === null) setStale(false);
    else if (result.stale && !staleRef.current) {
      // The band's version changed meanwhile (an import): show both versions.
      setStale(true);
      void load(false);
    }
  };

  useEffect(() => {
    void load(saver.current === null);
  }, [load, p.reloadToken]);

  useEffect(() => () => saver.current?.dispose(), []);

  const dirty = hasUnsavedText(save);
  useEffect(() => onDirtyChange(dirty), [dirty, onDirtyChange]);
  useEffect(() => () => onDirtyChange(false), [onDirtyChange]);

  // The canvas scale follows the available width and the height of the scrolling editor area,
  // so the whole page stays visible in small windows.
  useEffect(() => {
    if (box === null || typeof ResizeObserver === "undefined") return;
    const design = page?.design ?? { width: 1500, height: 1080 };
    const update = () =>
      setScale(
        editorScale(box.clientWidth, scrollBox ? scrollBox.clientHeight - 16 : null, design),
      );
    const ro = new ResizeObserver(update);
    ro.observe(box);
    if (scrollBox) ro.observe(scrollBox);
    update();
    return () => ro.disconnect();
  }, [box, scrollBox, page?.design]);

  const jump = (target: CaretTarget) => handle?.setCaret(target.line, target.offset);
  /** Canvas pages: a problem's element is selected (and the canvas focused). */
  const selectElement = (index: number) => {
    canvasHandle?.select([index]);
    canvasHandle?.focus();
  };

  // Canvas toolbar pickers (M3.6c).
  const onAddImage = () => {
    if (addingImage || busyRef.current || canvasHandle === null) return;
    setAddingImage(true);
    setNotice({ kind: "info", lines: [t(locale, "canvas.image.adding")] });
    void pickImage(api, locale, bandId, p.onEdited)
      .then(({ image, notice: n }) => {
        setNotice(n);
        if (image !== null) {
          canvasHandle.addImage(image);
          canvasHandle.focus();
        }
      })
      .finally(() => setAddingImage(false));
  };
  const onPdfViewChosen = (view: NewPdfView, file: string) => {
    setPdfPicker(false);
    if (canvasHandle === null) return;
    canvasHandle.addPdfView(view);
    setNotice({
      kind: "success",
      lines: [t(locale, "canvas.pdf.added", { page: view.page, file })],
    });
    setTimeout(() => canvasHandle.focus(), 0);
  };

  const finish = async (expected: string | null, then: Then | null) => {
    setBusy("finish");
    setNotice(null);
    try {
      const r = await src.finish(expected);
      setBusy(null);
      p.onEdited(r.undo);
      if (then !== null) {
        then();
        return;
      }
      // Stay: the page is the band's version now.
      setDetail(r.value);
      detailRef.current = r.value;
      baseRevision.current = r.value.revision;
      setStale(false);
      if (docRef.current !== null) saver.current?.reset(docRef.current, initialSaveState(null));
      if (r.value.libraryFit && docRef.current)
        setFit({ report: r.value.libraryFit, doc: docRef.current });
      setNotice({
        kind: "success",
        lines: [t(locale, src.wording?.["pageEditor.finished"] ?? "pageEditor.finished")],
      });
    } catch (e) {
      setBusy(null);
      const err = toCommandError(e);
      const report = fitReportOf(err);
      const current = docRef.current;
      if (report !== null && current !== null) {
        setFit({ report, doc: current });
        setDialog({ kind: "fit", report, doc: current, then });
        return;
      }
      if (err.code === "stale_record") {
        await load(false);
        setStale(true);
        if (then !== null) setDialog({ kind: "stale", then });
        else setNotice(errorNotice(err, locale));
        return;
      }
      setNotice(errorNotice(err, locale));
    }
  };

  /** Saves pending text; `false` (and a notice) if it could not be saved. */
  const flush = async (): Promise<boolean> => {
    const s = saver.current;
    if (s === null) return true;
    if (await s.flush()) return true;
    const err = s.current.error;
    setNotice({
      kind: "error",
      lines: [
        t(locale, "pageEditor.leaveUnsaved"),
        ...(err ? [t(locale, "error.detail", { message: err.message })] : []),
      ],
    });
    return false;
  };

  /** The leave flow: save, then the fit gate (or the stale choice). */
  const leave = async (then: Then) => {
    if (busyRef.current || dialog !== null) return;
    const s = saver.current;
    if (s === null || loadError !== null) {
      then();
      return;
    }
    if (!(await flush())) return;
    if (!s.current.hasDraft) {
      then();
      return;
    }
    if (staleRef.current) {
      setDialog({ kind: "stale", then });
      return;
    }
    await finish(baseRevision.current, then);
  };

  // The App runs the same flow before band switch, navigation and import.
  const leaveRef = useRef(leave);
  leaveRef.current = leave;
  useEffect(() => {
    setLeaveHandler((then) => void leaveRef.current(then));
    return () => setLeaveHandler(null);
  }, [setLeaveHandler]);

  const onKeepMineConfirm = async (then: Then | null) => {
    setDialog(null);
    if (!(await flush())) return;
    // Against the band's version the user has just seen (a newer one is refused again).
    await finish(detailRef.current?.revision ?? null, then);
  };

  const onDiscardConfirm = async (then: Then | null) => {
    const s = saver.current;
    setBusy("discard");
    try {
      // Pending text is dropped (the user confirmed); a save still running finishes first.
      if (s !== null && docRef.current !== null) {
        const st = s.current;
        s.reset(docRef.current, { ...st, status: st.hasDraft ? "saved" : "idle", error: null });
        await s.flush();
      }
      await src.discard();
      setDialog(null);
      setBusy(null);
      if (then !== null) {
        then();
        return;
      }
      const d = await load(true);
      if (d !== null && d.library === null) {
        // A draft-only page is gone with its draft.
        p.onExit(null);
        return;
      }
      setNotice({ kind: "info", lines: [t(locale, "pageEditor.discarded")] });
    } catch (e) {
      setBusy(null);
      setDialog(null);
      setNotice(errorNotice(toCommandError(e), locale));
    }
  };

  const index = pageId === null ? -1 : p.order.indexOf(pageId);
  const prev = index > 0 ? (p.order[index - 1] ?? null) : null;
  const next = index >= 0 ? (p.order[index + 1] ?? null) : null;
  const title = src.title(locale, detail);

  if (loadError !== null) {
    return (
      <section className="page-editor" aria-labelledby="page-editor-title">
        <p>
          <button type="button" className="link-button" onClick={() => p.onExit(null)}>
            ← {t(locale, "pageEditor.back")}
          </button>
        </p>
        <h1 id="page-editor-title">{title}</h1>
        <NoticeBox
          notice={
            loadError.code === "not_found"
              ? { kind: "error", lines: [t(locale, "pageEditor.notFound")] }
              : errorNotice(loadError, locale)
          }
        />
      </section>
    );
  }

  return (
    <>
      <PageEditorView
        locale={locale}
        title={title}
        songTitle={p.songTitle}
        doc={doc}
        page={page}
        palette={p.palette}
        scale={scale}
        editorRef={setHandle}
        handle={handle}
        canvasRef={setCanvasHandle}
        canvasHandle={canvasHandle}
        renderAsset={renderAsset}
        onAddImage={onAddImage}
        onAddPdf={() => {
          if (!busyRef.current) setPdfPicker(true);
        }}
        onSelectElement={selectElement}
        canvasBoxRef={setBox}
        scrollRef={setScrollBox}
        onChange={(d) => {
          showDoc(d);
          saver.current?.edit(d);
        }}
        onEditorBlur={() => void saver.current?.flush()}
        save={save}
        onRetry={() => saver.current?.retry()}
        fit={fit?.report ?? null}
        fitDoc={fit?.doc ?? null}
        onJump={jump}
        stale={stale ? { library: detail?.library ?? null } : null}
        onKeepMine={() => setDialog({ kind: "keepMine", then: null })}
        onDiscardMine={() => setDialog({ kind: "discard", then: null })}
        busy={busy}
        notice={notice}
        hasDraft={save.hasDraft || dirty}
        prevPageId={prev}
        nextPageId={next}
        onPrev={() => prev !== null && void leave(() => p.onExit(prev))}
        onNext={() => next !== null && void leave(() => p.onExit(next))}
        onFinish={() => void leave(() => p.onExit(null))}
        onBack={() => void leave(() => p.onExit(null))}
        onDiscard={() => setDialog({ kind: "discard", then: null })}
      />
      {dialog?.kind === "fit" && (
        <FitDialog
          locale={locale}
          problems={fitProblemTexts(locale, dialog.report, dialog.doc)}
          onFix={() => {
            const target = firstTarget(dialog.report, dialog.doc);
            const element =
              page?.layout === "canvas" ? firstProblemElement(dialog.report, dialog.doc) : null;
            setDialog(null);
            // After the dialog has closed (its focus handling), the caret goes to the problem
            // (canvas pages: its element is selected).
            setTimeout(() => {
              if (page?.layout === "canvas") {
                if (element !== null) selectElement(element);
                else canvasHandle?.focus();
              } else if (target) jump(target);
              else handle?.focus();
            }, 0);
          }}
          onKeep={() => {
            const then = dialog.then;
            setDialog(null);
            then?.();
          }}
          onDiscard={() => setDialog({ kind: "discard", then: dialog.then })}
        />
      )}
      {pdfPicker && (
        <AddPdfViewDialog
          api={api}
          locale={locale}
          bandId={bandId}
          onEdited={p.onEdited}
          onDone={onPdfViewChosen}
          onCancel={() => {
            setPdfPicker(false);
            setTimeout(() => canvasHandle?.focus(), 0);
          }}
        />
      )}
      {dialog?.kind === "discard" && (
        <DiscardDialog
          locale={locale}
          draftOnly={detail?.library === null}
          busy={busy !== null}
          onCancel={() => setDialog(null)}
          onConfirm={() => void onDiscardConfirm(dialog.then)}
        />
      )}
      {dialog?.kind === "stale" && (
        <StaleDialog
          locale={locale}
          onCancel={() => setDialog(null)}
          onLater={() => {
            const then = dialog.then;
            setDialog(null);
            then();
          }}
          onKeepMine={() => setDialog({ kind: "keepMine", then: dialog.then })}
          onDiscardMine={() => setDialog({ kind: "discard", then: dialog.then })}
        />
      )}
      {dialog?.kind === "keepMine" && (
        <KeepMineDialog
          locale={locale}
          busy={busy !== null}
          onCancel={() => setDialog(null)}
          onConfirm={() => void onKeepMineConfirm(dialog.then)}
        />
      )}
    </>
  );
}
