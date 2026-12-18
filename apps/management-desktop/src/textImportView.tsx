// The text / ChordPro import screen (M3.3d, ADR-0013): the proposed pages as small stage
// previews with their fit marks and problems, page break controls between them (one text line
// earlier/later, remove, snap to a block start) and a "break before line" picker per page, the
// format override, encoding, notes, metadata suggestions, the position and the summary.
// Presentational (no IPC): state and actions come from textImportScreen.tsx (logic in
// textImportModel.ts). Rendered by the tests with renderToStaticMarkup.
import { useEffect, useId, useRef, useState } from "react";
import type { Voice } from "@cs/contracts";
import { ScaledCanvas, StagePage } from "@cs/renderer";
import { t, type Locale } from "./i18n.js";
import type {
  KeyNotation,
  MetadataSuggestion,
  ProposedPage,
  SongDetail,
  TextFormat,
  TextProposal,
} from "./ipc.js";
import { ModalDialog } from "./editView.js";
import { problemText } from "./pageModel.js";
import {
  addedBreak,
  alreadyApplied,
  breakCandidates,
  currentValue,
  encodingName,
  fieldName,
  formatName,
  importCounts,
  lineExcerpt,
  movedBreak,
  noteText,
  proposedDoc,
  snapHint,
  snappedBreak,
  sourceLine,
  suggestionText,
  textLineAt,
  summaryText,
  type ImportPosition,
} from "./textImportModel.js";
import type { Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

/** Stage design canvas of a new page (cs-app's import defaults). */
const DESIGN = { width: 1500, height: 1080 };
/** Preview size: one fifth of the stage. */
const PREVIEW = { width: 300, height: 216 };

export const TEXT_FORMATS: readonly TextFormat[] = ["auto", "text", "chordpro"];

/** State of one metadata suggestion's "apply". */
export type ApplyState =
  | { status: "idle" }
  | { status: "saving" }
  | { status: "applied" }
  | { status: "failed"; message: string };

export interface TextImportViewProps {
  locale: Locale;
  proposal: TextProposal;
  /** The format the user chose (`auto` unless overridden). */
  choice: TextFormat;
  breaks: readonly number[];
  pages: readonly ProposedPage[];
  /** A request is running (repaginate, format, apply, import): controls are disabled. */
  busy: boolean;
  notice: Notice | null;
  palette: readonly Voice[];
  /** Library pages of the arrangement (`null` while loading). */
  pageCount: number | null;
  arrangementName: string;
  position: ImportPosition;
  song: SongDetail | null;
  applied: readonly ApplyState[];
  /** The key notation in effect (ADR-0018): keys are shown in it. */
  keyNotation: KeyNotation;
  onBack: () => void;
  onFormat: (f: TextFormat) => void;
  onBreaks: (breaks: number[]) => void;
  onPosition: (p: ImportPosition) => void;
  onApply: (index: number) => void;
  onImport: () => void;
}

export function TextImportView(p: TextImportViewProps) {
  const { locale, proposal } = p;
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);
  const counts = importCounts(p.pages);
  return (
    <section className="text-import" aria-labelledby="text-import-title">
      <p>
        <button type="button" className="link-button" onClick={p.onBack}>
          ← {t(locale, "textImport.back")}
        </button>
      </p>
      <h1 id="text-import-title" tabIndex={-1} ref={heading}>
        {t(locale, "textImport.title", { file: proposal.fileName })}
      </h1>
      <p className="subtitle">
        {t(locale, "textImport.subtitle", { arrangement: p.arrangementName })}
      </p>
      <p className="intro">{t(locale, "textImport.intro")}</p>
      <div role="status" aria-live="polite" className="live-region">
        {p.notice && <NoticeBox notice={p.notice} />}
      </div>

      <div className="ti-facts">
        <label className="ti-format">
          <span>{t(locale, "textImport.formatLabel")}</span>
          <select
            value={p.choice}
            disabled={p.busy}
            onChange={(e) => p.onFormat(e.currentTarget.value as TextFormat)}
          >
            {TEXT_FORMATS.map((f) => (
              <option key={f} value={f}>
                {f === "auto"
                  ? t(locale, "textImport.format.autoAs", {
                      format: formatName(locale, proposal.format),
                    })
                  : formatName(locale, f)}
              </option>
            ))}
          </select>
        </label>
        <p className="ti-encoding">
          {t(locale, "textImport.encoding", { encoding: encodingName(locale, proposal.encoding) })}
        </p>
      </div>
      <p className="hint">{t(locale, "textImport.formatHint")}</p>

      <h2>{t(locale, "textImport.pagesTitle")}</h2>
      <p className="hint">{t(locale, "textImport.breaksHint")}</p>
      <ol className="ti-pages" aria-label={t(locale, "textImport.pagesLabel")}>
        {p.pages.map((page, i) => (
          <ProposedPageItem key={`${i}-${page.firstLine}`} {...p} page={page} index={i} />
        ))}
      </ol>

      {proposal.notes.length > 0 && (
        <section className="ti-notes" aria-labelledby="ti-notes-title">
          <h2 id="ti-notes-title">{t(locale, "textImport.notesTitle")}</h2>
          <p className="hint">{t(locale, "textImport.notesHint")}</p>
          <ul>
            {proposal.notes.map((n, i) => (
              <li key={i}>{noteText(locale, n)}</li>
            ))}
          </ul>
        </section>
      )}

      {proposal.metadataSuggestions.length > 0 && (
        <MetadataSection {...p} suggestions={proposal.metadataSuggestions} />
      )}

      <section className="ti-finish" aria-labelledby="ti-finish-title">
        <h2 id="ti-finish-title">{t(locale, "textImport.finishTitle")}</h2>
        <PositionChooser {...p} />
        <p className="ti-summary">{summaryText(locale, counts)}</p>
        {counts.drafts > 0 && <p className="hint">{t(locale, "textImport.draftsHint")}</p>}
        <div className="dialog-actions">
          <button
            type="button"
            className="primary"
            disabled={p.busy || p.pageCount === null}
            onClick={p.onImport}
          >
            {t(locale, "textImport.import")}
          </button>
          <button type="button" disabled={p.busy} onClick={p.onBack}>
            {t(locale, "textImport.cancel")}
          </button>
        </div>
      </section>
    </section>
  );
}

