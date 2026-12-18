// <CanvasEditor>: editor for canvas pages (`layout: canvas`, ADR-0013): positioned text boxes,
// images and PDF views on the fixed design canvas. The page itself is drawn by `@cs/renderer`
// StagePage (so the editor looks exactly like the stage); the editor adds a transparent
// interaction layer on top (selection, drag, resize handles, guides, grid) in screen px and,
// while a text box is edited, a <LyricsEditor placement="box"> over that box.
//
// Controlled like <LyricsEditor>: `value` is the whole page document, `onChange` gets the whole
// page (canonical span form) after every committed edit; never on load. All geometry is integer
// canvas px, elements are kept inside the canvas and at least MIN_ELEMENT_PX in size.
import {
  useCallback,
  useEffect,
  useId,
  useImperativeHandle,
  useMemo,
  useReducer,
  useRef,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type Ref,
} from "react";
import type {
  AssetHash,
  CanvasElement,
  CanvasSize,
  PageDocument,
  PageStyle,
  Voice,
} from "@cs/contracts";
import {
  DEFAULT_DESIGN,
  PAGE_SCHEMA_V1,
  ScaledCanvas,
  StagePage,
  legacyTheme,
  resolveText,
  type PdfDocumentCache,
  type StageTheme,
} from "@cs/renderer";
import { LyricsEditor, type LyricsEditorHandle } from "./LyricsEditor.js";
import { editorText } from "./i18n.js";
import { canonicalPage, pageLyrics, stableJson } from "./model.js";
import {
  HANDLES,
  boundsOf,
  movingEdges,
  resizeRect,
  type Handle,
  type Rect,
  type Size,
} from "./canvasGeometry.js";
import {
  DEFAULT_GRID_PX,
  SNAP_SCREEN_PX,
  guidesFor,
  snapEdge,
  snapLines,
  snapMove,
  type Guide,
  type SnapLines,
} from "./canvasSnap.js";
import { applyLayerOp, stackOrder, type LayerOp } from "./canvasLayers.js";
import {
  canRedo,
  canUndo,
  commit,
  initHistory,
  redo as historyRedo,
  seal,
  undo as historyUndo,
  type History,
} from "./canvasHistory.js";
import {
  canvasElements,
  cleanSelection,
  duplicateElements,
  insertElements,
  moveElements,
  newImage,
  newPdfView,
  newTextBox,
  offsetElement,
  rectOf,
  removeElements,
  textBoxFromText,
  textBoxSummary,
  withCanvasElements,
  withRect,
  withTextBoxLines,
  type NewPdfView,
} from "./canvasModel.js";
import {
  CANVAS_CLIPBOARD_MIME,
  canvasClipJson,
  canvasClipText,
  pasteSource,
  type CanvasMemoryClip,
} from "./canvasClipboard.js";

export interface CanvasEditorProps {
  /**
   * The page document (a canvas page: its canvas blocks' elements are edited; other blocks are
   * kept). A value that differs from the last emitted one (e.g. "discard changes") replaces the
   * content, the selection and the undo history; passing back the emitted value is a no-op.
   */
  value: PageDocument;
  /** Band voice palette (`BandSettings.voice_palette`), for text boxes. */
  palette: readonly Voice[];
  /**
   * Called after every committed edit with the whole page: canvas elements in one canvas block,
   * text boxes in canonical span form. A drag is one call at its end; text editing calls it on
   * every change.
   */
  onChange?: ((doc: PageDocument) => void) | undefined;
  /** Design canvas (`Page.design`); 1500×1080 when omitted. */
  design?: CanvasSize | undefined;
  /** Page text/background style (`Page.style`); theme defaults when omitted. */
  style?: PageStyle | undefined;
  theme?: StageTheme | undefined;
  /** Display scale of the design canvas (canvas px → CSS px); default 1. */
  scale?: number | undefined;
  /** UI locale of the editor's own texts (en/de/fr/it/es; others fall back to English). */
  locale?: string | undefined;
  readOnly?: boolean | undefined;
  /** As StagePage `assetUrl`: asset hash → URL; images and PDF views are drawn by the renderer. */
  assetUrl?: ((hash: string) => string) | undefined;
  /** As StagePage `renderAsset`: the host draws image / PDF view previews (overrides assetUrl). */
  renderAsset?: ((element: CanvasElement) => ReactNode) | undefined;
  /** As StagePage `pdfCache`. */
  pdfCache?: PdfDocumentCache | undefined;
  /** Grid step in canvas px (snapping, Shift+arrow, duplicate/paste offset); default 20. */
  gridSize?: number | undefined;
  /** Initial snapping state (toolbar toggle); default true. */
  defaultSnap?: boolean | undefined;
  /** Initial grid visibility (toolbar toggle); default false. */
  defaultShowGrid?: boolean | undefined;
  autoFocus?: boolean | undefined;
  className?: string | undefined;
  ref?: Ref<CanvasEditorHandle> | undefined;
}

