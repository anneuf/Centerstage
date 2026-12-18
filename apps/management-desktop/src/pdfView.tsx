// Views of the band PDFs (M3.5b, ADR-0007): the "Add PDF pages" dialog, the replacement screen
// (new PDF, page mapping, before/after per band page, members' content listed, blocking
// drafts) and the band's PDF list in the settings. Presentational only: state and backend
// calls are in pdfScreens.tsx, pure logic in pdfModel.ts.
import { useEffect, useId, useRef } from "react";
import { t, type Locale } from "./i18n.js";
import type { AssetUse, PdfFit, ReplacementPreview, UnreferencedAssets } from "./ipc.js";
import { ModalDialog } from "./editView.js";
import {
  applyText,
  canApply,
  checkRange,
  fileStateText,
  firstPage,
  mappingRows,
  pageCountText,
  pdfChoiceText,
  personalText,
  previewPages,
  replaceSummary,
  sizeText,
  usesText,
  type RangeForm,
} from "./pdfModel.js";
import { PdfPagePreview } from "./pdfPreview.js";
import type { ImportPosition } from "./textImportModel.js";
import type { Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

// ---------------------------------------------------------------------------------------------
// Add PDF pages

export interface AddPdfForm extends RangeForm {
  /** The chosen PDF (hash); `null` before a choice. */
  asset: string | null;
  fit: PdfFit;
  position: ImportPosition;
}

export interface AddPdfPagesViewProps {
  locale: Locale;
  /** The band's PDFs (`null` while loading). */
  pdfs: AssetUse[] | null;
  form: AddPdfForm;
  /** Library pages of the arrangement (for the position). */
  pageCount: number;
  busy: boolean;
  /** A PDF file is being added (the file dialog is open or the file is checked). */
  addingFile: boolean;
  notice: Notice | null;
  onForm: (form: AddPdfForm) => void;
  onAddFile: () => void;
  onSubmit: () => void;
  onCancel: () => void;
}

export function AddPdfPagesDialogView(p: AddPdfPagesViewProps) {
  const { locale, form } = p;
  const id = useId();
  const chosen = p.pdfs?.find((a) => a.hash === form.asset) ?? null;
  const pageCount = chosen?.pdfPageCount ?? 0;
  const range = chosen === null ? null : checkRange(locale, form, pageCount);
  const ok = range !== null && range.ok;
  const count = ok ? range.count : 0;
  const shown = ok ? previewPages(range.first, range.last) : [];
  const disabled = p.busy || p.addingFile;
  return (
    <ModalDialog id="add-pdf" title={t(locale, "pdf.add.title")} onCancel={p.onCancel}>
      <form
        className="pdf-add"
        onSubmit={(e) => {
          e.preventDefault();
          if (ok && !disabled) p.onSubmit();
        }}
      >
        <p className="pdf-warning" role="note">
          {t(locale, "pdf.add.warning")}
        </p>
        <div role="status" aria-live="polite" className="live-region">
          {p.notice && <NoticeBox notice={p.notice} />}
        </div>
        <fieldset className="pdf-source">
          <legend>{t(locale, "pdf.add.sourceLegend")}</legend>
          {p.pdfs === null && <p>{t(locale, "pdf.assets.loading")}</p>}
          {p.pdfs !== null && p.pdfs.length === 0 && <p>{t(locale, "pdf.add.none")}</p>}
          {p.pdfs !== null && p.pdfs.length > 0 && (
            <ul className="pdf-choices">
              {p.pdfs.map((a) => (
                <li key={a.hash}>
                  <label>
                    <input
                      type="radio"
                      name={`${id}-pdf`}
                      checked={form.asset === a.hash}
                      disabled={disabled}
                      onChange={() =>
                        p.onForm({
                          ...form,
                          asset: a.hash,
                          first: "1",
                          last: String(a.pdfPageCount ?? 1),
                        })
                      }
                    />
                    <span className="pdf-name">{a.originalName}</span>
                    <span className="pdf-facts">{pdfChoiceText(locale, a)}</span>
                  </label>
                </li>
              ))}
            </ul>
          )}
          <button type="button" disabled={disabled} onClick={p.onAddFile}>
            {p.addingFile ? t(locale, "pdf.add.adding") : t(locale, "pdf.add.newFile")}
          </button>
        </fieldset>
        {chosen !== null && (
          <>
            <fieldset className="pdf-range">
              <legend>{pageCountText(locale, pageCount)}</legend>
              <div className="pdf-range-fields">
                <div className={`form-field${ok ? "" : " invalid"}`}>
                  <label htmlFor={`${id}-first`}>{t(locale, "pdf.add.from")}</label>
                  <input
                    id={`${id}-first`}
                    type="text"
                    inputMode="numeric"
                    autoComplete="off"
                    value={form.first}
                    disabled={disabled}
                    aria-invalid={ok ? undefined : true}
                    aria-describedby={`${id}-range`}
                    onChange={(e) => p.onForm({ ...form, first: e.target.value })}
                  />
                </div>
                <div className={`form-field${ok ? "" : " invalid"}`}>
                  <label htmlFor={`${id}-last`}>{t(locale, "pdf.add.to")}</label>
                  <input
                    id={`${id}-last`}
                    type="text"
                    inputMode="numeric"
                    autoComplete="off"
                    value={form.last}
                    disabled={disabled}
                    aria-invalid={ok ? undefined : true}
                    aria-describedby={`${id}-range`}
                    onChange={(e) => p.onForm({ ...form, last: e.target.value })}
                  />
                </div>
              </div>
              {range !== null && !range.ok ? (
                <ul id={`${id}-range`} className="field-errors">
                  <li>{range.message}</li>
                </ul>
              ) : (
                <span id={`${id}-range`} className="field-hint">
                  {t(locale, "pdf.add.rangeHint")}
                </span>
              )}
            </fieldset>
            <fieldset className="pdf-fit">
              <legend>{t(locale, "pdf.add.fitLegend")}</legend>
              {(["page", "width"] as const).map((fit) => (
                <label key={fit}>
                  <input
                    type="radio"
                    name={`${id}-fit`}
                    checked={form.fit === fit}
                    disabled={disabled}
                    onChange={() => p.onForm({ ...form, fit })}
                  />
                  {t(locale, fit === "page" ? "pdf.add.fitPage" : "pdf.add.fitWidth")}
                </label>
              ))}
            </fieldset>
            <PositionChooser
              locale={locale}
              count={p.pageCount}
              position={form.position}
              disabled={disabled}
              onPosition={(position) => p.onForm({ ...form, position })}
            />
            {shown.length > 0 && (
              <section className="pdf-range-preview" aria-labelledby={`${id}-preview`}>
                <h3 id={`${id}-preview`}>{t(locale, "pdf.add.previewTitle")}</h3>
                <ul className="pdf-previews">
                  {shown.map((page) => (
                    <li key={page}>
                      <PdfPagePreview
                        locale={locale}
                        asset={chosen.hash}
                        page={page}
                        fit={form.fit}
                        width={200}
                        label={t(locale, "pdf.previewLabel", { page, file: chosen.originalName })}
                      />
                      <span className="pdf-preview-caption">
                        {t(locale, "pdf.page", { n: page })}
                      </span>
                    </li>
                  ))}
                </ul>
                {count > shown.length && (
                  <p className="hint">
                    {t(locale, "pdf.add.previewMore", { n: count - shown.length })}
                  </p>
                )}
              </section>
            )}
          </>
        )}
        <div className="form-actions">
          <button type="submit" className="primary" disabled={!ok || disabled}>
            {p.busy
              ? t(locale, "pdf.add.adding")
              : count === 1
                ? t(locale, "pdf.add.submitOne")
                : t(locale, "pdf.add.submit", { n: count })}
          </button>
          <button type="button" disabled={p.busy} onClick={p.onCancel}>
            {t(locale, "pdf.add.cancel")}
          </button>
        </div>
      </form>
    </ModalDialog>
  );
}

/** Where new pages go: after the last page, or before/after a chosen page. */
function PositionChooser(p: {
  locale: Locale;
  count: number;
  position: ImportPosition;
  disabled: boolean;
  onPosition: (position: ImportPosition) => void;
}) {
  const { locale, count } = p;
  const id = useId();
  const after = p.position === "end" ? count : p.position;
  return (
    <fieldset className="ti-position">
      <legend>{t(locale, "textImport.positionLegend")}</legend>
      <label>
        <input
          type="radio"
          name={`${id}-where`}
          checked={p.position === "end" || count === 0}
          disabled={p.disabled}
          onChange={() => p.onPosition("end")}
        />
        {t(locale, "textImport.positionEnd")}
      </label>
      {count > 0 && (
        <label className="ti-position-after">
          <input
            type="radio"
            name={`${id}-where`}
            checked={p.position !== "end"}
            disabled={p.disabled}
            onChange={() => p.onPosition(Math.min(after, count - 1))}
          />
          <span id={`${id}-after`}>{t(locale, "textImport.positionAfter")}</span>
          <select
            aria-labelledby={`${id}-after`}
            value={p.position === "end" ? count - 1 : Math.min(p.position, count - 1)}
            disabled={p.disabled || p.position === "end"}
            onChange={(e) => p.onPosition(Number(e.currentTarget.value))}
          >
            {Array.from({ length: count }, (_, i) => (
              <option key={i} value={i}>
                {i === 0
                  ? t(locale, "textImport.positionStart")
                  : t(locale, "textImport.positionAfterPage", { n: i })}
              </option>
            ))}
          </select>
        </label>
      )}
    </fieldset>
  );
}

// ---------------------------------------------------------------------------------------------
// Replace a PDF

export interface ReplacePdfViewProps {
  locale: Locale;
  /** The PDF being replaced (`null` while loading). */
  old: AssetUse | null;
  /** The band's other PDFs (candidates for the new version). */
  others: AssetUse[];
  newAsset: string | null;
  /** The arrangement the replacement can be limited to (`null`: the whole band). */
  arrangementName: string | null;
  scoped: boolean;
  overrides: ReadonlyMap<number, number | null>;
  preview: ReplacementPreview | null;
  /** The preview is being computed. */
  loading: boolean;
  busy: boolean;
  addingFile: boolean;
  notice: Notice | null;
  onNewAsset: (hash: string) => void;
  onAddFile: () => void;
  onScoped: (scoped: boolean) => void;
  onMap: (oldPage: number, newPage: number | null) => void;
  onApply: () => void;
  onBack: () => void;
}

export function ReplacePdfView(p: ReplacePdfViewProps) {
  const { locale, old } = p;
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);
  const chosen = p.others.find((a) => a.hash === p.newAsset) ?? null;
  const oldName = old?.originalName ?? "";
  const rows =
    old !== null && chosen !== null
      ? mappingRows(old.pdfPageCount ?? 0, chosen.pdfPageCount ?? 0, p.overrides)
      : [];
  const disabled = p.busy || p.addingFile;
  const preview = p.preview;
  return (
    <section className="pdf-replace" aria-labelledby={`${id}-title`}>
      <p>
        <button type="button" className="link-button" disabled={p.busy} onClick={p.onBack}>
          ← {t(locale, "pdf.replace.back")}
        </button>
      </p>
      <h1 id={`${id}-title`} tabIndex={-1} ref={heading}>
        {t(locale, "pdf.replace.title", { file: oldName })}
      </h1>
      <p className="intro">{t(locale, "pdf.replace.intro")}</p>
      <div role="status" aria-live="polite" className="live-region">
        {p.notice && <NoticeBox notice={p.notice} />}
      </div>
      <fieldset className="pdf-source">
        <legend>{t(locale, "pdf.replace.newLegend")}</legend>
        {p.others.length === 0 && <p>{t(locale, "pdf.replace.noOther")}</p>}
        {p.others.length > 0 && (
          <ul className="pdf-choices">
            {p.others.map((a) => (
              <li key={a.hash}>
                <label>
                  <input
                    type="radio"
                    name={`${id}-new`}
                    checked={p.newAsset === a.hash}
                    disabled={disabled}
                    onChange={() => p.onNewAsset(a.hash)}
                  />
                  <span className="pdf-name">{a.originalName}</span>
                  <span className="pdf-facts">{pdfChoiceText(locale, a)}</span>
                </label>
              </li>
            ))}
          </ul>
        )}
        <button type="button" disabled={disabled} onClick={p.onAddFile}>
          {p.addingFile ? t(locale, "pdf.add.adding") : t(locale, "pdf.add.newFile")}
        </button>
        <p className="pdf-warning" role="note">
          {t(locale, "pdf.add.warning")}
        </p>
      </fieldset>
      {p.arrangementName !== null && (
        <label className="pdf-scope">
          <input
            type="checkbox"
            checked={p.scoped}
            disabled={disabled}
            onChange={(e) => p.onScoped(e.target.checked)}
          />
          {t(locale, "pdf.replace.scope", { arrangement: p.arrangementName })}
        </label>
      )}
      {old !== null && chosen !== null && (
        <>
          <h2 id={`${id}-mapping`}>{t(locale, "pdf.replace.mappingTitle")}</h2>
          <table className="pdf-mapping" aria-labelledby={`${id}-mapping`}>
            <thead>
              <tr>
                <th scope="col">{t(locale, "pdf.replace.colOld")}</th>
                <th scope="col">{t(locale, "pdf.replace.colNew")}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={r.oldPage} className={r.newPage === null ? "pdf-map-none" : undefined}>
                  <th scope="row">{t(locale, "pdf.page", { n: r.oldPage })}</th>
                  <td>
                    <select
                      aria-label={t(locale, "pdf.replace.newPageLabel", { n: r.oldPage })}
                      value={r.newPage === null ? "" : String(r.newPage)}
                      disabled={disabled}
                      onChange={(e) =>
                        p.onMap(r.oldPage, e.target.value === "" ? null : Number(e.target.value))
                      }
                    >
                      {Array.from({ length: chosen.pdfPageCount ?? 0 }, (_, i) => (
                        <option key={i + 1} value={String(i + 1)}>
                          {t(locale, "pdf.page", { n: i + 1 })}
                        </option>
                      ))}
                      <option value="">{t(locale, "pdf.replace.none")}</option>
                    </select>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          <h2 id={`${id}-pages`}>{t(locale, "pdf.replace.pagesTitle")}</h2>
          {preview === null && p.loading && <p>{t(locale, "pdf.replace.loading")}</p>}
          {preview !== null && (
            <ReplacementPages locale={locale} preview={preview} labelledBy={`${id}-pages`} />
          )}
          {preview !== null && preview.personalContents.length > 0 && (
            <section className="pdf-personal" aria-labelledby={`${id}-personal`}>
              <h2 id={`${id}-personal`}>{t(locale, "pdf.replace.personalTitle")}</h2>
              <p className="hint">{t(locale, "pdf.replace.personalHint")}</p>
              <ul>
                {preview.personalContents.map((pc) => (
                  <li key={pc.id}>{personalText(locale, pc)}</li>
                ))}
              </ul>
            </section>
          )}
          {preview !== null && preview.blockingDrafts.length > 0 && (
            <section className="pdf-drafts notice notice-error" aria-labelledby={`${id}-drafts`}>
              <h2 id={`${id}-drafts`}>{t(locale, "pdf.replace.draftsTitle")}</h2>
              <ul>
                {preview.blockingDrafts.map((d) => (
                  <li key={d.pageId}>
                    {t(locale, "pdf.replace.draftItem", {
                      arrangement: d.arrangementName ?? "",
                      page: d.pageNumber ?? "–",
                    })}
                  </li>
                ))}
              </ul>
            </section>
          )}
          {preview !== null && (
            <p className="pdf-summary">
              {preview.changedPages === 0 && preview.pages.length > 0
                ? t(locale, "pdf.replace.nothing")
                : replaceSummary(locale, preview)}
            </p>
          )}
          <div className="form-actions">
            <button
              type="button"
              className="primary"
              disabled={disabled || p.loading || !canApply(preview)}
              onClick={p.onApply}
            >
              {p.busy
                ? t(locale, "pdf.replace.applying")
                : applyText(locale, preview?.changedPages ?? 0)}
            </button>
            <button type="button" disabled={p.busy} onClick={p.onBack}>
              {t(locale, "pdf.add.cancel")}
            </button>
          </div>
        </>
      )}
    </section>
  );
}

