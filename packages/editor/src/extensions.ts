// Tiptap extensions for one cs.page lyrics block. Only MIT Tiptap packages are used:
// @tiptap/core, @tiptap/pm, @tiptap/extension-text, @tiptap/extension-bold, @tiptap/extensions
// (UndoRedo). Document, line, voice and chord are custom (small). No StarterKit: it brings nodes
// the model cannot store.
import {
  Extension,
  InputRule,
  Mark,
  Node,
  getSchema,
  mergeAttributes,
  type AnyExtension,
} from "@tiptap/core";
import Text from "@tiptap/extension-text";
import Bold from "@tiptap/extension-bold";
import { UndoRedo } from "@tiptap/extensions";
import { DOMSerializer, type Schema } from "@tiptap/pm/model";
import { Plugin, TextSelection, type EditorState, type Transaction } from "@tiptap/pm/state";
import { joinForward } from "@tiptap/pm/commands";
import { Decoration, DecorationSet, type EditorView } from "@tiptap/pm/view";
import {
  chordAtCaret,
  chordKey,
  deleteBackwardGrapheme,
  deleteChordAtCaret,
  deleteForwardKeepingChords,
  fixGraphemeAnchors,
  isChord,
  marksAcrossChords,
  moveChordAtCaret,
  normalizedCaret,
  type ChordPluginState,
} from "./chords.js";
import {
  CLIPBOARD_MIME,
  clipFromClipboard,
  clipText,
  clipToSlice,
  plainTextSlice,
  rememberCopy,
  sliceToClip,
} from "./clipboard.js";
import { LineMarks } from "./lineMarks.js";
import { nodeType } from "./types.js";

/** Voice ids are slugs (cs-domain `VoiceId`); only those become CSS custom property names. */
export const VOICE_ID = /^[a-z0-9-]{1,32}$/;

/** CSS custom property holding the colour of a voice (set from the palette on the canvas). */
export const voiceVar = (id: string) => `--cs-voice-${id}`;

export const CsDocument = Node.create({ name: "doc", topNode: true, content: "line+" });

/** One explicit stage line. Enter and Shift+Enter both start a new line (no soft breaks). */
export const CsLine = Node.create({
  name: "line",
  group: "block",
  content: "inline*",
  parseHTML: () => [
    { tag: "div.cs-line" },
    { tag: "p" },
    { tag: "li" },
    { tag: "h1" },
    { tag: "h2" },
  ],
  renderHTML: () => ["div", { class: "cs-line" }, 0],
  addKeyboardShortcuts() {
    return { "Shift-Enter": () => this.editor.commands.splitBlock() };
  },
});

/**
 * Voice (text colour). The colour comes from the palette at render time through a CSS custom
 * property set on the canvas, so a palette change needs no re-render and no inline `style`
 * attribute is written (the desktop CSP has no `'unsafe-inline'` styles; CSSOM is allowed).
 * Unknown ids keep their id (lossless) and fall back to the default text colour, like the renderer.
 */
export const VoiceMark = Mark.create({
  name: "voice",
  addAttributes: () => ({
    id: {
      default: null,
      parseHTML: (el) => el.getAttribute("data-voice"),
      renderHTML: (a) => ({ "data-voice": a["id"] }),
    },
  }),
  parseHTML: () => [{ tag: "span[data-voice]" }],
  renderHTML({ mark }) {
    const span = document.createElement("span");
    const id: unknown = mark.attrs["id"];
    if (typeof id === "string") {
      span.setAttribute("data-voice", id);
      if (VOICE_ID.test(id)) span.style.color = `var(${voiceVar(id)}, var(--cs-text))`;
    }
    return { dom: span, contentDOM: span };
  },
});

/** Bold without Markdown input/paste rules (`**x**` must stay text in lyrics). */
export const CsBold = Bold.extend({
  addInputRules: () => [],
  addPasteRules: () => [],
});

/** Zero-width inline atom; its label is drawn above the line like the renderer's chord span. */
export const ChordNode = Node.create({
  name: "chord",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,
  draggable: false,
  marks: "",
  addAttributes: () => ({
    symbol: {
      default: "",
      parseHTML: (el) => el.getAttribute("data-symbol"),
      renderHTML: (a) => ({ "data-symbol": a["symbol"] }),
    },
  }),
  parseHTML: () => [{ tag: "span.cs-chord[data-symbol]" }],
  renderHTML: ({ HTMLAttributes, node }) => [
    "span",
    mergeAttributes(HTMLAttributes, { class: "cs-chord", contenteditable: "false" }),
    String(node.attrs["symbol"]),
  ],
  renderText: () => "",
});

export interface ChordUiOptions {
  /** Ctrl/Cmd+K or double-click on a chord: open the chord input (current symbol or null). */
  onRequestChord: (req: { symbol: string | null }) => void;
  /** Tooltip of chords flagged as "two chords on one offset" (localized). */
  conflictTitle: () => string;
}