function ProposedPageItem(
  p: TextImportViewProps & {
    page: ProposedPage;
    index: number;
  },
) {
  const { locale, page, index, proposal } = p;
  const lines = proposal.lines;
  const doc = proposedDoc(page);
  const n = index + 1;
  const from = sourceLine(proposal.sourceLines, page.firstLine);
  const to = sourceLine(proposal.sourceLines, Math.max(page.firstLine, page.endLine - 1));
  const start = index === 0 ? 0 : (p.breaks[index - 1] ?? 0);
  const end = p.breaks[index] ?? lines.length;
  return (
    <li className={`ti-page${page.fits ? "" : " ti-unfit"}`}>
      {index > 0 && <BreakControls {...p} k={index - 1} />}
      <div className="ti-page-body">
        <div className="ti-preview">
          <ScaledCanvas width={DESIGN.width} height={DESIGN.height} viewport={PREVIEW}>
            <StagePage document={doc} design={DESIGN} voices={p.palette} locale={locale} />
          </ScaledCanvas>
        </div>
        <div className="ti-info">
          <h3>
            {from === to
              ? t(locale, "textImport.pageTitleOne", { n, from })
              : t(locale, "textImport.pageTitle", { n, from, to })}
          </h3>
          <ul className="page-marks">
            {page.fits ? (
              <li className="mark mark-fits">
                <span className="mark-text">{t(locale, "pages.mark.fits")}</span>
              </li>
            ) : (
              <li className="mark mark-doesNotFit">
                <span className="mark-text">{t(locale, "pages.mark.doesNotFit")}</span>
                <span className="mark-hint">{t(locale, "textImport.becomesDraft")}</span>
              </li>
            )}
          </ul>
          {page.problems.length > 0 && (
            <ul className="ti-problems">
              {page.problems.map((pr, j) => (
                <li key={j}>{problemText(locale, doc, pr)}</li>
              ))}
            </ul>
          )}
          {page.missingGlyphs.length > 0 && (
            <p className="hint">
              {t(locale, "textImport.missingGlyphs", { chars: page.missingGlyphs.join(" ") })}
            </p>
          )}
          <AddBreak {...p} candidates={breakCandidates(lines, p.breaks, start, end)} n={n} />
        </div>
      </div>
    </li>
  );
}

