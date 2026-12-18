// <LyricsEditor>: WYSIWYG editor for the flow (lyrics) lines of a `cs.page/1` page (ADR-0013).
// It draws the page on the same fixed design canvas as `@cs/renderer` `StagePage` (same theme
// values, same line boxes, same chord geometry; measured 0 px difference at scale 1) and emits
// cs.page – never ProseMirror JSON – on every change.
//
// Toolbar-free: formatting comes from keyboard shortcuts, the imperative handle, or the optional
// <LyricsToolbar>. The app imports "@cs/editor/editor.css" and "@cs/renderer/fonts.css" once.
import {
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type Ref,
} from "react";
import { EditorContent, useEditor, type Editor } from "@tiptap/react";
import type { JSONContent } from "@tiptap/core";
import { EditorState, TextSelection } from "@tiptap/pm/state";
import { redoDepth, undoDepth } from "@tiptap/pm/history";
import type { CanvasSize, Line, PageDocument, PageStyle, Voice, VoiceId } from "@cs/contracts";
import {
  DEFAULT_DESIGN,
  PAGE_SCHEMA_V1,
  centredTop,
  legacyTheme,
  linesHeight,
  resolveText,
  type StageTheme,
} from "@cs/renderer";
import { chordAtCaret, deleteChordAtCaret, docPos, setChordAtCaret, textOfLine } from "./chords.js";
import { VOICE_ID, csExtensions, csSchema, voiceVar } from "./extensions.js";
import { editorText } from "./i18n.js";
import {
  canonicalLines,
  canonicalPage,
  docToLines,
  emittedLines,
  linesToDoc,
  pageLyrics,
  stableJson,
  withPageLyrics,
} from "./model.js";
import { setLineMarks, type LineMark } from "./lineMarks.js";
import { isValidChordSymbol } from "./validate.js";

export interface LyricsEditorProps {
  /**
   * The page document. Its flow lines (all lyrics blocks) are edited; canvas blocks are kept.
   * Read when mounted and whenever a value arrives that differs from the last emitted one (e.g.
   * "discard changes"): then the editor content and its undo history are replaced.
   */
  value: PageDocument;
  /** Band voice palette (`BandSettings.voice_palette`). */
  palette: readonly Voice[];
  /**
   * Called after every user edit with the whole page in canonical span form (never on load or
   * on a `value` replacement). Lyrics blocks are merged into one.
   */
  onChange?: ((doc: PageDocument) => void) | undefined;
  /** UI locale of the editor's own texts (en/de/fr/it/es; others fall back to English). */
  locale?: string | undefined;
  readOnly?: boolean | undefined;
  /**
   * Problem marks per flow line (index as for `setCaret`), drawn on the line without changing
   * its layout. Changing them never resets the document, selection or undo history; between
   * updates they follow inserted/deleted lines. Out-of-range lines are ignored.
   */
  lineMarks?: readonly LineMark[] | undefined;
  /** Display scale of the design canvas (canvas px → CSS px); default 1. */
  scale?: number | undefined;
  /** Page text/background style (`Page.style`); theme defaults when omitted. */
  style?: PageStyle | undefined;
  /** Design canvas (`Page.design`); 1500×1080 when omitted. */
  design?: CanvasSize | undefined;
  theme?: StageTheme | undefined;
  /** Hide everything outside the frame, like the stage does. Default false: overflow is visible. */
  clip?: boolean | undefined;
  /**
   * `"flow"` (default): the lines are a page's flow lines (3 px left inset, vertically centred,
   * page background), as StagePage draws lyrics blocks. `"box"`: the lines of a canvas text box
   * (`design` = the box size): top-left aligned without inset on a transparent background, as
   * StagePage draws a `text_box` element (used by <CanvasEditor>).
   */
  placement?: "flow" | "box" | undefined;
  autoFocus?: boolean | undefined;
  className?: string | undefined;
  ref?: Ref<LyricsEditorHandle> | undefined;
}

/** Formatting state at the selection, for toolbars. */
export interface LyricsEditorState {
  readOnly: boolean;
  bold: boolean;
  /** Voice at the selection (null = default colour). */
  voice: VoiceId | null;
  /** Symbol of the chord at the caret, if any. */
  chord: string | null;
  canUndo: boolean;
  canRedo: boolean;
}

