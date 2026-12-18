// DEMO ONLY – not production navigation.
//
// A synthetic show (snapshot body) and a tiny TS stepper that derives cs-live-shaped `LiveView`
// values from a flat page index, so the stage view can be exercised by hand (dev server) and by
// the visual check. Production navigation is cs-live (Rust, authoritative on the stage server,
// ADR-0006/0015); the live data source (loopback API or cs-live as WASM) comes in a later step.
// This stepper deliberately implements only page steps, pause and blackout toggles.
import type { KeyNotation, Line, Page, PageDocument } from "@cs/contracts";
import { legacyVoicePalette } from "@cs/renderer";
import type { Gesture } from "../input/gesture.js";
import type { LiveView, Phase, SnapshotBody, SnapshotEntry, SnapshotSet } from "../model.js";

const BAND_ID = "00000000-0000-7000-8000-000000000001";
const ARR_ID = "00000000-0000-7000-8000-000000000002";

const line = (text: string, voice: string | null, bold = false): Line => ({
  spans: [{ text, voice, bold }],
  chords: [],
});
const blank: Line = { spans: [], chords: [] };

/** Main-area content of docs/development/legacy-reference/reconstruction.html (synthetic). */
export const reconstructionDocument: PageDocument = {
  schema: "cs.page/1",
  blocks: [
    {
      type: "lyrics",
      lines: [
        line("Synthetic verse line one for the lead voice", "voice-1"),
        line("another line that the lead voice sings here", "voice-1"),
        blank,
        line("Second voice takes over on this line", "voice-2"),
        line("and carries on with a longer second line of text", "voice-2"),
        blank,
        line("CHORUS SUNG BY BOTH VOICES TOGETHER", "voice-1-2", true),
        line("both voices again on the second chorus line", "voice-1-2"),
        line("and a third chorus line to fill the page", "voice-1-2"),
        blank,
        line("optional fourth voice in magenta", "voice-4"),
        line("optional fifth voice in cyan", "voice-5"),
        line("optional sixth voice in light red", "voice-6"),
      ],
    },
  ],
};

let idCounter = 100;
const nextId = () => `00000000-0000-7000-8000-${String(++idCounter).padStart(12, "0")}`;

const pages: Page[] = [];
function makePage(document: PageDocument, layout: Page["layout"] = "flow"): string {
  const id = nextId();
  pages.push({
    id,
    band_id: BAND_ID,
    arrangement_id: ARR_ID,
    design: { width: 1500, height: 1080 },
    layout,
    style: { background: "#000000", font_family: "Arimo", font_size_px: 42, line_height_px: null },
    document,
  });
  return id;
}

function song(
  title: string,
  pageCount: number,
  key: SnapshotEntry["key"] = null,
  bpm: number | null = null,
): SnapshotEntry {
  const page_ids = Array.from({ length: pageCount }, (_, i) =>
    makePage({
      schema: "cs.page/1",
      blocks: [
        {
          type: "lyrics",
          lines: [
            line(`${title} – synthetic page ${i + 1}`, "voice-1"),
            line("a second line for the second voice", "voice-2"),
          ],
        },
      ],
    }),
  );
  return { entry_id: nextId(), song_id: nextId(), title, key, bpm, page_ids };
}

const NATO = [
  "Alpha",
  "Bravo",
  "Charlie",
  "Delta",
  "Echo",
  "Foxtrot",
  "Golf",
  "Hotel",
  "India",
  "Juliett",
  "Kilo",
  "Lima",
];

// Set 1: 25 songs (> 20: windowing); song 13 has an empty arrangement (ADR-0006 amendment).
const set1: SnapshotSet = {
  label: "Set 1",
  entries: Array.from({ length: 25 }, (_, i) =>
    song(`Opener ${String(i + 1).padStart(2, "0")}`, i === 12 ? 0 : 1, {
      tonic: "A",
      mode: "major",
    }),
  ),
};
// Set 2: the reconstruction's setlist; Song Delta (3 pages, Em, 128) carries its page 2.
const set2: SnapshotSet = {
  label: "Set 2",
  entries: NATO.map((n) =>
    n === "Delta"
      ? song("Song Delta", 3, { tonic: "E", mode: "minor" }, 128)
      : song(`Song ${n}`, 2, { tonic: "G", mode: "major" }, 96),
  ),
};
const delta = set2.entries[3];
if (delta?.page_ids[1]) {
  const p = pages.find((x) => x.id === delta.page_ids[1]);
  if (p) p.document = reconstructionDocument;
}
// Set 3: unknown key/BPM shown empty; a 12-page song in F#m at 119.5 BPM whose status fields
// are too wide for the legacy font sizes (shrink to fit, M2.7c).
const set3: SnapshotSet = {
  label: "Encore",
  entries: [
    song("Song Mike", 1),
    song("Song Long Labels", 12, { tonic: "F#", mode: "minor" }, 119.5),
    song("Song November", 1),
  ],
};

