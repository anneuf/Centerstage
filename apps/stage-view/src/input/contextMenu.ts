// Blocks the browser context menu on the stage view (live and demo; M2.7c). On the kiosk a stray
// right click (mouse left plugged in, touch long-press) would open Chromium's menu over the stage,
// and no Chromium flag or policy disables it (deployment/linux-kiosk/RESULTS.md). The admin page
// does not call this and keeps its normal context menu.
import type { KeyTarget } from "./keys.js";

/** Cancels every `contextmenu` event on `target`. Returns a detach function. */
export function blockContextMenu(target: KeyTarget): () => void {
  const onContextMenu = (ev: Event) => ev.preventDefault();
  target.addEventListener("contextmenu", onContextMenu);
  return () => target.removeEventListener("contextmenu", onContextMenu);
}