/** Editor state for toolbars. */
export interface CanvasEditorState {
  readOnly: boolean;
  elementCount: number;
  /** Selected element indexes (positions in the page's canvas elements), ascending. */
  selection: readonly number[];
  /** Index of the text box being edited, or null. */
  editing: number | null;
  /** The text box editor is mounted (`textEditor()` returns its handle). */
  textEditorReady: boolean;
  canUndo: boolean;
  canRedo: boolean;
  /** Something was copied in this app (in-memory clipboard). */
  canPaste: boolean;
  snap: boolean;
  showGrid: boolean;
  gridSize: number;
}

export interface NewImage {
  asset: AssetHash;
  /** Pixel size of the image (natural size on the canvas, 1 image px = 1 canvas px). */
  width: number;
  height: number;
}

export interface CanvasEditorHandle {
  focus(): void;
  /** The current page as `onChange` would emit it. */
  getDocument(): PageDocument;
  getState(): CanvasEditorState;
  /** Called after every state change (content, selection, editing, toggles). */
  subscribe(listener: () => void): () => void;
  select(indexes: readonly number[]): void;
  /** Starts editing a text box (default: the single selected one). False if not possible. */
  editText(index?: number): boolean;
  stopEditing(): void;
  /** Adds an empty text box, centred, and starts editing it. Returns its index (-1: read-only). */
  addTextBox(): number;
  /**
   * Adds an image at its natural pixel size, centred (scaled down at its aspect ratio only when
   * larger than the canvas). Returns its index.
   */
  addImage(image: NewImage): number;
  /** Adds a PDF view of one page fitted into the canvas, centred. Returns its index. */
  addPdfView(view: NewPdfView): number;
  duplicate(): boolean;
  remove(): boolean;
  copy(): boolean;
  cut(): boolean;
  /** Pastes the in-memory clipboard (Ctrl+V also reads the system clipboard). */
  paste(): boolean;
  arrange(op: LayerOp): boolean;
  undo(): boolean;
  redo(): boolean;
  setSnap(on: boolean): void;
  setShowGrid(on: boolean): void;
  /** Handle of the text box editor while editing (for a LyricsToolbar), else null. */
  textEditor(): LyricsEditorHandle | null;
}

export const EMPTY_CANVAS_STATE: CanvasEditorState = {
  readOnly: true,
  elementCount: 0,
  selection: [],
  editing: null,
  textEditorReady: false,
  canUndo: false,
  canRedo: false,
  canPaste: false,
  snap: true,
  showGrid: false,
  gridSize: DEFAULT_GRID_PX,
};

/**
 * Clicks inside elements matching this selector do not end text editing (toolbars that format
 * the edited text). <LyricsToolbar> and <CanvasToolbar> match already.
 */
export const KEEP_EDITING_SELECTOR =
  ".cs-editor-toolbar, .cs-canvas-toolbar, [data-cs-canvas-keep-editing]";

/** Screen px a pointer must travel before a press becomes a drag. */
const DRAG_START_PX = 3;
/** Window (ms) in which consecutive arrow-key moves form one undo step. */
const NUDGE_COALESCE_MS = 1000;

// ---- in-memory clipboard, shared by all canvas editors of the app ----
let memoryClip: CanvasMemoryClip | null = null;
const clipListeners = new Set<() => void>();
function setMemoryClip(clip: CanvasMemoryClip | null) {
  memoryClip = clip;
  for (const l of clipListeners) l();
}
/** Test hook: forget the in-memory canvas clipboard. */
export function forgetCanvasClipboard(): void {
  setMemoryClip(null);
}

interface Editing {
  index: number;
  value: PageDocument;
  session: number;
}

interface Inner {
  history: History<CanvasElement[]>;
  selection: number[];
  editing: Editing | null;
  /** Elements while dragging (not committed yet). */
  preview: CanvasElement[] | null;
  guides: Guide[];
  snap: boolean;
  showGrid: boolean;
}

type Drag =
  | {
      kind: "move";
      pointerId: number;
      startX: number;
      startY: number;
      start: CanvasElement[];
      sel: number[];
      moved: boolean;
      /** Press on an already selected element: select only it if the press does not drag. */
      clickIndex: number | null;
      lines: SnapLines;
    }
  | {
      kind: "resize";
      pointerId: number;
      startX: number;
      startY: number;
      start: CanvasElement[];
      index: number;
      handle: Handle;
      startRect: Rect;
      keepAspect: boolean;
      moved: boolean;
      lines: SnapLines;
    };

interface Config {
  design: Size;
  scale: number;
  gridSize: number;
  editable: boolean;
  textBoxSize: Size;
}

const sameElements = (a: readonly CanvasElement[], b: readonly CanvasElement[]) =>
  a === b || stableJson(a) === stableJson(b);

function elementLabel(locale: string | undefined, el: CanvasElement, index: number): string {
  const n = index + 1;
  switch (el.kind.type) {
    case "text_box": {
      const text = textBoxSummary(el);
      return text
        ? editorText(locale, "canvas.element.text", { n, text })
        : editorText(locale, "canvas.element.textEmpty", { n });
    }
    case "image":
      return editorText(locale, "canvas.element.image", { n });
    case "pdf_view":
      return editorText(locale, "canvas.element.pdf", { n, pages: el.kind.pdf_pages.join(", ") });
  }
}

