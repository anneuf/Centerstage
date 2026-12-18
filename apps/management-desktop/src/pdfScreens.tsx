// Stateful band-PDF screens (M3.5b, ADR-0007): the "Add PDF pages" dialog of the page list, the
// replacement screen (from a PDF page or from the settings) and the band's PDF list in the
// settings. They call the backend through `DesktopApi`; markup in pdfView.tsx, pure logic in
// pdfModel.ts. Every write is one undoable step offered through `onEdited`; a refusal keeps
// what the user chose (stale: reload around it, the preview is computed again).
import { useCallback, useEffect, useRef, useState } from "react";
import { t, type Locale } from "./i18n.js";
import {
  toCommandError,
  type AssetUse,
  type DesktopApi,
  type Edited,
  type PageList,
  type PdfPagesAdded,
  type ReplacementPreview,
  type UndoEntry,
  type UnreferencedAssets,
} from "./ipc.js";
import {
  addedNotice,
  checkRange,
  fullRange,
  mappingRows,
  pdfAssets,
  replacementRequest,
} from "./pdfModel.js";
import {
  AddPdfPagesDialogView,
  PdfAssetsView,
  ReplacePdfView,
  type AddPdfForm,
} from "./pdfView.js";
import { PersonalOnOldPdfs } from "./personalPdfScreens.js";
import { positionArg } from "./textImportModel.js";
import { errorNotice, type Notice } from "./viewModel.js";

/**
 * Opens the PDF file dialog (Rust side) and adds the chosen PDF. Returns the added asset's hash
 * (`null`: cancelled or refused) and the notice to show.
 */
export async function addPdfFile(
  api: DesktopApi,
  locale: Locale,
  bandId: string,
  onEdited: (undo: UndoEntry | null) => void,
): Promise<{ hash: string | null; notice: Notice }> {
  try {
    const result = await api.addPdf(bandId, locale);
    if (result.status === "cancelled") {
      return { hash: null, notice: { kind: "info", lines: [t(locale, "pdf.add.cancelled")] } };
    }
    if (result.undo !== null) onEdited(result.undo);
    return { hash: result.value.asset.hash, notice: addedNotice(locale, result.value) };
  } catch (e) {
    return { hash: null, notice: errorNotice(toCommandError(e), locale) };
  }
}

// ---------------------------------------------------------------------------------------------
// Add PDF pages (dialog of the page list)

export interface AddPdfPagesDialogProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  /** The page list the pages go into (its revision guards the step). */
  list: PageList;
  onEdited: (undo: UndoEntry | null) => void;
  /** The pages were added. */
  onDone: (added: Edited<PdfPagesAdded>) => void;
  /** The arrangement changed elsewhere: the page list loads again (the dialog stays open). */
  onStale: () => void;
  onCancel: () => void;
}

export function AddPdfPagesDialog(p: AddPdfPagesDialogProps) {
  const { api, locale, bandId } = p;
  const [pdfs, setPdfs] = useState<AssetUse[] | null>(null);
  const [form, setForm] = useState<AddPdfForm>({
    asset: null,
    first: "1",
    last: "1",
    fit: "page",
    position: "end",
  });
  const [busy, setBusy] = useState(false);
  const [addingFile, setAddingFile] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);

  const load = useCallback(
    async (select: string | null) => {
      try {
        const list = pdfAssets(await api.assetList(bandId));
        setPdfs(list);
        setForm((f) => {
          const pick = select ?? f.asset ?? (list.length === 1 ? (list[0]?.hash ?? null) : null);
          const asset = list.find((a) => a.hash === pick) ?? null;
          if (asset === null) return { ...f, asset: null };
          if (asset.hash === f.asset) return f;
          return { ...f, asset: asset.hash, ...fullRange(asset.pdfPageCount ?? 1) };
        });
      } catch (e) {
        setPdfs([]);
        setNotice(errorNotice(toCommandError(e), locale));
      }
    },
    [api, bandId, locale],
  );

  useEffect(() => {
    void load(null);
  }, [load]);

  const onAddFile = () => {
    if (addingFile || busy) return;
    setAddingFile(true);
    setNotice(null);
    void addPdfFile(api, locale, bandId, p.onEdited)
      .then(async ({ hash, notice: n }) => {
        setNotice(n);
        if (hash !== null) await load(hash);
      })
      .finally(() => setAddingFile(false));
  };

  const onSubmit = () => {
    const asset = pdfs?.find((a) => a.hash === form.asset);
    if (busy || asset === undefined) return;
    const range = checkRange(locale, form, asset.pdfPageCount ?? 0);
    if (!range.ok) return;
    setBusy(true);
    setNotice(null);
    const libraryPages = p.list.pages.length;
    api
      .addPdfPages(
        bandId,
        p.list.arrangementId,
        p.list.arrangementRevision,
        { asset: asset.hash, firstPage: range.first, lastPage: range.last, fit: form.fit },
        positionArg(form.position, libraryPages) ?? null,
      )
      .then((added) => {
        setBusy(false);
        p.onDone(added);
      })
      .catch((e: unknown) => {
        const err = toCommandError(e);
        setBusy(false);
        setNotice(errorNotice(err, locale));
        if (err.code === "stale_record") p.onStale();
      });
  };

  return (
    <AddPdfPagesDialogView
      locale={locale}
      pdfs={pdfs}
      form={form}
      pageCount={p.list.pages.length}
      busy={busy}
      addingFile={addingFile}
      notice={notice}
      onForm={setForm}
      onAddFile={onAddFile}
      onSubmit={onSubmit}
      onCancel={() => !busy && p.onCancel()}
    />
  );
}

