// Library editing screens (M3.2c): song editor with arrangements, delete confirmation, trash,
// unsaved-changes and purge confirmations. Presentational (no IPC): state and actions come
// from editScreens.tsx (logic in editModel.ts). Rendered by the tests with
// renderToStaticMarkup.
import { useEffect, useRef, type ReactNode } from "react";
import { t, type Locale, type MessageKey } from "./i18n.js";
import type { ArrangementDetail, KeyNotation, SongDetail, UndoEntry } from "./ipc.js";
import {
  arrangementDirty,
  blockerLines,
  blocksDelete,
  setShowLines,
  fieldMessages,
  formChanged,
  formatWhen,
  otherFieldLines,
  songDirty,
  stashDiff,
  trashItemText,
  trashLines,
  MAX_SHORT_TEXT_CHARS,
  MAX_TAGS_TEXT_CHARS,
  type ArrangementEdit,
  type ArrangementField,
  type ArrangementForm,
  type DeleteDialog,
  type FieldErrors,
  type SongEditorState,
  type SongField,
  type SongForm,
} from "./editModel.js";
import { displayKey, type KeyNotationPreference } from "./keyNotation.js";
import { formatBpm, type Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

// ---------------------------------------------------------------------------------------------
// Building blocks

/**
 * A modal dialog (native `<dialog>`, opened with `showModal()`: focus stays inside, Escape
 * cancels, the page behind is inert). The first `autoFocus` control gets the focus.
 */
export function ModalDialog(p: {
  id: string;
  title: string;
  onCancel: () => void;
  children: ReactNode;
  role?: "dialog" | "alertdialog";
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current;
    if (d !== null && !d.open && typeof d.showModal === "function") d.showModal();
    return () => {
      if (d?.open) d.close();
    };
  }, []);
  return (
    <dialog
      ref={ref}
      className="modal"
      role={p.role}
      aria-labelledby={`${p.id}-title`}
      onCancel={(e) => {
        e.preventDefault();
        p.onCancel();
      }}
    >
      <h2 id={`${p.id}-title`}>{p.title}</h2>
      {p.children}
    </dialog>
  );
}

interface FieldProps {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  /** Only for short structured fields; free text (title, artist, notes, names) has none. */
  maxLength?: number;
  hint?: string;
  messages: readonly string[];
  required?: string;
  multiline?: boolean;
  disabled?: boolean;
  wide?: boolean;
  inputMode?: "text" | "decimal" | "numeric";
}

