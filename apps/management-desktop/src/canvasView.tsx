// Views of the canvas page pickers (M3.6c): the "Add a PDF view" dialog of the canvas toolbar
// (one of the band's PDFs or a new PDF file, the page, a stage-scale preview of that page –
// the view is placed like that: whole page, centred, full height). Presentational only: state and backend calls in canvasScreens.tsx, pure logic in
// canvasModel.ts / pdfModel.ts.
import { useId } from "react";
import { t, type Locale } from "./i18n.js";
import type { AssetUse } from "./ipc.js";
import { ModalDialog } from "./editView.js";
import { parsePdfPage } from "./canvasModel.js";
import { pdfChoiceText } from "./pdfModel.js";
import { PdfPagePreview } from "./pdfPreview.js";
import type { Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

export interface AddPdfViewForm {
  /** The chosen PDF (hash); `null` before a choice. */
  asset: string | null;
  /** The typed page number. */
  page: string;
}

export interface AddPdfViewDialogViewProps {
  locale: Locale;
  /** The band's PDFs (`null` while loading). */
  pdfs: AssetUse[] | null;
  form: AddPdfViewForm;
  /** A PDF file is being added, or the view is being placed. */
  busy: boolean;
  addingFile: boolean;
  notice: Notice | null;
  onForm: (form: AddPdfViewForm) => void;
  onAddFile: () => void;
  onSubmit: () => void;
  onCancel: () => void;
}

export function AddPdfViewDialogView(p: AddPdfViewDialogViewProps) {
  const { locale, form } = p;
  const id = useId();
  const chosen = p.pdfs?.find((a) => a.hash === form.asset) ?? null;
  const count = chosen?.pdfPageCount ?? 0;
  const page = chosen === null ? null : parsePdfPage(form.page, count);
  const ok = page !== null;
  const disabled = p.busy || p.addingFile;
  return (
    <ModalDialog id="add-pdf-view" title={t(locale, "canvas.pdf.title")} onCancel={p.onCancel}>
      <form
        className="pdf-add pdf-view-add"
        onSubmit={(e) => {
          e.preventDefault();
          if (ok && !disabled) p.onSubmit();
        }}
      >
        <p>{t(locale, "canvas.pdf.intro")}</p>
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
                      onChange={() => p.onForm({ ...form, asset: a.hash, page: "1" })}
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
            <div className={`form-field pdf-view-page${ok ? "" : " invalid"}`}>
              <label htmlFor={`${id}-page`}>{t(locale, "canvas.pdf.page")}</label>
              <input
                id={`${id}-page`}
                type="text"
                inputMode="numeric"
                autoComplete="off"
                value={form.page}
                disabled={disabled}
                aria-invalid={ok ? undefined : true}
                aria-describedby={`${id}-page-hint`}
                onChange={(e) => p.onForm({ ...form, page: e.target.value })}
              />
              {ok ? (
                <span id={`${id}-page-hint`} className="field-hint">
                  {t(locale, "canvas.pdf.pageHint", { pages: count })}
                </span>
              ) : (
                <ul id={`${id}-page-hint`} className="field-errors">
                  <li>{t(locale, "canvas.pdf.pageError", { pages: count })}</li>
                </ul>
              )}
            </div>
            {page !== null && (
              <section className="pdf-range-preview" aria-labelledby={`${id}-preview`}>
                <h3 id={`${id}-preview`}>{t(locale, "pdf.add.previewTitle")}</h3>
                <ul className="pdf-previews">
                  <li>
                    <PdfPagePreview
                      locale={locale}
                      asset={chosen.hash}
                      page={page}
                      fit="page"
                      width={200}
                      label={t(locale, "pdf.previewLabel", { page, file: chosen.originalName })}
                    />
                    <span className="pdf-preview-caption">
                      {t(locale, "pdf.page", { n: page })}
                    </span>
                  </li>
                </ul>
              </section>
            )}
          </>
        )}
        <div className="form-actions">
          <button type="submit" className="primary" disabled={!ok || disabled}>
            {t(locale, "canvas.pdf.submit")}
          </button>
          <button type="button" disabled={p.busy} onClick={p.onCancel}>
            {t(locale, "pdf.add.cancel")}
          </button>
        </div>
      </form>
    </ModalDialog>
  );
}