// ---------------------------------------------------------------------------------------------
// Replace a PDF

export interface ReplacePdfScreenProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  /** The PDF to replace (hash). */
  oldAsset: string;
  /** Opened from an arrangement's page: the replacement can be limited to it. */
  arrangement: { id: string; name: string } | null;
  onEdited: (undo: UndoEntry | null) => void;
  /** Back to where it was opened (`newAsset`: the replacement was applied with that PDF). */
  onClose: (newAsset: string | null) => void;
}

export function ReplacePdfScreen(p: ReplacePdfScreenProps) {
  const { api, locale, bandId, oldAsset } = p;
  const [pdfs, setPdfs] = useState<AssetUse[] | null>(null);
  const [newAsset, setNewAsset] = useState<string | null>(null);
  const [scoped, setScoped] = useState(p.arrangement !== null);
  const [overrides, setOverrides] = useState<ReadonlyMap<number, number | null>>(new Map());
  const [preview, setPreview] = useState<ReplacementPreview | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [addingFile, setAddingFile] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [again, setAgain] = useState(0);
  const request = useRef(0);

  const loadPdfs = useCallback(async () => {
    try {
      setPdfs(pdfAssets(await api.assetList(bandId)));
    } catch (e) {
      setPdfs([]);
      setNotice(errorNotice(toCommandError(e), locale));
    }
  }, [api, bandId, locale]);

  useEffect(() => {
    void loadPdfs();
  }, [loadPdfs]);

  const old = pdfs?.find((a) => a.hash === oldAsset) ?? null;
  const others = (pdfs ?? []).filter((a) => a.hash !== oldAsset);
  const chosen = others.find((a) => a.hash === newAsset) ?? null;
  const arrangementId = scoped && p.arrangement !== null ? p.arrangement.id : null;
  const rows =
    old !== null && chosen !== null
      ? mappingRows(old.pdfPageCount ?? 0, chosen.pdfPageCount ?? 0, overrides)
      : null;
  const req =
    rows !== null && chosen !== null
      ? replacementRequest(oldAsset, chosen.hash, arrangementId, rows)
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
      .previewPdfReplacement(bandId, req)
      .then((pv) => {
        if (n !== request.current) return;
        setPreview(pv);
      })
      .catch((e: unknown) => {
        if (n !== request.current) return;
        setPreview(null);
        setNotice(errorNotice(toCommandError(e), locale));
      })
      .finally(() => n === request.current && setLoading(false));
    // `reqKey` stands for `req` (a new object on every render).
  }, [api, bandId, locale, reqKey, again]);

  const onAddFile = () => {
    if (addingFile || busy) return;
    setAddingFile(true);
    setNotice(null);
    void addPdfFile(api, locale, bandId, p.onEdited)
      .then(async ({ hash, notice: n }) => {
        setNotice(n);
        await loadPdfs();
        if (hash !== null && hash !== oldAsset) {
          setNewAsset(hash);
          setOverrides(new Map());
        }
      })
      .finally(() => setAddingFile(false));
  };

  const onApply = () => {
    if (busy || req === null || preview === null) return;
    setBusy(true);
    setNotice(null);
    api
      .replacePdf(bandId, req, preview.revision)
      .then((done) => {
        p.onEdited(done.undo);
        p.onClose(req.newAsset);
      })
      .catch((e: unknown) => {
        setBusy(false);
        setNotice(errorNotice(toCommandError(e), locale));
        // Stale or blocked by a draft: show the current state, keep the choices.
        setAgain((n) => n + 1);
      });
  };

  return (
    <ReplacePdfView
      locale={locale}
      old={old}
      others={others}
      newAsset={newAsset}
      arrangementName={p.arrangement?.name ?? null}
      scoped={scoped}
      overrides={overrides}
      preview={preview}
      loading={loading}
      busy={busy}
      addingFile={addingFile}
      notice={notice}
      onNewAsset={(hash) => {
        setNewAsset(hash);
        setNotice(null);
      }}
      onAddFile={onAddFile}
      onScoped={setScoped}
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

// ---------------------------------------------------------------------------------------------
// The band's PDFs (settings)

export interface PdfAssetsSectionProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  /** Changes when the library changed outside (undo, import): load again. */
  reloadToken: number;
  onEdited: (undo: UndoEntry | null) => void;
}

