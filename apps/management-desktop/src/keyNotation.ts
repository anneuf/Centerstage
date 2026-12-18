// Key notation (M3.2d, M3.2e, ADR-0018): how keys are shown and typed. Stored keys stay
// canonical English (`B`, `Bb`, `F#m`); in German notation B natural is shown and read as `H`
// and B flat as `B`. Conversion keeps the key's meaning.
//
// The notation in effect on this computer is the personal preference if the user chose one,
// else the band setting of the current band (`BandEntry.keyNotation`), else English.
import type { BandEntry, KeyNotation } from "./ipc.js";

/** The personal choice: follow the band setting, or always one notation on this computer. */
export type KeyNotationPreference = "band" | KeyNotation;

/** A key as letter, accidental and mode (`null` if the text is not a key in that notation). */
function parseKeyText(
  text: string,
  notation: KeyNotation,
): { letter: string; accidental: "" | "#" | "b"; minor: boolean } | null {
  const m = /^\s*([A-H])([#♯b♭]?)(m?)\s*$/.exec(text);
  if (!m) return null;
  const raw = m[1] ?? "";
  const accRaw = m[2] ?? "";
  let accidental: "" | "#" | "b" =
    accRaw === "" ? "" : accRaw === "#" || accRaw === "♯" ? "#" : "b";
  let letter = raw;
  if (notation === "english") {
    if (raw === "H") return null;
  } else if (raw === "B") {
    // German `B` is B flat; `B` with an accidental is ambiguous (cs-domain rejects it).
    if (accidental !== "") return null;
    accidental = "b";
  } else if (raw === "H") {
    letter = "B";
  }
  return { letter, accidental, minor: m[3] === "m" };
}

function spellKey(
  k: { letter: string; accidental: "" | "#" | "b"; minor: boolean },
  notation: KeyNotation,
): string {
  let note = k.letter + k.accidental;
  if (notation === "german" && k.letter === "B")
    note = k.accidental === "b" ? "B" : "H" + k.accidental;
  return note + (k.minor ? "m" : "");
}

/**
 * `text` (a key typed or shown in notation `from`) spelled in notation `to`, with the same
 * meaning. Text that is not a key in `from` (blank, half typed, invalid) stays unchanged.
 */
export function convertKeyText(text: string, from: KeyNotation, to: KeyNotation): string {
  if (from === to) return text;
  const k = parseKeyText(text, from);
  return k === null ? text : spellKey(k, to);
}

/** A stored (canonical English) key as shown in `notation` (`""` for none). */
export function displayKey(stored: string | null, notation: KeyNotation): string {
  return stored === null ? "" : convertKeyText(stored, "english", notation);
}

/** The band's notation (`english` when unknown or missing). */
export function bandNotation(band: Pick<BandEntry, "keyNotation"> | null | undefined): KeyNotation {
  return band?.keyNotation === "german" ? "german" : "english";
}

/** The notation in effect: the personal choice, else the band setting, else English. */
export function effectiveNotation(
  preference: KeyNotationPreference,
  band: Pick<BandEntry, "keyNotation"> | null | undefined,
): KeyNotation {
  return preference === "band" ? bandNotation(band) : preference;
}