const stateKey = (s: CanvasEditorState) =>
  [
    s.readOnly,
    s.elementCount,
    s.selection.join(","),
    s.editing,
    s.textEditorReady,
    s.canUndo,
    s.canRedo,
    s.canPaste,
    s.snap,
    s.showGrid,
    s.gridSize,
  ].join("|");

export function CanvasEditor({
  value,
  palette,
  onChange,
  design = DEFAULT_DESIGN,
  style,
  theme = legacyTheme,
  scale = 1,
  locale,
  readOnly = false,
  assetUrl,
  renderAsset,
  pdfCache,
  gridSize = DEFAULT_GRID_PX,
  defaultSnap = true,
  defaultShowGrid = false,
  autoFocus = false,
  className,
  ref,
}: CanvasEditorProps) {
  const supported = value.schema === PAGE_SCHEMA_V1;
  const editable = supported && !readOnly;
  const [, rerender] = useReducer((n: number) => n + 1, 0);
  const hintId = useId();

  const innerRef = useRef<Inner | null>(null);
  innerRef.current ??= {
    history: initHistory(canvasElements(value)),
    selection: [],
    editing: null,
    preview: null,
    guides: [],
    snap: defaultSnap,
    showGrid: defaultShowGrid,
  };
  const S = (): Inner => innerRef.current as Inner;

  const baseRef = useRef(value);
  const emittedRef = useRef(value);
  const seenRef = useRef(value);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const localeRef = useRef(locale);
  localeRef.current = locale;
  const rootRef = useRef<HTMLDivElement>(null);
  const textOverlayRef = useRef<HTMLDivElement>(null);
  const textEditorRef = useRef<LyricsEditorHandle | null>(null);
  const dragRef = useRef<Drag | null>(null);
  const pointerFocusRef = useRef(false);
  const pendingFocusRef = useRef<number | "root" | null>(null);
  const pendingCopyRef = useRef<{ json: string; text: string } | null>(null);
  const pendingPasteRef = useRef(false);
  const sessionRef = useRef(0);
  const listeners = useRef(new Set<() => void>());
  const stateCache = useRef<{ key: string; state: CanvasEditorState }>({
    key: "",
    state: EMPTY_CANVAS_STATE,
  });

  const t = resolveText(style, theme);
  const cfgRef = useRef<Config>(null as unknown as Config);
  cfgRef.current = {
    design,
    scale,
    gridSize,
    editable,
    textBoxSize: {
      width: Math.min(600, design.width),
      height: Math.min(design.height, Math.round(2 * (t.lineHeightPx + t.chordRowPx))),
    },
  };

  // A new `value` from outside (not the one we emitted): replace content, selection, history.
  if (value !== seenRef.current) {
    seenRef.current = value;
    if (value !== emittedRef.current) {
      baseRef.current = value;
      emittedRef.current = value;
      dragRef.current = null;
      innerRef.current = {
        ...S(),
        history: initHistory(canvasElements(value)),
        selection: [],
        editing: null,
        preview: null,
        guides: [],
      };
    }
  }
  if (!editable && S().editing) innerRef.current = { ...S(), editing: null };

  const ctl = useMemo(() => {
    const cfg = () => cfgRef.current;
    const present = () => S().history.present;
    const update = (patch: Partial<Inner>) => {
      innerRef.current = { ...S(), ...patch };
      rerender();
    };
    const emit = (elements: CanvasElement[]) => {
      const out = canonicalPage(withCanvasElements(baseRef.current, elements));
      emittedRef.current = out;
      onChangeRef.current?.(out);
    };
    /** Commits `next` as one undo step (or coalesced with the previous one) and emits it. */
    const apply = (
      next: CanvasElement[],
      opts: { key?: string; window?: number; selection?: number[] } = {},
    ): boolean => {
      const s = S();
      if (sameElements(next, s.history.present)) {
        update({
          preview: null,
          guides: [],
          ...(opts.selection ? { selection: opts.selection } : {}),
        });
        return false;
      }
      update({
        history: commit(s.history, next, { key: opts.key, window: opts.window }),
        selection: opts.selection ?? cleanSelection(s.selection, next.length),
        preview: null,
        guides: [],
      });
      emit(next);
      return true;
    };
    const focusLater = (target: number | "root") => {
      pendingFocusRef.current = target;
    };

    const stopEditing = (focus = true) => {
      const s = S();
      if (!s.editing) return;
      if (focus) focusLater(s.editing.index);
      textEditorRef.current = null;
      update({ editing: null, history: seal(s.history) });
    };
    const editText = (index?: number): boolean => {
      const s = S();
      const i = index ?? (s.selection.length === 1 ? s.selection[0] : undefined);
      const el = i === undefined ? undefined : present()[i];
      if (!cfg().editable || i === undefined || !el || el.kind.type !== "text_box") return false;
      if (s.editing?.index === i) return true;
      // The text editor takes the focus itself; a deferred element focus would steal it.
      pendingFocusRef.current = null;
      sessionRef.current += 1;
      update({
        editing: {
          index: i,
          session: sessionRef.current,
          value: { schema: PAGE_SCHEMA_V1, blocks: [{ type: "lyrics", lines: el.kind.lines }] },
        },
        selection: [i],
        history: seal(s.history),
      });
      return true;
    };
    const onTextChange = (doc: PageDocument) => {
      const s = S();
      if (!s.editing) return;
      const { index, session } = s.editing;
      apply(withTextBoxLines(present(), index, pageLyrics(doc)), {
        key: `text:${String(session)}`,
      });
      const now = S();
      if (now.editing) innerRef.current = { ...now, editing: { ...now.editing, value: doc } };
    };

    const select = (indexes: readonly number[]) => {
      stopEditing(false);
      update({ selection: cleanSelection(indexes, present().length) });
    };
    const selected = () => cleanSelection(S().selection, present().length);

    const nudge = (dx: number, dy: number) => {
      const sel = selected();
      if (!cfg().editable || sel.length === 0) return;
      apply(moveElements(present(), sel, dx, dy, cfg().design), {
        key: `nudge:${sel.join(",")}`,
        window: NUDGE_COALESCE_MS,
      });
    };
    const resizeBy = (dw: number, dh: number) => {
      const sel = selected();
      if (!cfg().editable || sel.length === 0) return;
      const els = present();
      const next = els.map((el, i) =>
        sel.includes(i)
          ? withRect(el, resizeRect(rectOf(el), "se", dw, dh, { canvas: cfg().design }))
          : el,
      );
      apply(next, { key: `size:${sel.join(",")}`, window: NUDGE_COALESCE_MS });
    };
    const remove = (): boolean => {
      const sel = selected();
      if (!cfg().editable || sel.length === 0) return false;
      stopEditing(false);
      focusLater("root");
      return apply(removeElements(present(), sel), { selection: [] });
    };
    const duplicate = (): boolean => {
      const sel = selected();
      if (!cfg().editable || sel.length === 0) return false;
      stopEditing(false);
      const r = duplicateElements(present(), sel, cfg().gridSize, cfg().design);
      if (r.selection[0] !== undefined) focusLater(r.selection[0]);
      return apply(r.elements, { selection: r.selection });
    };
    const arrange = (op: LayerOp): boolean => {
      const sel = selected();
      if (!cfg().editable || sel.length === 0) return false;
      const next = applyLayerOp(present(), sel, op);
      return next === present() ? false : apply([...next]);
    };
    const copy = (cut: boolean): boolean => {
      const sel = selected();
      if (sel.length === 0 || (cut && !cfg().editable)) return false;
      stopEditing(false);
      const els = sel.map((i) => present()[i] as CanvasElement);
      const json = canvasClipJson(els);
      const text = canvasClipText(els);
      setMemoryClip({
        elements: structuredClone(els),
        text,
        json,
        offset: cut ? 0 : cfg().gridSize,
      });
      pendingCopyRef.current = { json, text };
      setTimeout(() => (pendingCopyRef.current = null), 0);
      if (cut) remove();
      return true;
    };
    /** Copy from a toolbar: the system clipboard through a synchronous copy event if allowed. */
    const copyFromButton = (cut: boolean): boolean => {
      if (!copy(cut)) return false;
      try {
        document.execCommand("copy");
      } catch {
        // No system clipboard: the in-memory copy is enough inside the app.
      }
      return true;
    };
    const pasteFrom = (privateData: string, plainText: string): boolean => {
      if (!cfg().editable) return false;
      stopEditing(false);
      const src = pasteSource(privateData, plainText, memoryClip);
      if (!src) return false;
      const { design: canvas, gridSize: grid } = cfg();
      let added: CanvasElement[];
      if (src.kind === "text") {
        added = [textBoxFromText(src.text, cfg().textBoxSize, canvas)];
      } else {
        const offset = src.fromMemory && memoryClip ? memoryClip.offset : 0;
        if (src.fromMemory && memoryClip) memoryClip.offset += grid;
        added = src.elements.map((el) => offsetElement(el, offset));
      }
      const r = insertElements(present(), added, canvas);
      if (r.selection[0] !== undefined) focusLater(r.selection[0]);
      return apply(r.elements, { selection: r.selection });
    };
    const add = (el: CanvasElement): number => {
      if (!cfg().editable) return -1;
      stopEditing(false);
      const r = insertElements(present(), [el], cfg().design);
      const index = r.selection[0] ?? -1;
      apply(r.elements, { selection: r.selection });
      if (index >= 0) focusLater(index);
      return index;
    };
    const undo = (): boolean => {
      if (!cfg().editable) return false;
      stopEditing(false);
      const s = S();
      const h = historyUndo(s.history);
      if (h === s.history) return false;
      update({
        history: h,
        selection: cleanSelection(s.selection, h.present.length),
        preview: null,
      });
      focusLater("root");
      emit(h.present);
      return true;
    };
    const redo = (): boolean => {
      if (!cfg().editable) return false;
      stopEditing(false);
      const s = S();
      const h = historyRedo(s.history);
      if (h === s.history) return false;
      update({
        history: h,
        selection: cleanSelection(s.selection, h.present.length),
        preview: null,
      });
      focusLater("root");
      emit(h.present);
      return true;
    };

    // ---- pointer ----
    const snapOptions = (lines: SnapLines) => ({
      lines,
      grid: cfg().gridSize,
      threshold: SNAP_SCREEN_PX / cfg().scale,
    });
    const linesWithout = (els: readonly CanvasElement[], exclude: readonly number[]) =>
      snapLines(cfg().design, els.filter((_, i) => !exclude.includes(i)).map(rectOf));

    const elementPointerDown = (i: number, e: ReactPointerEvent<HTMLElement>) => {
      if (e.button !== 0) return;
      const s = S();
      stopEditing(false);
      pointerFocusRef.current = true;
      e.currentTarget.focus({ preventScroll: true });
      pointerFocusRef.current = false;
      let sel = selected();
      let clickIndex: number | null = null;
      if (e.shiftKey)
        sel = sel.includes(i) ? sel.filter((x) => x !== i) : [...sel, i].sort((a, b) => a - b);
      else if (!sel.includes(i)) sel = [i];
      else clickIndex = i;
      update({ selection: sel });
      if (!cfg().editable || !sel.includes(i)) return;
      e.preventDefault();
      try {
        e.currentTarget.setPointerCapture(e.pointerId);
      } catch {
        // Synthetic events without an active pointer: the drag still works inside the element.
      }
      const start = s.history.present;
      dragRef.current = {
        kind: "move",
        pointerId: e.pointerId,
        startX: e.clientX,
        startY: e.clientY,
        start,
        sel,
        moved: false,
        clickIndex,
        lines: linesWithout(start, sel),
      };
    };
    const handlePointerDown = (handle: Handle, e: ReactPointerEvent<HTMLElement>) => {
      const sel = selected();
      const index = sel[0];
      const el = index === undefined ? undefined : present()[index];
      if (e.button !== 0 || !cfg().editable || sel.length !== 1 || index === undefined || !el)
        return;
      e.preventDefault();
      e.stopPropagation();
      try {
        e.currentTarget.setPointerCapture(e.pointerId);
      } catch {
        // see elementPointerDown
      }
      const start = present();
      dragRef.current = {
        kind: "resize",
        pointerId: e.pointerId,
        startX: e.clientX,
        startY: e.clientY,
        start,
        index,
        handle,
        startRect: rectOf(el),
        keepAspect: el.kind.type === "image",
        moved: false,
        lines: linesWithout(start, [index]),
      };
    };
    const pointerMove = (e: ReactPointerEvent<HTMLElement>) => {
      const d = dragRef.current;
      if (!d || e.pointerId !== d.pointerId) return;
      const sx = e.clientX - d.startX;
      const sy = e.clientY - d.startY;
      if (!d.moved && Math.hypot(sx, sy) < DRAG_START_PX) return;
      d.moved = true;
      const { design: canvas, scale: k } = cfg();
      const dx = sx / k;
      const dy = sy / k;
      const snapping = S().snap && !e.altKey;
      const opts = snapOptions(d.lines);
      if (d.kind === "move") {
        const box = boundsOf(d.sel.map((i) => rectOf(d.start[i] as CanvasElement)));
        if (!box) return;
        const delta = snapping ? snapMove(box, dx, dy, opts) : { dx, dy };
        const next = moveElements(d.start, d.sel, delta.dx, delta.dy, canvas);
        const moved = boundsOf(d.sel.map((i) => rectOf(next[i] as CanvasElement)));
        update({ preview: next, guides: snapping && moved ? guidesFor(moved, d.lines) : [] });
        return;
      }
      const r0 = d.startRect;
      const edges = movingEdges(d.handle);
      let ddx = dx;
      let ddy = dy;
      if (snapping && edges.x) {
        const from = edges.x === "left" ? r0.x : r0.x + r0.w;
        ddx = snapEdge(from + dx, "x", opts).value - from;
      }
      if (snapping && edges.y) {
        const from = edges.y === "top" ? r0.y : r0.y + r0.h;
        ddy = snapEdge(from + dy, "y", opts).value - from;
      }
      const r = resizeRect(r0, d.handle, ddx, ddy, {
        canvas,
        keepAspect: d.keepAspect !== e.shiftKey,
      });
      const next = d.start.map((el, i) => (i === d.index ? withRect(el, r) : el));
      update({ preview: next, guides: snapping ? guidesFor(r, d.lines) : [] });
    };
    const pointerUp = (e: ReactPointerEvent<HTMLElement>) => {
      const d = dragRef.current;
      if (!d || e.pointerId !== d.pointerId) return;
      dragRef.current = null;
      const s = S();
      if (d.moved && s.preview) {
        apply(s.preview);
        return;
      }
      const collapse = d.kind === "move" && d.clickIndex !== null ? [d.clickIndex] : null;
      update({ preview: null, guides: [], ...(collapse ? { selection: collapse } : {}) });
    };
    const pointerCancel = () => {
      if (!dragRef.current) return;
      dragRef.current = null;
      update({ preview: null, guides: [] });
    };
    const backgroundPointerDown = (e: ReactPointerEvent<HTMLElement>) => {
      if (e.target !== e.currentTarget || e.button !== 0) return;
      stopEditing(false);
      if (!e.shiftKey) update({ selection: [] });
      rootRef.current?.focus({ preventScroll: true });
    };
    const elementFocus = (i: number) => {
      if (pointerFocusRef.current) return;
      if (!S().selection.includes(i)) update({ selection: [i] });
    };

    // ---- keyboard ----
    const keyDown = (e: ReactKeyboardEvent<HTMLElement>) => {
      const target = e.target as Node;
      if (textOverlayRef.current?.contains(target)) {
        // ProseMirror marks every Escape as handled, so `defaultPrevented` says nothing here;
        // an Escape in the chord input only closes that input.
        const inChordInput = target instanceof Element && target.closest(".cs-editor-chord-input");
        if (e.key === "Escape" && !inChordInput) {
          e.preventDefault();
          stopEditing(true);
        }
        return;
      }
      if (e.defaultPrevented) return;
      const mod = e.ctrlKey || e.metaKey;
      const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
      const step = e.shiftKey ? cfg().gridSize : 1;
      const arrows: Record<string, [number, number]> = {
        ArrowLeft: [-step, 0],
        ArrowRight: [step, 0],
        ArrowUp: [0, -step],
        ArrowDown: [0, step],
      };
      const arrow = arrows[key];
      if (arrow && !mod) {
        if (selected().length === 0) return;
        e.preventDefault();
        if (e.altKey) resizeBy(arrow[0], arrow[1]);
        else nudge(arrow[0], arrow[1]);
        return;
      }
      if (mod && !e.altKey) {
        switch (key) {
          case "z":
            e.preventDefault();
            if (e.shiftKey) redo();
            else undo();
            return;
          case "y":
            e.preventDefault();
            redo();
            return;
          case "d":
            e.preventDefault(); // also the browser's bookmark shortcut
            duplicate();
            return;
          case "a":
            e.preventDefault();
            update({ selection: present().map((_, i) => i) });
            return;
          case "c":
            copy(false); // no preventDefault: the copy event writes the system clipboard
            return;
          case "x":
            copy(true);
            return;
          case "v":
            if (!cfg().editable) return;
            // The paste event (system clipboard) normally follows; if the platform fires none
            // for non-editable content, paste the in-memory copy.
            pendingPasteRef.current = true;
            setTimeout(() => {
              if (!pendingPasteRef.current) return;
              pendingPasteRef.current = false;
              pasteFrom("", "");
            }, 0);
            return;
        }
        return;
      }
      switch (key) {
        case "Escape":
          if (S().selection.length === 0) return;
          e.preventDefault();
          update({ selection: [] });
          focusLater("root");
          return;
        case "Delete":
        case "Backspace":
          if (selected().length === 0) return;
          e.preventDefault();
          remove();
          return;
        case "Enter":
          if (editText()) e.preventDefault();
          return;
      }
    };

    // ---- document-level clipboard and "click outside ends text editing" ----
    const onCopy = (e: ClipboardEvent) => {
      const p = pendingCopyRef.current;
      if (!p || !e.clipboardData) return;
      pendingCopyRef.current = null;
      e.clipboardData.setData(CANVAS_CLIPBOARD_MIME, p.json);
      e.clipboardData.setData("text/plain", p.text);
      e.preventDefault();
    };
    const onPaste = (e: ClipboardEvent) => {
      if (!pendingPasteRef.current) return;
      pendingPasteRef.current = false;
      e.preventDefault();
      const dt = e.clipboardData;
      pasteFrom(dt?.getData(CANVAS_CLIPBOARD_MIME) ?? "", dt?.getData("text/plain") ?? "");
    };
    const onDocumentPointerDown = (e: PointerEvent) => {
      if (!S().editing) return;
      const target = e.target instanceof Element ? e.target : null;
      if (!target) return;
      // Inside the canvas the element and background handlers decide.
      if (rootRef.current?.contains(target)) return;
      if (target.closest(KEEP_EDITING_SELECTOR)) return;
      stopEditing(false);
    };

    const setTextEditor = (h: LyricsEditorHandle | null) => {
      textEditorRef.current = h;
      for (const l of listeners.current) l();
    };

    return {
      apply,
      add,
      arrange,
      copy,
      copyFromButton,
      duplicate,
      editText,
      onTextChange,
      pasteFrom,
      redo,
      remove,
      select,
      setTextEditor,
      stopEditing,
      undo,
      update,
      elementPointerDown,
      handlePointerDown,
      pointerMove,
      pointerUp,
      pointerCancel,
      backgroundPointerDown,
      elementFocus,
      keyDown,
      onCopy,
      onPaste,
      onDocumentPointerDown,
    };
    // Everything reads refs, so the controller is created once per editor.
  }, []);

  useEffect(() => {
    document.addEventListener("copy", ctl.onCopy);
    document.addEventListener("cut", ctl.onCopy);
    document.addEventListener("paste", ctl.onPaste);
    document.addEventListener("pointerdown", ctl.onDocumentPointerDown, true);
    return () => {
      document.removeEventListener("copy", ctl.onCopy);
      document.removeEventListener("cut", ctl.onCopy);
      document.removeEventListener("paste", ctl.onPaste);
      document.removeEventListener("pointerdown", ctl.onDocumentPointerDown, true);
    };
  }, [ctl]);

  const readState = useCallback((): CanvasEditorState => {
    const s = innerRef.current as Inner;
    const next: CanvasEditorState = {
      readOnly: !cfgRef.current.editable,
      elementCount: s.history.present.length,
      selection: cleanSelection(s.selection, s.history.present.length),
      editing: s.editing?.index ?? null,
      textEditorReady: s.editing !== null && textEditorRef.current !== null,
      canUndo: canUndo(s.history),
      canRedo: canRedo(s.history),
      canPaste: memoryClip !== null,
      snap: s.snap,
      showGrid: s.showGrid,
      gridSize: cfgRef.current.gridSize,
    };
    const key = stateKey(next);
    if (key !== stateCache.current.key) stateCache.current = { key, state: next };
    return stateCache.current.state;
  }, []);

  // Listeners after every render (getState is cached, so unchanged state costs nothing), and
  // when the shared in-memory clipboard changes.
  useEffect(() => {
    for (const l of listeners.current) l();
  });
  useEffect(() => {
    const l = () => {
      for (const x of listeners.current) x();
    };
    clipListeners.add(l);
    return () => {
      clipListeners.delete(l);
    };
  }, []);

  // Deferred focus after structural changes, only if the focus is in the editor (or was lost
  // because its element disappeared): never steals it from a toolbar or another field.
  useEffect(() => {
    const f = pendingFocusRef.current;
    if (f === null) return;
    pendingFocusRef.current = null;
    const root = rootRef.current;
    if (!root) return;
    const active = document.activeElement;
    if (active && active !== document.body && !root.contains(active)) return;
    const target =
      f === "root"
        ? root
        : (root.querySelector<HTMLElement>(`[data-cs-index="${String(f)}"]`) ?? root);
    target.focus({ preventScroll: true });
  });

  useEffect(() => {
    if (autoFocus) rootRef.current?.focus({ preventScroll: true });
  }, [autoFocus]);

  // A new text editing session: caret at the end of the text (focuses the text editor). Runs
  // after the text editor's own effects, so its view is mounted.
  const editingSession = S().editing?.session ?? null;
  useEffect(() => {
    if (editingSession !== null)
      textEditorRef.current?.setCaret(Number.MAX_SAFE_INTEGER, Number.MAX_SAFE_INTEGER);
  }, [editingSession]);

  const handle = useMemo<CanvasEditorHandle>(
    () => ({
      focus: () => rootRef.current?.focus({ preventScroll: true }),
      getDocument: () =>
        canonicalPage(
          withCanvasElements(baseRef.current, (innerRef.current as Inner).history.present),
        ),
      getState: readState,
      subscribe: (listener) => {
        listeners.current.add(listener);
        return () => {
          listeners.current.delete(listener);
        };
      },
      select: ctl.select,
      editText: (index) => ctl.editText(index),
      stopEditing: () => ctl.stopEditing(true),
      addTextBox: () => {
        const c = cfgRef.current;
        const i = ctl.add(newTextBox(c.textBoxSize, c.design));
        if (i >= 0) ctl.editText(i);
        return i;
      },
      addImage: (img) =>
        ctl.add(
          newImage(img.asset, { width: img.width, height: img.height }, cfgRef.current.design),
        ),
      addPdfView: (view) => ctl.add(newPdfView(view, cfgRef.current.design)),
      duplicate: ctl.duplicate,
      remove: ctl.remove,
      copy: () => ctl.copyFromButton(false),
      cut: () => ctl.copyFromButton(true),
      paste: () => ctl.pasteFrom("", ""),
      arrange: ctl.arrange,
      undo: ctl.undo,
      redo: ctl.redo,
      setSnap: (on) => ctl.update({ snap: on }),
      setShowGrid: (on) => ctl.update({ showGrid: on }),
      textEditor: () => textEditorRef.current,
    }),
    [ctl, readState],
  );
  useImperativeHandle(ref, () => handle, [handle]);

  const rootClass = [
    "cs-canvas-editor",
    readOnly ? "cs-canvas-editor-readonly" : "",
    className ?? "",
  ]
    .filter(Boolean)
    .join(" ");
  const size = { width: design.width * scale, height: design.height * scale };

  if (!supported) {
    return (
      <div className={rootClass} style={size}>
        <div className="cs-editor-unsupported" role="alert">
          {editorText(locale, "editor.unsupported", { schema: value.schema })}
        </div>
      </div>
    );
  }

  const s = S();
  const elements = s.preview ?? s.history.present;
  const selection = cleanSelection(s.selection, elements.length);
  const editing = s.editing;
  const editingEl = editing ? elements[editing.index] : undefined;
  // While a text box is edited its lines are drawn by the text editor, not by the page.
  const shown = editing ? withTextBoxLines(elements, editing.index, []) : elements;
  const pageDoc = withCanvasElements(baseRef.current, shown);
  const px = (v: number) => v * scale;
  const single =
    selection.length === 1 && editable && !editing ? elements[selection[0] as number] : undefined;

  return (
    <div
      ref={rootRef}
      className={rootClass}
      style={size}
      role="group"
      aria-label={editorText(locale, "canvas.label")}
      aria-describedby={hintId}
      tabIndex={0}
      onKeyDown={ctl.keyDown}
    >
      <span id={hintId} className="cs-canvas-sr-only">
        {editorText(locale, "canvas.hint")}
      </span>
      <div className="cs-canvas-page" aria-hidden="true">
        <ScaledCanvas
          width={design.width}
          height={design.height}
          viewport={size}
          background="transparent"
        >
          <StagePage
            document={pageDoc}
            style={style}
            design={design}
            theme={theme}
            voices={palette}
            assetUrl={assetUrl}
            renderAsset={renderAsset}
            pdfCache={pdfCache}
            locale={locale}
          />
        </ScaledCanvas>
      </div>
      {s.showGrid && (
        <div
          className="cs-canvas-grid"
          aria-hidden="true"
          style={{ backgroundSize: `${String(px(gridSize))}px ${String(px(gridSize))}px` }}
        />
      )}
      <div
        className="cs-canvas-overlay"
        onPointerDown={ctl.backgroundPointerDown}
        onPointerMove={ctl.pointerMove}
        onPointerUp={ctl.pointerUp}
        onPointerCancel={ctl.pointerCancel}
        onLostPointerCapture={ctl.pointerCancel}
      >
        {stackOrder(elements).map((i) => {
          const el = elements[i] as CanvasElement;
          const isSelected = selection.includes(i);
          return (
            <div
              key={i}
              data-cs-index={i}
              data-kind={el.kind.type}
              className={[
                "cs-canvas-element",
                isSelected ? "cs-canvas-selected" : "",
                editing?.index === i ? "cs-canvas-editing" : "",
              ]
                .filter(Boolean)
                .join(" ")}
              role="button"
              tabIndex={0}
              aria-pressed={isSelected}
              aria-label={elementLabel(locale, el, i)}
              style={{ left: px(el.x), top: px(el.y), width: px(el.w), height: px(el.h) }}
              onPointerDown={(e) => ctl.elementPointerDown(i, e)}
              onDoubleClick={() => ctl.editText(i)}
              onFocus={() => ctl.elementFocus(i)}
            />
          );
        })}
        {single &&
          HANDLES.map((h) => {
            const { x, y } = handleAnchor(h, single);
            return (
              <div
                key={h}
                className={`cs-canvas-handle cs-canvas-handle-${h}`}
                data-handle={h}
                aria-hidden="true"
                style={{ left: px(x), top: px(y) }}
                onPointerDown={(e) => ctl.handlePointerDown(h, e)}
              />
            );
          })}
        {s.guides.map((g, k) => (
          <div
            key={k}
            className={`cs-canvas-guide cs-canvas-guide-${g.axis}`}
            data-guide={`${g.axis}:${String(g.pos)}`}
            aria-hidden="true"
            style={g.axis === "x" ? { left: px(g.pos) } : { top: px(g.pos) }}
          />
        ))}
      </div>
      {editing && editingEl && editingEl.kind.type === "text_box" && (
        <div
          ref={textOverlayRef}
          className="cs-canvas-text-edit"
          role="group"
          aria-label={editorText(locale, "canvas.editing", { n: editing.index + 1 })}
          style={{ left: px(editingEl.x), top: px(editingEl.y) }}
        >
          <LyricsEditor
            key={editing.session}
            ref={ctl.setTextEditor}
            value={editing.value}
            palette={palette}
            locale={locale}
            scale={scale}
            style={style}
            theme={theme}
            design={{ width: editingEl.w, height: editingEl.h }}
            placement="box"
            onChange={ctl.onTextChange}
          />
        </div>
      )}
    </div>
  );
}

function handleAnchor(h: Handle, el: CanvasElement): { x: number; y: number } {
  const x = h.includes("w") ? el.x : h.includes("e") ? el.x + el.w : el.x + el.w / 2;
  const y = h.startsWith("n") ? el.y : h.startsWith("s") ? el.y + el.h : el.y + el.h / 2;
  return { x, y };
}
