// @cs/editor – lyrics block editor and canvas page editor for `cs.page/1` pages (ADR-0013;
// Tiptap 3 on ProseMirror for text).
// Styles: import "@cs/renderer/fonts.css" and "@cs/editor/editor.css" once in the app.
export {
  EMPTY_EDITOR_STATE,
  LyricsEditor,
  type LyricsEditorHandle,
  type LyricsEditorProps,
  type LyricsEditorState,
} from "./LyricsEditor.js";
export { LyricsToolbar, shortcutLabel, type LyricsToolbarProps } from "./LyricsToolbar.js";
export {
  CanvasEditor,
  EMPTY_CANVAS_STATE,
  KEEP_EDITING_SELECTOR,
  forgetCanvasClipboard,
  type CanvasEditorHandle,
  type CanvasEditorProps,
  type CanvasEditorState,
  type NewImage,
} from "./CanvasEditor.js";
export { CanvasToolbar, type CanvasToolbarProps } from "./CanvasToolbar.js";
export {
  HANDLES,
  MIN_ELEMENT_PX,
  boundsOf,
  centredRect,
  clampDelta,
  clampRect,
  fitCentred,
  naturalCentred,
  moveRects,
  movingEdges,
  resizeRect,
  type Handle,
  type Rect,
  type ResizeOptions,
  type Size,
} from "./canvasGeometry.js";
export {
  DEFAULT_GRID_PX,
  SNAP_SCREEN_PX,
  guidesFor,
  snapEdge,
  snapLines,
  snapMove,
  type Guide,
  type SnapLines,
  type SnapOptions,
} from "./canvasSnap.js";
export { applyLayerOp, stackOrder, topZ, type LayerOp } from "./canvasLayers.js";
export {
  HISTORY_LIMIT,
  canRedo,
  canUndo,
  commit,
  initHistory,
  redo,
  seal,
  undo,
  type CommitOptions,
  type History,
} from "./canvasHistory.js";
export {
  A4_POINTS,
  canvasElements,
  duplicateElements,
  insertElements,
  moveElements,
  newImage,
  newPdfView,
  newTextBox,
  removeElements,
  textBoxFromText,
  withCanvasElements,
  type NewPdfView,
} from "./canvasModel.js";
export {
  CANVAS_CLIPBOARD_FORMAT,
  CANVAS_CLIPBOARD_MIME,
  canvasClipJson,
  canvasClipText,
  parseCanvasClip,
  pasteSource,
  type CanvasClip,
  type CanvasMemoryClip,
  type PasteSource,
} from "./canvasClipboard.js";
export {
  canonicalLine,
  canonicalLines,
  canonicalPage,
  docToLines,
  emittedLines,
  lineText,
  linesToDoc,
  nodeToLine,
  pageLyrics,
  stableJson,
  withPageLyrics,
} from "./model.js";
export {
  isValidChordSymbol,
  lineProblems,
  problemText,
  type LineProblem,
  type LineProblemKind,
} from "./validate.js";
export {
  EDITOR_LOCALES,
  EDITOR_MESSAGES,
  editorLocale,
  editorText,
  type EditorLocale,
  type EditorMessageKey,
} from "./i18n.js";
export { CLIPBOARD_FORMAT, CLIPBOARD_MIME, type ClipLines } from "./clipboard.js";
export { csExtensions, csSchema } from "./extensions.js";
export { lineMarkDecorations, type LineMark } from "./lineMarks.js";