// Set 4 (M2.7d): a set label too wide for the set box at 34 px (non-ASCII: counted
// conservatively, shrinks) and two titles whose first four words measure ~417.7 px and ~419.0 px
// in Chrome (Arimo 34 px, kerned): at the legacy wrap width (418 px for the current row inside its
// 1 px border, 420 px for the others) they stayed on one line and ran 1–2 px past the screen
// edge; at the 4 px narrower width they wrap (M2.7d).
const set4: SnapshotSet = {
  label: "Zugabe – Späte Überraschungen",
  entries: [
    song("Song Oscar", 1),
    song("Song Night Medley Endless Dreams", 1),
    song("Song Long Through Golden Dreams", 1),
    song("Song Papa", 1),
  ],
};

// Set 5 (M2.9b): PDF view pages on the synthetic demo chart (src/demo/demo-chart.pdf, generated
// by scripts/gen-demo-pdf.mjs; page N carries N red marker blocks bottom right). The asset is
// resolved by demoAssetUrl (src/demo/demoAssets.ts).
/** SHA-256 of src/demo/demo-chart.pdf (checked by demoAssets.test.ts). */
export const DEMO_PDF_HASH = "7c8e24de6137c19ff69293b3b5bca1669f032055e143b53436ffede4b7e6a4b1";
/** Pages of the demo chart. */
export const DEMO_PDF_PAGES = 3;

const pdfView = (
  pdfPage: number,
  fit: "page" | "width",
  rotation: 0 | 90 | 180 | 270,
  box: { x: number; y: number; w: number; h: number },
  zoom = 100,
) => ({
  ...box,
  z: 0,
  kind: {
    type: "pdf_view" as const,
    asset: DEMO_PDF_HASH,
    pdf_pages: [pdfPage],
    rotation,
    fit,
    zoom_percent: zoom,
  },
});
const canvasPage = (elements: ReturnType<typeof pdfView>[], lines: Line[] = []) => {
  const textBox = lines.length
    ? [{ x: 20, y: 20, w: 1460, h: 160, z: 1, kind: { type: "text_box" as const, lines } }]
    : [];
  return makePage(
    {
      schema: "cs.page/1",
      blocks: [{ type: "canvas", elements: [...elements, ...textBox] }],
    },
    "canvas",
  );
};
const full = { x: 0, y: 0, w: 1500, h: 1080 };
const chartEntry = (title: string, pageIds: string[]): SnapshotEntry => ({
  entry_id: nextId(),
  song_id: nextId(),
  title,
  key: { tonic: "D", mode: "major" },
  bpm: 104,
  page_ids: pageIds,
});
const set5: SnapshotSet = {
  label: "Charts",
  entries: [
    chartEntry("Song Quebec Chart", [
      // fit page: the whole A4 page, centred
      canvasPage([pdfView(1, "page", 0, full)]),
      // fit width: top of page 2 across the main area
      canvasPage([pdfView(2, "width", 0, full)]),
      // text box above a rotated page 3 at 80 %
      canvasPage(
        [pdfView(3, "page", 90, { x: 0, y: 200, w: 1500, h: 880 }, 80)],
        [line("Synthetic cue line above the chart", "voice-1")],
      ),
    ]),
    // A page number the PDF does not have: the error box (never a crash or a blank page).
    chartEntry("Song Romeo Broken Chart", [
      canvasPage([pdfView(DEMO_PDF_PAGES + 6, "page", 0, full)]),
    ]),
    song("Song Sierra", 1),
  ],
};

// Set 6 (M3.2e, ADR-0018): the keys whose spelling differs in German notation (B → H, Bb → B),
// for the key field check in English and German (`DemoState.keyNotation`). Appended last, so
// every earlier state, page and ID stays as it was.
const set6: SnapshotSet = {
  label: "Keys",
  entries: [
    song("Song Tango", 1, { tonic: "B", mode: "major" }, 100),
    song("Song Uniform", 1, { tonic: "Bb", mode: "major" }, 100),
    song("Song Victor", 1, { tonic: "B", mode: "minor" }, 100),
    song("Song Whiskey", 1, { tonic: "Bb", mode: "minor" }, 100),
    song("Song X-ray", 1, { tonic: "B#", mode: "minor" }, 100),
  ],
};

