// Pure logic of library editing (M3.2c), tested without a DOM: form values ↔ IPC inputs, field
// errors, the song editor's state transitions (save, stale record, reload, re-apply), the
// arrangement form, delete confirmation texts, undo texts and the Ctrl+Z rule.
//
// Rules: the user's typed values are never dropped silently. A refused save keeps the form; a
// reload after a stale refusal keeps the user's values next to the loaded version ("stash")
// until the user applies or discards them explicitly; both count as unsaved changes.
import { t, type Locale, type MessageKey } from "./i18n.js";
import {
  fieldErrorsOf,
  type ArrangementDetail,
  type ArrangementInput,
  type CommandError,
  type FieldError,
  type KeyNotation,
  type SongDetail,
  type SongInput,
  type UndoEntry,
  type Usage,
} from "./ipc.js";
import { convertKeyText, displayKey } from "./keyNotation.js";
import { errorNotice, formatBpm, type Notice } from "./viewModel.js";

// ---------------------------------------------------------------------------------------------
// Input limits for short structured fields (the same as the desktop IPC bounds in
// src-tauri/src/commands.rs; the backend checks them again). Free text (title, artist, notes,
// arrangement names) has no length limit (owner decision 2026-12-07); the title is still checked
// by cs-domain, whose error is shown at the field instead of truncating typed or pasted text.

export const MAX_SHORT_TEXT_CHARS = 20;
/** Tags as one comma-separated text: 50 tags × 50 characters + separators. */
export const MAX_TAGS_TEXT_CHARS = 2_600;
/** Longest duration in seconds (cs-domain: 1–7200). */
export const MAX_DURATION_S = 7_200;

// ---------------------------------------------------------------------------------------------
// Form values

/** The song form as typed (all text). */
export interface SongForm {
  title: string;
  artist: string;
  /** `m:ss` or plain seconds. */
  duration: string;
  key: string;
  keyNotation: KeyNotation;
  /** Decimal comma or point. */
  bpm: string;
  timeSignature: string;
  /** Comma-separated. */
  tags: string;
  notes: string;
  /** Edit only. */
  defaultArrangementId: string;
}

export type SongField = keyof SongForm;

export const EMPTY_SONG_FORM: SongForm = {
  title: "",
  artist: "",
  duration: "",
  key: "",
  keyNotation: "english",
  bpm: "",
  timeSignature: "",
  tags: "",
  notes: "",
  defaultArrangementId: "",
};

/**
 * The values a new song starts with (owner, M3 gate 2026-12-11: no empty cells in the library):
 * 4:00, E minor, 120 BPM, 4/4. The key is canonical English (ADR-0018) and shown in the notation
 * in effect. Used by every desktop path that creates a song (today only the "New song" form,
 * see `newSongForm`); the form shows them as ordinary, editable values, so the user can change
 * or clear each one. Existing songs never get them.
 */
export const NEW_SONG_DEFAULTS: Readonly<{
  durationS: number;
  key: string;
  bpm: string;
  timeSignature: string;
}> = {
  durationS: 240,
  key: "Em",
  bpm: "120",
  timeSignature: "4/4",
};

/** The fields compared for "unsaved changes" and listed in the stash, in form order. */
export const SONG_FIELDS: readonly SongField[] = [
  "title",
  "artist",
  "duration",
  "key",
  "keyNotation",
  "bpm",
  "timeSignature",
  "tags",
  "notes",
  "defaultArrangementId",
];