export function PdfAssetsSection(p: PdfAssetsSectionProps) {
  const { api, locale, bandId } = p;
  const [pdfs, setPdfs] = useState<AssetUse[] | null>(null);
  const [unused, setUnused] = useState<UnreferencedAssets | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [replacing, setReplacing] = useState<string | null>(null);
  // After a replacement: members' notes still on that PDF (M3.5b part 2).
  const [replaced, setReplaced] = useState<{ old: string; new: string } | null>(null);
  const [moving, setMoving] = useState(false);
  const [own, setOwn] = useState(0);
  const onMoving = useCallback((m: boolean) => {
    setMoving(m);
    // Back from a move: the "used by" counts may have changed.
    if (!m) setOwn((n) => n + 1);
  }, []);
  const listAgain = useCallback(() => {
    setReplaced(null);
    setOwn((n) => n + 1);
  }, []);

  useEffect(() => {
    let alive = true;
    Promise.all([api.assetList(bandId), api.unreferencedAssets(bandId)])
      .then(([list, u]) => {
        if (!alive) return;
        setPdfs(pdfAssets(list));
        setUnused(u);
      })
      .catch((e: unknown) => alive && setNotice(errorNotice(toCommandError(e), locale)));
    return () => {
      alive = false;
    };
  }, [api, bandId, locale, p.reloadToken, own]);

  if (replacing !== null) {
    return (
      <ReplacePdfScreen
        api={api}
        locale={locale}
        bandId={bandId}
        oldAsset={replacing}
        arrangement={null}
        onEdited={p.onEdited}
        onClose={(newAsset) => {
          setReplacing(null);
          if (newAsset !== null) setReplaced({ old: replacing, new: newAsset });
          setOwn((n) => n + 1);
        }}
      />
    );
  }
  if (replaced !== null) {
    return (
      <PersonalOnOldPdfs
        api={api}
        locale={locale}
        bandId={bandId}
        reloadToken={p.reloadToken}
        onlyAsset={replaced.old}
        preferAsset={replaced.new}
        onEdited={p.onEdited}
        onDone={listAgain}
      />
    );
  }
  return (
    <>
      {!moving && (
        <PdfAssetsView
          locale={locale}
          pdfs={pdfs}
          unused={unused}
          notice={notice}
          busy={false}
          onReplace={(hash) => {
            setNotice(null);
            setReplacing(hash);
          }}
        />
      )}
      <PersonalOnOldPdfs
        api={api}
        locale={locale}
        bandId={bandId}
        // Both only grow: the sum changes whenever either does.
        reloadToken={p.reloadToken + own}
        onlyAsset={null}
        onEdited={p.onEdited}
        onMoving={onMoving}
      />
    </>
  );
}
