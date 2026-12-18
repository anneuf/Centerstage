// Set and show builder views (M3.4b): the overview (shows and sets), the show detail (metadata,
// set slots, the stage check), the set detail (entries with arrangement, key/BPM in the
// effective notation, duration, fit and draft marks) and their dialogs. Presentational (no
// IPC): state and actions come from setsScreens.tsx (logic in setsModel.ts). Rendered by the
// tests with renderToStaticMarkup. Reorder: ↑/↓ buttons (keyboard) and drag and drop.
import { useEffect, useRef, useState, type DragEvent, type ReactNode } from "react";
import { t, type Locale } from "./i18n.js";
import type {
  KeyNotation,
  NamedRef,
  SetDetail,
  SetEntryDetail,
  SetRow,
  ShowCheck,
  ShowDetail,
  ShowRow,
  ShowSlotDetail,
  SongRow,
} from "./ipc.js";
import { ModalDialog, TextField } from "./editView.js";
import {
  arrangementText,
  checkErrorLines,
  checkHeadline,
  durationText,
  entryDurationText,
  entryMarks,
  formatShowDate,
  keyBpmText,
  pickerSongs,
  slotTitle,
  warningText,
  type EntryForm,
  type ShowForm,
} from "./setsModel.js";
import type { Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

/** DOM id of a row's control (focus follows a moved row). */
export function rowControlId(id: string, control: "open" | "up" | "down"): string {
  return `row-${id}-${control}`;
}

function Live(p: { notice: Notice | null; announce?: string | null }) {
  return (
    <div role="status" aria-live="polite" className="live-region">
      {p.notice && <NoticeBox notice={p.notice} />}
      {p.announce && <p className="visually-hidden">{p.announce}</p>}
    </div>
  );
}

function FocusedHeading(p: { id: string; text: string }) {
  const ref = useRef<HTMLHeadingElement>(null);
  useEffect(() => ref.current?.focus(), []);
  return (
    <h1 id={p.id} tabIndex={-1} ref={ref}>
      {p.text}
    </h1>
  );
}

/** Drag and drop of list rows (a mouse alternative to the ↑/↓ buttons). */
function useRowDrag(onDrop: (from: number, to: number) => void, disabled: boolean) {
  const [from, setFrom] = useState<number | null>(null);
  const [over, setOver] = useState<number | null>(null);
  return {
    over,
    props: (i: number) =>
      disabled
        ? {}
        : {
            draggable: true,
            onDragStart: (e: DragEvent) => {
              setFrom(i);
              e.dataTransfer.effectAllowed = "move";
              e.dataTransfer.setData("text/plain", String(i));
            },
            onDragOver: (e: DragEvent) => {
              if (from === null) return;
              e.preventDefault();
              setOver(i);
            },
            onDragLeave: () => setOver((o) => (o === i ? null : o)),
            onDrop: (e: DragEvent) => {
              e.preventDefault();
              const start = from;
              setFrom(null);
              setOver(null);
              if (start !== null && start !== i) onDrop(start, i);
            },
            onDragEnd: () => {
              setFrom(null);
              setOver(null);
            },
          },
  };
}

function MoveButtons(p: {
  locale: Locale;
  id: string;
  index: number;
  count: number;
  busy: boolean;
  what: string;
  onMove: (index: number, delta: -1 | 1) => void;
}) {
  const { locale } = p;
  return (
    <>
      <button
        type="button"
        id={rowControlId(p.id, "up")}
        disabled={p.busy || p.index === 0}
        aria-label={t(locale, "sets.moveUpLabel", { what: p.what })}
        onClick={() => p.onMove(p.index, -1)}
      >
        ↑ {t(locale, "sets.moveUp")}
      </button>
      <button
        type="button"
        id={rowControlId(p.id, "down")}
        disabled={p.busy || p.index === p.count - 1}
        aria-label={t(locale, "sets.moveDownLabel", { what: p.what })}
        onClick={() => p.onMove(p.index, 1)}
      >
        ↓ {t(locale, "sets.moveDown")}
      </button>
    </>
  );
}

function FitMark(p: { locale: Locale; fits: boolean }) {
  return (
    <span className={`mark ${p.fits ? "mark-fits" : "mark-doesNotFit"}`}>
      <span className="mark-text">
        {t(p.locale, p.fits ? "sets.mark.fits" : "sets.mark.unfit")}
      </span>
    </span>
  );
}

// ---------------------------------------------------------------------------------------------
// Overview

export interface SetsOverviewProps {
  locale: Locale;
  shows: readonly ShowRow[] | null;
  sets: readonly SetRow[] | null;
  busy: boolean;
  notice: Notice | null;
  onOpenShow: (id: string) => void;
  onOpenSet: (id: string) => void;
  onNewShow: () => void;
  onNewSet: () => void;
}

export function SetsOverviewView(p: SetsOverviewProps) {
  const { locale } = p;
  return (
    <section className="sets" aria-labelledby="sets-title">
      <FocusedHeading id="sets-title" text={t(locale, "setsShows.title")} />
      <p className="intro">{t(locale, "sets.intro")}</p>
      <Live notice={p.notice} />
      <section aria-labelledby="shows-title">
        <div className="section-head">
          <h2 id="shows-title">{t(locale, "shows.title")}</h2>
          <button type="button" className="primary" disabled={p.busy} onClick={p.onNewShow}>
            {t(locale, "shows.new")}
          </button>
        </div>
        {p.shows === null && <p>{t(locale, "sets.loading")}</p>}
        {p.shows !== null && p.shows.length === 0 && <p>{t(locale, "shows.empty")}</p>}
        {p.shows !== null && p.shows.length > 0 && (
          <table className="songs">
            <thead>
              <tr>
                <th scope="col">{t(locale, "shows.col.name")}</th>
                <th scope="col">{t(locale, "shows.col.date")}</th>
                <th scope="col">{t(locale, "shows.col.venue")}</th>
                <th scope="col" className="num">
                  {t(locale, "shows.col.sets")}
                </th>
                <th scope="col" className="num">
                  {t(locale, "sets.col.duration")}
                </th>
              </tr>
            </thead>
            <tbody>
              {p.shows.map((s) => (
                <tr key={s.id}>
                  <th scope="row">
                    <button
                      type="button"
                      className="link-button"
                      onClick={() => p.onOpenShow(s.id)}
                    >
                      {s.name}
                    </button>
                  </th>
                  <td>{formatShowDate(locale, s.date)}</td>
                  <td>{s.venue ?? ""}</td>
                  <td className="num">{s.setCount}</td>
                  <td className="num">{durationText(locale, s.duration)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>
      <section aria-labelledby="setlist-title">
        <div className="section-head">
          <h2 id="setlist-title">{t(locale, "sets.title")}</h2>
          <button type="button" className="primary" disabled={p.busy} onClick={p.onNewSet}>
            {t(locale, "sets.new")}
          </button>
        </div>
        {p.sets === null && <p>{t(locale, "sets.loading")}</p>}
        {p.sets !== null && p.sets.length === 0 && <p>{t(locale, "sets.empty")}</p>}
        {p.sets !== null && p.sets.length > 0 && (
          <table className="songs">
            <thead>
              <tr>
                <th scope="col">{t(locale, "sets.col.name")}</th>
                <th scope="col" className="num">
                  {t(locale, "sets.col.songs")}
                </th>
                <th scope="col" className="num">
                  {t(locale, "sets.col.duration")}
                </th>
                <th scope="col" className="num">
                  {t(locale, "sets.col.shows")}
                </th>
              </tr>
            </thead>
            <tbody>
              {p.sets.map((s) => (
                <tr key={s.id}>
                  <th scope="row">
                    <button type="button" className="link-button" onClick={() => p.onOpenSet(s.id)}>
                      {s.name}
                    </button>
                  </th>
                  <td className="num">{s.entryCount}</td>
                  <td className="num">{durationText(locale, s.duration)}</td>
                  <td className="num">{s.showCount}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </section>
    </section>
  );
}

// ---------------------------------------------------------------------------------------------
// Show detail

export interface ShowDetailViewProps {
  locale: Locale;
  show: ShowDetail | null;
  /** Sets the user can add (all sets of the band). */
  sets: readonly SetRow[];
  form: ShowForm;
  formMessages: Readonly<Record<string, string[]>>;
  formChanged: boolean;
  busy: boolean;
  notice: Notice | null;
  announce: string | null;
  check: ShowCheck | null;
  checking: boolean;
  onBack: () => void;
  onForm: (form: ShowForm) => void;
  onSaveForm: () => void;
  onAddSet: (setId: string) => void;
  onOpenSet: (setId: string) => void;
  onLabel: (slot: ShowSlotDetail, label: string) => void;
  onRemoveSlot: (slot: ShowSlotDetail) => void;
  onMove: (index: number, delta: -1 | 1) => void;
  onDrop: (from: number, to: number) => void;
  onCheck: () => void;
  onOpenPage: (songId: string, arrangementId: string) => void;
  onDuplicate: () => void;
  onDelete: () => void;
  /** Opens the show in the teleprompter window (M3.7c); absent: no button. */
  onStartTeleprompter?: (() => void) | undefined;
  /** The teleprompter is being opened. */
  startingTeleprompter?: boolean | undefined;
  /** The "as: Band / <member>" choice next to "Start teleprompter" (M3.9b). */
  teleprompterAs?: ReactNode;
}

/** A slot label: Enter or leaving the field saves, Escape restores. */
function SlotLabel(p: {
  locale: Locale;
  slot: ShowSlotDetail;
  busy: boolean;
  onLabel: (label: string) => void;
}) {
  const { locale, slot } = p;
  const [value, setValue] = useState(slot.label ?? "");
  const id = `slot-label-${slot.slotId}`;
  const save = () => {
    if (value.trim() !== (slot.label ?? "")) p.onLabel(value);
  };
  return (
    <div className="form-field slot-label">
      <label htmlFor={id}>{t(locale, "shows.label")}</label>
      <input
        id={id}
        type="text"
        value={value}
        disabled={p.busy}
        autoComplete="off"
        placeholder={t(locale, "shows.labelPlaceholder")}
        aria-describedby={`${id}-hint`}
        onChange={(e) => setValue(e.target.value)}
        onBlur={save}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            save();
          } else if (e.key === "Escape") {
            e.preventDefault();
            setValue(slot.label ?? "");
          }
        }}
      />
      <span id={`${id}-hint`} className="visually-hidden">
        {t(locale, "shows.labelHint")}
      </span>
    </div>
  );
}

export function ShowDetailView(p: ShowDetailViewProps) {
  const { locale, show } = p;
  const [pick, setPick] = useState("");
  const drag = useRowDrag(p.onDrop, p.busy);
  if (show === null) {
    return (
      <section className="sets" aria-labelledby="show-title">
        <BackLink locale={locale} onBack={p.onBack} />
        <h1 id="show-title">{t(locale, "shows.title")}</h1>
        <Live notice={p.notice} />
        {p.notice === null && <p>{t(locale, "sets.loading")}</p>}
      </section>
    );
  }
  const field = (name: keyof ShowForm) => p.formMessages[name] ?? [];
  const chosen = pick !== "" && p.sets.some((s) => s.id === pick) ? pick : (p.sets[0]?.id ?? "");
  return (
    <section className="sets show-detail" aria-labelledby="show-title">
      <BackLink locale={locale} onBack={p.onBack} />
      <FocusedHeading id="show-title" text={t(locale, "shows.detailTitle", { name: show.name })} />
      <p className="subtitle">
        {[formatShowDate(locale, show.date), show.venue ?? ""].filter((x) => x !== "").join(" · ")}
      </p>
      <Live notice={p.notice} announce={p.announce} />
      <p className="totals">
        <span>{t(locale, "sets.total", { duration: durationText(locale, show.duration) })}</span>
        <FitMark locale={locale} fits={show.fits} />
      </p>
      {p.onStartTeleprompter && (
        <div className="form-actions show-teleprompter">
          <button
            type="button"
            className="primary"
            disabled={p.busy || p.startingTeleprompter === true}
            aria-label={t(locale, "tp.startLabel", { show: show.name })}
            onClick={p.onStartTeleprompter}
          >
            {t(locale, p.startingTeleprompter === true ? "tp.starting" : "tp.start")}
          </button>
          {p.teleprompterAs}
        </div>
      )}

      <section aria-labelledby="slots-title">
        <h2 id="slots-title">{t(locale, "shows.slotsTitle")}</h2>
        {show.sets.length === 0 && <p>{t(locale, "shows.noSlots")}</p>}
        {show.sets.length > 0 && (
          <ol className="page-list" aria-label={t(locale, "shows.slotsTitle")}>
            {show.sets.map((slot, i) => {
              const what = slotTitle(locale, slot);
              return (
                <li
                  key={slot.slotId}
                  className={`page-row${drag.over === i ? " drop-target" : ""}`}
                  {...drag.props(i)}
                >
                  <div className="page-head">
                    <span className="page-number">{i + 1}.</span>
                    <span className="entry-title">{what}</span>
                    <span className="entry-facts">
                      {t(locale, "shows.slotFacts", {
                        n: slot.entryCount,
                        duration: durationText(locale, slot.duration),
                      })}
                    </span>
                  </div>
                  <span className="page-marks">
                    <FitMark locale={locale} fits={slot.fits} />
                  </span>
                  <SlotLabel
                    key={`${slot.slotId}-${slot.label ?? ""}`}
                    locale={locale}
                    slot={slot}
                    busy={p.busy}
                    onLabel={(label) => p.onLabel(slot, label)}
                  />
                  <div className="page-actions">
                    <button
                      type="button"
                      id={rowControlId(slot.slotId, "open")}
                      className="primary"
                      disabled={p.busy}
                      aria-label={t(locale, "shows.openSetLabel", { set: slot.setName })}
                      onClick={() => p.onOpenSet(slot.setId)}
                    >
                      {t(locale, "shows.openSet")}
                    </button>
                    <MoveButtons
                      locale={locale}
                      id={slot.slotId}
                      index={i}
                      count={show.sets.length}
                      busy={p.busy}
                      what={what}
                      onMove={p.onMove}
                    />
                    <button
                      type="button"
                      className="danger"
                      disabled={p.busy}
                      aria-label={t(locale, "shows.removeSlotLabel", { set: what })}
                      onClick={() => p.onRemoveSlot(slot)}
                    >
                      {t(locale, "shows.removeSlot")}
                    </button>
                  </div>
                </li>
              );
            })}
          </ol>
        )}
        <div className="add-row">
          {p.sets.length === 0 ? (
            <p className="hint">{t(locale, "shows.noSetsToAdd")}</p>
          ) : (
            <>
              <div className="form-field">
                <label htmlFor="add-set">{t(locale, "shows.addSetLabel")}</label>
                <select
                  id="add-set"
                  value={chosen}
                  disabled={p.busy}
                  onChange={(e) => setPick(e.target.value)}
                >
                  {p.sets.map((s) => (
                    <option key={s.id} value={s.id}>
                      {s.name}
                    </option>
                  ))}
                </select>
              </div>
              <button
                type="button"
                disabled={p.busy || chosen === ""}
                onClick={() => p.onAddSet(chosen)}
              >
                {t(locale, "shows.addSet")}
              </button>
            </>
          )}
        </div>
      </section>

      <section aria-labelledby="check-title" className="check">
        <div className="section-head">
          <h2 id="check-title">{t(locale, "check.title")}</h2>
          <button type="button" className="primary" disabled={p.checking} onClick={p.onCheck}>
            {t(locale, p.checking ? "check.running" : "check.button")}
          </button>
        </div>
        <p className="hint">{t(locale, "check.hint")}</p>
        <div role="status" aria-live="polite" className="live-region">
          {p.check !== null && (
            <CheckResult locale={locale} check={p.check} onOpenPage={p.onOpenPage} />
          )}
        </div>
      </section>

      <section aria-labelledby="show-meta-title">
        <h2 id="show-meta-title">{t(locale, "shows.metaTitle")}</h2>
        <form
          className="form-grid"
          onSubmit={(e) => {
            e.preventDefault();
            p.onSaveForm();
          }}
        >
          <TextField
            id="show-name"
            label={t(locale, "shows.name")}
            value={p.form.name}
            required={t(locale, "editor.required")}
            messages={field("name")}
            disabled={p.busy}
            onChange={(name) => p.onForm({ ...p.form, name })}
          />
          <DateField
            locale={locale}
            value={p.form.date}
            messages={field("date")}
            disabled={p.busy}
            onChange={(date) => p.onForm({ ...p.form, date })}
          />
          <TextField
            id="show-venue"
            label={t(locale, "shows.venue")}
            value={p.form.venue}
            messages={field("venue")}
            disabled={p.busy}
            onChange={(venue) => p.onForm({ ...p.form, venue })}
          />
          <TextField
            id="show-notes"
            label={t(locale, "shows.notes")}
            value={p.form.notes}
            messages={field("notes")}
            multiline
            wide
            disabled={p.busy}
            onChange={(notes) => p.onForm({ ...p.form, notes })}
          />
          <div className="form-actions wide">
            <button type="submit" className="primary" disabled={p.busy || !p.formChanged}>
              {t(locale, "shows.save")}
            </button>
            <span className="form-state">
              {t(locale, p.formChanged ? "editor.unsaved" : "editor.noChanges")}
            </span>
          </div>
        </form>
      </section>

      <div className="form-actions">
        <button type="button" disabled={p.busy} onClick={p.onDuplicate}>
          {t(locale, "shows.duplicate")}
        </button>
        <button type="button" className="danger" disabled={p.busy} onClick={p.onDelete}>
          {t(locale, "shows.delete")}
        </button>
      </div>
    </section>
  );
}

function DateField(p: {
  locale: Locale;
  value: string;
  messages: readonly string[];
  disabled: boolean;
  onChange: (v: string) => void;
}) {
  const id = "show-date";
  const errId = p.messages.length > 0 ? `${id}-error` : undefined;
  return (
    <div className={`form-field${p.messages.length ? " invalid" : ""}`}>
      <label htmlFor={id}>{t(p.locale, "shows.date")}</label>
      <input
        id={id}
        type="date"
        value={p.value}
        disabled={p.disabled}
        aria-invalid={p.messages.length > 0 ? true : undefined}
        aria-describedby={[`${id}-hint`, errId].filter(Boolean).join(" ")}
        onChange={(e) => p.onChange(e.target.value)}
      />
      <span id={`${id}-hint`} className="field-hint">
        {t(p.locale, "shows.dateHint")}
      </span>
      {errId && (
        <ul id={errId} className="field-errors">
          {p.messages.map((m, i) => (
            <li key={i}>{m}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

export function CheckResult(p: {
  locale: Locale;
  check: ShowCheck;
  onOpenPage: (songId: string, arrangementId: string) => void;
}) {
  const { locale, check } = p;
  return (
    <div className={`check-result ${check.loadable ? "check-ok" : "check-blocked"}`}>
      <p className="check-headline">{checkHeadline(locale, check)}</p>
      {check.unfitPages.length > 0 && (
        <>
          <p>{t(locale, "check.unfitIntro")}</p>
          <ul className="name-list">
            {check.unfitPages.map((u) => (
              <li key={u.pageId} className="check-page">
                <span>
                  {t(locale, "check.unfitPage", {
                    song: u.songTitle,
                    arrangement: u.arrangementName,
                    page: u.pageNumber,
                  })}
                  {u.hasDraft && ` ${t(locale, "check.hasDraft")}`}
                </span>
                <button
                  type="button"
                  className="link-button"
                  aria-label={t(locale, "check.openPagesLabel", {
                    song: u.songTitle,
                    arrangement: u.arrangementName,
                  })}
                  onClick={() => p.onOpenPage(u.songId, u.arrangementId)}
                >
                  {t(locale, "check.openPages")}
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      {checkErrorLines(locale, check).map((line, i) => (
        <p key={`e${i}`}>{line}</p>
      ))}
      {check.warnings.length > 0 && (
        <>
          <p>{t(locale, "check.warningsIntro")}</p>
          <ul className="name-list">
            {check.warnings.map((w, i) => (
              <li key={i}>{warningText(locale, w)}</li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

function BackLink(p: { locale: Locale; onBack: () => void; label?: string }) {
  return (
    <p>
      <button type="button" className="link-button" onClick={p.onBack}>
        ← {p.label ?? t(p.locale, "sets.back")}
      </button>
    </p>
  );
}

// ---------------------------------------------------------------------------------------------
// Set detail

export interface SetDetailViewProps {
  locale: Locale;
  set: SetDetail | null;
  keyNotation: KeyNotation;
  busy: boolean;
  notice: Notice | null;
  announce: string | null;
  /** The back link's text (to the show the set was opened from, else the overview). */
  backLabel: string;
  onBack: () => void;
  onOpenShow: (id: string) => void;
  onAddSong: () => void;
  onEdit: (entry: SetEntryDetail) => void;
  onRemove: (entry: SetEntryDetail) => void;
  onMove: (index: number, delta: -1 | 1) => void;
  onDrop: (from: number, to: number) => void;
  onRename: () => void;
  onDuplicate: () => void;
  onDelete: () => void;
}

export function SetDetailView(p: SetDetailViewProps) {
  const { locale, set } = p;
  const drag = useRowDrag(p.onDrop, p.busy);
  if (set === null) {
    return (
      <section className="sets" aria-labelledby="set-title">
        <BackLink locale={locale} onBack={p.onBack} label={p.backLabel} />
        <h1 id="set-title">{t(locale, "sets.title")}</h1>
        <Live notice={p.notice} />
        {p.notice === null && <p>{t(locale, "sets.loading")}</p>}
      </section>
    );
  }
  return (
    <section className="sets set-detail" aria-labelledby="set-title">
      <BackLink locale={locale} onBack={p.onBack} label={p.backLabel} />
      <FocusedHeading id="set-title" text={t(locale, "sets.detailTitle", { name: set.name })} />
      <Live notice={p.notice} announce={p.announce} />
      <p className="totals">
        <span>{t(locale, "sets.total", { duration: durationText(locale, set.duration) })}</span>
        <FitMark locale={locale} fits={set.fits} />
      </p>
      <ShowsUsing locale={locale} shows={set.shows} onOpenShow={p.onOpenShow} />
      <div className="section-head">
        <h2 id="entries-title">{t(locale, "sets.entriesTitle")}</h2>
        <button type="button" className="primary" disabled={p.busy} onClick={p.onAddSong}>
          {t(locale, "sets.addSong")}
        </button>
      </div>
      {set.entries.length === 0 && <p>{t(locale, "sets.noEntries")}</p>}
      {set.entries.length > 0 && (
        <>
          <p className="hint">{t(locale, "sets.reorderHint")}</p>
          <ol className="page-list" aria-labelledby="entries-title">
            {set.entries.map((e, i) => {
              const what = t(locale, "sets.entryWhat", { n: i + 1, song: e.songTitle });
              const keyBpm = keyBpmText(locale, e, p.keyNotation);
              return (
                <li
                  key={e.id}
                  className={`page-row${drag.over === i ? " drop-target" : ""}`}
                  {...drag.props(i)}
                >
                  <div className="page-head">
                    <span className="page-number">{i + 1}.</span>
                    <span className="entry-title">
                      {e.songTitle}
                      {e.artist !== null && <span className="entry-artist"> – {e.artist}</span>}
                    </span>
                    <span className="entry-facts">
                      {[arrangementText(locale, e), keyBpm, entryDurationText(e.durationS)]
                        .filter((x) => x !== "")
                        .join(" · ")}
                    </span>
                    {e.note !== null && <span className="entry-note">{e.note}</span>}
                  </div>
                  <ul className="page-marks">
                    {entryMarks(locale, e).map((m) => (
                      <li
                        key={m.kind}
                        className={`mark mark-${m.kind === "unfit" ? "doesNotFit" : "draft"}`}
                      >
                        <span className="mark-text">{m.text}</span>
                      </li>
                    ))}
                  </ul>
                  <div className="page-actions">
                    <button
                      type="button"
                      id={rowControlId(e.id, "open")}
                      disabled={p.busy}
                      aria-label={t(locale, "sets.editEntryLabel", { what })}
                      onClick={() => p.onEdit(e)}
                    >
                      {t(locale, "sets.editEntry")}
                    </button>
                    <MoveButtons
                      locale={locale}
                      id={e.id}
                      index={i}
                      count={set.entries.length}
                      busy={p.busy}
                      what={what}
                      onMove={p.onMove}
                    />
                    <button
                      type="button"
                      className="danger"
                      disabled={p.busy}
                      aria-label={t(locale, "sets.removeEntryLabel", { what })}
                      onClick={() => p.onRemove(e)}
                    >
                      {t(locale, "sets.removeEntry")}
                    </button>
                  </div>
                </li>
              );
            })}
          </ol>
        </>
      )}
      <div className="form-actions">
        <button type="button" disabled={p.busy} onClick={p.onRename}>
          {t(locale, "sets.rename")}
        </button>
        <button type="button" disabled={p.busy} onClick={p.onDuplicate}>
          {t(locale, "sets.duplicate")}
        </button>
        <button type="button" className="danger" disabled={p.busy} onClick={p.onDelete}>
          {t(locale, "sets.delete")}
        </button>
      </div>
    </section>
  );
}

function ShowsUsing(p: {
  locale: Locale;
  shows: readonly NamedRef[];
  onOpenShow: (id: string) => void;
}) {
  const { locale } = p;
  if (p.shows.length === 0) return <p className="hint">{t(locale, "sets.inNoShow")}</p>;
  return (
    <div className="used-in">
      <span>{t(locale, "sets.inShows")}</span>
      <ul className="inline-list">
        {p.shows.map((s) => (
          <li key={s.id}>
            <button type="button" className="link-button" onClick={() => p.onOpenShow(s.id)}>
              {s.name}
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Dialogs

/** One name (new set, rename, duplicate). */
export function NameDialog(p: {
  locale: Locale;
  id: string;
  title: string;
  label: string;
  submit: string;
  value: string;
  messages: readonly string[];
  hint?: string;
  busy: boolean;
  notice: Notice | null;
  onChange: (v: string) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  return (
    <ModalDialog id={p.id} title={p.title} onCancel={p.onCancel}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          p.onSubmit();
        }}
      >
        <Live notice={p.notice} />
        <TextField
          id={`${p.id}-name`}
          label={p.label}
          value={p.value}
          required={t(locale, "editor.required")}
          messages={p.messages}
          disabled={p.busy}
          onChange={p.onChange}
          {...(p.hint === undefined ? {} : { hint: p.hint })}
        />
        <div className="form-actions">
          <button type="submit" className="primary" disabled={p.busy}>
            {p.submit}
          </button>
          <button type="button" disabled={p.busy} onClick={p.onCancel}>
            {t(locale, "delete.cancel")}
          </button>
        </div>
      </form>
    </ModalDialog>
  );
}

/** A new show: name, date, venue. */
export function NewShowDialog(p: {
  locale: Locale;
  form: ShowForm;
  messages: Readonly<Record<string, string[]>>;
  busy: boolean;
  notice: Notice | null;
  onChange: (form: ShowForm) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  return (
    <ModalDialog id="new-show" title={t(locale, "shows.newTitle")} onCancel={p.onCancel}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          p.onSubmit();
        }}
      >
        <Live notice={p.notice} />
        <TextField
          id="new-show-name"
          label={t(locale, "shows.name")}
          value={p.form.name}
          required={t(locale, "editor.required")}
          messages={p.messages.name ?? []}
          disabled={p.busy}
          onChange={(name) => p.onChange({ ...p.form, name })}
        />
        <DateField
          locale={locale}
          value={p.form.date}
          messages={p.messages.date ?? []}
          disabled={p.busy}
          onChange={(date) => p.onChange({ ...p.form, date })}
        />
        <TextField
          id="new-show-venue"
          label={t(locale, "shows.venue")}
          value={p.form.venue}
          messages={p.messages.venue ?? []}
          disabled={p.busy}
          onChange={(venue) => p.onChange({ ...p.form, venue })}
        />
        <div className="form-actions">
          <button type="submit" className="primary" disabled={p.busy}>
            {t(locale, "shows.create")}
          </button>
          <button type="button" disabled={p.busy} onClick={p.onCancel}>
            {t(locale, "delete.cancel")}
          </button>
        </div>
      </form>
    </ModalDialog>
  );
}

/** Arrangement choice; `""` follows the song's default. */
function ArrangementSelect(p: {
  locale: Locale;
  id: string;
  arrangements: readonly { id: string; name: string; isDefault: boolean }[] | null;
  value: string;
  disabled: boolean;
  messages: readonly string[];
  onChange: (v: string) => void;
}) {
  const { locale } = p;
  const def = p.arrangements?.find((a) => a.isDefault);
  return (
    <div className={`form-field${p.messages.length ? " invalid" : ""}`}>
      <label htmlFor={p.id}>{t(locale, "entry.arrangement")}</label>
      <select
        id={p.id}
        value={p.value}
        disabled={p.disabled || p.arrangements === null}
        onChange={(e) => p.onChange(e.target.value)}
      >
        <option value="">
          {t(locale, "entry.followDefault", { arrangement: def?.name ?? "…" })}
        </option>
        {(p.arrangements ?? []).map((a) => (
          <option key={a.id} value={a.id}>
            {a.name}
          </option>
        ))}
      </select>
      {p.messages.length > 0 && (
        <ul className="field-errors">
          {p.messages.map((m, i) => (
            <li key={i}>{m}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** The choices of one entry: arrangement, key/BPM overrides (effective notation), note. */
export function EntryDialog(p: {
  locale: Locale;
  entry: SetEntryDetail;
  arrangements: readonly { id: string; name: string; isDefault: boolean }[] | null;
  form: EntryForm;
  messages: Readonly<Record<string, string[]>>;
  keyNotation: KeyNotation;
  busy: boolean;
  notice: Notice | null;
  onChange: (form: EntryForm) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  return (
    <ModalDialog
      id="entry-dialog"
      title={t(locale, "entry.title", { song: p.entry.songTitle })}
      onCancel={p.onCancel}
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          p.onSubmit();
        }}
      >
        <Live notice={p.notice} />
        <ArrangementSelect
          locale={locale}
          id="entry-arrangement"
          arrangements={p.arrangements}
          value={p.form.arrangementId}
          disabled={p.busy}
          messages={p.messages.arrangementId ?? []}
          onChange={(arrangementId) => p.onChange({ ...p.form, arrangementId })}
        />
        <TextField
          id="entry-key"
          label={t(locale, "entry.key")}
          value={p.form.key}
          maxLength={20}
          hint={t(
            locale,
            p.keyNotation === "german" ? "entry.keyHintGerman" : "entry.keyHintEnglish",
          )}
          messages={p.messages.keyOverride ?? []}
          disabled={p.busy}
          onChange={(key) => p.onChange({ ...p.form, key })}
        />
        <TextField
          id="entry-bpm"
          label={t(locale, "entry.bpm")}
          value={p.form.bpm}
          maxLength={20}
          inputMode="decimal"
          hint={t(locale, "entry.bpmHint")}
          messages={p.messages.bpmOverride ?? []}
          disabled={p.busy}
          onChange={(bpm) => p.onChange({ ...p.form, bpm })}
        />
        <TextField
          id="entry-note"
          label={t(locale, "entry.note")}
          value={p.form.note}
          messages={p.messages.note ?? []}
          disabled={p.busy}
          onChange={(note) => p.onChange({ ...p.form, note })}
        />
        <div className="form-actions">
          <button type="submit" className="primary" disabled={p.busy}>
            {t(locale, "entry.save")}
          </button>
          <button type="button" disabled={p.busy} onClick={p.onCancel}>
            {t(locale, "delete.cancel")}
          </button>
        </div>
      </form>
    </ModalDialog>
  );
}

/** Add a song: search the library, choose a song and its arrangement. */
export function AddSongDialog(p: {
  locale: Locale;
  songs: readonly SongRow[] | null;
  query: string;
  songId: string | null;
  arrangements: readonly { id: string; name: string; isDefault: boolean }[] | null;
  arrangementId: string;
  busy: boolean;
  notice: Notice | null;
  onQuery: (q: string) => void;
  onSong: (songId: string) => void;
  onArrangement: (id: string) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  const { shown, more } = pickerSongs(p.songs ?? [], p.query);
  return (
    <ModalDialog id="add-song" title={t(locale, "addSong.title")} onCancel={p.onCancel}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          p.onSubmit();
        }}
      >
        <Live notice={p.notice} />
        <div className="form-field">
          <label htmlFor="add-song-search">{t(locale, "addSong.search")}</label>
          <input
            id="add-song-search"
            type="search"
            value={p.query}
            maxLength={200}
            autoComplete="off"
            spellCheck={false}
            autoFocus
            aria-controls="add-song-list"
            onChange={(e) => p.onQuery(e.target.value)}
          />
        </div>
        {p.songs === null && <p>{t(locale, "sets.loading")}</p>}
        {p.songs !== null && shown.length === 0 && <p>{t(locale, "addSong.noMatch")}</p>}
        {shown.length > 0 && (
          <fieldset className="song-picker" id="add-song-list">
            <legend className="visually-hidden">{t(locale, "addSong.songs")}</legend>
            {shown.map((s) => (
              <label key={s.id} className="song-choice">
                <input
                  type="radio"
                  name="add-song"
                  value={s.id}
                  checked={p.songId === s.id}
                  disabled={p.busy}
                  onChange={() => p.onSong(s.id)}
                />
                <span>
                  {s.title}
                  {s.artist !== null && <span className="entry-artist"> – {s.artist}</span>}
                </span>
              </label>
            ))}
          </fieldset>
        )}
        {more > 0 && <p className="hint">{t(locale, "addSong.more", { n: more })}</p>}
        {p.songId !== null && (
          <ArrangementSelect
            locale={locale}
            id="add-song-arrangement"
            arrangements={p.arrangements}
            value={p.arrangementId}
            disabled={p.busy}
            messages={[]}
            onChange={p.onArrangement}
          />
        )}
        <div className="form-actions">
          <button type="submit" className="primary" disabled={p.busy || p.songId === null}>
            {t(locale, "addSong.add")}
          </button>
          <button type="button" disabled={p.busy} onClick={p.onCancel}>
            {t(locale, "addSong.close")}
          </button>
        </div>
      </form>
    </ModalDialog>
  );
}

/** Delete a set: the shows it leaves (undoable) or, while loading, a checking line. */
export function DeleteSetDialog(p: {
  locale: Locale;
  name: string;
  shows: readonly NamedRef[] | null;
  busy: boolean;
  notice: Notice | null;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  return (
    <ModalDialog
      id="delete-set"
      title={t(locale, "sets.deleteTitle", { name: p.name })}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <Live notice={p.notice} />
      {p.shows === null && p.notice === null && <p>{t(locale, "delete.checking")}</p>}
      {p.shows !== null && p.shows.length > 0 && (
        <>
          <p>{t(locale, "sets.deleteFromShows")}</p>
          <ul className="name-list">
            {p.shows.map((s) => (
              <li key={s.id}>{s.name}</li>
            ))}
          </ul>
        </>
      )}
      {p.shows !== null && <p className="hint">{t(locale, "sets.deleteHint")}</p>}
      <div className="form-actions">
        <button type="button" autoFocus disabled={p.busy} onClick={p.onCancel}>
          {t(locale, "delete.cancel")}
        </button>
        {p.shows !== null && (
          <button type="button" className="danger" disabled={p.busy} onClick={p.onConfirm}>
            {t(locale, "delete.confirm")}
          </button>
        )}
      </div>
    </ModalDialog>
  );
}

export function DeleteShowDialog(p: {
  locale: Locale;
  name: string;
  busy: boolean;
  notice: Notice | null;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  return (
    <ModalDialog
      id="delete-show"
      title={t(locale, "shows.deleteTitle", { name: p.name })}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <Live notice={p.notice} />
      <p>{t(locale, "shows.deleteText")}</p>
      <div className="form-actions">
        <button type="button" autoFocus disabled={p.busy} onClick={p.onCancel}>
          {t(locale, "delete.cancel")}
        </button>
        <button type="button" className="danger" disabled={p.busy} onClick={p.onConfirm}>
          {t(locale, "delete.confirm")}
        </button>
      </div>
    </ModalDialog>
  );
}