export interface LyricsEditorHandle {
  focus(): void;
  /**
   * Without a symbol: opens the chord input at the caret (rename if a chord is there). With a
   * symbol: inserts it at the caret or renames the chord there. False if not possible (read-only,
   * invalid symbol).
   */
  insertChord(symbol?: string): boolean;
  /**
   * Places the caret at a UTF-16 offset of a flow line (clamped), in front of chords anchored
   * there, and focuses the editor.
   */
  setCaret(line: number, offset: number): void;
  /** Deletes the chord at the caret (or the selected chord). */
  deleteChord(): boolean;
  /** Voice for the selection (or for the next typed text); null = default colour. */
  setVoice(voice: VoiceId | null): void;
  toggleBold(): void;
  undo(): boolean;
  redo(): boolean;
  /** The current page (canonical), as `onChange` would emit it. */
  getDocument(): PageDocument;
  getState(): LyricsEditorState;
  /** Called after every editor transaction (selection or content). */
  subscribe(listener: () => void): () => void;
}

export const EMPTY_EDITOR_STATE: LyricsEditorState = {
  readOnly: true,
  bold: false,
  voice: null,
  chord: null,
  canUndo: false,
  canRedo: false,
};

interface ChordInput {
  symbol: string;
  x: number;
  y: number;
  invalid: boolean;
}

const isBrowser = typeof window !== "undefined";
const noLines = (doc: PageDocument) => pageLyrics(doc).length === 0;
const schema = csSchema();

function sameState(a: LyricsEditorState, b: LyricsEditorState): boolean {
  return (
    a.readOnly === b.readOnly &&
    a.bold === b.bold &&
    a.voice === b.voice &&
    a.chord === b.chord &&
    a.canUndo === b.canUndo &&
    a.canRedo === b.canRedo
  );
}

function readState(editor: Editor | null): LyricsEditorState {
  if (!editor || editor.isDestroyed) return EMPTY_EDITOR_STATE;
  const state = editor.state;
  const voice: unknown = editor.getAttributes("voice")["id"];
  const chord = chordAtCaret(state);
  return {
    readOnly: !editor.isEditable,
    bold: editor.isActive("bold"),
    voice: typeof voice === "string" ? voice : null,
    chord: chord ? String(chord.node.attrs["symbol"]) : null,
    canUndo: undoDepth(state) > 0,
    canRedo: redoDepth(state) > 0,
  };
}

