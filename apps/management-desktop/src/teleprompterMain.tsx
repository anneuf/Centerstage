/// <reference types="vite/client" />
// Entry of the teleprompter window (M3.7c; a second Tauri window, `teleprompter.html`, created
// by `open_teleprompter_window` with its own capability). The band comes from the page's query
// (`?band=<uuid>`, set by Rust from a parsed band ID; checked again by every command). The UI
// language is the main window's choice (same app origin, same `localStorage` key) and follows
// it while the window is open.
import "@cs/renderer/fonts.css";
import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { blockContextMenu } from "@cs/stage-view";
import { t, type Locale } from "./i18n.js";
import { LOCALE_KEY, loadLocale, type LocaleStorage } from "./localeStore.js";
import { tauriTeleprompterApi } from "./teleprompterIpc.js";
import { TeleprompterWindow } from "./teleprompterView.js";

function storage(): LocaleStorage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

function Root({ bandId }: { bandId: string }) {
  const [locale, setLocale] = useState<Locale>(() => loadLocale(storage(), navigator.languages));
  useEffect(() => {
    document.documentElement.lang = locale;
    document.title = t(locale, "tp.title");
  }, [locale]);
  useEffect(() => {
    const onStorage = (e: StorageEvent) => {
      if (e.key === LOCALE_KEY) setLocale(loadLocale(storage(), navigator.languages));
    };
    window.addEventListener("storage", onStorage);
    return () => window.removeEventListener("storage", onStorage);
  }, []);
  return <TeleprompterWindow api={tauriTeleprompterApi} bandId={bandId} locale={locale} />;
}

// No context menu, like the stage view.
blockContextMenu(window);

const bandId = new URLSearchParams(location.search).get("band") ?? "";
const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <Root bandId={bandId} />
    </StrictMode>,
  );
}
