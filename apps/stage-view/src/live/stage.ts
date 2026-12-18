// Live performance view wiring: client state → stage model, pedal gestures → cs-live commands.
// The performance view has no other controls and no editing (backlog 2.7): its only input is
// the foot switch (PageDown/PageUp, arrows) through the shared gesture recognizer.
import { useSyncExternalStore } from "react";
import { toStageViewModel } from "../adapter.js";
import type { Gesture } from "../input/gesture.js";
import { attachFootSwitchKeys, type FootSwitchKeysOptions, type KeyTarget } from "../input/keys.js";
import type { StageViewModel } from "../model.js";
import type { ClientState, LiveClient } from "./client.js";
import type { Action, LoopbackState } from "./protocol.js";

/**
 * The stage model of the last state, or `null` (black screen): no state yet, no show (idle),
 * or the snapshot named by the state is not loaded yet (never rendered against another show).
 */
export function liveModel(
  cs: Pick<ClientState, "state" | "snapshot" | "snapshotId">,
): StageViewModel | null {
  const s = cs.state;
  if (!s?.view || !cs.snapshot || s.snapshot_id === null || cs.snapshotId !== s.snapshot_id) {
    return null;
  }
  return toStageViewModel(cs.snapshot, s.view);
}

/**
 * The command for a pedal gesture, or `null` when the browser key must be ignored: no state, or
 * the stage server reads a foot switch itself (`foot_switch.attached`, ADR-0008) – a press must
 * never count twice.
 */
export function pedalAction(state: LoopbackState | null, gesture: Gesture): Action | null {
  if (!state || state.foot_switch.attached) return null;
  return { action: gesture };
}

/**
 * Browser pedal keys → commands through `client.sendPedal` (one in flight plus at most one
 * pending press; a further press while both are taken is dropped – see client.ts).
 */
export function attachLivePedal(
  target: KeyTarget,
  client: Pick<LiveClient, "getState" | "sendPedal">,
  options?: FootSwitchKeysOptions,
): () => void {
  return attachFootSwitchKeys(
    target,
    (g) => {
      const action = pedalAction(client.getState().state, g);
      if (action) client.sendPedal(action);
    },
    options,
  );
}

/** React binding of a LiveClient's state. */
export function useClientState(client: Pick<LiveClient, "getState" | "subscribe">): ClientState {
  return useSyncExternalStore(client.subscribe, client.getState, client.getState);
}