/** Every band page showing the old PDF, with a before/after preview per PDF view. */
function ReplacementPages(p: { locale: Locale; preview: ReplacementPreview; labelledBy: string }) {
  const { locale, preview } = p;
  if (preview.pages.length === 0) return <p>{t(locale, "pdf.replace.noPages")}</p>;
  const oldName = preview.oldAsset.originalName;
  const newName = preview.newAsset.originalName;
  return (
    <ul className="pdf-replace-pages" aria-labelledby={p.labelledBy}>
      {preview.pages.map((page) => (
        <li key={page.pageId} className="pdf-replace-page">
          <h3>
            {t(locale, "pdf.replace.pageWhat", {
              song: page.songTitle,
              arrangement: page.arrangementName,
              page: page.pageNumber,
            })}
          </h3>
          {page.hasDraft && page.changes && (
            <p className="mark mark-draftDoesNotFit">{t(locale, "pdf.replace.hasDraft")}</p>
          )}
          {page.views.map((v, i) => {
            const before = firstPage(v.before);
            const after = firstPage(v.after);
            return (
              <div key={i} className="pdf-before-after">
                <figure>
                  <figcaption>
                    {t(locale, "pdf.replace.before")}:{" "}
                    {t(locale, "pdf.page", { n: v.before.join(", ") })}
                  </figcaption>
                  {before !== null && (
                    <PdfPagePreview
                      locale={locale}
                      asset={preview.oldAsset.hash}
                      page={before}
                      fit="page"
                      width={180}
                      label={t(locale, "pdf.previewLabel", { page: before, file: oldName })}
                    />
                  )}
                </figure>
                <span className="pdf-arrow" aria-hidden="true">
                  →
                </span>
                <figure>
                  {v.after === null || after === null ? (
                    <>
                      <figcaption>{t(locale, "pdf.replace.after")}</figcaption>
                      <p className="mark mark-stale">{t(locale, "pdf.replace.stays")}</p>
                    </>
                  ) : (
                    <>
                      <figcaption>
                        {t(locale, "pdf.replace.after")}:{" "}
                        {t(locale, "pdf.page", { n: v.after.join(", ") })}
                      </figcaption>
                      <PdfPagePreview
                        locale={locale}
                        asset={preview.newAsset.hash}
                        page={after}
                        fit="page"
                        width={180}
                        label={t(locale, "pdf.previewLabel", { page: after, file: newName })}
                      />
                    </>
                  )}
                </figure>
              </div>
            );
          })}
        </li>
      ))}
    </ul>
  );
}