/** `225` → `3:45`. */
export function formatDuration(seconds: number): string {
  const m = Math.floor(seconds / 60);
  const s = seconds % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

/**
 * `""` → `null` (unknown); `3:45` → 225; `225` → 225. `undefined` if not understood (the range
 * 1–7200 is checked by the backend).
 */
export function parseDuration(text: string): number | null | undefined {
  const v = text.trim();
  if (v === "") return null;
  const mmss = /^(\d{1,4}):([0-5]\d)$/.exec(v);
  if (mmss) return Number(mmss[1]) * 60 + Number(mmss[2]);
  if (/^\d{1,6}$/.test(v)) return Number(v);
  return undefined;
}

/** Comma-separated tags → list (trimmed, blanks dropped). */
export function parseTags(text: string): string[] {
  return text
    .split(",")
    .map((s) => s.trim())
    .filter((s) => s !== "");
}

/** Decimal comma → point (the backend reads `92.5`). */
export function normalizeBpm(text: string): string {
  return text.trim().replace(",", ".");
}

/** Trimmed text or `null` when blank. */
function orNull(text: string): string | null {
  const v = text.trim();
  return v === "" ? null : v;
}

// ---------------------------------------------------------------------------------------------
// Key notation (owner decision 2026-12-07, ADR-0018; functions in keyNotation.ts): the notation
// in effect on this computer (personal choice, else the band setting). Stored keys stay
// canonical English (`B`, `Bb`, `F#m`); in German notation the form shows and reads B
// natural as `H` and B flat as `B`. The form's notation always equals the effective one, so
// switching it never counts as an unsaved change; the key text is re-spelled instead, keeping
// its meaning.

export { convertKeyText, displayKey } from "./keyNotation.js";

export function songFormFromDetail(
  d: SongDetail,
  locale: Locale,
  notation: KeyNotation = "english",
): SongForm {
  return {
    title: d.title,
    artist: d.artist ?? "",
    duration: d.durationS === null ? "" : formatDuration(d.durationS),
    key: displayKey(d.key, notation),
    keyNotation: notation,
    bpm: d.bpm === null ? "" : formatBpm(d.bpm, locale),
    timeSignature: d.timeSignature ?? "",
    tags: d.tags.join(", "),
    notes: d.notes ?? "",
    defaultArrangementId: d.defaultArrangementId,
  };
}

/** The form of a new song: blank, with `NEW_SONG_DEFAULTS` filled in (key in `notation`). */
export function newSongForm(notation: KeyNotation = "english", locale: Locale = "en"): SongForm {
  return {
    ...EMPTY_SONG_FORM,
    duration: formatDuration(NEW_SONG_DEFAULTS.durationS),
    key: displayKey(NEW_SONG_DEFAULTS.key, notation),
    keyNotation: notation,
    bpm: formatBpm(NEW_SONG_DEFAULTS.bpm, locale),
    timeSignature: NEW_SONG_DEFAULTS.timeSignature,
  };
}

export function sameSongForm(a: SongForm, b: SongForm): boolean {
  return SONG_FIELDS.every((f) => a[f] === b[f]);
}

/**
 * The IPC input for `form`, or the field errors found before sending (the duration format;
 * everything else is checked by the backend). `create`: no default arrangement.
 */
export function songInputFromForm(
  form: SongForm,
  create: boolean,
): { input: SongInput } | { errors: FieldErrors } {
  const durationS = parseDuration(form.duration);
  if (durationS === undefined) {
    return {
      errors: {
        duration: [{ field: "durationS", code: "unparsable", problem: "" }],
      },
    };
  }
  const notes = form.notes.trim() === "" ? null : form.notes;
  return {
    input: {
      title: form.title.trim(),
      artist: orNull(form.artist),
      durationS,
      key: orNull(form.key),
      keyNotation: form.keyNotation,
      bpm: form.bpm.trim() === "" ? null : normalizeBpm(form.bpm),
      timeSignature: orNull(form.timeSignature),
      tags: parseTags(form.tags),
      notes,
      defaultArrangementId: create ? null : orNull(form.defaultArrangementId),
    },
  };
}

/** The arrangement form as typed. */
export interface ArrangementForm {
  name: string;
  keyOverride: string;
  keyNotation: KeyNotation;
  bpmOverride: string;
  notes: string;
}

export type ArrangementField = keyof ArrangementForm;

const ARRANGEMENT_FIELDS: readonly ArrangementField[] = [
  "name",
  "keyOverride",
  "keyNotation",
  "bpmOverride",
  "notes",
];

export const EMPTY_ARRANGEMENT_FORM: ArrangementForm = {
  name: "",
  keyOverride: "",
  keyNotation: "english",
  bpmOverride: "",
  notes: "",
};

export function arrangementFormFromDetail(
  a: ArrangementDetail,
  locale: Locale,
  notation: KeyNotation = "english",
): ArrangementForm {
  return {
    name: a.name,
    keyOverride: displayKey(a.keyOverride, notation),
    keyNotation: notation,
    bpmOverride: a.bpmOverride === null ? "" : formatBpm(a.bpmOverride, locale),
    notes: a.notes ?? "",
  };
}

export function sameArrangementForm(a: ArrangementForm, b: ArrangementForm): boolean {
  return ARRANGEMENT_FIELDS.every((f) => a[f] === b[f]);
}

export function arrangementInputFromForm(form: ArrangementForm): ArrangementInput {
  return {
    name: form.name.trim(),
    keyOverride: orNull(form.keyOverride),
    keyNotation: form.keyNotation,
    bpmOverride: form.bpmOverride.trim() === "" ? null : normalizeBpm(form.bpmOverride),
    notes: form.notes.trim() === "" ? null : form.notes,
  };
}

// ---------------------------------------------------------------------------------------------
// Field errors

/** Field errors by form field (`durationS` → `duration`, `tags[2]` → `tags`). */
export type FieldErrors = Readonly<Record<string, readonly FieldError[]>>;

const FIELD_ALIASES: Readonly<Record<string, string>> = {
  durationS: "duration",
};

/** The form field a backend field error belongs to. */
export function formFieldOf(field: string): string {
  const base = field.replace(/\[\d+\]$/, "");
  return FIELD_ALIASES[base] ?? base;
}

/** Groups the field errors of an `invalid_input` error by form field. */
export function groupFieldErrors(error: CommandError): FieldErrors {
  const out: Record<string, FieldError[]> = {};
  for (const e of fieldErrorsOf(error)) {
    const f = formFieldOf(e.field);
    (out[f] ??= []).push(e);
  }
  return out;
}

const FIELD_HINTS: Readonly<Record<string, MessageKey>> = {
  duration: "fieldHint.duration",
  key: "fieldHint.key",
  keyOverride: "fieldHint.key",
  bpm: "fieldHint.bpm",
  bpmOverride: "fieldHint.bpm",
  timeSignature: "fieldHint.timeSignature",
  tags: "fieldHint.tags",
  title: "fieldHint.title",
};

const CODE_KEYS: Readonly<Record<string, MessageKey>> = {
  empty: "fieldError.empty",
  too_long: "fieldError.too_long",
  out_of_range: "fieldError.out_of_range",
  duplicate: "fieldError.duplicate",
  unparsable: "fieldError.unparsable",
  not_allowed: "fieldError.not_allowed",
  invalid: "fieldError.invalid",
};

/** Localized messages for one form field (generic text by code, then the field's hint). */
export function fieldMessages(
  locale: Locale,
  field: string,
  errors: readonly FieldError[] | undefined,
): string[] {
  if (errors === undefined || errors.length === 0) return [];
  const lines = [
    ...new Set(errors.map((e) => t(locale, CODE_KEYS[e.code] ?? "fieldError.invalid"))),
  ];
  const hint = FIELD_HINTS[field];
  // "Empty" needs no format hint; every other problem does.
  if (hint !== undefined && errors.some((e) => e.code !== "empty")) lines.push(t(locale, hint));
  return lines;
}

/** Field errors that no form field shows (listed in the form's notice instead). */
export function otherFieldLines(
  locale: Locale,
  errors: FieldErrors,
  shown: readonly string[],
): string[] {
  return Object.entries(errors)
    .filter(([field]) => !shown.includes(field))
    .flatMap(([field, list]) =>
      list.map((e) => t(locale, "fieldError.other", { field, problem: e.problem || e.code })),
    );
}

function withoutField(errors: FieldErrors, field: string): FieldErrors {
  if (!(field in errors)) return errors;
  const { [field]: _gone, ...rest } = errors;
  return rest;
}

// ---------------------------------------------------------------------------------------------
// Arrangement form state

export type ArrangementMode = "create" | "edit" | "duplicate";

export interface ArrangementEdit {
  mode: ArrangementMode;
  /** edit/duplicate: the arrangement it starts from. */
  targetId: string | null;
  /** Name of the target when the form opened (headings). */
  targetName: string;
  /** edit: revision of the target the form was loaded from. */
  revision: string | null;
  base: ArrangementForm;
  form: ArrangementForm;
  errors: FieldErrors;
  notice: Notice | null;
  stale: boolean;
}

export function openArrangementCreate(notation: KeyNotation = "english"): ArrangementEdit {
  const form = { ...EMPTY_ARRANGEMENT_FORM, keyNotation: notation };
  return {
    mode: "create",
    targetId: null,
    targetName: "",
    revision: null,
    base: form,
    form,
    errors: {},
    notice: null,
    stale: false,
  };
}

export function openArrangementEdit(
  a: ArrangementDetail,
  locale: Locale,
  notation: KeyNotation = "english",
): ArrangementEdit {
  const form = arrangementFormFromDetail(a, locale, notation);
  return {
    mode: "edit",
    targetId: a.id,
    targetName: a.name,
    revision: a.revision,
    base: form,
    form,
    errors: {},
    notice: null,
    stale: false,
  };
}

/** Duplicate: only the name is asked; it starts as "<name> (copy)" (localized). */
export function openArrangementDuplicate(
  a: ArrangementDetail,
  locale: Locale,
  notation: KeyNotation = "english",
): ArrangementEdit {
  const form = {
    ...EMPTY_ARRANGEMENT_FORM,
    keyNotation: notation,
    name: t(locale, "arrangements.copyName", { name: a.name }),
  };
  return {
    mode: "duplicate",
    targetId: a.id,
    targetName: a.name,
    revision: null,
    base: form,
    form,
    errors: {},
    notice: null,
    stale: false,
  };
}

export function setArrangementField<K extends ArrangementField>(
  e: ArrangementEdit,
  field: K,
  value: ArrangementForm[K],
): ArrangementEdit {
  return { ...e, form: { ...e.form, [field]: value }, errors: withoutField(e.errors, field) };
}

/**
 * Whether the arrangement form holds something the user typed. A duplicate's suggested name and
 * an untouched edit form do not count; a new arrangement counts as soon as anything is typed.
 */
export function arrangementDirty(e: ArrangementEdit | null): boolean {
  return e !== null && !sameArrangementForm(e.form, e.base);
}

/** A refused arrangement save: the form stays as typed. */
export function arrangementFailed(
  e: ArrangementEdit,
  error: CommandError,
  locale: Locale,
): ArrangementEdit {
  if (error.code === "invalid_input") {
    return {
      ...e,
      errors: groupFieldErrors(error),
      notice: { kind: "error", lines: [t(locale, "editor.fixFields")] },
      stale: false,
    };
  }
  if (error.code === "stale_record") {
    return {
      ...e,
      errors: {},
      notice: { kind: "error", lines: [t(locale, "arrangements.stale")] },
      stale: true,
    };
  }
  return { ...e, notice: errorNotice(error, locale) };
}

/**
 * The song was loaded again while the arrangement form is open: an edit form takes the current
 * revision (the user saw the current name in the notice) and keeps the typed values; a vanished
 * target keeps the values and says so.
 */
export function arrangementReloaded(
  e: ArrangementEdit,
  detail: SongDetail,
  locale: Locale,
): ArrangementEdit {
  if (e.mode === "create") return e;
  const target = detail.arrangements.find((a) => a.id === e.targetId);
  if (target === undefined) {
    return {
      ...e,
      notice: { kind: "error", lines: [t(locale, "arrangements.gone")] },
      stale: false,
    };
  }
  if (e.mode === "duplicate" || !e.stale) return e;
  return {
    ...e,
    revision: target.revision,
    notice: { kind: "info", lines: [t(locale, "arrangements.reloaded", { name: target.name })] },
    stale: false,
  };
}

// ---------------------------------------------------------------------------------------------
// Song editor state

export type EditorBusy = "load" | "save" | "arrangement" | null;

export interface SongEditorState {
  /** `null`: a new song (not created yet). */
  songId: string | null;
  /** The loaded song (arrangement list, names); `null` before the first load / for a new song. */
  detail: SongDetail | null;
  /** Revision of the song the form's `base` came from (sent with the save). */
  revision: string | null;
  base: SongForm;
  form: SongForm;
  errors: FieldErrors;
  notice: Notice | null;
  /** The last save was refused as stale: offer "load the current version". */
  stale: boolean;
  /** The fields the user had changed, kept after a reload (shown next to the loaded version). */
  stash: Partial<SongForm> | null;
  busy: EditorBusy;
  /** Loading failed (e.g. the song is gone). */
  loadError: CommandError | null;
  arrangement: ArrangementEdit | null;
}

const BLANK_EDITOR: SongEditorState = {
  songId: null,
  detail: null,
  revision: null,
  base: EMPTY_SONG_FORM,
  form: EMPTY_SONG_FORM,
  errors: {},
  notice: null,
  stale: false,
  stash: null,
  busy: null,
  loadError: null,
  arrangement: null,
};

/** A blank editor whose forms use `notation` (the remembered preference). */
function blankEditor(notation: KeyNotation): SongEditorState {
  const form = { ...EMPTY_SONG_FORM, keyNotation: notation };
  return { ...BLANK_EDITOR, base: form, form };
}

/**
 * The editor of a new song, prefilled with `NEW_SONG_DEFAULTS`. They are its base, so an
 * untouched new song has no unsaved changes; a cleared value is sent as "none".
 */
export function newSongEditor(
  notation: KeyNotation = "english",
  locale: Locale = "en",
): SongEditorState {
  const form = newSongForm(notation, locale);
  return { ...BLANK_EDITOR, base: form, form };
}

export function loadingEditor(songId: string, notation: KeyNotation = "english"): SongEditorState {
  return { ...blankEditor(notation), songId, busy: "load" };
}

/** The editor's key notation (the preference it was opened with or last switched to). */
export function editorNotation(s: SongEditorState): KeyNotation {
  return s.base.keyNotation;
}

function withNotation<F extends { keyNotation: KeyNotation }>(
  form: F,
  keyField: keyof F & ("key" | "keyOverride"),
  to: KeyNotation,
): F {
  const text = String(form[keyField]);
  return { ...form, [keyField]: convertKeyText(text, form.keyNotation, to), keyNotation: to };
}

/**
 * Switches the key notation of the whole editor (song form, its loaded version, kept values and
 * an open arrangement form). Keys are re-spelled with the same meaning, so nothing becomes an
 * unsaved change and no stored key changes.
 */
export function setEditorNotation(s: SongEditorState, notation: KeyNotation): SongEditorState {
  if (editorNotation(s) === notation) return s;
  const from = editorNotation(s);
  const stash =
    s.stash === null
      ? null
      : {
          ...s.stash,
          ...(s.stash.key === undefined
            ? {}
            : { key: convertKeyText(s.stash.key, from, notation) }),
        };
  const a = s.arrangement;
  return {
    ...s,
    base: withNotation(s.base, "key", notation),
    form: withNotation(s.form, "key", notation),
    stash,
    arrangement:
      a === null
        ? null
        : {
            ...a,
            base: withNotation(a.base, "keyOverride", notation),
            form: withNotation(a.form, "keyOverride", notation),
          },
  };
}

export function songDirty(s: SongEditorState): boolean {
  return !sameSongForm(s.form, s.base) || s.stash !== null;
}

/** Unsaved changes anywhere in the editor (the navigation guard asks before leaving). */
export function editorDirty(s: SongEditorState | null): boolean {
  return s !== null && (songDirty(s) || arrangementDirty(s.arrangement));
}

export function setSongField<K extends SongField>(
  s: SongEditorState,
  field: K,
  value: SongForm[K],
): SongEditorState {
  return { ...s, form: { ...s.form, [field]: value }, errors: withoutField(s.errors, field) };
}

/** First load (or a load after an outside change): base and form from the song. */
export function editorLoaded(
  s: SongEditorState,
  detail: SongDetail,
  locale: Locale,
): SongEditorState {
  const form = songFormFromDetail(detail, locale, editorNotation(s));
  return {
    ...s,
    songId: detail.id,
    detail,
    revision: detail.revision,
    base: form,
    form,
    busy: null,
    loadError: null,
  };
}

/**
 * A newer version of the song arrived while the editor is open (after an arrangement edit, an
 * undo, a reload): the arrangement list follows; the song form follows only if it has no
 * unsaved changes – otherwise it keeps its values and its old revision, so a save is checked
 * against the version the user started from.
 */
export function editorRefreshed(
  s: SongEditorState,
  detail: SongDetail,
  locale: Locale,
): SongEditorState {
  const arrangement =
    s.arrangement === null ? null : arrangementReloaded(s.arrangement, detail, locale);
  if (songDirty(s)) return { ...s, detail, busy: null, arrangement };
  return { ...editorLoaded(s, detail, locale), arrangement };
}

export function editorLoadFailed(s: SongEditorState, error: CommandError): SongEditorState {
  return { ...s, busy: null, loadError: error };
}

export function editorBusy(s: SongEditorState, busy: EditorBusy): SongEditorState {
  return { ...s, busy };
}

/** The song was saved (created or updated): the form shows what is stored now. */
export function editorSaved(
  s: SongEditorState,
  detail: SongDetail,
  locale: Locale,
): SongEditorState {
  const loaded = editorLoaded(s, detail, locale);
  // Kept values the save did not include stay visible (never dropped by an unrelated save).
  const rest: Partial<SongForm> = {};
  if (s.stash !== null) {
    for (const f of SONG_FIELDS) {
      const v = s.stash[f];
      if (v !== undefined && v !== loaded.base[f]) Object.assign(rest, { [f]: v });
    }
  }
  return {
    ...loaded,
    errors: {},
    notice: null,
    stale: false,
    stash: Object.keys(rest).length > 0 ? rest : null,
  };
}

/** Whether the form differs from the loaded version (what a save would send). */
export function formChanged(s: SongEditorState): boolean {
  return !sameSongForm(s.form, s.base);
}

/** A refused save: the typed values stay. */
export function editorSaveFailed(
  s: SongEditorState,
  error: CommandError,
  locale: Locale,
): SongEditorState {
  const base = { ...s, busy: null };
  if (error.code === "invalid_input") {
    return {
      ...base,
      errors: groupFieldErrors(error),
      notice: { kind: "error", lines: [t(locale, "editor.fixFields")] },
      stale: false,
    };
  }
  if (error.code === "stale_record") {
    return {
      ...base,
      errors: {},
      notice: { kind: "error", lines: [t(locale, "editor.stale")] },
      stale: true,
    };
  }
  return { ...base, notice: errorNotice(error, locale) };
}

/** Local field errors found before sending (nothing was sent). */
export function editorInvalid(
  s: SongEditorState,
  errors: FieldErrors,
  locale: Locale,
): SongEditorState {
  return {
    ...s,
    errors,
    notice: { kind: "error", lines: [t(locale, "editor.fixFields")] },
  };
}

/** The fields the user changed in `form` compared with `base`. */
export function changedFields(form: SongForm, base: SongForm): Partial<SongForm> {
  const out: Partial<SongForm> = {};
  for (const f of SONG_FIELDS) if (form[f] !== base[f]) Object.assign(out, { [f]: form[f] });
  return out;
}

/**
 * "Load the current version" after a stale refusal: the form shows the stored version; the
 * fields the user had changed move to the stash (kept visible until applied or discarded).
 * Fields the user did not touch are not stashed, so re-applying never reverts someone else's
 * change to them.
 */
export function editorReloaded(
  s: SongEditorState,
  detail: SongDetail,
  locale: Locale,
): SongEditorState {
  const loaded = editorLoaded(s, detail, locale);
  const mine = changedFields(s.form, s.base);
  const stash = Object.keys(changedFields({ ...loaded.base, ...mine }, loaded.base)).length
    ? mine
    : null;
  return {
    ...loaded,
    errors: {},
    stash,
    stale: false,
    arrangement: s.arrangement === null ? null : arrangementReloaded(s.arrangement, detail, locale),
    notice: stash ? { kind: "info", lines: [t(locale, "editor.reloaded")] } : null,
  };
}

/** The stashed fields that differ from the loaded version (what the user would re-apply). */
export function stashDiff(s: SongEditorState): SongField[] {
  const stash = s.stash;
  if (stash === null) return [];
  return SONG_FIELDS.filter((f) => f in stash && stash[f] !== s.base[f]);
}

/**
 * Applies the stashed values on top of the loaded version (the save then uses the new
 * revision). A default arrangement that no longer exists falls back to the stored one.
 */
export function applyStash(s: SongEditorState): SongEditorState {
  if (s.stash === null) return s;
  const form: SongForm = { ...s.base, ...s.stash };
  if (!s.detail?.arrangements.some((a) => a.id === form.defaultArrangementId)) {
    form.defaultArrangementId = s.base.defaultArrangementId;
  }
  return { ...s, form, stash: null, notice: null };
}

/** The user discards the stashed values explicitly. */
export function discardStash(s: SongEditorState): SongEditorState {
  return { ...s, stash: null, notice: null };
}

// ---------------------------------------------------------------------------------------------
// Delete confirmation

export type DeleteTarget =
  | { kind: "song"; id: string; revision: string; name: string }
  | { kind: "arrangement"; id: string; revision: string; name: string };

export interface DeleteDialog {
  target: DeleteTarget;
  /** `null` while loading. */
  usage: Usage | null;
  busy: boolean;
  notice: Notice | null;
}

/**
 * Whether the backend refuses the delete (same rule as `Usage::blocks_delete`). Sets do not
 * block (ADR-0017 amendment M3.4a): the delete removes those set entries in the same undoable
 * step; the dialog lists them.
 */
export function blocksDelete(u: Usage): boolean {
  return u.isDefaultArrangement || u.pageDrafts > 0;
}

/** What goes to the trash with it (lines with a count > 0; the arrangement count for songs). */
export function trashLines(locale: Locale, target: DeleteTarget, u: Usage): string[] {
  const lines: string[] = [];
  if (target.kind === "song") lines.push(t(locale, "delete.arrangements", { n: u.arrangements }));
  lines.push(t(locale, "delete.pages", { n: u.pages }));
  if (u.personalContents > 0) lines.push(t(locale, "delete.personal", { n: u.personalContents }));
  return lines;
}

/** The shows whose sets lose the entries (a line after the list of sets; none without shows). */
export function setShowLines(locale: Locale, u: Usage): string[] {
  return u.shows.length > 0
    ? [t(locale, "delete.inShows", { names: u.shows.map((s) => s.name).join(", ") })]
    : [];
}

/** Why the delete is blocked. */
export function blockerLines(locale: Locale, u: Usage): string[] {
  const lines: string[] = [];
  if (u.isDefaultArrangement) lines.push(t(locale, "delete.blockedDefault"));
  if (u.pageDrafts > 0) lines.push(t(locale, "delete.blockedDrafts", { n: u.pageDrafts }));
  return lines;
}

// ---------------------------------------------------------------------------------------------
// Undo and trash texts

/** "Song “X” changed" etc. (names as they were at the time of the edit). */
export function actionText(locale: Locale, e: UndoEntry): string {
  return t(locale, `action.${e.action}`, {
    song: e.songTitle ?? "",
    arrangement: e.arrangementName ?? "",
    band: e.bandName ?? "",
    page: e.pageNumber ?? "",
    set: e.setName ?? "",
    show: e.showName ?? "",
    file: e.assetName ?? "",
    member: e.memberName ?? "",
  });
}

/**
 * What a trash item is: "Song “X”", "Arrangement “A” of “X”", "Page 2 of “A” (“X”)", "Set “S”"
 * or "Show “W”".
 */
export function trashItemText(locale: Locale, e: UndoEntry): string {
  const song = e.songTitle ?? "";
  const arrangement = e.arrangementName ?? "";
  if (e.action === "delete_page") {
    return t(locale, "trash.page", { song, arrangement, page: e.pageNumber ?? "" });
  }
  if (e.action === "delete_set") return t(locale, "trash.set", { set: e.setName ?? "" });
  if (e.action === "delete_show") return t(locale, "trash.show", { show: e.showName ?? "" });
  if (e.action === "delete_member") {
    return t(locale, "trash.member", { member: e.memberName ?? "" });
  }
  if (e.action === "delete_personal_content") {
    return t(locale, "trash.personal", { member: e.memberName ?? "", song });
  }
  return e.arrangementName === null
    ? t(locale, "trash.song", { song })
    : t(locale, "trash.arrangement", { song, arrangement });
}

export function formatWhen(locale: Locale, atMs: number): string {
  return new Intl.DateTimeFormat(locale, { dateStyle: "medium", timeStyle: "short" }).format(
    new Date(atMs),
  );
}

/** The notice after an edit, with its undo button (when the edit can be undone). */
export interface UndoOffer {
  entry: UndoEntry;
  text: string;
}

export function undoOffer(locale: Locale, entry: UndoEntry | null): UndoOffer | null {
  return entry === null ? null : { entry, text: actionText(locale, entry) };
}

// ---------------------------------------------------------------------------------------------
// Ctrl+Z

/** The parts of a keyboard event the undo shortcut looks at. */
export interface KeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

/** Ctrl+Z (Cmd+Z on macOS), without Shift/Alt (Ctrl+Shift+Z would be redo; there is none). */
export function isUndoShortcut(e: KeyLike): boolean {
  return (e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "z";
}

/** The parts of an event target the rule looks at. */
export interface TargetLike {
  tagName?: string;
  type?: string;
  isContentEditable?: boolean;
}

const NON_TEXT_INPUTS = new Set([
  "button",
  "checkbox",
  "radio",
  "submit",
  "reset",
  "range",
  "color",
  "file",
  "image",
]);

/**
 * Whether the focus is in a text field (there Ctrl+Z undoes typing, not a library edit): text
 * inputs, text areas, selects and editable content.
 */
export function isTextField(target: TargetLike | null): boolean {
  if (target === null) return false;
  if (target.isContentEditable === true) return true;
  const tag = (target.tagName ?? "").toUpperCase();
  if (tag === "TEXTAREA" || tag === "SELECT") return true;
  if (tag === "INPUT") return !NON_TEXT_INPUTS.has((target.type ?? "text").toLowerCase());
  return false;
}
