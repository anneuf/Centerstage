// Data model of the stage view.
//
// Input side: TypeScript mirrors of the Rust types the stage view consumes –
// `cs_live::engine::View` (+ `NextSlot`, `Position`, `Phase`, `cs_live::plan::PlanEntry`) and the
// parts of the `cs-snapshot v1` body (`cs_snapshot::model::SnapshotBody`) it reads. They are
// hand-written mirrors of the serde JSON shape, not generated contracts: keep them in sync with
// crates/cs-live/src/engine.rs and crates/cs-snapshot/src/model.rs. (Generating them belongs to
// the step that wires the live data source.)
//
// Output side: `StageViewModel`, everything the layout needs, already resolved and formatted.
import type { Locale as UiLocale } from "./i18n.js";
import type {
  Bpm,
  CanvasSize,
  KeyNotation,
  Locale,
  MusicalKey,
  Page,
  PageDocument,
  PageId,
  PageStyle,
  SetEntryId,
  SongId,
  Voice,
} from "@cs/contracts";

/** `cs_live::engine::Phase` (snake_case). */
export type Phase = "idle" | "prepared" | "live" | "paused" | "ended";

/** `cs_live::engine::Position`; `page` is 1-based. */
export interface LivePosition {
  set_index: number;
  entry_index: number;
  entry_id: SetEntryId | null;
  page: number;
}

/** `cs_live::plan::PlanEntry`. */
export interface LivePlanEntry {
  entry_id: SetEntryId;
  song_id: SongId;
  page_count: number;
}

/** `cs_live::engine::NextSlot`. */
export interface LiveNextSlot {
  set_index: number;
  set_label: string;
  /** `null` = placeholder page of an empty set. */
  entry: LivePlanEntry | null;
  crosses_set: boolean;
}

/** `cs_live::engine::View` (derived data for renderers). */
export interface LiveView {
  phase: Phase;
  blackout: boolean;
  revision: number;
  position: LivePosition;
  set_count: number;
  set_label: string;
  /** 0-based slot index in the set. */
  entry_index: number;
  /** Real entries in the set (0 for an empty set). */
  entry_count: number;
  /** `null` on the placeholder page of an empty set. */
  entry: LivePlanEntry | null;
  page: number;
  /** Navigable pages of the current slot (at least 1). */
  page_count: number;
  empty_page: boolean;
  /** `null` only on the last slot of the show. */
  next: LiveNextSlot | null;
}

/** `cs_snapshot::model::SnapshotEntry` (fields the stage view reads). */
export interface SnapshotEntry {
  entry_id: SetEntryId;
  song_id: SongId;
  title: string;
  key: MusicalKey | null;
  bpm: Bpm | null;
  page_ids: PageId[];
}

/** `cs_snapshot::model::SnapshotSet` (fields the stage view reads). */
export interface SnapshotSet {
  label: string;
  entries: SnapshotEntry[];
}

/** `cs_snapshot::model::SnapshotBody` (fields the stage view reads; extra fields are ignored). */
export interface SnapshotBody {
  band: {
    name: string;
    voice_palette: Voice[];
    locale: Locale;
    /** ADR-0018: how keys are shown; omitted for English (missing = English). */
    key_notation?: KeyNotation;
  };
  show: { name: string };
  sets: SnapshotSet[];
  pages: Page[];
}

/** One visible row of the setlist column. */
export interface SetlistRow {
  /** Index of the entry in the set (0-based). */
  index: number;
  title: string;
  current: boolean;
}

/** The song that follows the current slot (ADR-0006: across set boundaries). */
export interface NextSongModel {
  /** Empty for the placeholder page of an empty set. */
  title: string;
  setLabel: string;
  crossesSet: boolean;
}

/** Everything the stage layout renders. Strings are display-ready ("" = show nothing). */
export interface StageViewModel {
  /**
   * Locale of the stage markers and renderer status boxes: the snapshot's band locale if it is
   * a UI locale (ADR-0016), else English (`stageLocale`).
   */
  locale: UiLocale;
  phase: Phase;
  blackout: boolean;
  showName: string;
  setLabel: string;
  /** At most `SETLIST_WINDOW` rows of the current set, see `setlistWindow`. */
  setlist: SetlistRow[];
  title: string;
  key: string;
  bpm: string;
  /** "n/m" within the current slot. */
  pageLabel: string;
  /** `null` = empty page (empty arrangement or empty set, ADR-0006 amendment). */
  page: { document: PageDocument; style: PageStyle; design: CanvasSize } | null;
  voices: Voice[];
  /** Carried for later views (musician/minimal view); the legacy stage grid has no "next" region. */
  next: NextSongModel | null;
}