export const demoSnapshot: SnapshotBody = {
  band: { name: "Synthetic Band", voice_palette: [...legacyVoicePalette], locale: "en" },
  show: { name: "Sample Show" },
  sets: [set1, set2, set3, set4, set5, set6],
  pages,
};

/** One navigable page of the flattened show. */
interface Slot {
  set: number;
  entry: number;
  page: number;
}

function flatten(s: SnapshotBody): Slot[] {
  const out: Slot[] = [];
  s.sets.forEach((set, si) => {
    if (set.entries.length === 0) out.push({ set: si, entry: 0, page: 1 });
    set.entries.forEach((e, ei) => {
      for (let p = 1; p <= Math.max(1, e.page_ids.length); p++)
        out.push({ set: si, entry: ei, page: p });
    });
  });
  return out;
}

export interface DemoState {
  index: number;
  phase: Phase;
  blackout: boolean;
  /** Show name override (set box fit, M2.7d); default the demo show's name. */
  showName?: string;
  /** Band key notation override (M3.2e, ADR-0018); default the demo band's (English). */
  keyNotation?: KeyNotation;
}

/** The demo snapshot as seen in `state` (show name and key notation overrides applied). */
export function demoSnapshotFor(state: DemoState, s: SnapshotBody = demoSnapshot): SnapshotBody {
  let out = s;
  if (state.showName !== undefined) out = { ...out, show: { ...out.show, name: state.showName } };
  if (state.keyNotation !== undefined)
    out = { ...out, band: { ...out.band, key_notation: state.keyNotation } };
  return out;
}

export const demoSlots = flatten(demoSnapshot);

/** Flat index of a position in the demo show (-1 if absent). */
export function demoIndex(set: number, entry: number, page: number): number {
  return demoSlots.findIndex((s) => s.set === set && s.entry === entry && s.page === page);
}

const planEntry = (e: SnapshotEntry) => ({
  entry_id: e.entry_id,
  song_id: e.song_id,
  page_count: e.page_ids.length,
});

/** cs-live-shaped `View` for a demo state (mirrors `LiveEngine::view` for the demo show). */
export function demoView(state: DemoState, s: SnapshotBody = demoSnapshot): LiveView {
  const slots = s === demoSnapshot ? demoSlots : flatten(s);
  const slot = slots[Math.min(Math.max(state.index, 0), slots.length - 1)];
  if (!slot) throw new Error("demo show has no slots");
  const set = s.sets[slot.set];
  if (!set) throw new Error("demo slot outside the show");
  const e = set.entries[slot.entry];
  const nextSlot = slots.find(
    (x, i) => i > state.index && (x.set !== slot.set || x.entry !== slot.entry),
  );
  const nextSet = nextSlot ? s.sets[nextSlot.set] : undefined;
  const nextEntry = nextSlot ? nextSet?.entries[nextSlot.entry] : undefined;
  return {
    phase: state.phase,
    blackout: state.blackout,
    revision: state.index,
    position: {
      set_index: slot.set,
      entry_index: slot.entry,
      entry_id: e?.entry_id ?? null,
      page: slot.page,
    },
    set_count: s.sets.length,
    set_label: set.label,
    entry_index: slot.entry,
    entry_count: set.entries.length,
    entry: e ? planEntry(e) : null,
    page: slot.page,
    page_count: Math.max(1, e?.page_ids.length ?? 0),
    empty_page: !e || e.page_ids.length === 0,
    next:
      nextSlot && nextSet
        ? {
            set_index: nextSlot.set,
            set_label: nextSet.label,
            entry: nextEntry ? planEntry(nextEntry) : null,
            crosses_set: nextSlot.set !== slot.set,
          }
        : null,
  };
}

/** Demo key handling (PageDown/PageUp/arrows step one page, P pause, B blackout). */
export function demoStep(state: DemoState, key: string): DemoState {
  const forward = ["PageDown", "ArrowDown", "ArrowRight"].includes(key);
  const back = ["PageUp", "ArrowUp", "ArrowLeft"].includes(key);
  if (key === "p" || key === "P")
    return { ...state, phase: state.phase === "paused" ? "live" : "paused" };
  if (key === "b" || key === "B") return { ...state, blackout: !state.blackout };
  if (!forward && !back) return state;
  return demoGesture(state, forward ? "next_page" : "prev_page");
}