export function LyricsEditor({
  value,
  palette,
  onChange,
  locale,
  readOnly = false,
  scale = 1,
  style,
  design = DEFAULT_DESIGN,
  theme = legacyTheme,
  clip = false,
  placement = "flow",
  lineMarks,
  autoFocus = false,
  className,
  ref,
}: LyricsEditorProps) {
  const supported = value.schema === PAGE_SCHEMA_V1;
  const editable = supported && !readOnly;

  const baseRef = useRef<PageDocument>(value);
  const emittedRef = useRef<PageDocument>(value);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;
  const localeRef = useRef(locale);
  localeRef.current = locale;
  const rootRef = useRef<HTMLDivElement>(null);
  const editorRef = useRef<Editor | null>(null);
  const lineMarksRef = useRef<readonly LineMark[]>(lineMarks ?? []);
  lineMarksRef.current = lineMarks ?? [];
  const lineMarksKey = JSON.stringify(lineMarks ?? []);
  const listeners = useRef(new Set<() => void>());
  const stateRef = useRef<LyricsEditorState>(EMPTY_EDITOR_STATE);

  const [lines, setLines] = useState<Line[]>(() => canonicalLines(pageLyrics(value)));
  const [chordInput, setChordInput] = useState<ChordInput | null>(null);

  const notify = () => {
    const next = readState(editorRef.current);
    if (!sameState(next, stateRef.current)) stateRef.current = next;
    for (const l of listeners.current) l();
  };

  const openChordInput = (symbol: string | null) => {
    const ed = editorRef.current;
    const root = rootRef.current;
    if (!ed || !root || !ed.isEditable) return;
    const c = ed.view.coordsAtPos(ed.state.selection.from);
    const r = root.getBoundingClientRect();
    setChordInput({ symbol: symbol ?? "", x: c.left - r.left, y: c.top - r.top, invalid: false });
  };
  const openRef = useRef(openChordInput);
  openRef.current = openChordInput;

  const extensions = useMemo(
    () =>
      csExtensions({
        onRequestChord: ({ symbol }) => openRef.current(symbol),
        conflictTitle: () => editorText(localeRef.current, "chord.conflict"),
      }),
    [],
  );
  // Loaded straight into the initial document (no transaction), so opening never rewrites a page.
  const [content] = useState(() => linesToDoc(schema, pageLyrics(value)).toJSON() as JSONContent);
  const editorProps = useMemo(
    () => ({
      attributes: () => ({
        "aria-label": editorText(localeRef.current, "editor.label"),
        "aria-multiline": "true",
        // Owner decision 2026-12-07: no spellcheck in the lyrics editor.
        spellcheck: "false",
        autocorrect: "off",
        autocapitalize: "off",
        translate: "no",
        class: "cs-editor-text",
      }),
    }),
    [],
  );

  const editor = useEditor({
    extensions,
    content,
    editorProps,
    editable,
    autofocus: autoFocus,
    // Tiptap's injected CSS sets `white-space: pre-wrap` (soft wrapping); the stage never wraps.
    injectCSS: false,
    enablePasteRules: false,
    coreExtensionOptions: { clipboardTextSerializer: { blockSeparator: "\n" } },
    immediatelyRender: isBrowser,
    shouldRerenderOnTransaction: false,
    onUpdate: ({ editor: ed }) => {
      const next = docToLines(ed.state.doc);
      setLines(next);
      const out = canonicalPage(
        withPageLyrics(baseRef.current, emittedLines(next, noLines(baseRef.current))),
      );
      emittedRef.current = out;
      onChangeRef.current?.(out);
    },
    onTransaction: () => notify(),
  });
  editorRef.current = editor;

  // A new `value` from outside (not the one we emitted): replace content and history.
  useEffect(() => {
    if (!editor || value === emittedRef.current) return;
    baseRef.current = value;
    emittedRef.current = value;
    const incoming = canonicalLines(pageLyrics(value));
    const current = docToLines(editor.state.doc);
    if (stableJson(emittedLines(current, incoming.length === 0)) === stableJson(incoming)) return;
    const doc = linesToDoc(editor.schema, incoming);
    editor.view.updateState(
      EditorState.create({
        doc,
        plugins: editor.state.plugins,
        selection: TextSelection.atStart(doc),
      }),
    );
    editor.view.dispatch(setLineMarks(editor.state, lineMarksRef.current));
    setLines(docToLines(doc));
    setChordInput(null);
    notify();
  }, [editor, value]);

  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    if (editor.isEditable !== editable) editor.setEditable(editable, false);
    if (!editable) setChordInput(null);
    notify();
  }, [editor, editable]);

  // Line marks: replaced when their content changes (a new array with the same marks is a no-op).
  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    editor.view.dispatch(setLineMarks(editor.state, lineMarksRef.current));
  }, [editor, lineMarksKey]);

  // Locale change: refresh the editor's attributes and conflict tooltips.
  useEffect(() => {
    if (editor && !editor.isDestroyed) editor.view.setProps({});
  }, [editor, locale]);

  const handle = useMemo<LyricsEditorHandle>(() => {
    const ed = () => {
      const e = editorRef.current;
      return e && !e.isDestroyed ? e : null;
    };
    return {
      focus: () => ed()?.view.focus(),
      insertChord: (symbol) => {
        const e = ed();
        if (!e || !e.isEditable) return false;
        if (symbol === undefined) {
          const c = chordAtCaret(e.state);
          openRef.current(c ? String(c.node.attrs["symbol"]) : null);
          return true;
        }
        const tr = setChordAtCaret(e.state, symbol);
        if (!tr) return false;
        e.view.dispatch(tr);
        return true;
      },
      setCaret: (line, offset) => {
        const e = ed();
        if (!e) return;
        const doc = e.state.doc;
        const li = Math.max(0, Math.min(Math.trunc(line), doc.childCount - 1));
        const node = doc.child(li);
        const off = Math.max(0, Math.min(Math.trunc(offset), textOfLine(node).length));
        e.view.dispatch(e.state.tr.setSelection(TextSelection.create(doc, docPos(doc, li, off))));
        e.view.focus();
      },
      deleteChord: () => {
        const e = ed();
        if (!e || !e.isEditable) return false;
        const tr = deleteChordAtCaret(e.state);
        if (!tr) return false;
        e.view.dispatch(tr);
        return true;
      },
      setVoice: (voice) => {
        const e = ed();
        if (!e || !e.isEditable) return;
        if (voice === null) e.commands.unsetMark("voice");
        else e.commands.setMark("voice", { id: voice });
        e.view.focus(); // synchronous (Tiptap's focus command waits a frame)
      },
      toggleBold: () => {
        const e = ed();
        if (!e || !e.isEditable) return;
        e.commands.toggleBold();
        e.view.focus();
      },
      undo: () => {
        const e = ed();
        return e && e.isEditable ? e.commands.undo() : false;
      },
      redo: () => {
        const e = ed();
        return e && e.isEditable ? e.commands.redo() : false;
      },
      getDocument: () => {
        const e = ed();
        if (!e) return emittedRef.current;
        return canonicalPage(
          withPageLyrics(
            baseRef.current,
            emittedLines(docToLines(e.state.doc), noLines(baseRef.current)),
          ),
        );
      },
      getState: () => stateRef.current,
      subscribe: (listener) => {
        listeners.current.add(listener);
        return () => listeners.current.delete(listener);
      },
    };
  }, []);
  useImperativeHandle(ref, () => handle, [handle]);

  const closeChordInput = () => {
    setChordInput(null);
    // Synchronous focus: Tiptap's `commands.focus()` waits a frame and drops fast keystrokes.
    editorRef.current?.view.focus();
  };
  const applyChordInput = (raw: string) => {
    const ed = editorRef.current;
    if (!ed) return;
    const symbol = raw.trim();
    if (symbol === "") {
      // Emptying the input removes the chord at the caret (undoable); nothing to do otherwise.
      const tr = deleteChordAtCaret(ed.state);
      if (tr) ed.view.dispatch(tr);
      closeChordInput();
      return;
    }
    if (!isValidChordSymbol(symbol)) {
      setChordInput((c) => (c ? { ...c, invalid: true } : c));
      return;
    }
    const tr = setChordAtCaret(ed.state, symbol);
    if (tr) ed.view.dispatch(tr);
    closeChordInput();
  };

  const t = resolveText(style, theme);
  const box = placement === "box";
  const top = box ? 0 : centredTop(linesHeight(lines, t), design.height);
  const insetX = box ? 0 : theme.flowInsetXPx;
  const voiceVars: Record<string, string> = {};
  for (const v of palette) if (VOICE_ID.test(v.id)) voiceVars[voiceVar(v.id)] = v.color;
  const canvasStyle = {
    width: design.width,
    height: design.height,
    transform: `scale(${String(scale)})`,
    overflow: clip ? "hidden" : "visible",
    background: box ? "transparent" : t.background,
    color: theme.textColor,
    fontFamily: t.fontFamilyCss,
    fontSize: t.fontSizePx,
    lineHeight: `${String(t.lineHeightPx)}px`,
    "--cs-text": theme.textColor,
    "--cs-line-h": `${String(t.lineHeightPx)}px`,
    "--cs-chord-row": `${String(t.chordRowPx)}px`,
    "--cs-chord-font": `${String(t.chordFontSizePx)}px`,
    "--cs-chord-color": theme.chordColor,
    "--cs-chord-weight": theme.chordBold ? "700" : "400",
    ...voiceVars,
  } as CSSProperties;

  const rootClass = ["cs-editor", readOnly ? "cs-editor-readonly" : "", className ?? ""]
    .filter(Boolean)
    .join(" ");

  return (
    <div
      ref={rootRef}
      className={rootClass}
      style={{ width: design.width * scale, height: design.height * scale }}
    >
      <div className="cs-editor-canvas" style={canvasStyle}>
        {supported ? (
          <div
            className="cs-flow"
            style={{
              left: insetX,
              top,
              width: design.width - insetX,
            }}
          >
            <EditorContent editor={editor} />
          </div>
        ) : (
          <div className="cs-editor-unsupported" role="alert">
            {editorText(locale, "editor.unsupported", { schema: value.schema })}
          </div>
        )}
      </div>
      <div className="cs-editor-frame" aria-hidden="true" />
      {chordInput && (
        <div className="cs-editor-chord-input" style={{ left: chordInput.x, top: chordInput.y }}>
          <input
            autoFocus
            type="text"
            defaultValue={chordInput.symbol}
            aria-label={editorText(locale, "chord.input.label")}
            aria-invalid={chordInput.invalid}
            placeholder={editorText(locale, "chord.input.placeholder")}
            title={editorText(locale, "chord.input.hint")}
            spellCheck={false}
            autoComplete="off"
            autoCapitalize="off"
            onChange={() => {
              if (chordInput.invalid) setChordInput({ ...chordInput, invalid: false });
            }}
            onKeyDown={(e) => {
              // preventDefault: focus moves to the editor synchronously, so the Enter would
              // otherwise reach it and split the line (spike problem 2).
              if (e.key === "Escape") {
                e.preventDefault();
                closeChordInput();
              } else if (e.key === "Enter") {
                e.preventDefault();
                applyChordInput(e.currentTarget.value);
              }
            }}
            onBlur={() => setChordInput(null)}
          />
          {chordInput.invalid && (
            <div className="cs-editor-chord-error" role="alert">
              {editorText(locale, "chord.input.invalid")}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
