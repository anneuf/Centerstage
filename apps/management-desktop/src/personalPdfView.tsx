// Views of members' notes on old PDFs (M3.5b part 2; ADR-0007 amendment 2026-12-09): the list of
// personal content items still showing a PDF that their arrangement's band pages no longer show,
// and the move of ONE item to a new PDF (mapping, before/after, kept views). Each member decides
// for their own content: the texts say so, and there is deliberately no "move all".
// Presentational only: state and backend calls are in personalPdfScreens.tsx.
import { useEffect, useId, useRef } from "react";
import { t, type Locale } from "./i18n.js";
import type { AssetSummary, PersonalMovePreview, PersonalOnReplacedPdf } from "./ipc.js";
import {
  firstPage,
  mappingRows,
  memberText,
  moveSummary,
  pdfChoiceText,
  personalPageText,
  personalWhereText,
} from "./pdfModel.js";
import { PdfPagePreview } from "./pdfPreview.js";
import type { Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

// ---------------------------------------------------------------------------------------------
// The list

export interface PersonalOnOldPdfsViewProps {
  locale: Locale;
  /** `null` while loading. */
  items: PersonalOnReplacedPdf[] | null;
  notice: Notice | null;
  /** Shown right after a band replacement (heading level 1, intro and a "done" button). */
  afterReplace: boolean;
  onMove: (item: PersonalOnReplacedPdf) => void;
  /** After a replacement: back to where it was opened. */
  onDone?: (() => void) | undefined;
}

export function PersonalOnOldPdfsView(p: PersonalOnOldPdfsViewProps) {
  const { locale, items } = p;
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (p.afterReplace) heading.current?.focus();
  }, [p.afterReplace]);
  const title = t(locale, "pdf.personal.title");
  return (
    <section className="pdf-personal-old" aria-labelledby={`${id}-title`}>
      {p.afterReplace ? (
        <h1 id={`${id}-title`} tabIndex={-1} ref={heading}>
          {title}
        </h1>
      ) : (
        <h2 id={`${id}-title`}>{title}</h2>
      )}
      {p.afterReplace && <p className="intro">{t(locale, "pdf.personal.afterReplace")}</p>}
      {items !== null && items.length > 0 && (
        <p className="pdf-member-rule" role="note">
          {t(locale, "pdf.personal.intro")}
        </p>
      )}
      <div role="status" aria-live="polite" className="live-region">
        {p.notice && <NoticeBox notice={p.notice} />}
      </div>
      {items === null && <p>{t(locale, "pdf.assets.loading")}</p>}
      {items !== null && items.length === 0 && <p>{t(locale, "pdf.personal.none")}</p>}
      {items !== null && items.length > 0 && (
        <table className="pdf-table pdf-personal-table">
          <thead>
            <tr>
              <th scope="col">{t(locale, "pdf.personal.colMember")}</th>
              <th scope="col">{t(locale, "pdf.personal.colSong")}</th>
              <th scope="col">{t(locale, "pdf.personal.colArrangement")}</th>
              <th scope="col">{t(locale, "pdf.personal.colPage")}</th>
              <th scope="col">{t(locale, "pdf.personal.colOldPdf")}</th>
              <th scope="col">
                <span className="visually-hidden">{t(locale, "pdf.personal.move")}</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {items.map((item) => {
              const pc = item.personalContent;
              const member = memberText(locale, pc);
              const song = pc.songTitle ?? "";
              return (
                <tr key={`${pc.id}-${item.oldAsset.hash}`}>
                  <th scope="row">{member}</th>
                  <td>{song}</td>
                  <td>{pc.arrangementName ?? ""}</td>
                  <td>{personalPageText(locale, pc)}</td>
                  <td className="pdf-name">{item.oldAsset.originalName}</td>
                  <td>
                    <button
                      type="button"
                      aria-label={t(locale, "pdf.personal.moveLabel", { member, song })}
                      onClick={() => p.onMove(item)}
                    >
                      {t(locale, "pdf.personal.move")}
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {p.afterReplace && p.onDone && (
        <div className="form-actions">
          <button type="button" className="primary" onClick={p.onDone}>
            {t(locale, "pdf.personal.done")}
          </button>
        </div>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------------------------
// Moving one item

export interface PersonalMoveViewProps {
  locale: Locale;
  item: PersonalOnReplacedPdf;
  choices: { asset: AssetSummary; suggested: boolean }[];
  newAsset: string | null;
  overrides: ReadonlyMap<number, number | null>;
  preview: PersonalMovePreview | null;
  loading: boolean;
  busy: boolean;
  notice: Notice | null;
  onNewAsset: (hash: string) => void;
  onMap: (oldPage: number, newPage: number | null) => void;
  onApply: () => void;
  onBack: () => void;
}

export function PersonalMoveView(p: PersonalMoveViewProps) {
  const { locale, item } = p;
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);
  const pc = item.personalContent;
  const member = memberText(locale, pc);
  const chosen = p.choices.find((c) => c.asset.hash === p.newAsset)?.asset ?? null;
  const rows =
    chosen !== null
      ? mappingRows(item.oldAsset.pdfPageCount ?? 0, chosen.pdfPageCount ?? 0, p.overrides)
      : [];
  const preview = p.preview;
  return (
    <section className="pdf-replace pdf-move" aria-labelledby={`${id}-title`}>
      <p>
        <button type="button" className="link-button" disabled={p.busy} onClick={p.onBack}>
          ← {t(locale, "pdf.replace.back")}
        </button>
      </p>
      <h1 id={`${id}-title`} tabIndex={-1} ref={heading}>
        {t(locale, "pdf.move.title", { member })}
      </h1>
      <p className="intro">
        {personalWhereText(locale, pc)} ·{" "}
        {t(locale, "pdf.move.from", {
          file: item.oldAsset.originalName,
        })}
      </p>
      <p className="pdf-member-rule" role="note">
        {t(locale, "pdf.move.warning", { member })}
      </p>
      <div role="status" aria-live="polite" className="live-region">
        {p.notice && <NoticeBox notice={p.notice} />}
      </div>
      <fieldset className="pdf-source">
        <legend>{t(locale, "pdf.replace.newLegend")}</legend>
        {p.choices.length === 0 && <p>{t(locale, "pdf.replace.noOther")}</p>}
        {p.choices.length > 0 && (
          <ul className="pdf-choices">
            {p.choices.map(({ asset, suggested }) => (
              <li key={asset.hash}>
                <label>
                  <input
                    type="radio"
                    name={`${id}-new`}
                    checked={p.newAsset === asset.hash}
                    disabled={p.busy}
                    onChange={() => p.onNewAsset(asset.hash)}
                  />
                  <span className="pdf-name">{asset.originalName}</span>
                  <span className="pdf-facts">
                    {pdfChoiceText(locale, asset)}
                    {suggested && `, ${t(locale, "pdf.move.suggested")}`}
                  </span>
                </label>
              </li>
            ))}
          </ul>
        )}
      </fieldset>
      {chosen !== null && (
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
                      disabled={p.busy}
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
          <h2 id={`${id}-views`}>{t(locale, "pdf.move.viewsTitle", { member })}</h2>
          {preview === null && p.loading && <p>{t(locale, "pdf.replace.loading")}</p>}
          {preview !== null && <MoveViews locale={locale} preview={preview} />}
          {preview !== null && <p className="pdf-summary">{moveSummary(locale, preview)}</p>}
          <div className="form-actions">
            <button
              type="button"
              className="primary"
              disabled={p.busy || p.loading || preview === null || !preview.changes}
              onClick={p.onApply}
            >
              {p.busy ? t(locale, "pdf.move.applying") : t(locale, "pdf.move.apply", { member })}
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

/** The item's PDF views on the old PDF: before/after preview, or "stays on the old PDF". */
function MoveViews(p: { locale: Locale; preview: PersonalMovePreview }) {
  const { locale, preview } = p;
  const oldName = preview.oldAsset.originalName;
  const newName = preview.newAsset.originalName;
  return (
    <ul className="pdf-replace-pages">
      {preview.personalContent.views.map((v, i) => {
        const before = firstPage(v.before);
        const after = firstPage(v.after);
        return (
          <li key={i} className="pdf-replace-page">
            <div className="pdf-before-after">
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
          </li>
        );
      })}
    </ul>
  );
}