/** Demo navigation for a foot-switch gesture (mirrors the ADR-0006 rules for the demo show). */
export function demoGesture(state: DemoState, gesture: Gesture): DemoState {
  // Like ADR-0006: a step during blackout only lifts it; steps are ignored while paused.
  if (state.blackout) return { ...state, blackout: false };
  if (state.phase === "paused") return state;
  const last = demoSlots.length - 1;
  const i = Math.min(Math.max(state.index, 0), last);
  const cur = demoSlots[i];
  if (!cur) return state;
  const otherSong = (s: Slot) => s.set !== cur.set || s.entry !== cur.entry;
  let index = i;
  if (gesture === "next_page") index = Math.min(i + 1, last);
  else if (gesture === "prev_page") index = Math.max(i - 1, 0);
  else if (gesture === "next_song") {
    const j = demoSlots.findIndex((s, k) => k > i && otherSong(s));
    if (j >= 0) index = j;
  } else if (cur.page > 1) index = i - (cur.page - 1);
  else {
    const k = demoSlots.findLastIndex((s, n) => n < i && otherSong(s));
    const prev = demoSlots[k];
    if (prev) index = k - (prev.page - 1);
  }
  return { ...state, index, phase: "live" };
}

/** Keys of set 6 (index = entry) as used in the state names `keys-<name>[-german]`. */
export const DEMO_KEY_NAMES = ["b", "bb", "bm", "bbm", "bism"] as const;
type DemoKeyName = (typeof DEMO_KEY_NAMES)[number];

function keyStates(): Record<`keys-${DemoKeyName}` | `keys-${DemoKeyName}-german`, DemoState> {
  const out: Record<string, DemoState> = {};
  DEMO_KEY_NAMES.forEach((name, entry) => {
    const index = demoIndex(5, entry, 1);
    out[`keys-${name}`] = { index, phase: "live", blackout: false };
    out[`keys-${name}-german`] = { index, phase: "live", blackout: false, keyNotation: "german" };
  });
  return out as Record<`keys-${DemoKeyName}` | `keys-${DemoKeyName}-german`, DemoState>;
}

/** Named demo states (visual check, `?state=`). */
export const DEMO_STATES = {
  reconstruction: { index: demoIndex(1, 3, 2), phase: "live", blackout: false },
  pause: { index: demoIndex(1, 3, 2), phase: "paused", blackout: false },
  blackout: { index: demoIndex(1, 3, 2), phase: "live", blackout: true },
  "set-end": { index: demoIndex(0, 24, 1), phase: "live", blackout: false },
  "set-boundary": { index: demoIndex(1, 0, 1), phase: "live", blackout: false },
  "empty-page": { index: demoIndex(0, 12, 1), phase: "live", blackout: false },
  "unknown-key-bpm": { index: demoIndex(2, 0, 1), phase: "live", blackout: false },
  "long-labels": { index: demoIndex(2, 1, 4), phase: "live", blackout: false },
  // Set box shrink to fit (M2.7d): long show name (22 px) and set label; long setlist title.
  "long-names": {
    index: demoIndex(3, 1, 1),
    phase: "live",
    blackout: false,
    showName: "Midsummer Open Air Festival Main Stage",
  },
  // Show name too long even at the 16 px minimum: shortened with an ellipsis (last resort).
  "overlong-names": {
    index: demoIndex(3, 1, 1),
    phase: "live",
    blackout: false,
    showName:
      "Midsummer Open Air Festival Main Stage Late Night Double Headliner Anniversary Special Show 2026",
  },
  // PDF view pages (M2.9b): fit page, fit width, rotated with a text box, error box; the lyrics
  // page right before them (timing: page change into a PDF page).
  "before-charts": { index: demoIndex(3, 3, 1), phase: "live", blackout: false },
  "pdf-page": { index: demoIndex(4, 0, 1), phase: "live", blackout: false },
  "pdf-width": { index: demoIndex(4, 0, 2), phase: "live", blackout: false },
  "pdf-mixed": { index: demoIndex(4, 0, 3), phase: "live", blackout: false },
  "pdf-error": { index: demoIndex(4, 1, 1), phase: "live", blackout: false },
  // Key field in English and German notation (M3.2e, ADR-0018): B, Bb, Bm, Bbm, B#m.
  ...keyStates(),
} as const satisfies Record<string, DemoState>;

export type DemoStateName = keyof typeof DEMO_STATES;