/** The controls of break `k` (between page `k + 1` and page `k + 2`). */
function BreakControls(p: TextImportViewProps & { k: number }) {
  const { locale, proposal, k } = p;
  const lines = proposal.lines;
  const b = p.breaks[k] ?? 0;
  const line = sourceLine(proposal.sourceLines, textLineAt(lines, b));
  const label = t(locale, "textImport.breakLabel", { n: k + 2 });
  const up = movedBreak(lines, p.breaks, k, -1);
  const down = movedBreak(lines, p.breaks, k, 1);
  const hint = snapHint(lines, p.breaks, proposal.blockStarts, proposal.requestedBreaks, k);
  const snap = (target: number) => {
    const next = snappedBreak(lines, p.breaks, k, target);
    if (next !== null) p.onBreaks(next);
  };
  return (
    <div className="ti-break" role="group" aria-label={label}>
      <span className="ti-break-text">{t(locale, "textImport.breakAt", { line })}</span>
      <button
        type="button"
        disabled={p.busy || up === null}
        aria-label={t(locale, "textImport.breakUpLabel", { n: k + 2 })}
        onClick={() => up && p.onBreaks(up)}
      >
        ↑ {t(locale, "textImport.breakUp")}
      </button>
      <button
        type="button"
        disabled={p.busy || down === null}
        aria-label={t(locale, "textImport.breakDownLabel", { n: k + 2 })}
        onClick={() => down && p.onBreaks(down)}
      >
        ↓ {t(locale, "textImport.breakDown")}
      </button>
      <button
        type="button"
        disabled={p.busy}
        aria-label={t(locale, "textImport.breakRemoveLabel", { n: k + 2 })}
        onClick={() => p.onBreaks(p.breaks.filter((_, j) => j !== k))}
      >
        {t(locale, "textImport.breakRemove")}
      </button>
      {hint !== null && !hint.atBoundary && (
        <span className="ti-snap">
          <span className="hint">{t(locale, "textImport.snapHint")}</span>
          {hint.earlier !== null && <SnapButton {...p} target={hint.earlier} onSnap={snap} k={k} />}
          {hint.later !== null && <SnapButton {...p} target={hint.later} onSnap={snap} k={k} />}
        </span>
      )}
    </div>
  );
}

function SnapButton(
  p: TextImportViewProps & { target: number; k: number; onSnap: (line: number) => void },
) {
  const line = sourceLine(p.proposal.sourceLines, p.target);
  return (
    <button
      type="button"
      disabled={p.busy}
      aria-label={t(p.locale, "textImport.snapLabel", { n: p.k + 2, line })}
      onClick={() => p.onSnap(p.target)}
    >
      {t(p.locale, "textImport.snap", { line })}
    </button>
  );
}

