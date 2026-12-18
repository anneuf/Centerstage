// Stateful text / ChordPro import screen (M3.3d, ADR-0013). The proposal (lines, file, format)
// stays in Rust under its token; this screen sends the token with the user's breaks: every
// break change re-paginates there (the fit check is the production one), a format override
// re-proposes from the kept bytes. Import creates the pages in one undoable step; pages that do
// not fit become drafts (opened from the page list). Markup in textImportView.tsx.
// Leaving after the user changed breaks (own Back/Cancel, or the App's navigation through the
// leave handler) asks first: nothing is imported, the breaks would be lost.
import { useEffect, useRef, useState } from "react";
import type { Voice } from "@cs/contracts";
import { t, type Locale } from "./i18n.js";
import {
  fieldErrorsOf,
  toCommandError,
  type DesktopApi,
  type KeyNotation,
  type ProposedPage,
  type SongDetail,
  type TextFormat,
  type TextImported,
  type TextProposal,
  type UndoEntry,
} from "./ipc.js";
import {
  importCounts,
  positionArg,
  songInputWith,
  textImportNotice,
  type ImportCounts,
  type ImportPosition,
} from "./textImportModel.js";
import { LeaveImportDialog, TextImportView, type ApplyState } from "./textImportView.js";
import type { LeaveHandler } from "./pageScreens.js";
import type { Notice } from "./viewModel.js";

export interface TextImportScreenProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  songId: string;
  arrangementId: string;
  arrangementName: string;
  palette: readonly Voice[];
  proposal: TextProposal;
  /** An edit was saved (metadata applied, pages imported) with its undo entry. */
  onEdited: (undo: UndoEntry | null) => void;
  /** The key notation in effect (ADR-0018): metadata keys are shown and sent in it. */
  keyNotation: KeyNotation;
  /** Registers the ask-before-leaving flow with the App (`null`: nothing to ask). */
  setLeaveHandler: (handler: LeaveHandler | null) => void;
  /** Back to the page list: `done` after an import (with its counts), `null` when cancelled. */
  onClose: (done: { result: TextImported; counts: ImportCounts; file: string } | null) => void;
}

export function TextImportScreen(p: TextImportScreenProps) {
  const { api, locale, bandId, songId, arrangementId } = p;
  const [proposal, setProposal] = useState(p.proposal);
  const [choice, setChoice] = useState<TextFormat>("auto");
  // The breaks and the pages made for them (changed together, after the backend answered).
  const [view, setView] = useState<{ breaks: number[]; pages: ProposedPage[] }>({
    breaks: p.proposal.breaks,
    pages: p.proposal.pages,
  });
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [revision, setRevision] = useState<{ rev: string; count: number } | null>(null);
  const [song, setSong] = useState<SongDetail | null>(null);
  const [applied, setApplied] = useState<ApplyState[]>([]);
  const [position, setPosition] = useState<ImportPosition>("end");
  const [ownReload, setOwnReload] = useState(0);
  const busyRef = useRef(false);
  // The user changed breaks (a format change proposes new ones: nothing of theirs is left).
  const [edited, setEdited] = useState(false);
  const [confirmLeave, setConfirmLeave] = useState<(() => void) | null>(null);
  const { setLeaveHandler } = p;

  useEffect(() => {
    setLeaveHandler(edited ? (leave) => setConfirmLeave(() => leave) : null);
  }, [edited, setLeaveHandler]);
  useEffect(() => () => setLeaveHandler(null), [setLeaveHandler]);

  /** Back / Cancel: asks first when breaks were changed. */
  const onBack = () => {
    if (edited) setConfirmLeave(() => () => p.onClose(null));
    else p.onClose(null);
  };

  useEffect(() => {
    let alive = true;
    api
      .pageList(bandId, arrangementId)
      .then((l) => alive && setRevision({ rev: l.arrangementRevision, count: l.pages.length }))
      .catch((e: unknown) => alive && setNotice(textImportNotice(locale, toCommandError(e))));
    api
      .songDetail(bandId, songId)
      .then((d) => alive && setSong(d))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [api, bandId, songId, arrangementId, ownReload]);

  const run = async (work: () => Promise<void>) => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setNotice(null);
    try {
      await work();
    } catch (e) {
      const err = toCommandError(e);
      setNotice(textImportNotice(locale, err));
      if (err.code === "stale_record") setOwnReload((n) => n + 1);
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  };

  const onBreaks = (breaks: number[]) =>
    void run(async () => {
      const pages = await api.repaginateTextImport(proposal.token, breaks);
      setView({ breaks, pages });
      setEdited(true);
    });

  const onFormat = (format: TextFormat) =>
    void run(async () => {
      const next = await api.reproposeTextImport(proposal.token, format);
      setChoice(format);
      setProposal(next);
      setView({ breaks: next.breaks, pages: next.pages });
      setApplied([]);
      setEdited(false);
    });

  const onApply = (index: number) => {
    const s = proposal.metadataSuggestions[index];
    if (s === undefined || song === null) return;
    const input = songInputWith(song, s, p.keyNotation);
    if (input === null || busyRef.current) return;
    const mark = (state: ApplyState) =>
      setApplied((a) => {
        const next = [...a];
        next[index] = state;
        return next;
      });
    mark({ status: "saving" });
    void run(async () => {
      try {
        const edited = await api.updateSong(bandId, songId, song.revision, input);
        setSong(edited.value);
        mark({ status: "applied" });
        p.onEdited(edited.undo);
      } catch (e) {
        const err = toCommandError(e);
        const field = fieldErrorsOf(err)[0];
        if (field !== undefined) {
          mark({ status: "failed", message: t(locale, "textImport.metaRefused") });
          return;
        }
        mark({ status: "idle" });
        if (err.code === "stale_record") {
          // The song changed meanwhile: load it again, the user applies again.
          setSong(await api.songDetail(bandId, songId));
          setNotice({ kind: "error", lines: [t(locale, "textImport.error.songChanged")] });
          return;
        }
        throw err;
      }
    });
  };

  const onImport = () => {
    if (revision === null) return;
    void run(async () => {
      const done = await api.importTextPages(
        bandId,
        arrangementId,
        revision.rev,
        proposal.token,
        view.breaks,
        positionArg(position, revision.count),
      );
      p.onEdited(done.undo);
      setLeaveHandler(null);
      p.onClose({
        result: done.value,
        counts: importCounts(done.value.pages.map((x) => ({ fits: x.inLibrary }))),
        file: proposal.fileName,
      });
    });
  };

  return (
    <>
      <TextImportView
        locale={locale}
        proposal={proposal}
        choice={choice}
        breaks={view.breaks}
        pages={view.pages}
        busy={busy}
        notice={notice}
        palette={p.palette}
        pageCount={revision?.count ?? null}
        arrangementName={p.arrangementName}
        position={position}
        song={song}
        applied={applied}
        keyNotation={p.keyNotation}
        onBack={onBack}
        onFormat={onFormat}
        onBreaks={onBreaks}
        onPosition={setPosition}
        onApply={onApply}
        onImport={onImport}
      />
      {confirmLeave !== null && (
        <LeaveImportDialog
          locale={locale}
          onKeep={() => setConfirmLeave(null)}
          onLeave={() => {
            const leave = confirmLeave;
            setConfirmLeave(null);
            setEdited(false);
            setLeaveHandler(null);
            leave();
          }}
        />
      )}
    </>
  );
}
