// Pure logic of creating a band (M3.3h): the form, its input and the same-name hint.
import { t, type Locale } from "./i18n.js";
import type { CommandError, KeyNotation, NewBand, UndoEntry } from "./ipc.js";
import { errorNotice, type Notice } from "./viewModel.js";

export interface BandForm {
  name: string;
  /** The band's default UI language. */
  locale: Locale;
  keyNotation: KeyNotation;
}

/** A new form: language = the UI language, notation English (ADR-0018 default). */
export function initialBandForm(locale: Locale): BandForm {
  return { name: "", locale, keyNotation: "english" };
}

export function newBandInput(form: BandForm): NewBand {
  return { name: form.name, locale: form.locale, keyNotation: form.keyNotation };
}

/** Another band already has this name (names may repeat; only a hint). */
export function sameNameExists(name: string, existing: readonly string[]): boolean {
  const n = name.trim().toLocaleLowerCase();
  return n !== "" && existing.some((e) => e.trim().toLocaleLowerCase() === n);
}

/**
 * The notice for a refused undo: for a band creation it says why (cs-app gives only free text:
 * the band already has data or was changed), with the backend's detail; else the generic one.
 */
export function undoFailedNotice(locale: Locale, entry: UndoEntry, error: CommandError): Notice {
  if (error.code === "undo_not_possible" && entry.action === "create_band") {
    return {
      kind: "error",
      lines: [
        t(locale, "undo.createBandRefused", { band: entry.bandName ?? "" }),
        t(locale, "error.detail", { message: error.message }),
      ],
    };
  }
  return errorNotice(error, locale);
}