// ---------------------------------------------------------------------------------------------
// The band's PDFs (settings)

export interface PdfAssetsViewProps {
  locale: Locale;
  /** The band's PDFs (`null` while loading). */
  pdfs: AssetUse[] | null;
  unused: UnreferencedAssets | null;
  notice: Notice | null;
  busy: boolean;
  onReplace: (hash: string) => void;
}

export function PdfAssetsView(p: PdfAssetsViewProps) {
  const { locale } = p;
  const id = useId();
  const unusedPdfs = (p.unused?.assets ?? []).filter((a) => a.mime === "application/pdf");
  return (
    <section className="pdf-assets" aria-labelledby={`${id}-title`}>
      <h2 id={`${id}-title`}>{t(locale, "pdf.assets.title")}</h2>
      <p className="hint">{t(locale, "pdf.assets.intro")}</p>
      {p.notice && <NoticeBox notice={p.notice} />}
      {p.pdfs === null && <p>{t(locale, "pdf.assets.loading")}</p>}
      {p.pdfs !== null && p.pdfs.length === 0 && <p>{t(locale, "pdf.assets.empty")}</p>}
      {p.pdfs !== null && p.pdfs.length > 0 && (
        <table className="pdf-table">
          <thead>
            <tr>
              <th scope="col">{t(locale, "pdf.assets.colFile")}</th>
              <th scope="col">{t(locale, "pdf.assets.colPages")}</th>
              <th scope="col">{t(locale, "pdf.assets.colSize")}</th>
              <th scope="col">{t(locale, "pdf.assets.colUses")}</th>
              <th scope="col">
                <span className="visually-hidden">{t(locale, "pdf.assets.replace")}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {p.pdfs.map((a) => {
              const state = fileStateText(locale, a);
              return (
                <tr key={a.hash}>
                  <th scope="row" className="pdf-name">
                    {a.originalName}
                    {state && <span className="mark mark-stale">{state}</span>}
                  </th>
                  <td>{a.pdfPageCount ?? "–"}</td>
                  <td>{sizeText(locale, a.sizeBytes)}</td>
                  <td>{usesText(locale, a)}</td>
                  <td>
                    <button
                      type="button"
                      disabled={p.busy}
                      aria-label={t(locale, "pdf.assets.replaceLabel", { file: a.originalName })}
                      onClick={() => p.onReplace(a.hash)}
                    >
                      {t(locale, "pdf.assets.replace")}
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {p.unused !== null && (
        <section aria-labelledby={`${id}-unused`}>
          <h3 id={`${id}-unused`}>{t(locale, "pdf.assets.unusedTitle")}</h3>
          <p className="hint">{t(locale, "pdf.assets.unusedHint")}</p>
          {unusedPdfs.length === 0 && <p>{t(locale, "pdf.assets.unusedNone")}</p>}
          {unusedPdfs.length > 0 && (
            <ul className="pdf-unused">
              {unusedPdfs.map((a) => (
                <li key={a.hash}>
                  <span className="pdf-name">{a.originalName}</span>{" "}
                  <span className="pdf-facts">
                    {pdfChoiceText(locale, a)}
                    {a.historyEntries > 0 && `, ${t(locale, "pdf.assets.inHistory")}`}
                  </span>
                </li>
              ))}
            </ul>
          )}
          {p.unused.orphanFiles.length > 0 && (
            <p className="hint">
              {t(locale, "pdf.assets.orphans", { n: p.unused.orphanFiles.length })}
            </p>
          )}
        </section>
      )}
    </section>
  );
}
