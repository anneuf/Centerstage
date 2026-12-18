// Page editing screens (M3.3c, ADR-0013): the page list of an arrangement, the page editor
// (lyrics editor + toolbar from @cs/editor at stage scale, autosave status, stage check with
// jump-to-line; canvas pages with the canvas editor + toolbar, M3.6c), the fit gate dialogs and
// the stale-draft comparison. Presentational (no IPC):
// state and actions come from pageScreens.tsx (logic in pageModel.ts). Rendered by the tests
// with renderToStaticMarkup.
import { createContext, useContext, useEffect, useRef, type ReactNode, type Ref } from "react";
import type {
  CanvasElement,
  CanvasSize,
  Page,
  PageDocument,
  PageStyle,
  Voice,
} from "@cs/contracts";
import {
  CanvasEditor,
  CanvasToolbar,
  LyricsEditor,
  LyricsToolbar,
  type CanvasEditorHandle,
  type LyricsEditorHandle,
} from "@cs/editor";
import { problemElement } from "./canvasModel.js";
import { t, type Locale, type MessageKey } from "./i18n.js";
import type { FitReport } from "./ipc.js";
import { ModalDialog } from "./editView.js";
import { formatWhen } from "./editModel.js";
import {
  clippedEdges,
  problemLineMarks,
  pageMarks,
  previewText,
  problemTarget,
  problemText,
  saveStatusText,
  type CaretTarget,
  type PageRow,
  type SaveState,
  type UnlistedDraft,
} from "./pageModel.js";
import type { Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

// ---------------------------------------------------------------------------------------------
// Page list

export interface PageListViewProps {
  locale: Locale;
  /** The "Edit for: Band / <member>" choice (M3.9b). */
  editFor?: ReactNode;
  songTitle: string;
  arrangementName: string;
  /** `null` while loading. */
  rows: readonly PageRow[] | null;
  unlisted: readonly UnlistedDraft[];
  busy: boolean;
  notice: Notice | null;
  /** Short announcement after a move ("Page moved to position 3."). */
  announce: string | null;
  onBack: () => void;
  onNew: () => void;
  /** Creates an empty canvas page and opens it (M3.6c). */
  onNewCanvas?: (() => void) | undefined;
  /** Opens the file dialog of the text / ChordPro import (M3.3d). */
  onImportText: () => void;
  onOpen: (pageId: string) => void;
  onDuplicate: (row: PageRow) => void;
  onDelete: (row: PageRow) => void;
  onMove: (index: number, delta: -1 | 1) => void;
  /** Opens the "Add PDF pages" dialog (M3.5b). */
  onAddPdf?: (() => void) | undefined;
  /** Exports the arrangement's pages as a ChordPro file (save dialog on the Rust side, M3.7b). */
  onExportChordPro?: (() => void) | undefined;
  /** PDF pages (M3.5b): page ID → the PDF it shows and the row's text ("PDF “x.pdf”, page 2"). */
  pdfs?: ReadonlyMap<string, { asset: string; text: string }> | undefined;
  /** Opens the replacement of a page's PDF (M3.5b). */
  onReplacePdf?: ((asset: string) => void) | undefined;
}

/** DOM id of a row's control (focus follows a moved page). */
/**
 * Wording of the page editor for what it edits (M3.9b): a member's own version replaces the
 * texts that speak of "the band's version". Keys not listed keep their text.
 */
export type EditorWording = Partial<Record<MessageKey, MessageKey>>;
export const EditorWordingContext = createContext<EditorWording>({});

/** The key to show for `key` in the current editor wording. */
function useWording(): (key: MessageKey) => MessageKey {
  const wording = useContext(EditorWordingContext);
  return (key) => wording[key] ?? key;
}

export function pageControlId(pageId: string, control: "open" | "up" | "down"): string {
  return `page-${pageId}-${control}`;
}

export function PageListView(p: PageListViewProps) {
  const { locale } = p;
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);
  return (
    <section className="pages" aria-labelledby="pages-title">
      <p>
        <button type="button" className="link-button" onClick={p.onBack}>
          ← {t(locale, "pages.back")}
        </button>
      </p>
      <h1 id="pages-title" tabIndex={-1} ref={heading}>
        {t(locale, "pages.title", { arrangement: p.arrangementName })}
      </h1>
      <p className="subtitle">{t(locale, "pages.subtitle", { song: p.songTitle })}</p>
      {p.editFor}
      <p className="intro">{t(locale, "pages.intro")}</p>
      <div role="status" aria-live="polite" className="live-region">
        {p.notice && <NoticeBox notice={p.notice} />}
        {p.announce && <p className="visually-hidden">{p.announce}</p>}
      </div>
      <div className="section-head">
        <button type="button" className="primary" disabled={p.busy} onClick={p.onNew}>
          {t(locale, "pages.new")}
        </button>
        {p.onNewCanvas && (
          <button type="button" disabled={p.busy} onClick={p.onNewCanvas}>
            {t(locale, "pages.newCanvas")}
          </button>
        )}
        <button type="button" disabled={p.busy} onClick={p.onImportText}>
          {t(locale, "pages.importText")}
        </button>
        {p.onAddPdf && (
          <button type="button" disabled={p.busy} onClick={p.onAddPdf}>
            {t(locale, "pages.addPdf")}
          </button>
        )}
        {p.onExportChordPro && (
          <button type="button" disabled={p.busy} onClick={p.onExportChordPro}>
            {t(locale, "pages.exportChordPro")}
          </button>
        )}
      </div>
      {p.rows === null && <p>{t(locale, "pages.loading")}</p>}
      {p.rows !== null && p.rows.length === 0 && <p>{t(locale, "pages.empty")}</p>}
      {p.rows !== null && p.rows.length > 0 && (
        <ol className="page-list" aria-label={t(locale, "pages.listLabel")}>
          {p.rows.map((row, i) => {
            const n = row.number;
            const last = i === (p.rows?.length ?? 0) - 1;
            const pdf = p.pdfs?.get(row.id);
            return (
              <li key={row.id} className="page-row">
                <div className="page-head">
                  <span className="page-number">{t(locale, "pages.number", { n })}</span>
                  <span className="page-preview">{pdf?.text ?? previewText(locale, row)}</span>
                </div>
                <ul className="page-marks">
                  {pageMarks(locale, row).map((m) => (
                    <li key={m.kind} className={`mark mark-${m.kind}`}>
                      <span className="mark-text">{m.text}</span>
                      {m.hint && <span className="mark-hint">{m.hint}</span>}
                    </li>
                  ))}
                </ul>
                <div className="page-actions">
                  <button
                    type="button"
                    id={pageControlId(row.id, "open")}
                    className="primary"
                    disabled={p.busy}
                    aria-label={t(locale, "pages.openLabel", { n })}
                    onClick={() => p.onOpen(row.id)}
                  >
                    {t(locale, "pages.open")}
                  </button>
                  <button
                    type="button"
                    id={pageControlId(row.id, "up")}
                    disabled={p.busy || i === 0}
                    aria-label={t(locale, "pages.moveUpLabel", { n })}
                    onClick={() => p.onMove(i, -1)}
                  >
                    ↑ {t(locale, "pages.moveUp")}
                  </button>
                  <button
                    type="button"
                    id={pageControlId(row.id, "down")}
                    disabled={p.busy || last}
                    aria-label={t(locale, "pages.moveDownLabel", { n })}
                    onClick={() => p.onMove(i, 1)}
                  >
                    ↓ {t(locale, "pages.moveDown")}
                  </button>
                  <button
                    type="button"
                    disabled={p.busy}
                    aria-label={t(locale, "pages.duplicateLabel", { n })}
                    onClick={() => p.onDuplicate(row)}
                  >
                    {t(locale, "pages.duplicate")}
                  </button>
                  {pdf && p.onReplacePdf && (
                    <button
                      type="button"
                      disabled={p.busy}
                      aria-label={t(locale, "pages.replacePdfLabel", { n })}
                      onClick={() => p.onReplacePdf?.(pdf.asset)}
                    >
                      {t(locale, "pages.replacePdf")}
                    </button>
                  )}
                  <button
                    type="button"
                    className="danger"
                    disabled={p.busy}
                    aria-label={t(locale, "pages.deleteLabel", { n })}
                    onClick={() => p.onDelete(row)}
                  >
                    {t(locale, "pages.delete")}
                  </button>
                </div>
              </li>
            );
          })}
        </ol>
      )}
      {p.unlisted.length > 0 && (
        <section className="unlisted" aria-labelledby="unlisted-title">
          <h2 id="unlisted-title">{t(locale, "pages.unlistedTitle")}</h2>
          <p className="hint">{t(locale, "pages.unlistedHint")}</p>
          <ul className="page-list">
            {p.unlisted.map((d) => (
              <li key={d.pageId} className="page-row">
                <div className="page-head">
                  <span className="page-preview">
                    {t(locale, "pages.unlisted", {
                      when: d.savedAtMs === null ? "–" : formatWhen(locale, d.savedAtMs),
                    })}
                  </span>
                </div>
                {d.fits === false && (
                  <ul className="page-marks">
                    <li className="mark mark-draftDoesNotFit">
                      <span className="mark-text">{t(locale, "pages.mark.draftDoesNotFit")}</span>
                    </li>
                  </ul>
                )}
                <div className="page-actions">
                  <button
                    type="button"
                    className="primary"
                    disabled={p.busy}
                    onClick={() => p.onOpen(d.pageId)}
                  >
                    {t(locale, "pages.open")}
                  </button>
                </div>
              </li>
            ))}
          </ul>
        </section>
      )}
    </section>
  );
}

