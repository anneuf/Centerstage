// Optional toolbar for <CanvasEditor>: add elements, edit (duplicate, delete, clipboard), arrange
// (layers), undo/redo and the snap/grid toggles. While a text box is edited it also shows the
// <LyricsToolbar> (voices, bold, chord) for that text. All words come from the editor's i18n
// table; image and PDF pickers belong to the host (`onAddImage` / `onAddPdf`, then the host calls
// `addImage` / `addPdfView` on the editor handle).
import { useCallback, useSyncExternalStore, type MouseEvent } from "react";
import type { Voice } from "@cs/contracts";
import { editorText, type EditorMessageKey } from "./i18n.js";
import { LyricsToolbar, shortcutLabel } from "./LyricsToolbar.js";
import {
  EMPTY_CANVAS_STATE,
  type CanvasEditorHandle,
  type CanvasEditorState,
} from "./CanvasEditor.js";

export interface CanvasToolbarProps {
  /** Handle of the canvas editor (from its `ref`); null while it is not mounted. */
  editor: CanvasEditorHandle | null;
  /** Band voice palette, for the text formatting buttons while a text box is edited. */
  palette: readonly Voice[];
  locale?: string | undefined;
  /** Shows an "add image" button; the host picks the image and calls `editor.addImage`. */
  onAddImage?: (() => void) | undefined;
  /** Shows an "add PDF page" button; the host picks the page and calls `editor.addPdfView`. */
  onAddPdf?: (() => void) | undefined;
  className?: string | undefined;
}

const noSubscribe = () => () => {};

export function CanvasToolbar({
  editor,
  palette,
  locale,
  onAddImage,
  onAddPdf,
  className,
}: CanvasToolbarProps) {
  const subscribe = useCallback(
    (cb: () => void) => (editor ? editor.subscribe(cb) : noSubscribe()),
    [editor],
  );
  const state: CanvasEditorState = useSyncExternalStore(
    subscribe,
    () => editor?.getState() ?? EMPTY_CANVAS_STATE,
    () => EMPTY_CANVAS_STATE,
  );
  const t = (key: EditorMessageKey, params?: Record<string, string | number>) =>
    editorText(locale, key, params);
  const off = !editor || state.readOnly;
  const none = state.selection.length === 0;
  // Keep the focus (and the selection / text caret) in the editor when a button is clicked.
  const keepFocus = (e: MouseEvent) => e.preventDefault();

  const button = (
    cls: string,
    label: EditorMessageKey,
    disabled: boolean,
    onClick: () => void,
    hint?: string,
  ) => (
    <button
      type="button"
      className={`cs-canvas-${cls}`}
      title={hint ?? t(label)}
      disabled={disabled}
      onClick={onClick}
    >
      {t(label)}
    </button>
  );

  return (
    <div
      role="toolbar"
      aria-label={t("canvasToolbar.label")}
      className={["cs-canvas-toolbar", className ?? ""].filter(Boolean).join(" ")}
      onMouseDown={keepFocus}
    >
      <div role="group" aria-label={t("canvasToolbar.add")} className="cs-canvas-toolbar-group">
        {button("add-text", "canvasToolbar.addText", off, () => editor?.addTextBox())}
        {onAddImage && button("add-image", "canvasToolbar.addImage", off, onAddImage)}
        {onAddPdf && button("add-pdf", "canvasToolbar.addPdf", off, onAddPdf)}
      </div>
      <div role="group" aria-label={t("canvasToolbar.edit")} className="cs-canvas-toolbar-group">
        {button(
          "duplicate",
          "canvasToolbar.duplicate",
          off || none,
          () => editor?.duplicate(),
          t("canvasToolbar.duplicateHint", { shortcut: shortcutLabel("D") }),
        )}
        {button("delete", "canvasToolbar.delete", off || none, () => editor?.remove())}
        {button(
          "copy",
          "canvasToolbar.copy",
          !editor || none,
          () => editor?.copy(),
          t("canvasToolbar.copyHint", { shortcut: shortcutLabel("C") }),
        )}
        {button(
          "cut",
          "canvasToolbar.cut",
          off || none,
          () => editor?.cut(),
          t("canvasToolbar.cutHint", { shortcut: shortcutLabel("X") }),
        )}
        {button(
          "paste",
          "canvasToolbar.paste",
          off || !state.canPaste,
          () => editor?.paste(),
          t("canvasToolbar.pasteHint", { shortcut: shortcutLabel("V") }),
        )}
      </div>
      <div role="group" aria-label={t("canvasToolbar.arrange")} className="cs-canvas-toolbar-group">
        {button("front", "canvasToolbar.front", off || none, () => editor?.arrange("front"))}
        {button("forward", "canvasToolbar.forward", off || none, () => editor?.arrange("forward"))}
        {button("backward", "canvasToolbar.backward", off || none, () =>
          editor?.arrange("backward"),
        )}
        {button("back", "canvasToolbar.back", off || none, () => editor?.arrange("back"))}
      </div>
      <div className="cs-canvas-toolbar-group">
        {button(
          "undo",
          "canvasToolbar.undo",
          off || !state.canUndo,
          () => editor?.undo(),
          t("canvasToolbar.undoHint", { shortcut: shortcutLabel("Z") }),
        )}
        {button(
          "redo",
          "canvasToolbar.redo",
          off || !state.canRedo,
          () => editor?.redo(),
          t("canvasToolbar.redoHint", { shortcut: shortcutLabel("Y") }),
        )}
      </div>
      <div className="cs-canvas-toolbar-group">
        <button
          type="button"
          className="cs-canvas-snap"
          aria-pressed={state.snap}
          title={t("canvasToolbar.snapHint")}
          disabled={!editor}
          onClick={() => editor?.setSnap(!state.snap)}
        >
          {t("canvasToolbar.snap")}
        </button>
        <button
          type="button"
          className="cs-canvas-grid-toggle"
          aria-pressed={state.showGrid}
          title={t("canvasToolbar.gridHint", { size: state.gridSize })}
          disabled={!editor}
          onClick={() => editor?.setShowGrid(!state.showGrid)}
        >
          {t("canvasToolbar.grid")}
        </button>
      </div>
      {state.editing !== null && (
        <LyricsToolbar editor={editor?.textEditor() ?? null} palette={palette} locale={locale} />
      )}
    </div>
  );
}
