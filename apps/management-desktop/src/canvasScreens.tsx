// Stateful canvas page pickers (M3.6c): "Add image…" (the image file dialog opens on the Rust
// side; the image is then placed by the canvas editor at its pixel aspect ratio) and the
// "Add a PDF view" dialog (one of the band's PDFs or a new PDF file, a page). Markup in
// canvasView.tsx, pure logic in canvasModel.ts. Adding a file is one undoable step offered
// through `onEdited`; placing an element is an edit of the page draft (autosaved).
import { useCallback, useContext, useEffect, useState } from "react";
import type { NewImage, NewPdfView } from "@cs/editor";
import { t, type Locale } from "./i18n.js";
import { toCommandError, type AssetUse, type DesktopApi, type UndoEntry } from "./ipc.js";
import { imageAddedNotice, newImageOf, parsePdfPage, pdfPageSize } from "./canvasModel.js";
import { AddPdfViewDialogView, type AddPdfViewForm } from "./canvasView.js";
import { pdfAssets } from "./pdfModel.js";
import { PdfPreviewContext, type PdfPreviewSupport } from "./pdfPreview.js";
import { addPdfFile } from "./pdfScreens.js";
import { errorNotice, type Notice } from "./viewModel.js";

/**
 * "Add image…": opens the image file dialog (Rust side) and adds the chosen image to the band.
 * Returns where to place it (`null`: cancelled, refused, or its size is unknown) and the notice.
 */
export async function pickImage(
  api: Pick<DesktopApi, "addImage">,
  locale: Locale,
  bandId: string,
  onEdited: (undo: UndoEntry | null) => void,
): Promise<{ image: NewImage | null; notice: Notice }> {
  try {
    const result = await api.addImage(bandId, locale);
    if (result.status === "cancelled") {
      return {
        image: null,
        notice: { kind: "info", lines: [t(locale, "canvas.image.cancelled")] },
      };
    }
    if (result.undo !== null) onEdited(result.undo);
    const image = newImageOf(result.value.asset);
    return { image, notice: imageAddedNotice(locale, result.value, image !== null) };
  } catch (e) {
    return { image: null, notice: errorNotice(toCommandError(e), locale) };
  }
}

/** Longest wait for a PDF page's size before the view is placed as A4 portrait. */
const PAGE_SIZE_TIMEOUT_MS = 4000;

/** The shown size of a PDF page (aspect ratio of the new view); `undefined` if not known. */
export async function pdfViewPageSize(
  support: PdfPreviewSupport | null,
  asset: string,
  page: number,
): Promise<{ width: number; height: number } | undefined> {
  if (support === null) return undefined;
  const acquiring = support.pdfCache.acquire(asset, support.assetUrl(asset)).catch(() => null);
  const lease = await Promise.race([
    acquiring,
    new Promise<null>((ok) => setTimeout(() => ok(null), PAGE_SIZE_TIMEOUT_MS)),
  ]);
  if (lease === null) {
    // Too slow: a lease that arrives later is given back at once.
    void acquiring.then((late) => late?.release());
    return undefined;
  }
  try {
    const p = await lease.doc.getPage(page);
    const size = p.size();
    return size.width > 0 && size.height > 0 ? pdfPageSize(size, p.rotate) : undefined;
  } catch {
    return undefined;
  } finally {
    lease.release();
  }
}

export interface AddPdfViewDialogProps {
  api: DesktopApi;
  locale: Locale;
  bandId: string;
  onEdited: (undo: UndoEntry | null) => void;
  /** The view to place (the dialog has closed). */
  onDone: (view: NewPdfView, fileName: string) => void;
  onCancel: () => void;
}

export function AddPdfViewDialog(p: AddPdfViewDialogProps) {
  const { api, locale, bandId } = p;
  const support = useContext(PdfPreviewContext);
  const [pdfs, setPdfs] = useState<AssetUse[] | null>(null);
  const [form, setForm] = useState<AddPdfViewForm>({ asset: null, page: "1" });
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
          return asset.hash === f.asset ? f : { asset: asset.hash, page: "1" };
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
    const page = parsePdfPage(form.page, asset.pdfPageCount ?? 0);
    if (page === null) return;
    setBusy(true);
    void pdfViewPageSize(support, asset.hash, page).then((pageSize) => {
      setBusy(false);
      p.onDone(
        { asset: asset.hash, page, fit: "page", ...(pageSize ? { pageSize } : {}) },
        asset.originalName,
      );
    });
  };

  return (
    <AddPdfViewDialogView
      locale={locale}
      pdfs={pdfs}
      form={form}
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