/** The delete confirmation of a page (or why it cannot be deleted: its draft). */
export interface PageDeleteDialog {
  row: PageRow;
  /** Set when a draft blocks the delete: when it was saved (`null`: unknown). */
  blockedByDraft: { savedAtMs: number | null } | null;
  busy: boolean;
  notice: Notice | null;
}

export function PageDeleteDialogView(p: {
  locale: Locale;
  dialog: PageDeleteDialog;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { locale, dialog } = p;
  const n = dialog.row.number;
  const blocked = dialog.blockedByDraft;
  return (
    <ModalDialog
      id="page-delete-dialog"
      title={t(locale, blocked ? "pageDelete.blockedTitle" : "pageDelete.title", { n })}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <div role="status" aria-live="polite" className="live-region">
        {dialog.notice && <NoticeBox notice={dialog.notice} />}
      </div>
      {blocked ? (
        <p>
          {t(locale, "pageDelete.blockedDraft", {
            when: blocked.savedAtMs === null ? "–" : formatWhen(locale, blocked.savedAtMs),
          })}
        </p>
      ) : (
        <>
          <p>{t(locale, "pageDelete.text")}</p>
          <p className="hint">{t(locale, "pageDelete.personal")}</p>
        </>
      )}
      <div className="form-actions">
        <button type="button" autoFocus onClick={p.onCancel} disabled={dialog.busy}>
          {t(locale, blocked ? "delete.close" : "delete.cancel")}
        </button>
        {!blocked && (
          <button type="button" className="danger" disabled={dialog.busy} onClick={p.onConfirm}>
            {t(locale, "delete.confirm")}
          </button>
        )}
      </div>
    </ModalDialog>
  );
}

// ---------------------------------------------------------------------------------------------
// Page editor

/** The page the editor shows (layout and style for the canvas). */
export interface EditorPage {
  layout: "flow" | "canvas";
  design: CanvasSize;
  style: PageStyle;
}

export interface PageEditorViewProps {
  locale: Locale;
  /** "Page 2 of “Standard”". */
  title: string;
  songTitle: string;
  /** `null` while loading. */
  doc: PageDocument | null;
  page: EditorPage | null;
  palette: readonly Voice[];
  /** Display scale of the 1500×1080 design canvas. */
  scale: number;
  editorRef: Ref<LyricsEditorHandle>;
  /** The editor handle for the toolbar (`null` until mounted). */
  handle: LyricsEditorHandle | null;
  /** Canvas pages (M3.6c): the canvas editor's handle ref and the handle for its toolbar. */
  canvasRef?: Ref<CanvasEditorHandle> | undefined;
  canvasHandle?: CanvasEditorHandle | null | undefined;
  /** Canvas pages: draws images and PDF views (the renderer's placeholder without it). */
  renderAsset?: ((element: CanvasElement) => ReactNode) | undefined;
  /** Canvas pages: the toolbar's "Image" and "PDF page" pickers. */
  onAddImage?: (() => void) | undefined;
  onAddPdf?: (() => void) | undefined;
  /** Canvas pages: a problem of an element was chosen (select it in the editor). */
  onSelectElement?: ((index: number) => void) | undefined;
  /** Measures the width available for the canvas (scale). */
  canvasBoxRef: Ref<HTMLDivElement>;
  /** The scrolling editor area: its height limits the canvas scale (small windows). */
  scrollRef?: Ref<HTMLDivElement> | undefined;
  onChange: (doc: PageDocument) => void;
  onEditorBlur: () => void;
  save: SaveState;
  onRetry: () => void;
  /** The fit report of `fitDoc` (from the last save or the load); `null`: not known yet. */
  fit: FitReport | null;
  fitDoc: PageDocument | null;
  onJump: (target: CaretTarget) => void;
  /** The draft is stale: the band's version now (`null`: the page is gone from the library). */
  stale: { library: Page | null } | null;
  onKeepMine: () => void;
  onDiscardMine: () => void;
  busy: "finish" | "discard" | null;
  notice: Notice | null;
  hasDraft: boolean;
  prevPageId: string | null;
  nextPageId: string | null;
  onPrev: () => void;
  onNext: () => void;
  onFinish: () => void;
  onBack: () => void;
  onDiscard: () => void;
}

function SaveStatusLine(p: { locale: Locale; save: SaveState; onRetry: () => void }) {
  const { locale, save } = p;
  return (
    <div className={`save-status save-${save.status}`}>
      <span role="status" aria-live="polite" className="save-text">
        {saveStatusText(locale, save)}
      </span>
      {save.status === "failed" && (
        <>
          <button type="button" onClick={p.onRetry}>
            {t(locale, "save.retry")}
          </button>
          {save.error && (
            <span className="save-error">
              {t(locale, "save.failedDetail", { message: save.error.message })}
            </span>
          )}
        </>
      )}
    </div>
  );
}

/** The stage check: fits / list of problems (each one jumps to its line). */
export function FitPanel(p: {
  locale: Locale;
  fit: FitReport | null;
  doc: PageDocument | null;
  onJump: (target: CaretTarget) => void;
  /** Canvas pages (M3.6c): a problem of an element selects it. */
  onElement?: ((index: number) => void) | undefined;
}) {
  const { locale, fit, doc } = p;
  return (
    <section className="fit-panel" aria-labelledby="fit-title">
      <h2 id="fit-title">{t(locale, "fit.title")}</h2>
      {fit === null && <p className="hint">{t(locale, "fit.unknown")}</p>}
      {fit !== null && fit.fits && <p className="fit-ok">✓ {t(locale, "fit.ok")}</p>}
      {fit !== null && !fit.fits && doc !== null && (
        <>
          <p className="fit-bad">
            ✕{" "}
            {fit.problems.length === 1
              ? t(locale, "fit.notOkOne")
              : t(locale, "fit.notOk", { n: fit.problems.length })}
          </p>
          <p className="hint">{t(locale, p.onElement ? "fit.selectHint" : "fit.jumpHint")}</p>
          <ul className="fit-problems">
            {fit.problems.map((problem, i) => {
              const target = problemTarget(doc, problem);
              const element = p.onElement ? problemElement(doc, problem) : null;
              const text = problemText(locale, doc, problem);
              return (
                <li key={i}>
                  {target !== null ? (
                    <button type="button" className="link-button" onClick={() => p.onJump(target)}>
                      {text}
                    </button>
                  ) : element !== null ? (
                    <button
                      type="button"
                      className="link-button"
                      onClick={() => p.onElement?.(element)}
                    >
                      {text}
                    </button>
                  ) : (
                    <span>{text}</span>
                  )}
                </li>
              );
            })}
          </ul>
        </>
      )}
      {fit !== null && fit.missingGlyphs.length > 0 && (
        <p className="hint">
          {t(locale, "fit.missingGlyphs", { chars: fit.missingGlyphs.join(" ") })}
        </p>
      )}
    </section>
  );
}

export function PageEditorView(p: PageEditorViewProps) {
  const w = useWording();
  const { locale, page } = p;
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), [p.title]);
  const busy = p.busy !== null;
  const canvas = page?.layout === "canvas";
  const edges = clippedEdges(p.fit);
  // Problem marks on the lines, from the fit result of the last autosave (empty when it fits).
  const marks = problemLineMarks(locale, p.fit, p.fitDoc);
  const frameClass = `canvas-frame${edges.right ? " clipped-right" : ""}${edges.bottom ? " clipped-bottom" : ""}`;
  return (
    <section className="page-editor" aria-labelledby="page-editor-title">
      <div className="page-editor-head">
        <button type="button" className="link-button" disabled={busy} onClick={p.onBack}>
          ← {t(locale, "pageEditor.back")}
        </button>
        <h1 id="page-editor-title" tabIndex={-1} ref={heading}>
          {p.title}
        </h1>
        <p className="subtitle">{t(locale, "pageEditor.subtitle", { song: p.songTitle })}</p>
      </div>
      <div role="status" aria-live="polite" className="live-region">
        {p.busy === "finish" && (
          <NoticeBox notice={{ kind: "info", lines: [t(locale, "pageEditor.finishing")] }} />
        )}
        {p.busy !== "finish" && p.notice && <NoticeBox notice={p.notice} />}
      </div>
      {p.doc === null || page === null ? (
        <p>{t(locale, "pageEditor.loading")}</p>
      ) : (
        <>
          <div className={`editor-bar${canvas ? " canvas-bar" : ""}`}>
            {canvas ? (
              <CanvasToolbar
                editor={p.canvasHandle ?? null}
                palette={p.palette}
                locale={locale}
                onAddImage={p.onAddImage}
                onAddPdf={p.onAddPdf}
              />
            ) : (
              <LyricsToolbar editor={p.handle} palette={p.palette} locale={locale} />
            )}
          </div>
          {/* Only this area scrolls: toolbar and actions stay in view at any window size. */}
          <div className="editor-scroll" ref={p.scrollRef}>
            {p.stale && (
              <section className="stale-panel" aria-labelledby="stale-title">
                <h2 id="stale-title">{t(locale, "stale.title")}</h2>
                <p>{t(locale, w("stale.text"))}</p>
                <div className="form-actions">
                  <button type="button" disabled={busy} onClick={p.onKeepMine}>
                    {t(locale, "stale.keepMine")}
                  </button>
                  <button
                    type="button"
                    className="danger"
                    disabled={busy}
                    onClick={p.onDiscardMine}
                  >
                    {t(locale, "stale.discardMine")}
                  </button>
                </div>
              </section>
            )}
            <div className={`editor-columns${p.stale ? " comparing" : ""}`}>
              <div className="editor-main">
                {p.stale && <h2 className="column-title">{t(locale, "stale.mine")}</h2>}
                <div
                  className="stage-canvas-box"
                  ref={p.canvasBoxRef}
                  role="group"
                  aria-label={t(
                    locale,
                    canvas ? "pageEditor.canvasEditorLabel" : "pageEditor.editorLabel",
                  )}
                  onBlur={p.onEditorBlur}
                >
                  {/* Clipped at the frame like the stage; a red edge marks cut-off content. */}
                  <div className={canvas ? "canvas-frame canvas-page-frame" : frameClass}>
                    {canvas ? (
                      <CanvasEditor
                        ref={p.canvasRef}
                        value={p.doc}
                        palette={p.palette}
                        style={page.style}
                        design={page.design}
                        scale={p.scale}
                        locale={locale}
                        readOnly={busy}
                        renderAsset={p.renderAsset}
                        onChange={p.onChange}
                      />
                    ) : (
                      <LyricsEditor
                        ref={p.editorRef}
                        value={p.doc}
                        palette={p.palette}
                        style={page.style}
                        design={page.design}
                        scale={p.scale}
                        locale={locale}
                        readOnly={busy}
                        lineMarks={marks}
                        onChange={p.onChange}
                      />
                    )}
                  </div>
                </div>
                {edges.right && <p className="clip-note">{t(locale, "fit.clippedRight")}</p>}
                {edges.bottom && <p className="clip-note">{t(locale, "fit.clippedBottom")}</p>}
              </div>
              {p.stale && (
                <div className="editor-library" aria-labelledby="library-version-title">
                  <h2 id="library-version-title" className="column-title">
                    {t(locale, w("stale.library"))}
                  </h2>
                  {p.stale.library === null ? (
                    <p>{t(locale, "stale.libraryGone")}</p>
                  ) : (
                    <div className="stage-canvas-box">
                      <div className="canvas-frame">
                        {p.stale.library.layout === "canvas" ? (
                          <CanvasEditor
                            value={p.stale.library.document}
                            palette={p.palette}
                            style={p.stale.library.style}
                            design={p.stale.library.design}
                            scale={p.scale / 2}
                            locale={locale}
                            renderAsset={p.renderAsset}
                            readOnly
                          />
                        ) : (
                          <LyricsEditor
                            value={p.stale.library.document}
                            palette={p.palette}
                            style={p.stale.library.style}
                            design={p.stale.library.design}
                            scale={p.scale / 2}
                            locale={locale}
                            readOnly
                          />
                        )}
                      </div>
                    </div>
                  )}
                </div>
              )}
            </div>
            <FitPanel
              locale={locale}
              fit={p.fit}
              doc={p.fitDoc}
              onJump={p.onJump}
              onElement={canvas ? p.onSelectElement : undefined}
            />
            {canvas && <p className="hint">{t(locale, "pageEditor.canvasHint")}</p>}
            <p className="hint">{t(locale, "pageEditor.draftHint")}</p>
            {canvas && <p className="hint">{t(locale, "canvas.assetsHint")}</p>}
          </div>
          <div className="editor-footer">
            <SaveStatusLine locale={locale} save={p.save} onRetry={p.onRetry} />
            <div className="form-actions">
              <button type="button" disabled={busy || p.prevPageId === null} onClick={p.onPrev}>
                ← {t(locale, "pageEditor.prev")}
              </button>
              <button type="button" disabled={busy || p.nextPageId === null} onClick={p.onNext}>
                {t(locale, "pageEditor.next")} →
              </button>
              <button
                type="button"
                className="danger"
                disabled={busy || !p.hasDraft}
                onClick={p.onDiscard}
              >
                {t(locale, "pageEditor.discard")}
              </button>
              <button type="button" className="primary" disabled={busy} onClick={p.onFinish}>
                {t(locale, "pageEditor.finish")}
              </button>
            </div>
          </div>
        </>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------------------------
// Dialogs of the fit gate

/** Leaving with a page that does not fit: fix now (default) / keep as draft / discard. */
export function FitDialog(p: {
  locale: Locale;
  problems: readonly string[];
  onFix: () => void;
  onKeep: () => void;
  onDiscard: () => void;
}) {
  const { locale } = p;
  const w = useWording();
  return (
    <ModalDialog
      id="fit-dialog"
      title={t(locale, "fitDialog.title")}
      onCancel={p.onFix}
      role="alertdialog"
    >
      <p>{t(locale, w("fitDialog.text"))}</p>
      <ul className="name-list">
        {p.problems.map((line, i) => (
          <li key={i}>{line}</li>
        ))}
      </ul>
      <p className="hint">{t(locale, "fitDialog.keepHint")}</p>
      <div className="form-actions">
        <button type="button" className="primary" autoFocus onClick={p.onFix}>
          {t(locale, "fitDialog.fix")}
        </button>
        <button type="button" onClick={p.onKeep}>
          {t(locale, "fitDialog.keep")}
        </button>
        <button type="button" className="danger" onClick={p.onDiscard}>
          {t(locale, "fitDialog.discard")}
        </button>
      </div>
    </ModalDialog>
  );
}

/** "Discard your changes?" – the draft cannot be restored. */
export function DiscardDialog(p: {
  locale: Locale;
  draftOnly: boolean;
  busy: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const { locale } = p;
  const w = useWording();
  return (
    <ModalDialog
      id="discard-dialog"
      title={t(locale, "discardDialog.title")}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <p>{t(locale, w(p.draftOnly ? "discardDialog.textDraftOnly" : "discardDialog.text"))}</p>
      <div className="form-actions">
        <button type="button" autoFocus disabled={p.busy} onClick={p.onCancel}>
          {t(locale, "discardDialog.cancel")}
        </button>
        <button type="button" className="danger" disabled={p.busy} onClick={p.onConfirm}>
          {t(locale, "discardDialog.confirm")}
        </button>
      </div>
    </ModalDialog>
  );
}

/** Leaving with a stale draft: keep mine / discard mine / decide later (keep the draft). */
export function StaleDialog(p: {
  locale: Locale;
  onKeepMine: () => void;
  onDiscardMine: () => void;
  onLater: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  const w = useWording();
  return (
    <ModalDialog
      id="stale-dialog"
      title={t(locale, "stale.title")}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <p>{t(locale, w("stale.text"))}</p>
      <div className="form-actions">
        <button type="button" autoFocus onClick={p.onCancel}>
          {t(locale, "keepMine.cancel")}
        </button>
        <button type="button" onClick={p.onLater}>
          {t(locale, "stale.later")}
        </button>
        <button type="button" onClick={p.onKeepMine}>
          {t(locale, "stale.keepMine")}
        </button>
        <button type="button" className="danger" onClick={p.onDiscardMine}>
          {t(locale, "stale.discardMine")}
        </button>
      </div>
    </ModalDialog>
  );
}

/** "Replace the band's version with your draft?" (finishing a stale draft). */
export function KeepMineDialog(p: {
  locale: Locale;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  const w = useWording();
  return (
    <ModalDialog
      id="keep-mine-dialog"
      title={t(locale, w("keepMine.title"))}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <p>{t(locale, w("keepMine.text"))}</p>
      <div className="form-actions">
        <button type="button" autoFocus disabled={p.busy} onClick={p.onCancel}>
          {t(locale, "keepMine.cancel")}
        </button>
        <button type="button" className="primary" disabled={p.busy} onClick={p.onConfirm}>
          {t(locale, "keepMine.confirm")}
        </button>
      </div>
    </ModalDialog>
  );
}
