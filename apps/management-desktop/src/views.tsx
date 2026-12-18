// Presentational components of the desktop shell (no IPC, no state): rendered by App and by
// the tests (renderToStaticMarkup).
import { useRef, useState, type ReactNode } from "react";
import type { Voice } from "@cs/contracts";
import { asLocale, LOCALES, t, type Locale } from "./i18n.js";
import type {
  AppInfo,
  BandEntry,
  BandSettingsDetail,
  KeyNotation,
  LibrarySummary,
  SongRow,
} from "./ipc.js";
import { bandNotation, type KeyNotationPreference } from "./keyNotation.js";
import { filterSongs, songRowView, summaryItems, type Notice } from "./viewModel.js";

export type View = "library" | "setsShows" | "members" | "trash" | "settings";

export const VIEWS: readonly {
  id: View;
  label: "nav.library" | "nav.setsShows" | "nav.members" | "nav.trash" | "nav.settings";
}[] = [
  { id: "library", label: "nav.library" },
  { id: "setsShows", label: "nav.setsShows" },
  { id: "members", label: "nav.members" },
  { id: "trash", label: "nav.trash" },
  { id: "settings", label: "nav.settings" },
];

export function NoticeBox({ notice }: { notice: Notice }) {
  const { action } = notice;
  return (
    <div className={`notice notice-${notice.kind}${action ? " notice-with-action" : ""}`}>
      <div className="notice-lines">
        {notice.lines.map((line, i) => (
          <p key={i}>{line}</p>
        ))}
      </div>
      {action && (
        <button type="button" aria-label={action.ariaLabel} onClick={action.onClick}>
          {action.label}
        </button>
      )}
    </div>
  );
}

export interface FrameProps {
  locale: Locale;
  view: View;
  onView: (view: View) => void;
  bands: readonly BandEntry[];
  bandId: string | null;
  onBand: (bandId: string) => void;
  importing: boolean;
  onImport: () => void;
  /** Opens the "create a band" dialog (M3.3h); absent: no button. */
  onCreateBand?: (() => void) | undefined;
  /**
   * Opens the teleprompter window of the current band (M3.7c; it resumes the stored session);
   * absent: no button.
   */
  onTeleprompter?: (() => void) | undefined;
  /** Opens the "join a band" dialog (M4.5b); absent: no button. */
  onJoinBand?: (() => void) | undefined;
  /** The current band's sync status (M4.5b); absent: not shown. */
  syncStatus?: ReactNode | undefined;
  /** An import preview is open: navigation, band switcher and import wait for it. */
  locked?: boolean;
  /** Result of the last import or action (announced to screen readers). */
  notice: Notice | null;
  children: ReactNode;
}

export function Frame(p: FrameProps) {
  const { locale } = p;
  return (
    <div className="app">
      <header className="topbar">
        <span className="brand">{t(locale, "app.name")}</span>
        <label className="band-switcher">
          <span>{t(locale, "band.label")}</span>
          <select
            value={p.bandId ?? ""}
            disabled={p.bands.length === 0 || p.locked === true}
            onChange={(e) => p.onBand(e.target.value)}
          >
            {p.bands.length === 0 && <option value="">{t(locale, "band.none")}</option>}
            {p.bands.map((b) => (
              <option key={b.id} value={b.id}>
                {b.name}
              </option>
            ))}
          </select>
        </label>
        {p.syncStatus}
        <div className="topbar-actions">
          {p.onTeleprompter && (
            <button
              type="button"
              className="topbar-teleprompter"
              aria-label={t(locale, "tp.menuLabel")}
              title={t(locale, "tp.menuLabel")}
              disabled={p.locked === true}
              onClick={p.onTeleprompter}
            >
              {t(locale, "tp.menu")}
            </button>
          )}
          {p.onJoinBand && (
            <button
              type="button"
              className="topbar-join"
              disabled={p.importing || p.locked === true}
              onClick={p.onJoinBand}
            >
              {t(locale, "join.menu")}
            </button>
          )}
          {p.onCreateBand && (
            <button
              type="button"
              disabled={p.importing || p.locked === true}
              onClick={p.onCreateBand}
            >
              {t(locale, "band.createMenu")}
            </button>
          )}
          <button
            type="button"
            className="primary"
            disabled={p.importing || p.locked === true}
            onClick={p.onImport}
          >
            {t(locale, "import.button")}
          </button>
        </div>
      </header>
      <div className="body">
        <nav aria-label={t(locale, "nav.label")} className="sidebar">
          <ul>
            {VIEWS.map((v) => (
              <li key={v.id}>
                <button
                  type="button"
                  aria-current={p.view === v.id && p.locked !== true ? "page" : undefined}
                  disabled={p.locked === true}
                  onClick={() => p.onView(v.id)}
                >
                  {t(locale, v.label)}
                </button>
              </li>
            ))}
          </ul>
        </nav>
        <main className="content">
          <div role="status" aria-live="polite" className="live-region">
            {p.importing && (
              <NoticeBox notice={{ kind: "info", lines: [t(locale, "import.busy")] }} />
            )}
            {!p.importing && p.notice && <NoticeBox notice={p.notice} />}
          </div>
          {p.children}
        </main>
      </div>
    </div>
  );
}