const defaultUi: ChordUiOptions = { onRequestChord: () => {}, conflictTitle: () => "" };

function decorations(state: EditorState, opts: ChordUiOptions): DecorationSet {
  const decos: Decoration[] = [];
  const caretChord = chordAtCaret(state);
  state.doc.forEach((line, linePos) => {
    let has = false;
    let prevChord: number | null = null;
    line.forEach((n, o) => {
      const pos = linePos + 1 + o;
      if (isChord(n)) {
        has = true;
        if (prevChord !== null) {
          // Two chords on one offset (e.g. the text between them was deleted): flagged, never
          // silently dropped (owner decision 2026-12-07).
          const attrs = { class: "cs-chord-conflict", title: opts.conflictTitle() };
          decos.push(Decoration.node(prevChord, prevChord + 1, attrs));
          decos.push(Decoration.node(pos, pos + 1, attrs));
        }
        prevChord = pos;
        if (caretChord?.pos === pos)
          decos.push(Decoration.node(pos, pos + 1, { class: "cs-chord-at-caret" }));
      } else prevChord = null;
    });
    // Layout-relevant: a line with chords gets the chord row (like the renderer's line box).
    if (has) decos.push(Decoration.node(linePos, linePos + line.nodeSize, { class: "has-chords" }));
  });
  return DecorationSet.create(state.doc, decos);
}

export const ChordEditing = Extension.create<ChordUiOptions>({
  name: "csChordEditing",
  // Before Tiptap's core keymap (Backspace, Delete; Alt+Backspace is "delete word" on macOS).
  priority: 1000,
  addOptions: () => defaultUi,
  addKeyboardShortcuts() {
    const run = (f: (s: EditorState) => Transaction | null) => () => {
      if (!this.editor.isEditable) return false;
      const tr = f(this.editor.state);
      if (!tr) return false;
      this.editor.view.dispatch(tr);
      return true;
    };
    return {
      "Mod-k": () => {
        if (!this.editor.isEditable) return false;
        const c = chordAtCaret(this.editor.state);
        this.options.onRequestChord({ symbol: c ? String(c.node.attrs["symbol"]) : null });
        return true;
      },
      "Alt-ArrowRight": run((s) => moveChordAtCaret(s, 1)),
      "Alt-ArrowLeft": run((s) => moveChordAtCaret(s, -1)),
      "Alt-Backspace": run(deleteChordAtCaret),
      "Alt-Delete": run(deleteChordAtCaret),
      Backspace: run(deleteBackwardGrapheme),
    };
  },
  addInputRules() {
    // ChordPro-style typing: `[Am]` becomes a chord over the next typed character. (U+FFFC is the
    // placeholder ProseMirror uses for a chord node inside the matched text.)
    return [
      new InputRule({
        find: /\[([^\s[\]￼]+)\]$/,
        handler: ({ state, range, match }) => {
          const tr = state.tr;
          // The chord node carries no marks; keep the voice/bold of the text being typed.
          const marks = state.doc.resolve(range.from).marks();
          tr.replaceWith(
            range.from,
            range.to,
            nodeType(state.schema, "chord").create({ symbol: match[1] }),
          );
          tr.setSelection(TextSelection.create(tr.doc, range.from + 1));
          tr.setMeta(chordKey, { keepAfter: range.from + 1 });
          tr.setStoredMarks(marks);
        },
      }),
    ];
  },
  addProseMirrorPlugins() {
    return [chordPlugin(this.options, this.editor.schema)];
  },
});

function writeClipboard(view: EditorView, event: ClipboardEvent, cut: boolean): boolean {
  const sel = view.state.selection;
  if (sel.empty || !event.clipboardData) return false;
  const clip = sliceToClip(sel.content());
  const text = rememberCopy(clip);
  event.preventDefault();
  event.clipboardData.clearData();
  event.clipboardData.setData("text/plain", text);
  event.clipboardData.setData(CLIPBOARD_MIME, JSON.stringify(clip));
  if (cut && view.editable)
    view.dispatch(view.state.tr.deleteSelection().scrollIntoView().setMeta("uiEvent", "cut"));
  return true;
}

