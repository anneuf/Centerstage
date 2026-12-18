// The teleprompter window (M3.7c, ADR-0014 M3.7c amendment): a show of the library on this
// computer, rendered exactly like the stage (`@cs/stage-view`: `toStageViewModel(snapshot,
// state.view)` in the 1920×1080 legacy layout) and navigated with the stage's rules, which run
// in cs-app (`teleprompter_apply`). The window only recognizes gestures (the stage view's
// recognizer: PageDown/PageUp or arrows, short press = page, long press = song, debounce) and
// renders what comes back.
//
// - Start, focus and every new open version: `teleprompter_state`, then `teleprompter_check`.
//   A changed library version is offered ("Load the new version"), never loaded by itself; an
//   unloadable or deleted show keeps the open version and says so.
// - Keys send steps without a revision (each press counts once, one pending at most); clicks
//   on the controls send the shown revision (refused as stale if the state moved).
// - The state is polled every few seconds (cheap, in memory) so a show opened from the main
//   window appears without a focus change; nothing else is polled.
// - Assets (PDF pages, images) come over `teleprompter_asset_bytes` – only those of the open
//   snapshot, verified in Rust; images are drawn from bytes (no `blob:` in the CSP).
// - M3.7d: the song list (GO TO / START SET) and END SHOW (confirmed; never from the keys) send
//   the shown revision like every click; banners are one line with a details toggle.
import { useCallback, useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import {
  StageView,
  attachFootSwitchKeys,
  systemClock,
  toStageViewModel,
  type SnapshotBody,
} from "@cs/stage-view";
import { t, type Locale, type MessageKey } from "./i18n.js";
import { showCheckOf, toCommandError, type CommandError, type ShowRow } from "./ipc.js";
import { useCanvasAssets } from "./canvasAssets.js";
import { PdfPreviewContext, desktopPdfCache, usePdfPreviewSupport } from "./pdfPreview.js";
import {
  CloseShowDialog,
  EndShowDialog,
  GotoDialog,
  OpenShowDialog,
} from "./teleprompterDialogs.js";
import type {
  AssetProblem,
  TeleprompterAction,
  TeleprompterApi,
  TeleprompterState,
} from "./teleprompterIpc.js";
import {
  StepQueue,
  assetBanner,
  bannerText,
  controlsFor,
  gestureAction,
  gotoAction,
  gotoList,
  hasShow,
  hintFor,
  libraryBanner,
  libraryNotice,
  memberRecoveryText,
  personalBanner,
  personalNotice,
  viewAsText,
  type PersonalNotice,
  newerState,
  openChoice,
  parseSnapshot,
  recoveryLines,
  reloadedNotice,
  showCheckLines,
  startSetAction,
  statusText,
  type BannerText,
  type LibraryNotice,
  type OpenChoice,
} from "./teleprompterModel.js";
import { errorNotice, type Notice } from "./viewModel.js";
import { memberSnapshot, parseLayer, type PersonalLayer } from "./personalModel.js";

/** How often the state is read again (in memory on the Rust side). */
export const STATE_POLL_MS = 2000;
/** How long a step hint stays. */
export const HINT_MS = 2500;
/** `busy` (all read slots taken): wait and ask again. */
const BUSY_RETRY_MS = 150;
const BUSY_RETRIES = 40;

const wait = (ms: number) => new Promise((ok) => setTimeout(ok, ms));

async function retryBusy<T>(f: () => Promise<T>): Promise<T> {
  for (let attempt = 0; ; attempt++) {
    try {
      return await f();
    } catch (e) {
      if (toCommandError(e).code !== "busy" || attempt >= BUSY_RETRIES) throw e;
      await wait(BUSY_RETRY_MS);
    }
  }
}

export interface TeleprompterWindowProps {
  api: TeleprompterApi;
  bandId: string;
  locale: Locale;
}

type Dialog =
  | { kind: "close"; showName: string }
  | { kind: "end"; showName: string }
  | { kind: "goto" }
  | { kind: "open"; show: ShowRow; choice: Exclude<OpenChoice, { kind: "open" }> };

export function TeleprompterWindow({ api, bandId, locale }: TeleprompterWindowProps) {
  const [state, setState] = useState<TeleprompterState | null>(null);
  const [loadError, setLoadError] = useState<Notice | null>(null);
  const [snapshot, setSnapshot] = useState<{ id: string; body: SnapshotBody } | null>(null);
  const [library, setLibrary] = useState<LibraryNotice | null>(null);
  // M3.9b: the member's personal layer (fetched once per layer ID) and the check about it.
  const [layer, setLayer] = useState<{ id: string; body: PersonalLayer } | null>(null);
  const [layerFailed, setLayerFailed] = useState<string | null>(null);
  const [personal, setPersonal] = useState<PersonalNotice | null>(null);
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const [assetProblems, setAssetProblems] = useState<AssetProblem[]>([]);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [hint, setHint] = useState<MessageKey | null>(null);
  const [shows, setShows] = useState<ShowRow[] | null>(null);
  const [dialog, setDialog] = useState<Dialog | null>(null);
  const [busy, setBusy] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);
  const current = useRef<TeleprompterState | null>(null);
  current.current = state;
  const dialogOpen = useRef(false);
  dialogOpen.current = dialog !== null;

  const accept = useCallback((s: TeleprompterState) => {
    setState((cur) => {
      const next = newerState(cur, s);
      current.current = next;
      return next;
    });
  }, []);

  const failed = useCallback(
    (e: unknown): CommandError => {
      const err = toCommandError(e);
      setNotice(errorNotice(err, locale));
      return err;
    },
    [locale],
  );

  // State and check ----------------------------------------------------------------------------

  const refresh = useCallback(async () => {
    try {
      accept(await api.teleprompterState(bandId));
      setLoadError(null);
    } catch (e) {
      setLoadError(errorNotice(toCommandError(e), locale));
    }
  }, [accept, api, bandId, locale]);

  const runCheck = useCallback(async () => {
    try {
      const c = await api.teleprompterCheck(bandId);
      setLibrary(libraryNotice(c));
      setPersonal(personalNotice(c));
      setAssetProblems(c.assetProblems);
    } catch {
      // The check only informs; the open version stays usable. Next focus tries again.
    }
  }, [api, bandId]);

  // Start: state, then (by the effect below) snapshot and check. Polling and focus.
  useEffect(() => {
    void refresh();
    const poll = setInterval(() => void refresh(), STATE_POLL_MS);
    const onFocus = () => {
      void refresh().then(() => {
        if (current.current?.snapshotId) void runCheck();
      });
    };
    const onVisible = () => {
      if (document.visibilityState === "visible") onFocus();
    };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      clearInterval(poll);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [refresh, runCheck]);

  // Every new open version: its snapshot bytes once, then the library check. Idle: the shows.
  const snapshotId = state !== null && hasShow(state) ? state.snapshotId : null;
  const idle = state !== null && !hasShow(state);
  useEffect(() => {
    if (snapshotId === null) {
      setSnapshot(null);
      setLibrary(null);
      setPersonal(null);
      setAssetProblems([]);
      return;
    }
    let alive = true;
    retryBusy(() => api.teleprompterSnapshot(bandId, snapshotId))
      .then((bytes) => {
        if (alive) setSnapshot({ id: snapshotId, body: parseSnapshot(bytes) });
      })
      .catch((e: unknown) => {
        if (!alive) return;
        // Another version was opened meanwhile: read the state again (the effect follows).
        if (toCommandError(e).code === "stale_record") void refresh();
        else failed(e);
      });
    void runCheck();
    return () => {
      alive = false;
    };
  }, [api, bandId, failed, refresh, runCheck, snapshotId]);

  // The member's personal layer: fetched once per layer ID (the pages resolve through it).
  const layerId = state !== null && hasShow(state) ? (state.member?.layerId ?? null) : null;
  useEffect(() => {
    if (layerId === null) {
      setLayer(null);
      setLayerFailed(null);
      return;
    }
    let alive = true;
    retryBusy(() => api.teleprompterPersonalLayer(bandId, layerId))
      .then((bytes) => {
        if (!alive) return;
        setLayer({ id: layerId, body: parseLayer(bytes) });
        setLayerFailed(null);
      })
      .catch((e: unknown) => {
        if (!alive) return;
        if (toCommandError(e).code === "stale_record") void refresh();
        // Never block the show: the band's pages are shown, and the window says so.
        else setLayerFailed(layerId);
      });
    return () => {
      alive = false;
    };
  }, [api, bandId, layerId, refresh]);

  useEffect(() => {
    if (!idle) return;
    let alive = true;
    api
      .showList(bandId)
      .then((list) => alive && setShows(list))
      .catch((e: unknown) => alive && failed(e));
    return () => {
      alive = false;
    };
  }, [api, bandId, failed, idle]);

  // Steps ----------------------------------------------------------------------------------

  const showHint = useCallback((key: MessageKey | null) => setHint(key), []);
  useEffect(() => {
    if (hint === null) return;
    const id = setTimeout(() => setHint(null), HINT_MS);
    return () => clearTimeout(id);
  }, [hint]);

  const step = useCallback(
    async (action: TeleprompterAction, expectedRevision: number | null): Promise<boolean> => {
      try {
        const r = await api.teleprompterApply(bandId, action, expectedRevision);
        accept(r.state);
        showHint(hintFor(action, r.outcome, r.state.phase, r.state.blackout));
        return r.outcome.status === "accepted";
      } catch (e) {
        const err = toCommandError(e);
        if (err.code === "failed") showHint("tp.hint.failed");
        else failed(err);
        return false;
      }
    },
    [accept, api, bandId, failed, showHint],
  );

  const queue = useMemo(() => new StepQueue((a) => step(a, null)), [step]);

  // Pedal / keyboard: the stage view's recognizer; F11 and Escape for fullscreen.
  const toggleFullscreen = useCallback(
    async (on: boolean) => {
      try {
        setFullscreen(await api.teleprompterFullscreen(on));
      } catch (e) {
        failed(e);
      }
    },
    [api, failed],
  );
  const fullscreenRef = useRef(fullscreen);
  fullscreenRef.current = fullscreen;
  useEffect(() => {
    const detach = attachFootSwitchKeys(window, (g) => {
      if (dialogOpen.current || !hasShow(current.current)) return;
      queue.press(gestureAction(g));
    });
    const onKey = (e: KeyboardEvent) => {
      if (e.repeat) return;
      if (e.key === "F11") {
        e.preventDefault();
        void toggleFullscreen(!fullscreenRef.current);
      } else if (e.key === "Escape" && fullscreenRef.current && !dialogOpen.current) {
        e.preventDefault();
        void toggleFullscreen(false);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      detach();
      window.removeEventListener("keydown", onKey);
    };
  }, [queue, toggleFullscreen]);

  /** A click on a control: sent with the revision the window shows. */
  const click = (action: TeleprompterAction) => {
    const s = current.current;
    if (s === null) return;
    void step(action, s.revision);
  };

  // Open, reload, close ------------------------------------------------------------------------

  const doOpen = async (show: ShowRow) => {
    setBusy(true);
    setNotice(null);
    try {
      const opened = await api.teleprompterOpen(bandId, show.id);
      setDialog(null);
      accept(opened.state);
      setAssetProblems(opened.assetProblems);
      setNotice({ kind: "success", lines: [t(locale, "tp.opened", { show: show.name })] });
    } catch (e) {
      setDialog(null);
      const err = toCommandError(e);
      const check = showCheckOf(err);
      setNotice(
        check === null
          ? errorNotice(err, locale)
          : {
              kind: "error",
              lines: [t(locale, "error.show_not_loadable"), ...showCheckLines(locale, check)],
            },
      );
    } finally {
      setBusy(false);
    }
  };

  const onOpen = (show: ShowRow) => {
    const choice = openChoice(current.current, show.id);
    if (choice.kind === "open") void doOpen(show);
    else setDialog({ kind: "open", show, choice });
  };

  const onReload = async () => {
    const expected = library?.snapshotId ?? personal?.snapshotId ?? null;
    if (expected === null || busy) return;
    setBusy(true);
    setNotice(null);
    try {
      const opened = await api.teleprompterReload(bandId, expected);
      accept(opened.state);
      setAssetProblems(opened.assetProblems);
      setLibrary(null);
      setPersonal(null);
      setNotice(reloadedNotice(locale, opened));
    } catch (e) {
      const err = toCommandError(e);
      const check = showCheckOf(err);
      if (check !== null) {
        setLibrary({ kind: "not_loadable", snapshotId: expected, check });
      } else {
        setNotice(errorNotice(err, locale));
        // Another version is open, or the show is gone: look again.
        await refresh();
        await runCheck();
      }
    } finally {
      setBusy(false);
    }
  };

  const onClose = async () => {
    setBusy(true);
    try {
      accept(await api.teleprompterClose(bandId));
      setDialog(null);
      queue.clearPending();
      setNotice({ kind: "success", lines: [t(locale, "tp.closed")] });
    } catch (e) {
      setDialog(null);
      failed(e);
    } finally {
      setBusy(false);
    }
  };

  // Render -------------------------------------------------------------------------------------

  const model = useMemo(() => {
    if (state === null || state.view === null || snapshot === null) return null;
    if (snapshot.id !== state.snapshotId) return null;
    const member = state.member ?? null;
    if (member === null || layerFailed === member.layerId)
      return toStageViewModel(snapshot.body, state.view);
    // As a member: wait for their layer, then resolve every page through it (M3.9b).
    if (layer === null || layer.id !== member.layerId) return null;
    return toStageViewModel(memberSnapshot(snapshot.body, layer.body), state.view);
  }, [snapshot, state, layer, layerFailed]);

  const controls = controlsFor(state);
  const showName = state?.show?.name ?? "";
  const hide = (key: string) => setHidden((h) => new Set(h).add(key));
  const libraryKey = library ? `${library.kind}:${library.snapshotId}` : "";
  const libraryShown = library !== null && !hidden.has(libraryKey);
  const assetKey = `assets:${snapshotId ?? ""}:${assetProblems.map((p) => p.hash).join(",")}`;
  const assets = hidden.has(assetKey) ? null : assetBanner(locale, assetProblems);
  const memberRecoveryKey = `member:${state?.sessionId ?? ""}:${snapshotId ?? ""}:${state?.memberRecovery?.code ?? ""}`;
  const personalKey = personal ? `personal:${personal.kind}:${personal.snapshotId}` : "";
  const adjustedKey = `adjusted:${state?.sessionId ?? ""}:${snapshotId ?? ""}`;
  const songs = useMemo(
    () =>
      snapshot !== null && state !== null && snapshot.id === state.snapshotId
        ? gotoList(locale, snapshot.body, state.view)
        : null,
    [locale, snapshot, state],
  );
  const dismiss = (onClick: () => void) => (
    <button type="button" onClick={onClick}>
      {t(locale, "tp.dismiss")}
    </button>
  );
  /** A jump from the song list: the dialog closes, the step carries the shown revision. */
  const jump = (action: TeleprompterAction) => {
    setDialog(null);
    queue.clearPending();
    click(action);
  };

  const navButton = (
    action: "prev_song" | "prev_page" | "next_page" | "next_song",
    text: MessageKey,
    label: MessageKey,
    icon: string,
  ) => (
    <button
      key={action}
      type="button"
      className={`tp-nav tp-${action}`}
      disabled={!controls.navigate}
      aria-label={t(locale, label)}
      title={t(locale, label)}
      onClick={() => click({ action })}
    >
      {action.startsWith("prev") && <span aria-hidden="true">{icon}</span>}
      <span className="tp-nav-text">{t(locale, text)}</span>
      {action.startsWith("next") && <span aria-hidden="true">{icon}</span>}
    </button>
  );

  return (
    <div className="tp-window" data-phase={state?.phase ?? "loading"}>
      <div className="tp-banners" role="status" aria-live="polite">
        {loadError && (
          <Banner locale={locale} kind={loadError.kind} text={bannerText(loadError.lines)} />
        )}
        {notice && (
          <Banner locale={locale} kind={notice.kind} text={bannerText(notice.lines)}>
            {dismiss(() => setNotice(null))}
          </Banner>
        )}
        {state?.positionAdjusted && !hidden.has(adjustedKey) && (
          <Banner locale={locale} kind="info" text={bannerText([t(locale, "tp.adjusted")])}>
            {dismiss(() => hide(adjustedKey))}
          </Banner>
        )}
        {library !== null && libraryShown && (
          <Banner
            locale={locale}
            kind={library.kind === "changed" ? "info" : "warning"}
            text={libraryBanner(locale, library, showName)}
            className={`tp-library tp-library-${library.kind}`}
          >
            {library.kind === "changed" && (
              <button
                type="button"
                className="primary"
                disabled={busy}
                onClick={() => void onReload()}
              >
                {t(locale, "tp.changed.reload")}
              </button>
            )}
            <button type="button" onClick={() => hide(libraryKey)}>
              {t(locale, library.kind === "changed" ? "tp.changed.later" : "tp.dismiss")}
            </button>
          </Banner>
        )}
        {state?.memberRecovery != null && !hidden.has(memberRecoveryKey) && (
          <Banner
            locale={locale}
            kind="warning"
            text={bannerText([memberRecoveryText(locale, state.memberRecovery)])}
            className="tp-member-recovery"
          >
            {dismiss(() => hide(memberRecoveryKey))}
          </Banner>
        )}
        {state?.member != null && layerFailed === state.member.layerId && (
          <Banner
            locale={locale}
            kind="warning"
            text={bannerText([t(locale, "tp.personal.layerFailed", { member: state.member.name })])}
            className="tp-layer-failed"
          />
        )}
        {personal !== null && !hidden.has(personalKey) && (
          <Banner
            locale={locale}
            kind={personal.kind === "changed" ? "info" : "warning"}
            text={personalBanner(locale, personal, state?.member?.name ?? "")}
            className={`tp-personal tp-personal-${personal.kind}`}
          >
            {personal.kind !== "not_loadable" && (
              <button
                type="button"
                className="primary"
                disabled={busy}
                onClick={() => void onReload()}
              >
                {t(locale, "tp.changed.reload")}
              </button>
            )}
            <button type="button" onClick={() => hide(personalKey)}>
              {t(locale, "tp.dismiss")}
            </button>
          </Banner>
        )}
        {assets !== null && (
          <Banner locale={locale} kind="warning" text={assets} className="tp-assets">
            {dismiss(() => hide(assetKey))}
          </Banner>
        )}
      </div>

      <div className="tp-stage">
        {state !== null && state.recovery !== null && (
          <ShowPicker
            locale={locale}
            title={t(locale, "tp.recovery.title")}
            lines={recoveryLines(locale, state.recovery)}
            shows={shows}
            busy={busy}
            onOpen={onOpen}
            className="tp-recovery"
          />
        )}
        {state !== null && state.recovery === null && !hasShow(state) && (
          <ShowPicker
            locale={locale}
            title={t(locale, "tp.idle.title")}
            lines={[t(locale, "tp.idle.text")]}
            shows={shows}
            busy={busy}
            onOpen={onOpen}
            className="tp-idle"
          />
        )}
        {hasShow(state) && (
          <PdfAssets api={api} bandId={bandId}>
            <StageArea
              api={api}
              bandId={bandId}
              locale={locale}
              model={model}
              loading={model === null}
              dimmed={state?.phase === "ended"}
            />
          </PdfAssets>
        )}
        {hasShow(state) && state?.phase === "ended" && (
          <EndedOverlay
            locale={locale}
            showName={showName}
            onClose={() => setDialog({ kind: "close", showName })}
          />
        )}
      </div>

      <div className="tp-toolbar" role="toolbar" aria-label={t(locale, "tp.controls")}>
        <span className="tp-status" data-revision={state?.revision ?? ""}>
          {statusText(locale, state)}
        </span>
        {hasShow(state) && (
          <span
            className={`tp-view-as${state?.member != null ? " tp-view-member" : ""}`}
            data-member={state?.member?.id ?? ""}
          >
            {viewAsText(locale, state)}
          </span>
        )}
        <span className="tp-hint" role="status" aria-live="assertive">
          {hint ? t(locale, hint) : ""}
        </span>
        <span className="tp-buttons tp-buttons-nav">
          {navButton("prev_song", "tp.prevSong", "tp.prevSongLabel", "◀◀")}
          {navButton("prev_page", "tp.prevPage", "tp.prevPageLabel", "◀")}
          {navButton("next_page", "tp.nextPage", "tp.nextPageLabel", "▶")}
          {navButton("next_song", "tp.nextSong", "tp.nextSongLabel", "▶▶")}
          {controls.pause !== null && (
            <button
              type="button"
              className="tp-pause"
              aria-pressed={controls.pause === "resume"}
              onClick={() => click({ action: controls.pause ?? "pause" })}
            >
              {t(locale, controls.pause === "pause" ? "tp.pause" : "tp.resume")}
            </button>
          )}
          {controls.blackout !== null && (
            <button
              type="button"
              className="tp-blackout"
              aria-pressed={controls.blackout === false}
              onClick={() => click({ action: "blackout", args: { on: controls.blackout ?? true } })}
            >
              {t(locale, controls.blackout ? "tp.blackout" : "tp.blackoutOff")}
            </button>
          )}
        </span>
        <span className="tp-buttons tp-buttons-show">
          {controls.close && (
            <button
              type="button"
              className="tp-songs"
              disabled={!controls.jump || songs === null}
              aria-label={t(locale, "tp.songsLabel")}
              title={t(locale, "tp.songsLabel")}
              onClick={() => setDialog({ kind: "goto" })}
            >
              {t(locale, "tp.songs")}
            </button>
          )}
          {library !== null && library.kind === "changed" && !libraryShown && (
            <button
              type="button"
              className="tp-new-version"
              disabled={busy}
              aria-label={t(locale, "tp.changed.shortLabel")}
              onClick={() => void onReload()}
            >
              {t(locale, "tp.changed.short")}
            </button>
          )}
          <button
            type="button"
            className="tp-fullscreen"
            aria-pressed={fullscreen}
            aria-label={t(locale, "tp.fullscreenLabel")}
            title={t(locale, "tp.fullscreenLabel")}
            onClick={() => void toggleFullscreen(!fullscreen)}
          >
            {t(locale, fullscreen ? "tp.fullscreenExit" : "tp.fullscreen")}
          </button>
          {controls.endShow && (
            <button
              type="button"
              className="danger tp-end-show"
              onClick={() => setDialog({ kind: "end", showName })}
            >
              {t(locale, "tp.endShow")}
            </button>
          )}
          {controls.close && (
            <button
              type="button"
              className="danger tp-close"
              onClick={() => setDialog({ kind: "close", showName })}
            >
              {t(locale, "tp.closeShow")}
            </button>
          )}
        </span>
        <span className="tp-keys">{t(locale, "tp.keys")}</span>
      </div>

      {dialog?.kind === "close" && (
        <CloseShowDialog
          locale={locale}
          showName={dialog.showName}
          busy={busy}
          onConfirm={() => void onClose()}
          onCancel={() => setDialog(null)}
        />
      )}
      {dialog?.kind === "end" && (
        <EndShowDialog
          locale={locale}
          showName={dialog.showName}
          busy={busy}
          onConfirm={() => jump({ action: "end_show" })}
          onCancel={() => setDialog(null)}
        />
      )}
      {dialog?.kind === "goto" && songs !== null && (
        <GotoDialog
          locale={locale}
          sets={songs}
          blackout={state?.blackout ?? false}
          onGoto={(setIndex, entryId) => jump(gotoAction(setIndex, entryId))}
          onStartSet={(setIndex) => jump(startSetAction(setIndex))}
          onCancel={() => setDialog(null)}
        />
      )}
      {dialog?.kind === "open" && (
        <OpenShowDialog
          locale={locale}
          choice={dialog.choice}
          showName={dialog.show.name}
          busy={busy}
          onOpen={() => void doOpen(dialog.show)}
          onContinue={() => setDialog(null)}
          onCancel={() => setDialog(null)}
        />
      )}
    </div>
  );
}

/**
 * A one-line banner (M3.7d): the summary, its action buttons inline, and – when there is more
 * to say – a "Details" toggle (`aria-expanded`) that shows the full text below the line.
 */
/**
 * "Show ended" over the dimmed last page (M3.7e): says so in large type and offers Close show.
 * Its button gets the focus when the overlay appears (the End show dialog has just closed), so
 * keyboard users land on the only action left; the heading is announced as a status.
 */
export function EndedOverlay(p: { locale: Locale; showName: string; onClose: () => void }) {
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    button.current?.focus();
  }, []);
  const { locale } = p;
  return (
    <section className="tp-ended" aria-labelledby="tp-ended-title">
      <div className="tp-ended-box">
        <h2 id="tp-ended-title" role="status">
          {t(locale, "tp.ended.title")}
        </h2>
        <p>{t(locale, "tp.ended.text", { show: p.showName })}</p>
        <button ref={button} type="button" className="danger tp-ended-close" onClick={p.onClose}>
          {t(locale, "tp.closeShow")}
        </button>
      </div>
    </section>
  );
}