/** "New page break before line …" for one page. */
function AddBreak(p: TextImportViewProps & { candidates: readonly number[]; n: number }) {
  const { locale, proposal, candidates } = p;
  const id = useId();
  const [choice, setChoice] = useState<number | null>(null);
  if (candidates.length === 0) return null;
  const selected = choice !== null && candidates.includes(choice) ? choice : candidates[0];
  return (
    <div className="ti-add-break">
      <label htmlFor={id}>{t(locale, "textImport.addBreakLabel", { n: p.n })}</label>
      <select
        id={id}
        value={selected}
        disabled={p.busy}
        onChange={(e) => setChoice(Number(e.currentTarget.value))}
      >
        {candidates.map((c) => (
          <option key={c} value={c}>
            {t(locale, "textImport.lineOption", {
              line: sourceLine(proposal.sourceLines, c),
              text: lineExcerpt(proposal.lines[c]),
            })}
          </option>
        ))}
      </select>
      <button
        type="button"
        disabled={p.busy || selected === undefined}
        onClick={() => {
          const next =
            selected === undefined ? null : addedBreak(proposal.lines, p.breaks, selected);
          if (next !== null) p.onBreaks(next);
        }}
      >
        {t(locale, "textImport.addBreak")}
      </button>
    </div>
  );
}

function MetadataSection(p: TextImportViewProps & { suggestions: readonly MetadataSuggestion[] }) {
  const { locale, song } = p;
  return (
    <section className="ti-meta" aria-labelledby="ti-meta-title">
      <h2 id="ti-meta-title">{t(locale, "textImport.metaTitle")}</h2>
      <p className="hint">{t(locale, "textImport.metaHint")}</p>
      <ul>
        {p.suggestions.map((s, i) => {
          const state = p.applied[i] ?? { status: "idle" };
          const name = fieldName(locale, s.field);
          const current = song === null ? null : currentValue(song, s.field, p.keyNotation);
          const shown = suggestionText(s, p.keyNotation);
          const same = song !== null && alreadyApplied(song, s);
          return (
            <li key={i} className="ti-meta-item">
              <span className="ti-meta-field">{name}</span>
              <span className="ti-meta-value">{shown}</span>
              {s.field === "subtitle" ? (
                <span className="hint">{t(locale, "textImport.metaNoField")}</span>
              ) : (
                <>
                  <span className="hint">
                    {current === null || current === ""
                      ? t(locale, "textImport.metaNone")
                      : t(locale, "textImport.metaCurrent", { value: current })}
                  </span>
                  {state.status === "applied" || same ? (
                    <span className="mark mark-fits">
                      <span className="mark-text">{t(locale, "textImport.metaApplied")}</span>
                    </span>
                  ) : (
                    <button
                      type="button"
                      disabled={p.busy || song === null || state.status === "saving"}
                      aria-label={t(locale, "textImport.metaApplyLabel", {
                        field: name,
                        value: shown,
                      })}
                      onClick={() => p.onApply(i)}
                    >
                      {t(locale, "textImport.metaApply")}
                    </button>
                  )}
                  {state.status === "failed" && (
                    <span className="field-error">{state.message}</span>
                  )}
                </>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function PositionChooser(p: TextImportViewProps) {
  const { locale } = p;
  const count = p.pageCount ?? 0;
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
          disabled={p.busy}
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
            disabled={p.busy}
            onChange={() => p.onPosition(Math.min(after, count - 1))}
          />
          <span id={`${id}-after`}>{t(locale, "textImport.positionAfter")}</span>
          <select
            aria-labelledby={`${id}-after`}
            value={p.position === "end" ? count - 1 : Math.min(p.position, count - 1)}
            disabled={p.busy || p.position === "end"}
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

/** Asked before leaving the import after the user changed breaks (nothing imported yet). */
export function LeaveImportDialog(p: { locale: Locale; onKeep: () => void; onLeave: () => void }) {
  const { locale } = p;
  return (
    <ModalDialog
      id="leave-import"
      title={t(locale, "textImport.leaveTitle")}
      onCancel={p.onKeep}
      role="alertdialog"
    >
      <p>{t(locale, "textImport.leaveText")}</p>
      <div className="form-actions">
        <button type="button" className="primary" autoFocus onClick={p.onKeep}>
          {t(locale, "textImport.leaveKeep")}
        </button>
        <button type="button" className="danger" onClick={p.onLeave}>
          {t(locale, "textImport.leaveLeave")}
        </button>
      </div>
    </ModalDialog>
  );
}
