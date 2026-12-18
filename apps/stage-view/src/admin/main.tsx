// Local admin entry (`/admin` → admin.html, served by the stage server). Connects as
// `hello {view: "admin"}` over the loopback API; reads the show list over HTTP (read-only).
// Locale: `?lang=en|de|fr|it|es`, else the browser language if supported, else English.
import { useCallback, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "@cs/renderer/fonts.css";
import { pickLocale, t } from "../i18n.js";
import { LiveClient, httpFetchSnapshot, loopbackUrl } from "../live/client.js";
import type { ShowSummary } from "../live/protocol.js";
import { useClientState } from "../live/stage.js";
import { AdminView, type ShowList } from "./AdminView.js";

const locale = pickLocale(new URLSearchParams(location.search).get("lang"), navigator.languages);
document.documentElement.lang = locale;
document.title = t(locale, "admin.title");

async function fetchShows(): Promise<ShowSummary[]> {
  const res = await fetch("/api/v1/shows");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const body: unknown = await res.json();
  if (!Array.isArray(body)) throw new Error("not a list");
  return body as ShowSummary[];
}

const client = new LiveClient({
  url: loopbackUrl(location),
  view: "admin",
  createSocket: (url) => new WebSocket(url),
  fetchSnapshot: httpFetchSnapshot,
});

function AdminApp() {
  const cs = useClientState(client);
  const [shows, setShows] = useState<ShowList>(null);
  const refresh = useCallback(() => {
    setShows(null);
    fetchShows().then(setShows, () => setShows("error"));
  }, []);
  useEffect(() => {
    client.start();
    return () => client.stop();
  }, []);
  // (Re)read the list whenever the connection comes back (the box may have imported new data).
  useEffect(() => {
    if (cs.connection === "connected") refresh();
  }, [cs.connection, refresh]);
  return (
    <AdminView
      locale={locale}
      cs={cs}
      shows={shows}
      onLoadShow={(id) => client.loadShow(id)}
      onAction={(a) => client.sendCommand(a)}
      onRefreshShows={refresh}
    />
  );
}

const root = document.getElementById("root");
if (!root) throw new Error("#root missing");
createRoot(root).render(<AdminApp />);
