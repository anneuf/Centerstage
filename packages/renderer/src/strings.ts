// Localized texts of the renderer itself (ADR-0016: en, de, fr, it, es, like the apps). The
// renderer draws page content, which is never translated; only its own status boxes (asset
// errors, loading) need words. Every locale table is typed against the `en` keys, so a missing
// translation fails the type check.

/** UI locales (ADR-0016). Wider than the band locale of the current domain contract (en/de). */
export type RendererLocale = "en" | "de" | "fr" | "it" | "es";

const en = {
  "pdf.loading": "Loading PDF…",
  "pdf.unavailable": "PDF not available",
  "pdf.invalid": "PDF cannot be read",
  "pdf.password": "PDF is password-protected",
  "pdf.page": "PDF page {page} does not exist",
  "pdf.unsupported": "This browser cannot show PDFs",
  "pdf.render": "PDF could not be displayed",
  "image.unavailable": "Image not available",
} as const;

export type RendererMessageKey = keyof typeof en;

const de: Record<RendererMessageKey, string> = {
  "pdf.loading": "PDF wird geladen…",
  "pdf.unavailable": "PDF nicht verfügbar",
  "pdf.invalid": "PDF kann nicht gelesen werden",
  "pdf.password": "PDF ist passwortgeschützt",
  "pdf.page": "PDF-Seite {page} gibt es nicht",
  "pdf.unsupported": "Dieser Browser kann keine PDFs anzeigen",
  "pdf.render": "PDF konnte nicht angezeigt werden",
  "image.unavailable": "Bild nicht verfügbar",
};

// fr: draft – native-speaker review required before release (ADR-0016).
const fr: Record<RendererMessageKey, string> = {
  "pdf.loading": "Chargement du PDF…",
  "pdf.unavailable": "PDF indisponible",
  "pdf.invalid": "Impossible de lire le PDF",
  "pdf.password": "Le PDF est protégé par un mot de passe",
  "pdf.page": "La page {page} du PDF n’existe pas",
  "pdf.unsupported": "Ce navigateur ne peut pas afficher les PDF",
  "pdf.render": "Impossible d’afficher le PDF",
  "image.unavailable": "Image indisponible",
};

// it: draft – native-speaker review required before release (ADR-0016).
const it: Record<RendererMessageKey, string> = {
  "pdf.loading": "Caricamento PDF…",
  "pdf.unavailable": "PDF non disponibile",
  "pdf.invalid": "Impossibile leggere il PDF",
  "pdf.password": "Il PDF è protetto da password",
  "pdf.page": "La pagina {page} del PDF non esiste",
  "pdf.unsupported": "Questo browser non può mostrare PDF",
  "pdf.render": "Impossibile visualizzare il PDF",
  "image.unavailable": "Immagine non disponibile",
};

// es: draft – native-speaker review required before release (ADR-0016).
const es: Record<RendererMessageKey, string> = {
  "pdf.loading": "Cargando PDF…",
  "pdf.unavailable": "PDF no disponible",
  "pdf.invalid": "No se puede leer el PDF",
  "pdf.password": "El PDF está protegido con contraseña",
  "pdf.page": "La página {page} del PDF no existe",
  "pdf.unsupported": "Este navegador no puede mostrar PDF",
  "pdf.render": "No se ha podido mostrar el PDF",
  "image.unavailable": "Imagen no disponible",
};

export const RENDERER_MESSAGES: Record<RendererLocale, Record<RendererMessageKey, string>> = {
  en,
  de,
  fr,
  it,
  es,
};

/** The renderer message `key` in `locale` (unknown or missing locales fall back to English). */
export function rendererText(
  locale: string | undefined,
  key: RendererMessageKey,
  params?: Record<string, string | number>,
): string {
  const table = Object.hasOwn(RENDERER_MESSAGES, locale ?? "")
    ? RENDERER_MESSAGES[locale as RendererLocale]
    : en;
  const text = table[key];
  if (!params) return text;
  return text.replace(/\{(\w+)\}/g, (m, name: string) =>
    name in params ? String(params[name]) : m,
  );
}
