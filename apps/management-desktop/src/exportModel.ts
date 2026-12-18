// ChordPro export in the desktop (M3.7b, ADR-0013 M3.7a amendment): the notice after an
// export – the written file's name and the export warnings of cs-app as localized texts – and
// the call itself (the save dialog opens on the Rust side). Pure apart from the API call; no
// undo (an export changes nothing in the library).
import { t, type Locale, type MessageKey } from "./i18n.js";
import {
  toCommandError,
  type ChordProExported,
  type DesktopApi,
  type ExportWarning,
  type ExportWarningCode,
} from "./ipc.js";
import { errorNotice, type Notice } from "./viewModel.js";

/** Codes whose text shows a count (with a singular form for one). */
const COUNTED: ReadonlySet<ExportWarningCode> = new Set<ExportWarningCode>([
  "voice_colours_dropped",
  "bold_dropped",
  "chord_skipped",
  "chord_moved",
  "control_characters_replaced",
  "canvas_text_exported",
  "image_skipped",
  "pdf_view_skipped",
  "unlisted_drafts_not_exported",
]);

/** Codes whose text names a page. */
const PAGED: ReadonlySet<ExportWarningCode> = new Set<ExportWarningCode>([
  "voice_colours_dropped",
  "bold_dropped",
  "chord_skipped",
  "chord_moved",
  "control_characters_replaced",
  "canvas_text_exported",
  "image_skipped",
  "pdf_view_skipped",
  "empty_page",
  "draft_not_exported",
]);

function isKnown(code: string): code is ExportWarningCode {
  return COUNTED.has(code as ExportWarningCode) || PAGED.has(code as ExportWarningCode);
}

/** The localized text of one export warning (a generic text for unknown or incomplete ones). */
export function exportWarningText(locale: Locale, w: ExportWarning): string {
  const unknown = () => t(locale, "export.warn.unknown", { code: w.code });
  if (!isKnown(w.code)) return unknown();
  const counted = COUNTED.has(w.code);
  if ((counted && w.count === null) || (PAGED.has(w.code) && w.page === null)) return unknown();
  const one = counted && w.count === 1;
  const key = `export.warn.${w.code}${one ? "One" : ""}` as MessageKey;
  return t(locale, key, {
    count: w.count ?? 0,
    page: w.page ?? 0,
    chord: w.text ?? "",
  });
}

/** The notice after a written export: the file name, then each warning. */
export function exportedNotice(locale: Locale, done: ChordProExported): Notice {
  const lines = [t(locale, "export.done", { file: done.fileName })];
  if (done.warnings.length > 0) {
    lines.push(t(locale, "export.warningsIntro"));
    for (const w of done.warnings) lines.push(exportWarningText(locale, w));
  }
  return { kind: "success", lines };
}

/**
 * "Export as ChordPro…": opens the save dialog (Rust side) and writes the arrangement's library
 * pages; returns the notice to show (written, cancelled or why it failed). Never throws.
 */
export async function exportChordPro(
  api: Pick<DesktopApi, "exportChordPro">,
  locale: Locale,
  bandId: string,
  arrangementId: string,
): Promise<Notice> {
  try {
    const result = await api.exportChordPro(bandId, arrangementId, locale);
    if (result.status === "cancelled") {
      return { kind: "info", lines: [t(locale, "export.cancelled")] };
    }
    return exportedNotice(locale, result);
  } catch (e) {
    const err = toCommandError(e);
    if (err.code === "failed") {
      return {
        kind: "error",
        lines: [t(locale, "export.failed"), t(locale, "error.detail", { message: err.message })],
      };
    }
    return errorNotice(err, locale);
  }
}
