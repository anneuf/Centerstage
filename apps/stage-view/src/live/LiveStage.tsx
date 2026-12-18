// The live performance view: the stage layout driven by the stage server (loopback API). No
// controls, no editing – the foot switch is the only input (attached by the caller).
import { useMemo } from "react";
import type { StageTheme } from "@cs/renderer";
import { StageView } from "../StageView.js";
import type { Clock } from "../clock.js";
import { liveAssetUrl, type LiveClient } from "./client.js";
import { liveModel, useClientState } from "./stage.js";

export interface LiveStageProps {
  client: Pick<LiveClient, "getState" | "subscribe">;
  clock: Clock;
  theme?: StageTheme | undefined;
  viewport?: { width: number; height: number } | undefined;
  /** Asset hash → URL (default: the stage server's asset endpoint, liveAssetUrl). */
  assetUrl?: ((hash: string) => string) | undefined;
}

export function LiveStage({
  client,
  clock,
  theme,
  viewport,
  assetUrl = liveAssetUrl,
}: LiveStageProps) {
  const cs = useClientState(client);
  const { state, snapshot, snapshotId } = cs;
  const model = useMemo(
    () => liveModel({ state, snapshot, snapshotId }),
    [state, snapshot, snapshotId],
  );
  return (
    <StageView
      model={model}
      clock={clock}
      theme={theme}
      viewport={viewport}
      stale={cs.stale}
      assetUrl={assetUrl}
    />
  );
}
