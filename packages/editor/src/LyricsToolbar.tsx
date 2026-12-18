// Optional small toolbar for <LyricsEditor>: voice colour from the band palette, bold, chord.
// All words come from the editor's i18n table; voice names are band data (shown as configured).
import { useCallback, useSyncExternalStore, type MouseEvent } from "react";
import type { Voice } from "@cs/contracts";
import { editorText } from "./i18n.js";
import {
  EMPTY_EDITOR_STATE,
  type LyricsEditorHandle,
  type LyricsEditorState,
} from "./LyricsEditor.js";

export interface LyricsToolbarProps {
  /** Handle of the editor (from its `ref`); null while it is not mounted. */
  editor: LyricsEditorHandle | null;
  palette: readonly Voice[];
  locale?: string | undefined;
  className?: string | undefined;
}

const noSubscribe = () => () => {};

/** Shortcut text for the current platform ("Ctrl+K" or "⌘K"). */
export function shortcutLabel(key: string, mac = isMac()): string {
  return mac ? `⌘${key}` : `Ctrl+${key}`;
}

function isMac(): boolean {
  if (typeof navigator === "undefined") return false;
  return /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
}

export function LyricsToolbar({ editor, palette, locale, className }: LyricsToolbarProps) {
  const subscribe = useCallback(
    (cb: () => void) => (editor ? editor.subscribe(cb) : noSubscribe()),
    [editor],
  );
  const state: LyricsEditorState = useSyncExternalStore(
    subscribe,
    () => editor?.getState() ?? EMPTY_EDITOR_STATE,
    () => EMPTY_EDITOR_STATE,
  );
  const t = (key: Parameters<typeof editorText>[1], params?: Record<string, string>) =>
    editorText(locale, key, params);
  const disabled = !editor || state.readOnly;
  // Keep the focus (and the selection) in the editor when a button is pressed.
  const keepFocus = (e: MouseEvent) => e.preventDefault();

  return (
    <div
      role="toolbar"
      aria-label={t("toolbar.label")}
      className={["cs-editor-toolbar", className ?? ""].filter(Boolean).join(" ")}
      onMouseDown={keepFocus}
    >
      <div role="group" aria-label={t("toolbar.voice")} className="cs-editor-toolbar-voices">
        <button
          type="button"
          className="cs-editor-voice"
          aria-pressed={state.voice === null}
          disabled={disabled}
          onClick={() => editor?.setVoice(null)}
        >
          {t("toolbar.voiceDefault")}
        </button>
        {palette.map((v) => (
          <button
            key={v.id}
            type="button"
            className="cs-editor-voice"
            data-voice={v.id}
            aria-pressed={state.voice === v.id}
            disabled={disabled}
            onClick={() => editor?.setVoice(v.id)}
          >
            <span className="cs-editor-swatch" style={{ background: v.color }} aria-hidden="true" />
            {v.name}
          </button>
        ))}
      </div>
      <button
        type="button"
        className="cs-editor-bold"
        aria-label={t("toolbar.bold")}
        title={t("toolbar.boldHint", { shortcut: shortcutLabel("B") })}
        aria-pressed={state.bold}
        disabled={disabled}
        onClick={() => editor?.toggleBold()}
      >
        {t("toolbar.boldShort")}
      </button>
      <button
        type="button"
        className="cs-editor-chord-button"
        title={t("toolbar.chordHint", { shortcut: shortcutLabel("K") })}
        disabled={disabled}
        onClick={() => editor?.insertChord()}
      >
        {t("toolbar.chord")}
      </button>
    </div>
  );
}