/** The chord plugin on its own (used by the extension and by the unit tests). */
export function chordPlugin(opts: ChordUiOptions, schema: Schema): Plugin<ChordPluginState> {
  // Drag to other programs: text only (no chords, no colours), like copy.
  const base = typeof document === "undefined" ? null : DOMSerializer.fromSchema(schema);
  const dragSerializer = base
    ? new DOMSerializer({ ...base.nodes, chord: () => ["span"] }, {})
    : undefined;
  return new Plugin<ChordPluginState>({
    key: chordKey,
    state: {
      init: () => ({ keepAfter: null }),
      apply(tr, value) {
        const meta = tr.getMeta(chordKey) as Partial<ChordPluginState> | undefined;
        if (meta && "keepAfter" in meta) return { keepAfter: meta.keepAfter ?? null };
        if (value.keepAfter === null) return value;
        const mapped = tr.mapping.map(value.keepAfter);
        return tr.selection.empty && tr.selection.from === mapped
          ? { keepAfter: mapped }
          : { keepAfter: null };
      },
    },
    appendTransaction(trs, _old, state) {
      let tr = trs.some((t) => t.docChanged) ? fixGraphemeAnchors(trs, state) : null;
      const keep = chordKey.getState(state)?.keepAfter ?? null;
      const skip = trs.some(
        (t) => (t.getMeta(chordKey) as { skipNormalize?: boolean } | undefined)?.skipNormalize,
      );
      const sel = tr ? tr.selection : state.selection;
      if (sel instanceof TextSelection && sel.empty && !skip && sel.from !== keep) {
        const target = normalizedCaret(sel.$from);
        if (target !== sel.from) {
          tr ??= state.tr;
          tr.setSelection(TextSelection.create(tr.doc, target));
        }
      }
      // Marks across chords (spike problem 3): text typed next to a chord keeps the style of the
      // text around it. Only when nothing is stored (an explicit toggle by the user wins).
      const stored = tr ? tr.storedMarks : state.storedMarks;
      if (stored === null) {
        const finalSel = tr ? tr.selection : state.selection;
        const marks = marksAcrossChords(finalSel);
        if (marks) {
          const current = finalSel.$from.marks();
          const same = marks.length === current.length && marks.every((m) => m.isInSet(current));
          if (!same) {
            tr ??= state.tr;
            tr.setStoredMarks(marks);
          }
        }
      }
      return tr;
    },
    props: {
      decorations: (state) => decorations(state, opts),
      handleKeyDown(view, event) {
        const { state } = view;
        const plain = !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
        const sel = state.selection;
        if (plain && event.key === "ArrowRight" && sel.empty && isChord(sel.$from.nodeAfter)) {
          // Jump over the zero-width chord(s), then let the browser move one character
          // (keeps the browser's visual bidi movement).
          let p = sel.from;
          while (isChord(state.doc.resolve(p).nodeAfter)) p += 1;
          view.dispatch(
            state.tr
              .setSelection(TextSelection.create(state.doc, p))
              .setMeta(chordKey, { skipNormalize: true }),
          );
          return false;
        }
        if (
          plain &&
          view.editable &&
          event.key === "Delete" &&
          sel.empty &&
          isChord(sel.$from.nodeAfter)
        ) {
          const tr = deleteForwardKeepingChords(state);
          if (tr) {
            view.dispatch(tr);
            return true;
          }
          // End of line: join the next line, chords stay at the end of this line.
          let p = sel.from;
          while (isChord(state.doc.resolve(p).nodeAfter)) p += 1;
          view.dispatch(
            state.tr
              .setSelection(TextSelection.create(state.doc, p))
              .setMeta(chordKey, { skipNormalize: true }),
          );
          joinForward(view.state, view.dispatch);
          return true;
        }
        return false;
      },
      handleDoubleClickOn(view, _pos, node) {
        if (!isChord(node) || !view.editable) return false;
        opts.onRequestChord({ symbol: String(node.attrs["symbol"]) });
        return true;
      },
      handleDOMEvents: {
        copy: (view, event) => writeClipboard(view, event, false),
        cut: (view, event) => writeClipboard(view, event, true),
      },
      handlePaste(view, event) {
        const data = event.clipboardData;
        if (!data) return false;
        const text = data.getData("text/plain");
        const clip = clipFromClipboard(data.getData(CLIPBOARD_MIME), text);
        if (!clip && text === "") return false; // e.g. HTML only: ProseMirror's parser (our rules)
        const { state } = view;
        const marks = marksAcrossChords(state.selection) ?? state.selection.$from.marks();
        const slice = clip
          ? clipToSlice(state.schema, clip)
          : plainTextSlice(state.schema, text, marks);
        view.dispatch(
          state.tr
            .replaceSelection(slice)
            .scrollIntoView()
            .setMeta("paste", true)
            .setMeta("uiEvent", "paste"),
        );
        return true;
      },
      clipboardTextParser: (text, $context) =>
        plainTextSlice($context.doc.type.schema, text, $context.marks()),
      clipboardTextSerializer: (slice) => clipText(sliceToClip(slice)),
      ...(dragSerializer ? { clipboardSerializer: dragSerializer } : {}),
    },
  });
}

export function csExtensions(ui: ChordUiOptions = defaultUi): AnyExtension[] {
  return [
    CsDocument,
    CsLine,
    Text,
    CsBold,
    VoiceMark,
    ChordNode,
    UndoRedo,
    ChordEditing.configure(ui),
    LineMarks,
  ];
}

/** The editor schema (doc > line+; text, chord; marks bold, voice). */
export function csSchema(): Schema {
  return getSchema(csExtensions());
}
