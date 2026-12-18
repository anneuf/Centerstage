/// <reference types="vite/client" />
// Entry of the desktop UI (M3.1). The UI language and the key notation are remembered on this
// device (localStorage of the app's own origin, see localeStore.ts; no band data there).
// Stage font (Arimo, bundled, OFL-1.1) and the lyrics editor's styles (M3.3c): files of the app
// origin only (CSP font-src/style-src 'self').
import "@cs/renderer/fonts.css";
import "@cs/editor/editor.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App.js";
import type { Locale } from "./i18n.js";
import { tauriApi } from "./ipc.js";
import type { KeyNotationPreference } from "./keyNotation.js";
import {
  loadKeyNotationPreference,
  loadLocale,
  saveKeyNotationPreference,
  saveLocale,
  type LocaleStorage,
} from "./localeStore.js";

function storage(): LocaleStorage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

function onLocaleChange(locale: Locale): void {
  document.documentElement.lang = locale;
  saveLocale(storage(), locale);
}

function onKeyNotationChange(preference: KeyNotationPreference): void {
  saveKeyNotationPreference(storage(), preference);
}

const locale = loadLocale(storage(), navigator.languages);
document.documentElement.lang = locale;

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <App
        api={tauriApi}
        initialLocale={locale}
        onLocaleChange={onLocaleChange}
        initialKeyNotation={loadKeyNotationPreference(storage())}
        onKeyNotationChange={onKeyNotationChange}
      />
    </StrictMode>,
  );
}