export function Banner(p: {
  locale: Locale;
  kind: Notice["kind"] | "warning";
  text: BannerText;
  className?: string;
  children?: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const { summary, details } = p.text;
  return (
    <div className={`notice notice-${p.kind} tp-banner ${p.className ?? ""}`.trim()}>
      <p className="tp-banner-summary" title={summary}>
        {summary}
      </p>
      {(details.length > 0 || p.children) && (
        <div className="tp-banner-actions">
          {details.length > 0 && (
            <button
              type="button"
              className="tp-banner-toggle"
              aria-expanded={open}
              aria-controls={id}
              onClick={() => setOpen((o) => !o)}
            >
              {t(p.locale, open ? "tp.detailsHide" : "tp.details")}
            </button>
          )}
          {p.children}
        </div>
      )}
      {details.length > 0 && (
        <div id={id} className="tp-banner-details" hidden={!open}>
          {details.map((line, i) => (
            <p key={i}>{line}</p>
          ))}
        </div>
      )}
    </div>
  );
}

export function ShowPicker(p: {
  locale: Locale;
  title: string;
  lines: readonly string[];
  shows: readonly ShowRow[] | null;
  busy: boolean;
  onOpen: (show: ShowRow) => void;
  className: string;
}) {
  const { locale } = p;
  return (
    <section className={`tp-picker ${p.className}`} aria-labelledby="tp-picker-title">
      <h1 id="tp-picker-title">{p.title}</h1>
      {p.lines.map((line, i) => (
        <p key={i}>{line}</p>
      ))}
      {p.shows === null && <p>{t(locale, "tp.loading")}</p>}
      {p.shows !== null && p.shows.length === 0 && <p>{t(locale, "tp.idle.noShows")}</p>}
      {p.shows !== null && p.shows.length > 0 && (
        <ul className="tp-shows">
          {p.shows.map((s) => (
            <li key={s.id}>
              <span className="tp-show-name">{s.name}</span>
              <span className="tp-show-facts">
                {[s.date ?? "", s.venue ?? ""].filter((x) => x !== "").join(" · ")}
              </span>
              <button
                type="button"
                className="primary"
                disabled={p.busy}
                aria-label={t(locale, "tp.idle.openLabel", { show: s.name })}
                onClick={() => p.onOpen(s)}
              >
                {t(locale, "tp.idle.open")}
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** PDF previews and images of the open snapshot over the teleprompter's own asset command. */
function PdfAssets(p: { api: TeleprompterApi; bandId: string; children: ReactNode }) {
  const { api } = p;
  const bytes = useMemo(
    () => ({
      assetBytes: (bandId: string, hash: string) => api.teleprompterAssetBytes(bandId, hash),
    }),
    [api],
  );
  const cache = useMemo(() => desktopPdfCache(bytes), [bytes]);
  const support = usePdfPreviewSupport(cache, p.bandId);
  return <PdfPreviewContext.Provider value={support}>{p.children}</PdfPreviewContext.Provider>;
}

/** The stage layout, filling the space between the banners and the toolbar. */
function StageArea(p: {
  api: TeleprompterApi;
  bandId: string;
  locale: Locale;
  model: ReturnType<typeof toStageViewModel> | null;
  loading: boolean;
  /** After END SHOW: the last page stays, dimmed, behind the "Show ended" overlay. */
  dimmed?: boolean;
}) {
  const { api } = p;
  const bytes = useMemo(
    () => ({
      assetBytes: (bandId: string, hash: string) => api.teleprompterAssetBytes(bandId, hash),
    }),
    [api],
  );
  const renderAsset = useCanvasAssets(bytes, p.bandId, p.locale);
  return (
    <div
      className={p.dimmed ? "tp-stage-view tp-dimmed" : "tp-stage-view"}
      aria-busy={p.loading}
      aria-hidden={p.dimmed ? true : undefined}
    >
      <StageView model={p.model} clock={systemClock} renderAsset={renderAsset} />
    </div>
  );
}
