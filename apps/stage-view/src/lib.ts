// Reusable parts of the stage view for other apps (M3.7c: the desktop teleprompter renders a
// show exactly like the stage): the stage layout, the adapter from a snapshot + cs-live `view`
// to the layout model, the clock and the foot-switch key path (gesture recognizer, ADR-0006).
// Nothing here talks to a stage server; the stage's own entry points are main.tsx and admin.
export { StageView, SCREEN, REGIONS, type StageViewProps, type RegionName } from "./StageView.js";
export { toStageViewModel, setlistWindow, formatKey, formatBpm } from "./adapter.js";
export type {
  LivePosition,
  LivePlanEntry,
  LiveNextSlot,
  LiveView,
  Phase,
  SnapshotBody,
  SnapshotEntry,
  SnapshotSet,
  StageViewModel,
} from "./model.js";
export { systemClock, fixedClock, formatClock, type Clock } from "./clock.js";
export {
  DEFAULT_TIMING,
  GestureRecognizer,
  type Gesture,
  type Pedal,
  type Timing,
} from "./input/gesture.js";
export { PEDAL_KEYS, attachFootSwitchKeys, type FootSwitchKeysOptions } from "./input/keys.js";
export { blockContextMenu } from "./input/contextMenu.js";