export function EmptyState({
  locale,
  importing,
  onImport,
}: {
  locale: Locale;
  importing: boolean;
  onImport: () => void;
}) {
  return (
    <section className="empty" aria-labelledby="empty-title">
      <h1 id="empty-title">{t(locale, "empty.title")}</h1>
      <p>{t(locale, "empty.text")}</p>
      <button type="button" className="primary large" disabled={importing} onClick={onImport}>
        {t(locale, "import.button")}
      </button>
    </section>
  );
}

export function SummaryList({ locale, summary }: { locale: Locale; summary: LibrarySummary }) {
  return (
    <section aria-labelledby="summary-title">
      <h2 id="summary-title">{t(locale, "library.summary")}</h2>
      <dl className="summary">
        {summaryItems(summary).map((item) => (
          <div key={item.id} className="summary-item">
            <dt>{t(locale, item.key)}</dt>
            <dd>{item.value}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

export function SongList({
  locale,
  songs,
  query,
  onQuery,
  onOpenSong,
  onNewSong,
  keyNotation = "english",
}: {
  locale: Locale;
  songs: readonly SongRow[];
  query: string;
  onQuery: (query: string) => void;
  /** The notation in effect (ADR-0018); stored keys are English. */
  keyNotation?: KeyNotation | undefined;
  /** Editing (M3.2c): the title opens the song editor. */
  onOpenSong?: ((songId: string) => void) | undefined;
  onNewSong?: (() => void) | undefined;
}) {
  const shown = filterSongs(songs, query);
  return (
    <section aria-labelledby="songs-title">
      <div className="section-head">
        <h2 id="songs-title">{t(locale, "library.songs")}</h2>
        {onNewSong && (
          <button type="button" className="primary" onClick={onNewSong}>
            {t(locale, "songs.new")}
          </button>
        )}
      </div>
      {onOpenSong && songs.length > 0 && <p className="hint">{t(locale, "songs.openHint")}</p>}
      <div className="search">
        <label htmlFor="song-search">{t(locale, "songs.search")}</label>
        <input
          id="song-search"
          type="search"
          value={query}
          maxLength={200}
          placeholder={t(locale, "songs.searchHint")}
          autoComplete="off"
          spellCheck={false}
          onChange={(e) => onQuery(e.target.value)}
        />
        <span className="count">
          {t(locale, "songs.count", { shown: shown.length, total: songs.length })}
        </span>
      </div>
      {songs.length === 0 && <p>{t(locale, "songs.empty")}</p>}
      {songs.length > 0 && shown.length === 0 && (
        <p>{t(locale, "songs.noMatch", { query: query.trim() })}</p>
      )}
      {shown.length > 0 && (
        <table className="songs">
          <thead>
            <tr>
              <th scope="col">{t(locale, "songs.title")}</th>
              <th scope="col">{t(locale, "songs.artist")}</th>
              <th scope="col">{t(locale, "songs.key")}</th>
              <th scope="col" className="num">
                {t(locale, "songs.bpm")}
              </th>
              <th scope="col" className="num">
                {t(locale, "songs.arrangements")}
              </th>
            </tr>
          </thead>
          <tbody>
            {shown.map((row) => {
              const v = songRowView(row, locale, keyNotation);
              return (
                <tr key={v.id}>
                  <th scope="row">
                    {onOpenSong ? (
                      <button
                        type="button"
                        className="link-button"
                        onClick={() => onOpenSong(v.id)}
                      >
                        {v.title}
                      </button>
                    ) : (
                      v.title
                    )}
                  </th>
                  <td>{v.artist}</td>
                  <td>{v.key}</td>
                  <td className="num">{v.bpm}</td>
                  <td className="num">{v.arrangements}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </section>
  );
}

export interface LibraryViewProps {
  locale: Locale;
  info: AppInfo | null;
  bands: readonly BandEntry[] | null;
  summary: LibrarySummary | null;
  songs: readonly SongRow[] | null;
  query: string;
  onQuery: (query: string) => void;
  importing: boolean;
  onImport: () => void;
  /** Loading the band's data failed. */
  error: Notice | null;
  onOpenSong?: (songId: string) => void;
  onNewSong?: () => void;
  /** The notation in effect for the key column (ADR-0018). */
  keyNotation?: KeyNotation | undefined;
}

export function LibraryView(p: LibraryViewProps) {
  const { locale } = p;
  if (p.info?.libraryError) {
    return (
      <section className="unavailable" aria-labelledby="library-title">
        <h1 id="library-title">{t(locale, "library.title")}</h1>
        <NoticeBox
          notice={{
            kind: "error",
            lines: [
              t(locale, "library.unavailable"),
              t(locale, "error.detail", { message: p.info.libraryError }),
            ],
          }}
        />
      </section>
    );
  }
  if (p.bands === null) return <p>{t(locale, "library.loading")}</p>;
  if (p.bands.length === 0) {
    return <EmptyState locale={locale} importing={p.importing} onImport={p.onImport} />;
  }
  return (
    <div className="library">
      <h1>{t(locale, "library.title")}</h1>
      {p.error && <NoticeBox notice={p.error} />}
      {!p.error && (p.summary === null || p.songs === null) && (
        <p>{t(locale, "library.loading")}</p>
      )}
      {p.summary && p.summary.songs === 0 && p.onNewSong && (
        <div className="empty-band">
          <h2>{t(locale, "library.emptyBandTitle")}</h2>
          <p>{t(locale, "library.emptyBandNewSong")}</p>
          <p>{t(locale, "library.emptyBandImportText")}</p>
        </div>
      )}
      {p.summary && <SummaryList locale={locale} summary={p.summary} />}
      {p.songs && (
        <SongList
          locale={locale}
          songs={p.songs}
          query={p.query}
          onQuery={p.onQuery}
          onOpenSong={p.onOpenSong}
          onNewSong={p.onNewSong}
          keyNotation={p.keyNotation}
        />
      )}
    </div>
  );
}

export function PlaceholderView({ locale }: { locale: Locale }) {
  return (
    <section aria-labelledby="sets-title">
      <h1 id="sets-title">{t(locale, "setsShows.title")}</h1>
      <p>{t(locale, "setsShows.noBand")}</p>
    </section>
  );
}

/** The band part of the settings view (M3.2e, ADR-0018). */
export interface BandSettingsProps {
  /** The current band (`null`: no band in the library yet). */
  band: BandEntry | null;
  /** The loaded settings of `band` (`null` while loading or after an error). */
  detail: BandSettingsDetail | null;
  /** A change is being saved. */
  busy: boolean;
  /** Loading failed. */
  error: Notice | null;
  onKeyNotation: (notation: KeyNotation) => void;
  /** Renames the band (M3.3h); absent: the name is not shown as a field. */
  onRenameBand?: ((name: string) => Promise<BandRenameResult>) | undefined;
  /** Renames a voice (M3.3g); absent: names are read-only. */
  onRenameVoice?: ((voiceId: string, name: string) => Promise<VoiceRenameResult>) | undefined;
  /** The band's PDFs (M3.5b, "Sheets/PDFs"); absent: not shown. */
  pdfs?: ReactNode | undefined;
  /** Sharing the band (M4.5b, "Share this band"); absent: not shown. */
  sharing?: ReactNode | undefined;
}

/** Outcome of a voice rename: saved, or refused (`lines`: messages for the name field). */
export type VoiceRenameResult = { ok: true } | { ok: false; lines: string[] };

function asNotation(value: string): KeyNotation {
  return value === "german" ? "german" : "english";
}

function asPreference(value: string): KeyNotationPreference {
  return value === "german" || value === "english" ? value : "band";
}

export function SettingsView({
  locale,
  info,
  onLocale,
  keyNotation,
  onKeyNotation,
  band,
  device,
}: {
  locale: Locale;
  info: AppInfo | null;
  onLocale: (locale: Locale) => void;
  /** The personal choice on this computer: follow the band, or one notation (ADR-0018). */
  keyNotation: KeyNotationPreference;
  onKeyNotation: (preference: KeyNotationPreference) => void;
  /** The band settings (absent: the library is not open). */
  band?: BandSettingsProps | undefined;
  /** Device-wide sections after the band (M4.5b: host accounts, diagnostics). */
  device?: ReactNode | undefined;
}) {
  const bandLabel = t(locale, `keyNotation.${bandNotation(band?.band)}`);
  return (
    <section aria-labelledby="settings-title">
      <h1 id="settings-title">{t(locale, "settings.title")}</h1>
      <section aria-labelledby="settings-device">
        <h2 id="settings-device">{t(locale, "settings.deviceTitle")}</h2>
        <div className="field">
          <label htmlFor="locale">{t(locale, "settings.language")}</label>
          <select
            id="locale"
            value={locale}
            onChange={(e) => {
              const l = asLocale(e.target.value);
              if (l) onLocale(l);
            }}
          >
            {LOCALES.map((l) => (
              // Each language name in its own language; `lang` lets screen readers say it right.
              <option key={l} value={l} lang={l}>
                {t(locale, `locale.${l}`)}
              </option>
            ))}
          </select>
        </div>
        <div className="field">
          <label htmlFor="keyNotation">{t(locale, "label.keyNotation")}</label>
          <select
            id="keyNotation"
            value={keyNotation}
            aria-describedby="keyNotation-hint"
            onChange={(e) => onKeyNotation(asPreference(e.target.value))}
          >
            <option value="band">{t(locale, "keyNotation.band", { notation: bandLabel })}</option>
            <option value="english">{t(locale, "keyNotation.english")}</option>
            <option value="german">{t(locale, "keyNotation.german")}</option>
          </select>
          <span id="keyNotation-hint" className="field-hint">
            {t(locale, "settings.keyNotationHint")}
          </span>
        </div>
        {info && (
          <dl className="facts">
            <dt>{t(locale, "settings.dataDir")}</dt>
            <dd className="path">{info.dataDir}</dd>
            <dt>{t(locale, "settings.version")}</dt>
            <dd>
              {info.version}
              {info.debugBuild && ` (${t(locale, "settings.debug")})`}
            </dd>
          </dl>
        )}
      </section>
      {band && <BandSettingsSection locale={locale} {...band} />}
      {device}
    </section>
  );
}

function BandSettingsSection(p: BandSettingsProps & { locale: Locale }) {
  const { locale } = p;
  if (p.band === null) {
    return (
      <section aria-labelledby="settings-band">
        <h2 id="settings-band">{t(locale, "settings.bandTitleNone")}</h2>
        <p>{t(locale, "settings.noBand")}</p>
      </section>
    );
  }
  const detail = p.detail !== null && p.detail.bandId === p.band.id ? p.detail : null;
  return (
    <section aria-labelledby="settings-band">
      <h2 id="settings-band">{t(locale, "settings.bandTitle", { band: p.band.name })}</h2>
      {p.error && <NoticeBox notice={p.error} />}
      {!p.error && detail === null && <p>{t(locale, "settings.bandLoading")}</p>}
      {detail !== null && p.onRenameBand && (
        <BandNameField
          // Distinct from the voices' key: siblings with one key would be confused on update.
          key={`name-${detail.bandId}`}
          locale={locale}
          name={detail.name}
          busy={p.busy}
          onRename={p.onRenameBand}
        />
      )}
      {detail !== null && (
        <div className="field">
          <label htmlFor="bandKeyNotation">{t(locale, "settings.bandKeyNotation")}</label>
          <select
            id="bandKeyNotation"
            value={detail.keyNotation}
            disabled={p.busy}
            aria-busy={p.busy || undefined}
            aria-describedby="bandKeyNotation-hint"
            onChange={(e) => p.onKeyNotation(asNotation(e.target.value))}
          >
            <option value="english">{t(locale, "keyNotation.english")}</option>
            <option value="german">{t(locale, "keyNotation.german")}</option>
          </select>
          <span id="bandKeyNotation-hint" className="field-hint">
            {p.busy ? t(locale, "editor.saving") : t(locale, "settings.bandKeyNotationHint")}
          </span>
        </div>
      )}
      {detail !== null && detail.voicePalette.length > 0 && (
        <VoiceNames
          key={detail.bandId}
          locale={locale}
          voices={detail.voicePalette}
          busy={p.busy}
          onRename={p.onRenameVoice}
        />
      )}
      {p.sharing}
      {p.pdfs}
    </section>
  );
}

/**
 * The band's voices (M3.3g): colour (swatch and code) and an editable name. Enter or leaving
 * the field saves a changed name, Escape restores the saved one. A typed name stays in its
 * field until it is saved – also after a refusal (stale: the settings reload around it).
 */
function VoiceNames(p: {
  locale: Locale;
  voices: readonly Voice[];
  busy: boolean;
  onRename: BandSettingsProps["onRenameVoice"];
}) {
  const { locale } = p;
  const [typed, setTyped] = useState<Readonly<Record<string, string>>>({});
  const [errors, setErrors] = useState<Readonly<Record<string, readonly string[]>>>({});
  const forget = (id: string) => {
    setTyped(({ [id]: _t, ...rest }) => rest);
    setErrors(({ [id]: _e, ...rest }) => rest);
  };
  // One save at a time (Enter, then the blur that follows, must not save twice).
  const saving = useRef(false);
  const save = async (v: Voice) => {
    const name = typed[v.id];
    if (name === undefined || p.onRename === undefined || p.busy || saving.current) return;
    if (name.trim() === v.name) {
      forget(v.id);
      return;
    }
    saving.current = true;
    try {
      const r = await p.onRename(v.id, name);
      if (r.ok) forget(v.id);
      else setErrors((e) => ({ ...e, [v.id]: r.lines }));
    } finally {
      saving.current = false;
    }
  };
  return (
    <fieldset className="voices">
      <legend>{t(locale, "settings.voices")}</legend>
      <p className="field-hint" id="voices-hint">
        {t(locale, "settings.voicesHint")}
      </p>
      <ul className="voice-list">
        {p.voices.map((v, i) => {
          const id = `voice-name-${v.id}`;
          const lines = errors[v.id] ?? [];
          return (
            <li key={v.id} className="voice-row">
              <span className="voice-swatch" style={{ background: v.color }} aria-hidden="true" />
              <label htmlFor={id}>{t(locale, "settings.voiceLabel", { n: i + 1 })}</label>
              <input
                id={id}
                type="text"
                value={typed[v.id] ?? v.name}
                readOnly={p.onRename === undefined}
                aria-busy={p.busy || undefined}
                aria-invalid={lines.length > 0 || undefined}
                aria-describedby={`${id}-color${lines.length > 0 ? ` ${id}-error` : ""}`}
                onChange={(e) => {
                  const value = e.target.value;
                  setTyped((x) => ({ ...x, [v.id]: value }));
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    void save(v);
                  } else if (e.key === "Escape") {
                    forget(v.id);
                  }
                }}
                onBlur={() => void save(v)}
              />
              <span id={`${id}-color`} className="voice-color">
                {t(locale, "settings.voiceColor", { color: v.color })}
              </span>
              {lines.length > 0 && (
                <ul id={`${id}-error`} className="field-errors">
                  {lines.map((m, k) => (
                    <li key={k}>{m}</li>
                  ))}
                </ul>
              )}
            </li>
          );
        })}
      </ul>
    </fieldset>
  );
}

/** Outcome of a band rename: saved, or refused (`lines`: messages for the name field). */
export type BandRenameResult = { ok: true } | { ok: false; lines: string[] };

/**
 * The band name in the settings (M3.3h): Enter or leaving the field saves a changed name,
 * Escape restores the saved one; a typed name stays until it is saved (also after a refusal).
 */
export function BandNameField(p: {
  locale: Locale;
  /** The saved name. */
  name: string;
  busy: boolean;
  onRename: (name: string) => Promise<BandRenameResult>;
}) {
  const { locale } = p;
  const [typed, setTyped] = useState<string | null>(null);
  const [lines, setLines] = useState<readonly string[]>([]);
  const saving = useRef(false);
  const forget = () => {
    setTyped(null);
    setLines([]);
  };
  const save = async () => {
    if (typed === null || p.busy || saving.current) return;
    if (typed.trim() === p.name) {
      forget();
      return;
    }
    saving.current = true;
    try {
      const r = await p.onRename(typed);
      if (r.ok) forget();
      else setLines(r.lines);
    } finally {
      saving.current = false;
    }
  };
  const id = "band-name";
  return (
    <div className={`form-field${lines.length > 0 ? " invalid" : ""}`}>
      <label htmlFor={id}>{t(locale, "settings.bandName")}</label>
      <input
        id={id}
        type="text"
        autoComplete="off"
        spellCheck={false}
        value={typed ?? p.name}
        aria-busy={p.busy || undefined}
        aria-invalid={lines.length > 0 || undefined}
        aria-describedby={`${id}-hint${lines.length > 0 ? ` ${id}-error` : ""}`}
        onChange={(e) => setTyped(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            void save();
          } else if (e.key === "Escape") {
            forget();
          }
        }}
        onBlur={() => void save()}
      />
      <span id={`${id}-hint`} className="field-hint">
        {t(locale, "settings.bandNameHint")}
      </span>
      {lines.length > 0 && (
        <ul id={`${id}-error`} className="field-errors">
          {lines.map((m, k) => (
            <li key={k}>{m}</li>
          ))}
        </ul>
      )}
    </div>
  );
}
