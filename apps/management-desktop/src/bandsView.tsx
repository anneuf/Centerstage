// Bands in the app (M3.3h): the welcome screen of an empty library (create a band or import
// band data) and the "create a band" dialog (the band name field of the settings is in
// views.tsx).
// Presentational; state and IPC in App.tsx, pure logic in bandsModel.ts. Rendered by the tests
// with renderToStaticMarkup.
import { useEffect, useRef } from "react";
import { LOCALES, t, type Locale } from "./i18n.js";
import type { KeyNotation } from "./ipc.js";
import { ModalDialog, TextField } from "./editView.js";
import { sameNameExists, type BandForm } from "./bandsModel.js";
import type { Notice } from "./viewModel.js";
import { NoticeBox } from "./views.js";

export function WelcomeView(p: {
  locale: Locale;
  importing: boolean;
  onCreate: () => void;
  onImport: () => void;
  /** Opens "Join a band" (M4.5b); absent: not offered. */
  onJoin?: (() => void) | undefined;
}) {
  const { locale } = p;
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);
  return (
    <section className="welcome" aria-labelledby="welcome-title">
      <h1 id="welcome-title" tabIndex={-1} ref={heading}>
        {t(locale, "welcome.title")}
      </h1>
      <p className="intro">{t(locale, "welcome.text")}</p>
      <ul className="welcome-choices">
        <li>
          <button type="button" className="primary large" onClick={p.onCreate}>
            {t(locale, "band.create")}
          </button>
          <p className="hint">{t(locale, "welcome.createHint")}</p>
        </li>
        <li>
          <button type="button" className="large" disabled={p.importing} onClick={p.onImport}>
            {t(locale, "import.button")}
          </button>
          <p className="hint">{t(locale, "welcome.importHint")}</p>
        </li>
        {p.onJoin && (
          <li>
            <button type="button" className="large" onClick={p.onJoin}>
              {t(locale, "join.menu")}
            </button>
            <p className="hint">{t(locale, "welcome.joinHint")}</p>
          </li>
        )}
      </ul>
    </section>
  );
}

export interface CreateBandDialogProps {
  locale: Locale;
  form: BandForm;
  /** Names of the bands in the library (a hint when the new name repeats one). */
  existing: readonly string[];
  busy: boolean;
  /** Messages for the name field (from `invalid_input`). */
  nameMessages: readonly string[];
  notice: Notice | null;
  onChange: (form: BandForm) => void;
  onCreate: () => void;
  onCancel: () => void;
}

export function CreateBandDialog(p: CreateBandDialogProps) {
  const { locale, form } = p;
  const repeats = sameNameExists(form.name, p.existing);
  return (
    <ModalDialog
      id="create-band"
      title={t(locale, "createBand.title")}
      onCancel={() => !p.busy && p.onCancel()}
    >
      <form
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          if (!p.busy) p.onCreate();
        }}
      >
        <p className="hint">{t(locale, "createBand.intro")}</p>
        {p.notice && <NoticeBox notice={p.notice} />}
        <TextField
          id="create-band-name"
          label={t(locale, "createBand.name")}
          value={form.name}
          onChange={(name) => p.onChange({ ...form, name })}
          required={t(locale, "editor.required")}
          messages={p.nameMessages}
          {...(repeats ? { hint: t(locale, "createBand.sameName") } : {})}
          disabled={p.busy}
          wide
        />
        <div className="form-field">
          <label htmlFor="create-band-locale">{t(locale, "createBand.locale")}</label>
          <select
            id="create-band-locale"
            value={form.locale}
            disabled={p.busy}
            aria-describedby="create-band-locale-hint"
            onChange={(e) => {
              const l = LOCALES.find((x) => x === e.target.value);
              if (l) p.onChange({ ...form, locale: l });
            }}
          >
            {LOCALES.map((l) => (
              <option key={l} value={l} lang={l}>
                {t(locale, `locale.${l}`)}
              </option>
            ))}
          </select>
          <span id="create-band-locale-hint" className="field-hint">
            {t(locale, "createBand.localeHint")}
          </span>
        </div>
        <div className="form-field">
          <label htmlFor="create-band-notation">{t(locale, "settings.bandKeyNotation")}</label>
          <select
            id="create-band-notation"
            value={form.keyNotation}
            disabled={p.busy}
            aria-describedby="create-band-notation-hint"
            onChange={(e) =>
              p.onChange({
                ...form,
                keyNotation: (e.target.value === "german" ? "german" : "english") as KeyNotation,
              })
            }
          >
            <option value="english">{t(locale, "keyNotation.english")}</option>
            <option value="german">{t(locale, "keyNotation.german")}</option>
          </select>
          <span id="create-band-notation-hint" className="field-hint">
            {t(locale, "settings.bandKeyNotationHint")}
          </span>
        </div>
        <div className="form-actions">
          <button type="submit" className="primary" disabled={p.busy}>
            {p.busy ? t(locale, "createBand.creating") : t(locale, "createBand.create")}
          </button>
          <button type="button" disabled={p.busy} onClick={p.onCancel}>
            {t(locale, "createBand.cancel")}
          </button>
        </div>
      </form>
    </ModalDialog>
  );
}
