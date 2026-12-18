// Stateful screens for members' notes on old PDFs (M3.5b part 2; ADR-0007 amendment
// 2026-12-09): the list (in Settings → Sheets/PDFs and right after a band replacement) and the
// move of ONE personal content item to a new PDF. Each move is one undoable step offered through
// `onEdited`; a refusal keeps the choices (stale: the preview is computed again).
import { useCallback, useEffect, useRef, useState } from "react";
import type { Locale } from "./i18n.js";
import {
  toCommandError,
  type AssetUse,
  type DesktopApi,
  type PersonalMovePreview,
  type PersonalOnReplacedPdf,
  type UndoEntry,
} from "./ipc.js";
import {
  defaultMoveTarget,
  mappingRows,
  moveChoices,
  movedNotice,
  pdfAssets,
  personalItems,
  personalMoveRequest,
} from "./pdfModel.js";
import { PersonalMoveView, PersonalOnOldPdfsView } from "./personalPdfView.js";
import { errorNotice, type Notice } from "./viewModel.js";

// ---------------------------------------------------------------------------------------------
// The list

export interface PersonalOnOldPdfsProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  /** Changes when the library changed outside (undo, import): load again. */
  reloadToken: number;
  /** Only items on this old PDF (`null`: all). */
  onlyAsset: string | null;
  /** The new PDF of the replacement just made: the move starts with it (`null`: none). */
  preferAsset?: string | null;
  onEdited: (undo: UndoEntry | null) => void;
  /**
   * Shown right after a band replacement: back to where it was opened. Called at once when
   * no item is on the old PDF.
   */
  onDone?: () => void;
  /** The move screen is open (the settings hide the PDF list meanwhile). */
  onMoving?: (moving: boolean) => void;
}

export function PersonalOnOldPdfs(p: PersonalOnOldPdfsProps) {
  const { api, locale, bandId, onlyAsset, onDone, onMoving } = p;
  const [items, setItems] = useState<PersonalOnReplacedPdf[] | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [moving, setMoving] = useState<PersonalOnReplacedPdf | null>(null);
  const [own, setOwn] = useState(0);
  // After a replacement with nothing to show, go straight back (once, on the first load).
  const first = useRef(true);

  useEffect(() => {
    let alive = true;
    api
      .personalOnReplacedPdfs(bandId)
      .then((list) => {
        if (!alive) return;
        const shown = personalItems(list, onlyAsset);
        setItems(shown);
        if (first.current && shown.length === 0 && onDone) onDone();
        first.current = false;
      })
      .catch((e: unknown) => {
        if (!alive) return;
        setItems([]);
        setNotice(errorNotice(toCommandError(e), locale));
        first.current = false;
      });
    return () => {
      alive = false;
    };
  }, [api, bandId, locale, onlyAsset, onDone, p.reloadToken, own]);

  const open = (item: PersonalOnReplacedPdf | null) => {
    setMoving(item);
    onMoving?.(item !== null);
  };

  if (moving !== null) {
    return (
      <PersonalMoveScreen
        api={api}
        locale={locale}
        bandId={bandId}
        item={moving}
        preferAsset={p.preferAsset ?? null}
        onEdited={p.onEdited}
        onClose={(moved) => {
          open(null);
          setNotice(moved === null ? null : movedNotice(locale, moved));
          setOwn((n) => n + 1);
        }}
      />
    );
  }
  return (
    <PersonalOnOldPdfsView
      locale={locale}
      items={items}
      notice={notice}
      afterReplace={onDone !== undefined}
      onMove={(item) => {
        setNotice(null);
        open(item);
      }}
      onDone={onDone}
    />
  );
}

// ---------------------------------------------------------------------------------------------
// Moving one item

export interface PersonalMoveScreenProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  item: PersonalOnReplacedPdf;
  /** The move starts with this PDF when the arrangement's band pages show it. */
  preferAsset: string | null;
  onEdited: (undo: UndoEntry | null) => void;
  /** Back to the list (`moved`: the result, `null` when nothing was moved). */
  onClose: (moved: PersonalMovePreview | null) => void;
}

export function PersonalMoveScreen(p: PersonalMoveScreenProps) {
  const { api, locale, bandId, item } = p;
  const [pdfs, setPdfs] = useState<AssetUse[]>([]);
  const [newAsset, setNewAsset] = useState<string | null>(defaultMoveTarget(item, p.preferAsset));
  const [overrides, setOverrides] = useState<ReadonlyMap<number, number | null>>(new Map());
  const [preview, setPreview] = useState<PersonalMovePreview | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [again, setAgain] = useState(0);
  const request = useRef(0);

  const loadPdfs = useCallback(async () => {
    try {
      setPdfs(pdfAssets(await api.assetList(bandId)));
    } catch (e) {
      setNotice(errorNotice(toCommandError(e), locale));
    }
  }, [api, bandId, locale]);

  useEffect(() => {
    void loadPdfs();
  }, [loadPdfs]);

  const choices = moveChoices(pdfs, item, p.preferAsset);
  const chosen = choices.find((c) => c.asset.hash === newAsset)?.asset ?? null;
  const req =
    chosen !== null
      ? personalMoveRequest(
          item,
          chosen.hash,
          mappingRows(item.oldAsset.pdfPageCount ?? 0, chosen.pdfPageCount ?? 0, overrides),
        )
      : null;
  const reqKey = req === null ? null : JSON.stringify(req);

  // The preview follows every choice (only the newest answer is shown).
  useEffect(() => {
    if (req === null) {
      setPreview(null);
      return;
    }
    const n = ++request.current;
    setLoading(true);
    api
      .previewPersonalPdfMove(bandId, req)
      .then((pv) => n === request.current && setPreview(pv))
      .catch((e: unknown) => {
        if (n !== request.current) return;
        setPreview(null);
        setNotice(errorNotice(toCommandError(e), locale));
      })
      .finally(() => n === request.current && setLoading(false));
    // `reqKey` stands for `req` (a new object on every render).
  }, [api, bandId, locale, reqKey, again]);

  const onApply = () => {
    if (busy || req === null || preview === null || !preview.changes) return;
    setBusy(true);
    setNotice(null);
    api
      .movePersonalPdf(bandId, req, preview.revision)
      .then((done) => {
        p.onEdited(done.undo);
        p.onClose(done.value);
      })
      .catch((e: unknown) => {
        setBusy(false);
        setNotice(errorNotice(toCommandError(e), locale));
        // Stale: show the current state, keep the choices.
        setAgain((n) => n + 1);
      });
  };

  return (
    <PersonalMoveView
      locale={locale}
      item={item}
      choices={choices}
      newAsset={newAsset}
      overrides={overrides}
      preview={preview}
      loading={loading}
      busy={busy}
      notice={notice}
      onNewAsset={(hash) => {
        setNewAsset(hash);
        setNotice(null);
      }}
      onMap={(oldPage, newPage) =>
        setOverrides((m) => {
          const next = new Map(m);
          next.set(oldPage, newPage);
          return next;
        })
      }
      onApply={onApply}
      onBack={() => !busy && p.onClose(null)}
    />
  );
}
