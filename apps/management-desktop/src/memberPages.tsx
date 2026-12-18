// The page list "for a member" (M3.9b, ADR-0007 M3.9a amendment): for every stage page of an
// arrangement where the member's view comes from (own version of the page, own version for the
// whole song, or the band's page), a preview of what the member sees, and the actions:
// "Make my own version", edit it (the normal lyrics/canvas editor with drafts, autosave, the
// fit gate and stale handling), "Back to the band version" (the own version goes to the trash,
// undoable), "Own version for the whole song", "PDF pages…" (PDF page(s) → stage pages from–to
// with a preview of what is replaced or created) and the member's content without a page.
import { useContext, useEffect, useId, useMemo, useState, type ReactNode } from "react";
import type { Page, Voice } from "@cs/contracts";
import { ScaledCanvas, StagePage, legacyVoicePalette } from "@cs/renderer";
import { t, type Locale } from "./i18n.js";
import {
  fieldErrorsOf,
  toCommandError,
  type AssetUse,
  type DesktopApi,
  type MemberView,
  type PdfAssignmentPreview,
  type PersonalDetail,
  type PersonalItem,
  type StagePageView,
  type UndoEntry,
} from "./ipc.js";
import { ModalDialog } from "./editView.js";
import type { EditorWording } from "./pageView.js";
import { UnreferencedSection } from "./membersScreens.js";
import type { EditorDetail, EditorSource } from "./pageScreens.js";
import { editorPalette } from "./pageModel.js";
import { pdfAssets } from "./pdfModel.js";
import { addPdfFile } from "./pdfScreens.js";
import { PdfPreviewContext } from "./pdfPreview.js";
import {
  assignmentRequest,
  copyBody,
  editorBody,
  emptyLyrics,
  itemText,
  kindText,
  pdfPagesText,
  sourceText,
  stagePageMarks,
  type AssignForm,
} from "./personalModel.js";
import { errorNotice, type Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

// ---------------------------------------------------------------------------------------------
// Editor source of a personal item

function editorDetail(d: PersonalDetail): EditorDetail {
  return {
    number: d.item.scope === "page" && !d.item.unreferenced ? d.item.pageNumber : null,
    revision: d.item.revision,
    library: d.libraryPage,
    libraryFit: d.libraryFit,
    draft:
      d.draft === null
        ? null
        : {
            page: d.draft.page,
            baseRevision: d.draft.baseRevision,
            stale: d.draft.stale,
            savedAtMs: d.draft.savedAtMs,
            fit: d.draft.fit,
          },
  };
}

/** The page editor's texts about "the band's version", said of the own version instead. */
const PERSONAL_WORDING: EditorWording = {
  "pageEditor.finished": "personalEditor.finished",
  "fitDialog.text": "personalEditor.fitText",
  "discardDialog.text": "personalEditor.discardText",
  "stale.text": "personalEditor.staleText",
  "stale.library": "personalEditor.staleLibrary",
  "keepMine.title": "personalEditor.keepMineTitle",
  "keepMine.text": "personalEditor.keepMineText",
};

/**
 * A member's own version in the page editor: the same draft / fit gate / stale flow as a band
 * page (cs-app `personal`). Lyrics are saved as rich text, canvas pages as canvas (a PDF view
 * or ChordPro item becomes canvas / rich text once it is edited).
 */
export function personalSource(
  api: DesktopApi,
  bandId: string,
  personalContentId: string,
  names: { member: string; arrangement: string },
): EditorSource {
  let scope: { song: boolean; noPage: boolean } = { song: false, noPage: false };
  return {
    load: async () => {
      const d = await api.personalDetail(bandId, personalContentId);
      scope = { song: d.item.scope === "song", noPage: d.item.unreferenced };
      return editorDetail(d);
    },
    save: async (base, doc, layout) => {
      const r = await api.savePersonalDraft(
        bandId,
        personalContentId,
        base,
        editorBody(layout, doc),
      );
      return { ...r, pageId: r.personalContentId };
    },
    finish: async (expected) => {
      const r = await api.finishPersonal(bandId, personalContentId, expected);
      return { value: editorDetail(r.value), undo: r.undo };
    },
    discard: () => api.discardPersonalDraft(bandId, personalContentId),
    wording: PERSONAL_WORDING,
    title: (locale, d) => {
      const params = { member: names.member, arrangement: names.arrangement };
      if (scope.song) return t(locale, "personalEditor.titleSong", params);
      if (d === null || d.number === null) return t(locale, "personalEditor.titleNoPage", params);
      return t(locale, "personalEditor.title", { ...params, n: d.number });
    },
  };
}

// ---------------------------------------------------------------------------------------------
// Preview of what the member sees

const PREVIEW_WIDTH = 200;

export function ShownPreview(p: {
  locale: Locale;
  page: Page;
  palette: readonly Voice[];
  label: string;
}) {
  const support = useContext(PdfPreviewContext);
  const { design } = p.page;
  const height = Math.round((PREVIEW_WIDTH * design.height) / design.width);
  return (
    <div className="member-preview" role="img" aria-label={p.label}>
      <ScaledCanvas
        width={design.width}
        height={design.height}
        viewport={{ width: PREVIEW_WIDTH, height }}
      >
        <StagePage
          document={p.page.document}
          style={p.page.style}
          design={design}
          voices={p.palette}
          locale={p.locale}
          assetUrl={support?.assetUrl}
          pdfCache={support?.pdfCache}
        />
      </ScaledCanvas>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// The member-mode page list

export interface MemberPagesScreenProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  memberId: string;
  arrangementId: string;
  reloadToken: number;
  onEdited: (undo: UndoEntry | null) => void;
  onBack: () => void;
  /** Opens an own version in the page editor. */
  onOpen: (source: EditorSource) => void;
  /** The "Edit for" choice. */
  editFor: ReactNode;
}

type Confirm = { item: PersonalItem; what: string };

export function MemberPagesScreen(p: MemberPagesScreenProps) {
  const { api, locale, bandId, memberId, arrangementId } = p;
  const [view, setView] = useState<MemberView | null>(null);
  const [own, setOwn] = useState(0);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const [assigning, setAssigning] = useState(false);
  const [palette, setPalette] = useState<readonly Voice[]>(legacyVoicePalette);

  useEffect(() => {
    let alive = true;
    api
      .bandSettings(bandId)
      .then((s) => alive && setPalette(editorPalette(s)))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [api, bandId]);

  useEffect(() => {
    let alive = true;
    api
      .memberView(bandId, memberId, arrangementId)
      .then((v) => alive && setView(v))
      .catch((e: unknown) => alive && setNotice(errorNotice(toCommandError(e), locale)));
    return () => {
      alive = false;
    };
  }, [api, bandId, memberId, arrangementId, p.reloadToken, own]);

  const reload = () => setOwn((n) => n + 1);
  const items = useMemo(() => new Map((view?.items ?? []).map((i) => [i.id, i])), [view]);
  const names = { member: view?.memberName ?? "", arrangement: view?.arrangementName ?? "" };
  const open = (id: string) => p.onOpen(personalSource(api, bandId, id, names));

  const run = async (work: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setNotice(null);
    try {
      await work();
    } catch (e) {
      const err = toCommandError(e);
      const dup = fieldErrorsOf(err).some((f) => f.field === "target" && f.code === "duplicate");
      setNotice(
        dup
          ? { kind: "error", lines: [t(locale, "personal.targetDuplicate")] }
          : errorNotice(err, locale),
      );
      reload();
    } finally {
      setBusy(false);
    }
  };

  const onMakeOwn = (row: StagePageView) =>
    void run(async () => {
      const made = await api.makeOwnVersion(bandId, memberId, row.pageId);
      p.onEdited(made.undo);
      if (!made.value.item.inLibrary) {
        // The copy does not fit: it is a draft to be fixed in the editor (nothing is lost).
        open(made.value.item.id);
        return;
      }
      setNotice({ kind: "success", lines: [t(locale, "memberPages.made", { n: row.number })] });
      reload();
    });

  const onSongWide = () =>
    void run(async () => {
      if (view === null) return;
      const first = view.pages[0];
      let body = editorBody("flow", emptyLyrics());
      if (first !== undefined) {
        const d = await api.pageDetail(bandId, first.pageId);
        if (d.library !== null) body = copyBody(d.library);
      }
      const made = await api.createPersonal(
        bandId,
        memberId,
        arrangementId,
        { scope: "song" },
        body,
      );
      p.onEdited(made.undo);
      open(made.value.item.id);
    });

  const onBackToBand = async () => {
    if (confirm === null) return;
    const { item } = confirm;
    setConfirm(null);
    await run(async () => {
      if (item.revision === null) {
        await api.discardPersonalDraft(bandId, item.id);
        setNotice({ kind: "info", lines: [t(locale, "memberPages.draftDiscarded")] });
      } else {
        const entry = await api.deletePersonal(bandId, item.id, item.revision);
        p.onEdited(entry);
      }
      reload();
    });
  };

  const askBack = (id: string | null, what: string) => {
    const item = id === null ? undefined : items.get(id);
    if (item === undefined) return;
    if (item.hasDraft && item.revision !== null) {
      setNotice({ kind: "error", lines: [t(locale, "memberPages.backBlockedDraft")] });
      return;
    }
    setConfirm({ item, what });
  };

  const songItem = view?.songItem ?? null;
  const draftOnly = (view?.items ?? []).filter((i) => !i.inLibrary);
  return (
    <section className="pages member-pages" aria-labelledby="member-pages-title">
      <p>
        <button type="button" className="link-button" onClick={p.onBack}>
          ← {t(locale, "pages.back")}
        </button>
      </p>
      <h1 id="member-pages-title">
        {t(locale, "memberPages.title", {
          member: view?.memberName ?? "",
          arrangement: view?.arrangementName ?? "",
        })}
      </h1>
      <p className="subtitle">{t(locale, "pages.subtitle", { song: view?.songTitle ?? "" })}</p>
      {p.editFor}
      <p className="intro">{t(locale, "memberPages.intro")}</p>
      {view !== null && !view.memberActive && (
        <p className="hint">{t(locale, "memberPages.memberLeft", { member: view.memberName })}</p>
      )}
      <div role="status" aria-live="polite" className="live-region">
        {notice && <NoticeBox notice={notice} />}
      </div>
      {view === null && notice === null && <p>{t(locale, "pages.loading")}</p>}
      {view !== null && (
        <>
          <div className="section-head member-song">
            {songItem === null ? (
              <button type="button" disabled={busy} onClick={onSongWide}>
                {t(locale, "memberPages.songWide")}
              </button>
            ) : (
              <>
                <span className="member-song-text">
                  {t(locale, "memberPages.songWideHas", { kind: kindText(locale, songItem.kind) })}
                  {songItem.fits ? "" : ` · ${t(locale, "memberPages.mark.doesNotFit")}`}
                </span>
                <button
                  type="button"
                  className="primary"
                  disabled={busy}
                  onClick={() => open(songItem.id)}
                >
                  {t(locale, "memberPages.editSongWide")}
                </button>
                <button
                  type="button"
                  className="danger"
                  disabled={busy}
                  onClick={() => askBack(songItem.id, t(locale, "memberPages.songWideWhat"))}
                >
                  {t(locale, "memberPages.backSong")}
                </button>
              </>
            )}
            <button
              type="button"
              disabled={busy || view.pages.length === 0}
              onClick={() => {
                setNotice(null);
                setAssigning(true);
              }}
            >
              {t(locale, "memberPages.assignPdf")}
            </button>
          </div>
          {view.pagesWithoutPersonal > 0 && (
            <p className="hint">
              {t(locale, "memberPages.newWithoutHint", { n: view.pagesWithoutPersonal })}
            </p>
          )}
          {view.pages.length === 0 && <p>{t(locale, "pages.empty")}</p>}
          {view.pages.length > 0 && (
            <ol className="page-list member-page-list" aria-label={t(locale, "pages.listLabel")}>
              {view.pages.map((row) => {
                const n = row.number;
                const ownItem = row.ownPageItem;
                return (
                  <li key={row.pageId} className={`page-row member-page source-${row.source}`}>
                    <ShownPreview
                      locale={locale}
                      page={row.shown}
                      palette={palette}
                      label={t(locale, "memberPages.previewLabel", { n, member: names.member })}
                    />
                    <div className="member-page-info">
                      <div className="page-head">
                        <span className="page-number">{t(locale, "pages.number", { n })}</span>
                        <span className={`badge badge-source badge-${row.source}`}>
                          {sourceText(locale, row.source)}
                        </span>
                      </div>
                      <ul className="page-marks">
                        {stagePageMarks(locale, row).map((m) => (
                          <li key={m.kind} className={`mark mark-${m.kind}`}>
                            <span className="mark-text">{m.text}</span>
                          </li>
                        ))}
                      </ul>
                      <div className="page-actions">
                        {ownItem === null ? (
                          <button
                            type="button"
                            className="primary"
                            disabled={busy}
                            aria-label={t(locale, "memberPages.makeOwnLabel", { n })}
                            onClick={() => onMakeOwn(row)}
                          >
                            {t(locale, "memberPages.makeOwn")}
                          </button>
                        ) : (
                          <>
                            <button
                              type="button"
                              className="primary"
                              disabled={busy}
                              aria-label={t(locale, "memberPages.editOwnLabel", { n })}
                              onClick={() => open(ownItem)}
                            >
                              {t(locale, "memberPages.editOwn")}
                            </button>
                            <button
                              type="button"
                              className="danger"
                              disabled={busy}
                              aria-label={t(locale, "memberPages.backLabel", { n })}
                              onClick={() => askBack(ownItem, t(locale, "pages.number", { n }))}
                            >
                              {t(locale, "memberPages.back")}
                            </button>
                          </>
                        )}
                      </div>
                    </div>
                  </li>
                );
              })}
            </ol>
          )}
          {draftOnly.length > 0 && (
            <section className="unlisted" aria-labelledby="member-drafts-title">
              <h2 id="member-drafts-title">{t(locale, "memberPages.draftOnlyTitle")}</h2>
              <ul className="page-list">
                {draftOnly.map((i) => (
                  <li key={i.id} className="page-row">
                    <div className="page-head">
                      <span className="page-preview">{itemText(locale, i)}</span>
                    </div>
                    <div className="page-actions">
                      <button
                        type="button"
                        className="primary"
                        disabled={busy}
                        onClick={() => open(i.id)}
                      >
                        {t(locale, "pages.open")}
                      </button>
                    </div>
                  </li>
                ))}
              </ul>
            </section>
          )}
          <UnreferencedSection
            api={api}
            locale={locale}
            bandId={bandId}
            memberId={memberId}
            arrangementId={arrangementId}
            reloadToken={p.reloadToken + own}
            onEdited={(u) => {
              p.onEdited(u);
              reload();
            }}
          />
        </>
      )}
      {confirm !== null && (
        <ModalDialog
          id="back-to-band"
          title={t(locale, "memberPages.backTitle", { what: confirm.what })}
          onCancel={() => setConfirm(null)}
          role="alertdialog"
        >
          <p>
            {t(
              locale,
              confirm.item.revision === null ? "memberPages.backTextDraft" : "memberPages.backText",
              { member: names.member },
            )}
          </p>
          <div className="form-actions">
            <button type="button" autoFocus onClick={() => setConfirm(null)}>
              {t(locale, "delete.cancel")}
            </button>
            <button type="button" className="danger" onClick={() => void onBackToBand()}>
              {t(locale, "memberPages.backConfirm")}
            </button>
          </div>
        </ModalDialog>
      )}
      {assigning && view !== null && (
        <PdfAssignDialog
          api={api}
          locale={locale}
          bandId={bandId}
          view={view}
          onEdited={p.onEdited}
          onCancel={() => setAssigning(false)}
          onDone={(preview) => {
            setAssigning(false);
            setNotice({
              kind: "success",
              lines: [
                t(locale, "assign.done", { creates: preview.creates, replaces: preview.replaces }),
              ],
            });
            reload();
          }}
        />
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------------------------
// PDF assignment: PDF page(s) → stage pages from–to

export function PdfAssignDialog(p: {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  view: MemberView;
  onEdited: (undo: UndoEntry | null) => void;
  onCancel: () => void;
  onDone: (preview: PdfAssignmentPreview) => void;
}) {
  const { api, locale, bandId, view } = p;
  const base = useId();
  const count = view.pages.length;
  const [pdfs, setPdfs] = useState<AssetUse[] | null>(null);
  const [form, setForm] = useState<AssignForm>({
    asset: "",
    pdfPages: "1",
    firstPage: 1,
    lastPage: count,
    mode: "all",
    fit: "page",
  });
  const [preview, setPreview] = useState<PdfAssignmentPreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);

  const loadPdfs = async (select: string | null) => {
    const list = pdfAssets(await api.assetList(bandId));
    setPdfs(list);
    const pick = select ?? list[0]?.hash ?? "";
    setForm((f) => ({ ...f, asset: f.asset === "" || select !== null ? pick : f.asset }));
  };

  useEffect(() => {
    loadPdfs(null).catch((e: unknown) => setNotice(errorNotice(toCommandError(e), locale)));
  }, []);

  const pdf = pdfs?.find((a) => a.hash === form.asset) ?? null;
  const set = (f: Partial<AssignForm>) => {
    setForm((x) => ({ ...x, ...f }));
    setPreview(null);
  };

  const onPreview = async () => {
    const r = assignmentRequest(
      form,
      view.memberId,
      view.arrangementId,
      pdf?.pdfPageCount ?? 0,
      count,
    );
    if ("problem" in r) {
      setNotice({ kind: "error", lines: [t(locale, r.problem)] });
      return;
    }
    setBusy(true);
    setNotice(null);
    try {
      setPreview(await api.previewPdfAssignment(bandId, r.request));
    } catch (e) {
      setNotice(errorNotice(toCommandError(e), locale));
    } finally {
      setBusy(false);
    }
  };

  const onAssign = async () => {
    if (preview === null) return;
    const r = assignmentRequest(
      form,
      view.memberId,
      view.arrangementId,
      pdf?.pdfPageCount ?? 0,
      count,
    );
    if ("problem" in r) return;
    setBusy(true);
    setNotice(null);
    try {
      const done = await api.assignPdf(bandId, r.request, preview.revision);
      p.onEdited(done.undo);
      p.onDone(done.value);
    } catch (e) {
      const err = toCommandError(e);
      setNotice(
        err.code === "in_use"
          ? { kind: "error", lines: [t(locale, "assign.blockedDrafts")] }
          : errorNotice(err, locale),
      );
      if (err.code === "stale_record") setPreview(null);
    } finally {
      setBusy(false);
    }
  };

  const onAddFile = async () => {
    setBusy(true);
    const { hash, notice: n } = await addPdfFile(api, locale, bandId, p.onEdited);
    setNotice(n);
    if (hash !== null) await loadPdfs(hash).catch(() => undefined);
    setPreview(null);
    setBusy(false);
  };

  const pageOptions = view.pages.map((pg) => (
    <option key={pg.pageId} value={pg.number}>
      {pg.number}
    </option>
  ));
  return (
    <ModalDialog
      id="assign-pdf"
      title={t(locale, "assign.title", { member: view.memberName })}
      onCancel={p.onCancel}
    >
      <p className="hint">{t(locale, "assign.intro")}</p>
      <div role="status" aria-live="polite" className="live-region">
        {notice && <NoticeBox notice={notice} />}
      </div>
      <div className="form-grid">
        <div className="field wide">
          <label htmlFor={`${base}-pdf`}>{t(locale, "assign.pdf")}</label>
          <select
            id={`${base}-pdf`}
            value={form.asset}
            disabled={busy || pdfs === null}
            onChange={(e) => set({ asset: e.target.value })}
          >
            {(pdfs ?? []).length === 0 && <option value="">{t(locale, "assign.noPdfs")}</option>}
            {(pdfs ?? []).map((a) => (
              <option key={a.hash} value={a.hash}>
                {a.originalName} ({a.pdfPageCount ?? "?"})
              </option>
            ))}
          </select>
          <button
            type="button"
            className="link-button"
            disabled={busy}
            onClick={() => void onAddFile()}
          >
            {t(locale, "pdf.add.newFile")}
          </button>
        </div>
        <div className="field">
          <label htmlFor={`${base}-pages`}>{t(locale, "assign.pdfPages")}</label>
          <input
            id={`${base}-pages`}
            value={form.pdfPages}
            disabled={busy}
            aria-describedby={`${base}-pages-hint`}
            onChange={(e) => set({ pdfPages: e.target.value })}
          />
          <p id={`${base}-pages-hint`} className="hint">
            {t(locale, "assign.pdfPagesHint", { count: pdf?.pdfPageCount ?? "?" })}
          </p>
        </div>
        <div className="field">
          <label htmlFor={`${base}-from`}>{t(locale, "assign.from")}</label>
          <select
            id={`${base}-from`}
            value={form.firstPage}
            disabled={busy}
            onChange={(e) => {
              const v = Number(e.target.value);
              set({ firstPage: v, lastPage: Math.max(v, form.lastPage) });
            }}
          >
            {pageOptions}
          </select>
        </div>
        <div className="field">
          <label htmlFor={`${base}-to`}>{t(locale, "assign.to")}</label>
          <select
            id={`${base}-to`}
            value={form.lastPage}
            disabled={busy}
            onChange={(e) => set({ lastPage: Number(e.target.value) })}
          >
            {pageOptions}
          </select>
        </div>
        <fieldset className="field wide">
          <legend>{t(locale, "assign.mode")}</legend>
          {(["all", "one_each"] as const).map((m) => (
            <label key={m} className="radio">
              <input
                type="radio"
                name={`${base}-mode`}
                checked={form.mode === m}
                disabled={busy}
                onChange={() => set({ mode: m })}
              />
              {t(locale, `assign.mode.${m}`)}
            </label>
          ))}
        </fieldset>
        <fieldset className="field wide">
          <legend>{t(locale, "pdf.add.fitLegend")}</legend>
          {(["page", "width"] as const).map((f) => (
            <label key={f} className="radio">
              <input
                type="radio"
                name={`${base}-fit`}
                checked={form.fit === f}
                disabled={busy}
                onChange={() => set({ fit: f })}
              />
              {t(locale, f === "page" ? "pdf.add.fitPage" : "pdf.add.fitWidth")}
            </label>
          ))}
        </fieldset>
      </div>
      {preview !== null && (
        <section className="assign-preview" aria-labelledby={`${base}-preview`}>
          <h3 id={`${base}-preview`}>
            {t(locale, "assign.previewTitle", {
              creates: preview.creates,
              replaces: preview.replaces,
            })}
          </h3>
          <ul className="assign-rows">
            {preview.rows.map((r) => (
              <li key={r.pageId} className={`assign-row assign-${r.change}`}>
                {t(locale, `assign.row.${r.change}`, {
                  n: r.pageNumber,
                  pdf: pdfPagesText(locale, r.pdfPages),
                  before:
                    r.beforePdf !== null
                      ? pdfPagesText(locale, r.beforePdf.pdfPages)
                      : r.beforeKind !== null
                        ? kindText(locale, r.beforeKind)
                        : "",
                })}
                {r.hasDraft ? ` · ${t(locale, "assign.rowDraft")}` : ""}
              </li>
            ))}
          </ul>
          {preview.blockingDrafts.length > 0 && (
            <p className="field-error">{t(locale, "assign.blockedDrafts")}</p>
          )}
        </section>
      )}
      <div className="form-actions">
        <button type="button" disabled={busy} onClick={p.onCancel}>
          {t(locale, "delete.cancel")}
        </button>
        <button type="button" disabled={busy || form.asset === ""} onClick={() => void onPreview()}>
          {t(locale, "assign.preview")}
        </button>
        <button
          type="button"
          className="primary"
          disabled={busy || preview === null || preview.blockingDrafts.length > 0}
          onClick={() => void onAssign()}
        >
          {t(locale, "assign.apply")}
        </button>
      </div>
    </ModalDialog>
  );
}
