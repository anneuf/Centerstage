// Dialogs of the teleprompter (M3.7c): opening a show while one is running or paused (main
// window and teleprompter window), closing the open show; M3.7d: ending the show and the song
// list (GO TO / START SET). Presentational; the default button is always the harmless one, or
// in the song list the current song.
import { useEffect, useRef } from "react";
import { t, type Locale } from "./i18n.js";
import { ModalDialog } from "./editView.js";
import { openChoiceText, type GotoSet, type OpenChoice } from "./teleprompterModel.js";

/**
 * "Replace the show?" (another show is running or paused: open / cancel) or "already open"
 * (the same show: continue where it is / start from the first page / cancel).
 */
export function OpenShowDialog(p: {
  locale: Locale;
  choice: Exclude<OpenChoice, { kind: "open" }>;
  showName: string;
  busy: boolean;
  /** Opens the show on its first page (replacing what is open). */
  onOpen: () => void;
  /** Same show: keep its position and only show the window. */
  onContinue: () => void;
  onCancel: () => void;
}) {
  const { locale, choice } = p;
  const same = choice.kind === "confirmSame";
  return (
    <ModalDialog
      id="tp-open-dialog"
      title={t(locale, same ? "tp.confirm.titleSame" : "tp.confirm.titleOther")}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <p>{openChoiceText(locale, choice, p.showName)}</p>
      <div className="form-actions">
        {same ? (
          <>
            <button
              type="button"
              className="primary"
              autoFocus
              disabled={p.busy}
              onClick={p.onContinue}
            >
              {t(locale, "tp.confirm.continue")}
            </button>
            <button type="button" disabled={p.busy} onClick={p.onOpen}>
              {t(locale, "tp.confirm.restart")}
            </button>
            <button type="button" disabled={p.busy} onClick={p.onCancel}>
              {t(locale, "tp.confirm.cancel")}
            </button>
          </>
        ) : (
          <>
            <button type="button" autoFocus disabled={p.busy} onClick={p.onCancel}>
              {t(locale, "tp.confirm.cancel")}
            </button>
            <button type="button" className="danger" disabled={p.busy} onClick={p.onOpen}>
              {t(locale, "tp.confirm.open", { show: p.showName })}
            </button>
          </>
        )}
      </div>
    </ModalDialog>
  );
}

/** "Close the show?" – the teleprompter forgets the show and its position. */
export function CloseShowDialog(p: {
  locale: Locale;
  showName: string;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  return (
    <ModalDialog
      id="tp-close-dialog"
      title={t(locale, "tp.close.title")}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <p>{t(locale, "tp.close.text", { show: p.showName })}</p>
      <div className="form-actions">
        <button type="button" autoFocus disabled={p.busy} onClick={p.onCancel}>
          {t(locale, "tp.close.cancel")}
        </button>
        <button type="button" className="danger" disabled={p.busy} onClick={p.onConfirm}>
          {t(locale, "tp.close.confirm")}
        </button>
      </div>
    </ModalDialog>
  );
}

/** "End the show?" – END SHOW only after this confirmation (never from the pedal keys). */
export function EndShowDialog(p: {
  locale: Locale;
  showName: string;
  busy: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  return (
    <ModalDialog
      id="tp-end-dialog"
      title={t(locale, "tp.end.title")}
      onCancel={p.onCancel}
      role="alertdialog"
    >
      <p>{t(locale, "tp.end.text", { show: p.showName })}</p>
      <div className="form-actions">
        <button type="button" autoFocus disabled={p.busy} onClick={p.onCancel}>
          {t(locale, "tp.end.cancel")}
        </button>
        <button type="button" className="danger" disabled={p.busy} onClick={p.onConfirm}>
          {t(locale, "tp.end.confirm")}
        </button>
      </div>
    </ModalDialog>
  );
}

/**
 * The song list: the open show's sets with their songs (the current one marked and focused);
 * a song goes to its first page, "Start this set" to the set's first song. During a blackout
 * the targets are disabled (cs-live refuses jumps then; switch the screen on first).
 */
export function GotoDialog(p: {
  locale: Locale;
  sets: readonly GotoSet[];
  blackout: boolean;
  onGoto: (setIndex: number, entryId: string | null) => void;
  onStartSet: (setIndex: number) => void;
  onCancel: () => void;
}) {
  const { locale } = p;
  const anyCurrent = p.sets.some((s) => s.entries.some((e) => e.current));
  const list = useRef<HTMLDivElement>(null);
  // `showModal()` (ModalDialog's effect, which runs after this one) focuses the first button;
  // move the focus to the current song once the dialog is open, and scroll it into view.
  useEffect(() => {
    const id = requestAnimationFrame(() => {
      const el = list.current?.querySelector<HTMLButtonElement>(
        ".tp-goto-song.current:not(:disabled)",
      );
      if (el) {
        el.focus();
        el.scrollIntoView({ block: "nearest" });
      }
    });
    return () => cancelAnimationFrame(id);
  }, []);
  return (
    <ModalDialog id="tp-goto-dialog" title={t(locale, "tp.goto.title")} onCancel={p.onCancel}>
      <p>{t(locale, p.blackout ? "tp.goto.blackout" : "tp.goto.intro")}</p>
      <div className="tp-goto-list" ref={list}>
        {p.sets.map((set, si) => (
          <section
            key={set.setIndex}
            className="tp-goto-set"
            aria-labelledby={`tp-goto-set-${set.setIndex}`}
          >
            <div className="tp-goto-set-head">
              <h3 id={`tp-goto-set-${set.setIndex}`}>
                {set.setIndex + 1}. {set.label}
              </h3>
              <button
                type="button"
                className="tp-goto-start-set"
                disabled={p.blackout}
                aria-label={t(locale, "tp.goto.startSetLabel", { set: set.label })}
                onClick={() => p.onStartSet(set.setIndex)}
              >
                {t(locale, "tp.goto.startSet")}
              </button>
            </div>
            <ol className="tp-goto-songs">
              {set.entries.map((e, ei) => (
                <li key={e.entryId ?? "empty"}>
                  <button
                    type="button"
                    className={e.current ? "tp-goto-song current" : "tp-goto-song"}
                    disabled={p.blackout}
                    aria-current={e.current ? "true" : undefined}
                    aria-label={t(locale, "tp.goto.songLabel", {
                      number: e.number,
                      song: e.title,
                      set: set.label,
                    })}
                    autoFocus={e.current || (!anyCurrent && si === 0 && ei === 0)}
                    onClick={() => p.onGoto(set.setIndex, e.entryId)}
                  >
                    <span className="tp-goto-number">{e.number}.</span>
                    <span className="tp-goto-title">{e.title}</span>
                    {e.current && (
                      <span className="badge tp-goto-now">{t(locale, "tp.goto.current")}</span>
                    )}
                  </button>
                </li>
              ))}
            </ol>
          </section>
        ))}
      </div>
      <div className="form-actions">
        <button type="button" autoFocus={p.blackout} onClick={p.onCancel}>
          {t(locale, "tp.goto.close")}
        </button>
      </div>
    </ModalDialog>
  );
}
