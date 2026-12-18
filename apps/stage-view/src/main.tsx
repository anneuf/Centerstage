/// <reference types="vite/client" />
// Stage view entry.
//
// Live mode (default): follows the stage server over the loopback API (`ws://<host>/ws`,
// docs/architecture/contracts/loopback-api.md); the foot switch keys send cs-live commands.
// Demo mode (`?demo` or `?state=<DemoStateName>`): the synthetic demo show (src/demo, DEMO ONLY)
// for development and the visual check.
// Asset bytes (PDF/image elements, M2.9b): live from the stage server (`/api/v1/assets/<hash>`,
// LiveStage default), demo from the bundled synthetic chart (demoAssetUrl).
//
// Query: ?clock=HH:MM:SS fixes the clock, ?font=arial uses the system Arial instead of the
// bundled Arimo (visual check only). Demo only: ?lang=<locale> replaces the band locale (stage
// markers in en/de/fr/it/es), ?stale=1 shows the offline marker (visual check, M3.1b). Sets document.title = "DONE" once fonts are loaded (visual
// check / smoke handshake).
import { useEffect, useMemo, useState } from "react";
import { createRoot } from "react-dom/client";
import "@cs/renderer/fonts.css";
import { legacyTheme, type StageTheme } from "@cs/renderer";
import { StageView } from "./StageView.js";
import { toStageViewModel } from "./adapter.js";
import { fixedClock, systemClock, type Clock } from "./clock.js";
import { blockContextMenu } from "./input/contextMenu.js";
import { attachFootSwitchKeys } from "./input/keys.js";
import { LiveClient, httpFetchSnapshot, loopbackUrl } from "./live/client.js";
import { LiveStage } from "./live/LiveStage.js";
import { attachLivePedal } from "./live/stage.js";
import {
  DEMO_STATES,
  demoGesture,
  demoSnapshotFor,
  demoStep,
  demoView,
  type DemoState,
  type DemoStateName,
} from "./demo/demoShow.js";
import { demoAssetUrl } from "./demo/demoAssets.js";
import { asLocale } from "./i18n.js";

const q = new URLSearchParams(location.search);
const demo = q.has("demo") || q.has("state");
const stateName = q.get("state") ?? "reconstruction";
const initial: DemoState =
  stateName in DEMO_STATES ? DEMO_STATES[stateName as DemoStateName] : DEMO_STATES.reconstruction;
const clockParam = /^(\d\d):(\d\d):(\d\d)$/.exec(q.get("clock") ?? "");
const clock: Clock = clockParam
  ? fixedClock(Number(clockParam[1]), Number(clockParam[2]), Number(clockParam[3]))
  : systemClock;

// Visual check only: system Arial (what the baseline uses) to isolate layout from glyph shapes.
const arial = q.get("font") === "arial";
const theme: StageTheme = arial
  ? { ...legacyTheme, fontFamily: "Arial", fallbackFonts: ["Arial", "sans-serif"] }
  : legacyTheme;
const baseSnapshot = demoSnapshotFor(initial);
const snapshot = arial
  ? {
      ...baseSnapshot,
      pages: baseSnapshot.pages.map((p) => ({ ...p, style: { ...p.style, font_family: "Arial" } })),
    }
  : baseSnapshot;

// Demo only (visual check): marker locale and offline marker.
const demoLocale = asLocale(q.get("lang"));
const demoStale = q.get("stale") === "1";

function DemoApp() {
  const [state, setState] = useState<DemoState>(initial);
  useEffect(() => {
    // Foot switch (PageDown/PageUp, arrows): short press = page, long press = song (ADR-0006).
    const detach = attachFootSwitchKeys(window, (g) => setState((s) => demoGesture(s, g)));
    // Demo only: P pause, B blackout.
    const onKey = (ev: KeyboardEvent) => {
      if (ev.repeat || !["p", "P", "b", "B"].includes(ev.key)) return;
      setState((s) => demoStep(s, ev.key));
    };
    window.addEventListener("keydown", onKey);
    return () => {
      detach();
      window.removeEventListener("keydown", onKey);
    };
  }, []);
  const model = useMemo(() => {
    const m = toStageViewModel(snapshot, demoView(state));
    return demoLocale ? { ...m, locale: demoLocale } : m;
  }, [state]);
  return (
    <StageView
      model={model}
      clock={clock}
      theme={theme}
      assetUrl={demoAssetUrl}
      stale={demoStale}
    />
  );
}

function LiveApp({ client }: { client: LiveClient }) {
  useEffect(() => {
    client.start();
    // The only input of the performance view: foot switch keys (ignored while the server
    // reads the foot switch itself, see attachLivePedal).
    const detach = attachLivePedal(window, client);
    return () => {
      detach();
      client.stop();
    };
  }, [client]);
  return <LiveStage client={client} clock={clock} theme={theme} />;
}

// No context menu on the stage view, live or demo (kiosk: no flag/policy disables it).
blockContextMenu(window);

const root = document.getElementById("root");
if (!root) throw new Error("#root missing");
createRoot(root).render(
  demo ? (
    <DemoApp />
  ) : (
    <LiveApp
      client={
        new LiveClient({
          url: loopbackUrl(location),
          view: "stage",
          createSocket: (url) => new WebSocket(url),
          fetchSnapshot: httpFetchSnapshot,
        })
      }
    />
  ),
);

void Promise.all([document.fonts.load("400 42px Arimo"), document.fonts.load("700 42px Arimo")])
  .then(() => document.fonts.ready)
  .then(() => setTimeout(() => (document.title = "DONE"), 300));