/** Label above the input (room for long translations), hint and errors linked to the input. */
export function TextField(p: FieldProps) {
  const hintId = p.hint ? `${p.id}-hint` : undefined;
  const errId = p.messages.length > 0 ? `${p.id}-error` : undefined;
  const describedBy = [hintId, errId].filter(Boolean).join(" ") || undefined;
  const common = {
    id: p.id,
    value: p.value,
    maxLength: p.maxLength,
    disabled: p.disabled,
    "aria-invalid": p.messages.length > 0 ? true : undefined,
    "aria-describedby": describedBy,
    "aria-required": p.required ? true : undefined,
    onChange: (e: { target: { value: string } }) => p.onChange(e.target.value),
  };
  return (
    <div className={`form-field${p.wide ? " wide" : ""}${p.messages.length ? " invalid" : ""}`}>
      <label htmlFor={p.id}>
        {p.label}
        {p.required && <span className="required"> ({p.required})</span>}
      </label>
      {p.multiline ? (
        <textarea rows={4} {...common} />
      ) : (
        <input
          type="text"
          autoComplete="off"
          spellCheck={false}
          inputMode={p.inputMode}
          {...common}
        />
      )}
      {p.hint && (
        <span id={hintId} className="field-hint">
          {p.hint}
        </span>
      )}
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

/**
 * The personal key notation choice as offered in the forms (owner decision 2026-12-07): the same
 * three options as Settings, writing the same preference (ADR-0018).
 */
export interface NotationChoice {
  /** The stored personal choice (`"band"`: follow the band setting). */
  choice: KeyNotationPreference;
  /** The current band's notation (named in the "Same as the band" option). */
  band: KeyNotation;
  onChoice: (choice: KeyNotationPreference) => void;
}

function NotationField(p: {
  id: string;
  locale: Locale;
  /** The form's notation (the one in effect). */
  value: KeyNotation;
  onChange: (value: KeyNotation) => void;
  /** With it, the field shows and changes the personal choice incl. "Same as the band". */
  choice?: NotationChoice | undefined;
  disabled?: boolean;
}) {
  const c = p.choice;
  return (
    <div className="form-field">
      <label htmlFor={p.id}>{t(p.locale, "label.keyNotation")}</label>
      <select
        id={p.id}
        value={c ? c.choice : p.value}
        disabled={p.disabled}
        onChange={(e) => {
          const v = e.target.value;
          const n = v === "german" ? "german" : "english";
          if (c) c.onChoice(v === "band" ? "band" : n);
          else p.onChange(n);
        }}
      >
        {c && (
          <option value="band">
            {t(p.locale, "keyNotation.band", {
              notation: t(p.locale, `keyNotation.${c.band}`),
            })}
          </option>
        )}
        <option value="english">{t(p.locale, "keyNotation.english")}</option>
        <option value="german">{t(p.locale, "keyNotation.german")}</option>
      </select>
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Song editor

const SONG_LABELS: Readonly<Record<SongField, MessageKey>> = {
  title: "label.title",
  artist: "label.artist",
  duration: "label.duration",
  key: "label.key",
  keyNotation: "label.keyNotation",
  bpm: "label.bpm",
  timeSignature: "label.timeSignature",
  tags: "label.tags",
  notes: "label.notes",
  defaultArrangementId: "label.defaultArrangement",
};

/** Fields with an input in the song form (their errors show at the input). */
const SONG_INPUT_FIELDS: readonly string[] = Object.keys(SONG_LABELS);
const ARRANGEMENT_INPUT_FIELDS: readonly string[] = ["name", "keyOverride", "bpmOverride", "notes"];

/** A form value for display (stash list). */
function displayValue(
  locale: Locale,
  field: SongField,
  form: Partial<SongForm>,
  detail: SongDetail | null,
): string {
  const v = form[field] ?? "";
  if (field === "keyNotation")
    return t(locale, v === "german" ? "keyNotation.german" : "keyNotation.english");
  if (field === "defaultArrangementId") {
    return detail?.arrangements.find((a) => a.id === v)?.name ?? (v || t(locale, "stash.empty"));
  }
  return v.trim() === "" ? t(locale, "stash.empty") : v;
}

export interface SongEditorViewProps {
  locale: Locale;
  state: SongEditorState;
  onField: <K extends SongField>(field: K, value: SongForm[K]) => void;
  onSave: () => void;
  onBack: () => void;
  onDelete: () => void;
  /** Stale refusal: load the stored version (the user's values go to the stash). */
  onReload: () => void;
  onApplyStash: () => void;
  onDiscardStash: () => void;
  arrangement: ArrangementCallbacks;
  /** The personal notation choice for the notation field (incl. "Same as the band"). */
  notation?: NotationChoice | undefined;
}

export interface ArrangementCallbacks {
  onNew: () => void;
  onEdit: (a: ArrangementDetail) => void;
  onDuplicate: (a: ArrangementDetail) => void;
  onDelete: (a: ArrangementDetail) => void;
  onField: <K extends ArrangementField>(field: K, value: ArrangementForm[K]) => void;
  onSave: () => void;
  onCancel: () => void;
  /** Stale refusal: load the stored song again (the typed values stay in the form). */
  onReload: () => void;
  /** The personal notation choice for the form's notation field (incl. "Same as the band"). */
  notation?: NotationChoice | undefined;
  /** Opens the pages of an arrangement (M3.3c). */
  onPages?: ((a: ArrangementDetail) => void) | undefined;
  /** Exports the arrangement's pages as ChordPro (save dialog on the Rust side, M3.7c UI). */
  onExport?: ((a: ArrangementDetail) => void) | undefined;
  /** The last export's notice, shown in the arrangement section (next to the button). */
  exportNotice?: Notice | null | undefined;
  /** The "Edit for: Band / <member>" choice (M3.9b): which pages "Pages…" opens. */
  editFor?: ReactNode;
}

function StashPanel(p: {
  locale: Locale;
  state: SongEditorState;
  onApply: () => void;
  onDiscard: () => void;
}) {
  const { locale, state } = p;
  const fields = stashDiff(state);
  if (state.stash === null) return null;
  return (
    <section className="stash" aria-labelledby="stash-title">
      <h2 id="stash-title">{t(locale, "stash.title")}</h2>
      <dl>
        {fields.map((f) => (
          <div key={f} className="stash-row">
            <dt>{t(locale, SONG_LABELS[f])}</dt>
            <dd>{displayValue(locale, f, state.stash ?? {}, state.detail)}</dd>
          </div>
        ))}
      </dl>
      <div className="form-actions">
        <button type="button" className="primary" onClick={p.onApply}>
          {t(locale, "stash.apply")}
        </button>
        <button type="button" onClick={p.onDiscard}>
          {t(locale, "stash.discard")}
        </button>
      </div>
    </section>
  );
}

export function SongEditorView(p: SongEditorViewProps) {
  const { locale, state } = p;
  const heading = useRef<HTMLHeadingElement>(null);
  const creating = state.songId === null;
  // The heading takes the focus when a song opens or a new one is created.
  useEffect(() => heading.current?.focus(), [state.songId]);

  const busy = state.busy !== null;
  const dirty = songDirty(state);
  const f = state.form;
  const msg = (field: string) => fieldMessages(locale, field, state.errors[field]);
  const field = (
    name: "title" | "artist" | "duration" | "key" | "bpm" | "timeSignature" | "tags" | "notes",
    extra: Partial<FieldProps>,
  ) => (
    <TextField
      id={`song-${name}`}
      label={t(locale, SONG_LABELS[name])}
      value={f[name]}
      onChange={(v) => p.onField(name, v)}
      messages={msg(name)}
      disabled={busy}
      {...extra}
    />
  );
  const others = otherFieldLines(locale, state.errors, SONG_INPUT_FIELDS);
  const title = creating
    ? t(locale, "editor.titleNew")
    : t(locale, "editor.titleEdit", { title: state.detail?.title ?? "" });

  if (state.loadError !== null) {
    return (
      <section className="song-editor" aria-labelledby="editor-title">
        <p>
          <button type="button" className="link-button" onClick={p.onBack}>
            ← {t(locale, "editor.back")}
          </button>
        </p>
        <h1 id="editor-title" tabIndex={-1} ref={heading}>
          {t(locale, "editor.titleEdit", { title: state.detail?.title ?? "" })}
        </h1>
        <NoticeBox
          notice={{
            kind: "error",
            lines:
              state.loadError.code === "not_found"
                ? [t(locale, "editor.notFound")]
                : [
                    t(locale, `error.${state.loadError.code}`),
                    t(locale, "error.detail", { message: state.loadError.message }),
                  ],
          }}
        />
      </section>
    );
  }
  if (!creating && state.detail === null) {
    return <p role="status">{t(locale, "editor.loading")}</p>;
  }

  return (
    <section className="song-editor" aria-labelledby="editor-title">
      <p>
        <button type="button" className="link-button" onClick={p.onBack}>
          ← {t(locale, "editor.back")}
        </button>
      </p>
      <h1 id="editor-title" tabIndex={-1} ref={heading}>
        {title}
      </h1>
      <div role="status" aria-live="polite" className="live-region">
        {state.busy === "save" && (
          <NoticeBox notice={{ kind: "info", lines: [t(locale, "editor.saving")] }} />
        )}
        {state.busy !== "save" && state.notice && (
          <NoticeBox notice={{ ...state.notice, lines: [...state.notice.lines, ...others] }} />
        )}
      </div>
      {state.stale && (
        <p>
          <button type="button" className="primary" disabled={busy} onClick={p.onReload}>
            {t(locale, "editor.reload")}
          </button>
        </p>
      )}
      <StashPanel
        locale={locale}
        state={state}
        onApply={p.onApplyStash}
        onDiscard={p.onDiscardStash}
      />

      <form
        className="edit-form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          if (!busy) p.onSave();
        }}
      >
        <div className="form-grid">
          {field("title", {
            required: t(locale, "editor.required"),
            wide: true,
          })}
          {field("artist", { wide: true })}
          {field("duration", {
            maxLength: MAX_SHORT_TEXT_CHARS,
            hint: t(locale, "hint.duration"),
            inputMode: "numeric",
          })}
          {field("key", {
            maxLength: MAX_SHORT_TEXT_CHARS,
            hint: t(locale, f.keyNotation === "german" ? "hint.keyGerman" : "hint.key"),
          })}
          <NotationField
            id="song-keyNotation"
            locale={locale}
            value={f.keyNotation}
            choice={p.notation}
            disabled={busy}
            onChange={(v) => p.onField("keyNotation", v)}
          />
          {field("bpm", {
            maxLength: MAX_SHORT_TEXT_CHARS,
            hint: t(locale, "hint.bpm"),
            inputMode: "decimal",
          })}
          {field("timeSignature", {
            maxLength: MAX_SHORT_TEXT_CHARS,
            hint: t(locale, "hint.timeSignature"),
          })}
          {field("tags", {
            maxLength: MAX_TAGS_TEXT_CHARS,
            hint: t(locale, "hint.tags"),
            wide: true,
          })}
          {!creating && state.detail !== null && (
            <div className={`form-field${msg("defaultArrangementId").length ? " invalid" : ""}`}>
              <label htmlFor="song-defaultArrangementId">
                {t(locale, "label.defaultArrangement")}
              </label>
              <select
                id="song-defaultArrangementId"
                value={f.defaultArrangementId}
                disabled={busy}
                onChange={(e) => p.onField("defaultArrangementId", e.target.value)}
              >
                {state.detail.arrangements.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.name}
                  </option>
                ))}
              </select>
              {msg("defaultArrangementId").length > 0 && (
                <ul className="field-errors">
                  {msg("defaultArrangementId").map((m, i) => (
                    <li key={i}>{m}</li>
                  ))}
                </ul>
              )}
            </div>
          )}
          {field("notes", { multiline: true, wide: true })}
        </div>
        {state.detail !== null && Object.keys(state.detail.extra).length > 0 && (
          <details className="extra">
            <summary>{t(locale, "label.extra")}</summary>
            <dl>
              {Object.entries(state.detail.extra).map(([k, v]) => (
                <div key={k} className="stash-row">
                  <dt>{k}</dt>
                  <dd>{v}</dd>
                </div>
              ))}
            </dl>
          </details>
        )}
        <div className="form-actions sticky-actions">
          <span className="form-state">
            {t(locale, dirty ? "editor.unsaved" : "editor.noChanges")}
          </span>
          {!creating && (
            <button type="button" className="danger" disabled={busy} onClick={p.onDelete}>
              {t(locale, "editor.delete")}
            </button>
          )}
          <button
            type="submit"
            className="primary"
            disabled={busy || (!creating && !formChanged(state))}
          >
            {t(locale, creating ? "editor.create" : "editor.save")}
          </button>
        </div>
      </form>

      {creating && (
        <p className="hint">
          {t(locale, "editor.createHint", { name: t(locale, "arrangements.defaultName") })}
        </p>
      )}
      {!creating && state.detail !== null && (
        <ArrangementSection
          locale={locale}
          notation={state.base.keyNotation}
          detail={state.detail}
          edit={state.arrangement}
          busy={busy}
          cb={p.arrangement}
        />
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------------------------
// Arrangements

function ArrangementSection(p: {
  locale: Locale;
  /** The notation in effect: stored (English) key overrides are shown in it. */
  notation: KeyNotation;
  detail: SongDetail;
  edit: ArrangementEdit | null;
  busy: boolean;
  cb: ArrangementCallbacks;
}) {
  const { locale, detail, edit, cb } = p;
  // While a form is open the other actions wait (opening another form would drop its values).
  const locked = p.busy || edit !== null;
  return (
    <section className="arrangements" aria-labelledby="arrangements-title">
      <div className="section-head">
        <h2 id="arrangements-title">{t(locale, "arrangements.title")}</h2>
        <button type="button" disabled={locked} onClick={cb.onNew}>
          {t(locale, "arrangements.new")}
        </button>
      </div>
      {cb.editFor}
      {cb.onExport && (
        <div role="status" aria-live="polite" className="live-region arrangement-notice">
          {cb.exportNotice && <NoticeBox notice={cb.exportNotice} />}
        </div>
      )}
      {edit !== null && edit.mode === "create" && (
        <ArrangementFormView locale={locale} edit={edit} busy={p.busy} cb={cb} />
      )}
      <ul className="arrangement-list">
        {detail.arrangements.map((a) => (
          <li key={a.id} className="arrangement">
            <div className="arrangement-head">
              <span className="arrangement-name">{a.name}</span>
              {a.isDefault && (
                <span className="badge badge-default">{t(locale, "arrangements.default")}</span>
              )}
              <span className="arrangement-facts">
                {[
                  t(locale, "arrangements.pages", { n: a.pageCount }),
                  a.keyOverride &&
                    t(locale, "arrangements.key", { key: displayKey(a.keyOverride, p.notation) }),
                  a.bpmOverride &&
                    t(locale, "arrangements.bpm", { bpm: formatBpm(a.bpmOverride, locale) }),
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
              <span className="arrangement-actions">
                {cb.onPages && (
                  <button
                    type="button"
                    className="primary"
                    disabled={locked}
                    aria-label={t(locale, "arrangements.openPagesLabel", { name: a.name })}
                    onClick={() => cb.onPages?.(a)}
                  >
                    {t(locale, "arrangements.openPages")}
                  </button>
                )}
                <button
                  type="button"
                  disabled={locked}
                  aria-label={t(locale, "arrangements.editLabel", { name: a.name })}
                  onClick={() => cb.onEdit(a)}
                >
                  {t(locale, "arrangements.edit")}
                </button>
                {cb.onExport && (
                  <button
                    type="button"
                    className="arrangement-export"
                    disabled={locked}
                    aria-label={t(locale, "arrangements.exportChordProLabel", { name: a.name })}
                    onClick={() => cb.onExport?.(a)}
                  >
                    {t(locale, "pages.exportChordPro")}
                  </button>
                )}
                <button
                  type="button"
                  disabled={locked}
                  aria-label={t(locale, "arrangements.duplicateLabel", { name: a.name })}
                  onClick={() => cb.onDuplicate(a)}
                >
                  {t(locale, "arrangements.duplicate")}
                </button>
                <button
                  type="button"
                  className="danger"
                  disabled={locked}
                  aria-label={t(locale, "arrangements.deleteLabel", { name: a.name })}
                  onClick={() => cb.onDelete(a)}
                >
                  {t(locale, "arrangements.delete")}
                </button>
              </span>
            </div>
            {edit !== null && edit.mode !== "create" && edit.targetId === a.id && (
              <ArrangementFormView locale={locale} edit={edit} busy={p.busy} cb={cb} />
            )}
          </li>
        ))}
      </ul>
      {/* A form whose arrangement vanished (deleted elsewhere) stays visible with its values. */}
      {edit !== null &&
        edit.mode !== "create" &&
        !detail.arrangements.some((a) => a.id === edit.targetId) && (
          <ArrangementFormView locale={locale} edit={edit} busy={p.busy} cb={cb} />
        )}
    </section>
  );
}

function ArrangementFormView(p: {
  locale: Locale;
  edit: ArrangementEdit;
  busy: boolean;
  cb: ArrangementCallbacks;
}) {
  const { locale, edit, cb } = p;
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), [edit.mode, edit.targetId]);
  const msg = (field: string) => fieldMessages(locale, field, edit.errors[field]);
  const title =
    edit.mode === "create"
      ? t(locale, "arrangements.formNew")
      : edit.mode === "edit"
        ? t(locale, "arrangements.formEdit", { name: edit.targetName })
        : t(locale, "arrangements.formDuplicate", { name: edit.targetName });
  const others = otherFieldLines(locale, edit.errors as FieldErrors, ARRANGEMENT_INPUT_FIELDS);
  const full = edit.mode !== "duplicate";
  return (
    <form
      className="arrangement-form"
      aria-labelledby="arrangement-form-title"
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        if (!p.busy) cb.onSave();
      }}
    >
      <h3 id="arrangement-form-title" tabIndex={-1} ref={heading}>
        {title}
      </h3>
      {edit.mode !== "edit" && (
        <p className="hint">
          {t(
            locale,
            edit.mode === "duplicate" ? "arrangements.duplicateHint" : "arrangements.newHint",
          )}
        </p>
      )}
      <div role="status" aria-live="polite" className="live-region">
        {edit.notice && (
          <NoticeBox notice={{ ...edit.notice, lines: [...edit.notice.lines, ...others] }} />
        )}
      </div>
      {edit.stale && (
        <p>
          <button type="button" className="primary" disabled={p.busy} onClick={cb.onReload}>
            {t(locale, "editor.reload")}
          </button>
        </p>
      )}
      <div className="form-grid">
        <TextField
          id="arrangement-name"
          label={t(locale, "label.name")}
          value={edit.form.name}
          onChange={(v) => cb.onField("name", v)}
          messages={msg("name")}
          required={t(locale, "editor.required")}
          disabled={p.busy}
          wide
        />
        {full && (
          <>
            <TextField
              id="arrangement-keyOverride"
              label={t(locale, "label.keyOverride")}
              value={edit.form.keyOverride}
              onChange={(v) => cb.onField("keyOverride", v)}
              maxLength={MAX_SHORT_TEXT_CHARS}
              hint={t(locale, "hint.override")}
              messages={msg("keyOverride")}
              disabled={p.busy}
            />
            <NotationField
              id="arrangement-keyNotation"
              locale={locale}
              value={edit.form.keyNotation}
              choice={cb.notation}
              disabled={p.busy}
              onChange={(v) => cb.onField("keyNotation", v)}
            />
            <TextField
              id="arrangement-bpmOverride"
              label={t(locale, "label.bpmOverride")}
              value={edit.form.bpmOverride}
              onChange={(v) => cb.onField("bpmOverride", v)}
              maxLength={MAX_SHORT_TEXT_CHARS}
              hint={t(locale, "hint.override")}
              messages={msg("bpmOverride")}
              disabled={p.busy}
              inputMode="decimal"
            />
            <TextField
              id="arrangement-notes"
              label={t(locale, "label.notes")}
              value={edit.form.notes}
              onChange={(v) => cb.onField("notes", v)}
              messages={msg("notes")}
              disabled={p.busy}
              multiline
              wide
            />
          </>
        )}
      </div>
      <div className="form-actions">
        <button type="button" disabled={p.busy} onClick={cb.onCancel}>
          {t(locale, "arrangements.cancel")}
        </button>
        <button
          type="submit"
          className="primary"
          disabled={p.busy || (edit.mode === "edit" && !arrangementDirty(edit))}
        >
          {t(
            locale,
            edit.mode === "create"
              ? "arrangements.createButton"
              : edit.mode === "edit"
                ? "arrangements.save"
                : "arrangements.duplicateButton",
          )}
        </button>
      </div>
    </form>
  );
}

// ---------------------------------------------------------------------------------------------
// Delete confirmation

export function DeleteDialogView(p: {
  locale: Locale;
  dialog: DeleteDialog;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { locale, dialog } = p;
  const { target, usage } = dialog;
  const blocked = usage !== null && blocksDelete(usage);
  const title = blocked
    ? t(locale, "delete.blockedTitle", { name: target.name })
    : t(locale, target.kind === "song" ? "delete.songTitle" : "delete.arrangementTitle", {
        name: target.name,
      });
  return (
    <ModalDialog id="delete-dialog" title={title} onCancel={p.onCancel} role="alertdialog">
      <div role="status" aria-live="polite" className="live-region">
        {usage === null && dialog.notice === null && <p>{t(locale, "delete.checking")}</p>}
        {dialog.notice && <NoticeBox notice={dialog.notice} />}
      </div>
      {usage !== null && blocked && (
        <>
          {blockerLines(locale, usage).map((line, i) => (
            <p key={i}>{line}</p>
          ))}
        </>
      )}
      {usage !== null && !blocked && (
        <>
          <p>{t(locale, "delete.toTrash")}</p>
          <ul className="name-list">
            {trashLines(locale, target, usage).map((line, i) => (
              <li key={i}>{line}</li>
            ))}
          </ul>
          {usage.sets.length > 0 && (
            <>
              <p>
                {t(locale, "delete.fromSets", {
                  n: usage.setEntries ?? usage.sets.length,
                })}
              </p>
              <ul className="name-list">
                {usage.sets.map((s) => (
                  <li key={s.id}>{s.name}</li>
                ))}
              </ul>
              {setShowLines(locale, usage).map((line, i) => (
                <p key={i}>{line}</p>
              ))}
            </>
          )}
          <p className="hint">
            {t(locale, usage.sets.length > 0 ? "delete.restoreHintSets" : "delete.restoreHint")}
          </p>
        </>
      )}
      <div className="form-actions">
        {/* The safe choice has the focus; Escape cancels. */}
        <button type="button" autoFocus onClick={p.onCancel} disabled={dialog.busy}>
          {t(locale, blocked ? "delete.close" : "delete.cancel")}
        </button>
        {usage !== null && !blocked && (
          <button type="button" className="danger" disabled={dialog.busy} onClick={p.onConfirm}>
            {t(locale, "delete.confirm")}
          </button>
        )}
      </div>
    </ModalDialog>
  );
}

/** "Discard unsaved changes?" before leaving the editor. */
export function GuardDialog(p: { locale: Locale; onKeep: () => void; onDiscard: () => void }) {
  const { locale } = p;
  return (
    <ModalDialog
      id="guard-dialog"
      title={t(locale, "guard.title")}
      onCancel={p.onKeep}
      role="alertdialog"
    >
      <p>{t(locale, "guard.text")}</p>
      <div className="form-actions">
        <button type="button" className="primary" autoFocus onClick={p.onKeep}>
          {t(locale, "guard.keep")}
        </button>
        <button type="button" className="danger" onClick={p.onDiscard}>
          {t(locale, "guard.discard")}
        </button>
      </div>
    </ModalDialog>
  );
}

// ---------------------------------------------------------------------------------------------
// Trash

export interface TrashViewProps {
  locale: Locale;
  items: readonly UndoEntry[] | null;
  busy: boolean;
  notice: Notice | null;
  onRestore: (e: UndoEntry) => void;
  onPurge: (e: UndoEntry) => void;
}

export function TrashView(p: TrashViewProps) {
  const { locale } = p;
  return (
    <section className="trash" aria-labelledby="trash-title">
      <h1 id="trash-title">{t(locale, "trash.title")}</h1>
      <p className="intro">{t(locale, "trash.intro")}</p>
      <div role="status" aria-live="polite" className="live-region">
        {p.notice && <NoticeBox notice={p.notice} />}
      </div>
      {p.items === null && <p>{t(locale, "trash.loading")}</p>}
      {p.items !== null && p.items.length === 0 && <p>{t(locale, "trash.empty")}</p>}
      {p.items !== null && p.items.length > 0 && (
        <ul className="trash-list">
          {p.items.map((e) => {
            const what = trashItemText(locale, e);
            return (
              <li key={e.id} className="trash-item">
                <div className="trash-text">
                  <span className="item-label">{what}</span>
                  <span className="trash-when">
                    {t(locale, "trash.deletedAt", { date: formatWhen(locale, e.atMs) })}
                  </span>
                </div>
                <span className="arrangement-actions">
                  <button
                    type="button"
                    className="primary"
                    disabled={p.busy}
                    aria-label={t(locale, "trash.restoreLabel", { what })}
                    onClick={() => p.onRestore(e)}
                  >
                    {t(locale, "trash.restore")}
                  </button>
                  <button
                    type="button"
                    className="danger"
                    disabled={p.busy}
                    aria-label={t(locale, "trash.purgeLabel", { what })}
                    onClick={() => p.onPurge(e)}
                  >
                    {t(locale, "trash.purge")}
                  </button>
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

/** Separate confirmation before removing a trash item for good. */
export function PurgeDialog(p: {
  locale: Locale;
  entry: UndoEntry;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  return (
    <ModalDialog
      id="purge-dialog"
      title={t(locale, "purge.title")}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <p>{t(locale, "purge.text", { what: trashItemText(locale, p.entry) })}</p>
      <div className="form-actions">
        <button type="button" autoFocus disabled={p.busy} onClick={p.onCancel}>
          {t(locale, "purge.cancel")}
        </button>
        <button type="button" className="danger" disabled={p.busy} onClick={p.onConfirm}>
          {t(locale, "purge.confirm")}
        </button>
      </div>
    </ModalDialog>
  );
}
