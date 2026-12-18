// DEMO ONLY – asset resolver of the demo show: the bundled synthetic chart (emitted by Vite as a
// hashed file, same origin, offline). Unknown hashes resolve to a path that does not exist.
import demoChartUrl from "./demo-chart.pdf?url";
import { DEMO_PDF_HASH } from "./demoShow.js";

export function demoAssetUrl(hash: string): string {
  return hash === DEMO_PDF_HASH ? demoChartUrl : `./demo-assets-missing/${hash}`;
}
