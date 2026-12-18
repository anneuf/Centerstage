# @cs/editor

Lyrics block editor and canvas page editor for `cs.page/1` pages (ADR-0013): Tiptap 3 on
ProseMirror for text, storing only `cs.page` (never ProseMirror JSON or HTML). The canvas editor
(`<CanvasEditor>`, M3.6b) is described in [Canvas pages](#canvas-pages) below. WYSIWYG on the same fixed design canvas as
`@cs/renderer` `StagePage`: 0 differing pixels at scale 1 and 0.000 canvas px geometry delta in
Chromium, Edge and WebKit (browser tests below). Owner: editor-pdf-specialist. Origin: the M3.3b
spike (`prototypes/m3/editor-spike/RESULTS.md`).

## Use

```tsx
import "@cs/renderer/fonts.css";
import "@cs/editor/editor.css";
import { LyricsEditor, LyricsToolbar, type LyricsEditorHandle } from "@cs/editor";

const [handle, setHandle] = useState<LyricsEditorHandle | null>(null);
<LyricsToolbar editor={handle} palette={band.voice_palette} locale={uiLocale} />
<LyricsEditor
  ref={setHandle}
  value={page.document}          // PageDocument (cs.page/1)
  palette={band.voice_palette}
  style={page.style}             // optional, as for StagePage
  design={page.design}           // optional, default 1500×1080
  scale={0.5}                    // display scale; default 1
  locale={uiLocale}              // en/de/fr/it/es, else English
  readOnly={false}
  onChange={(doc) => saveDraft(doc)}   // after every edit; never on load
/>
```

- **Value:** all lyrics blocks of the page are edited as one flow (as `StagePage` stacks them);
  canvas blocks are kept. `onChange` emits the whole page in **canonical span form** (cs-domain
  `Line::canonicalize`: no empty spans, adjacent same-style spans merged, an empty line has zero
  spans; lines are never added or removed – an empty block opens as one empty line and is emitted
  as zero lines again while it stays empty). Lyrics blocks are merged into one on output.
- **Controlled updates:** a `value` that differs from the last emitted one (e.g. "discard
  changes") replaces the content and the undo history. Passing back the emitted value is a no-op.
- **Unknown schema** (not `cs.page/1`): nothing is editable, a localized message is shown, nothing
  is emitted.
- **Line marks** (`lineMarks?: readonly { line; kind: "error"; label? }[]`, M3.3f): problem marks
  per flow line (index as for `setCaret`; out-of-range ignored), drawn as a decoration on the line
  (class `cs-line-problem`, `title` and `data-problem-label` = label): a red bar in the 3 px flow
  inset and a tint, no layout change (pages without marks stay pixel-identical to `StagePage`;
  with marks only the marked line box differs, tested). Changing the prop never resets document,
  selection or undo history; until the next update marks follow inserted/deleted lines (a mark is
  dropped when its own line is split at its start or merged away – the app recomputes anyway).
- **Placement** (`placement?: "flow" | "box"`, default `"flow"`): `"box"` edits the lines of a
  canvas text box instead (`design` = box size; top-left, no 3 px inset, transparent background,
  as StagePage draws `text_box` elements). Used by `<CanvasEditor>`.
- **Overflow** is visible past the dashed frame while editing (ADR-0013); `clip` hides it like the
  stage. The fit check itself is cs-domain's (`check_fit`), not the editor's.

### Handle (`ref`)

`focus()`, `insertChord(symbol?)` (no symbol: open the chord input), `deleteChord()`,
`setVoice(id | null)`, `toggleBold()`, `undo()`, `redo()`, `setCaret(line, offset)`,
`getDocument()`, `getState()` (bold, voice, chord at caret, canUndo/canRedo, readOnly),
`subscribe(listener)`.

### Pure helpers

`canonicalLine(s)`, `canonicalPage`, `pageLyrics`, `withPageLyrics`, `linesToDoc`, `docToLines`,
`lineProblems` + `problemText` (localized structural problems, e.g. two chords on one letter),
`editorText` (i18n table, en/de/fr/it/es; fr/it/es are drafts needing native review, ADR-0016).

## Editing behaviour

| Action | Keys |
| --- | --- |
| Insert / rename chord at caret | Ctrl/⌘+K (input: Enter applies, Esc cancels, empty removes), double-click a chord, toolbar |
| Type chords inline | `[Am]` becomes a chord over the next typed character |
| Move chord | Alt+←/→ (one grapheme, skips taken offsets, stays on the line) |
| Delete chord | Alt+Backspace/Delete, or click it and press Delete |
| Bold | Ctrl/⌘+B; voice colours from the toolbar |
| New line | Enter or Shift+Enter (explicit lines only; no wrapping) |

- A chord moves with its letter when text is typed before it (owner, 2026-12-07).
- Two chords on one offset are both kept and outlined red (owner); the fit check refuses them.
- Text typed next to a chord keeps the style of the text around it (before it, else after it).
- Backspace deletes a whole grapheme cluster in every engine (Chromium alone would delete only a
  combining mark); chord anchors never split a grapheme.
- Clipboard (owner): other programs get plain text only (no chords, no colours, no HTML); copy and
  paste inside the editor keep chords and styles (private clipboard type
  `application/x-centerstage-lines+json`, fallback: remembered last copy with the same text).
  Pasted plain text keeps blank lines.
- Spellcheck, autocorrect and autocapitalize are off (owner).
- Chord symbols are stored exactly as typed (no notation conversion; see the task report).
- No inline `style` attributes are written (desktop CSP `style-src 'self'`): voice colours are CSS
  custom properties set through CSSOM.

## Canvas pages

`<CanvasEditor>` edits canvas pages (`layout: canvas`: one `canvas` block of elements
`{x, y, w, h, z, kind}` in canvas px; kinds `text_box{lines}`, `image{asset}`, `pdf_view{...}`).

```tsx
const [canvas, setCanvas] = useState<CanvasEditorHandle | null>(null);
<CanvasToolbar
  editor={canvas}
  palette={band.voice_palette}
  locale={uiLocale}
  onAddImage={pickImage}         // optional; the host picks, then calls canvas.addImage(...)
  onAddPdf={pickPdfPage}         // optional; then canvas.addPdfView(...)
/>
<CanvasEditor
  ref={setCanvas}
  value={page.document}          // PageDocument (cs.page/1), as for LyricsEditor
  palette={band.voice_palette}
  design={page.design}           // optional, default 1500×1080
  style={page.style}             // optional, as for StagePage
  scale={0.5}                    // display scale; default 1
  locale={uiLocale}
  assetUrl={(hash) => assetUrl(hash)}      // as StagePage: images + PDF views drawn by the renderer
  renderAsset={(el) => <Preview el={el} />} // or: the host draws image / PDF previews
  gridSize={20}                  // default 20; defaultSnap (true), defaultShowGrid (false)
  readOnly={false}
  onChange={(doc) => saveDraft(doc)}
/>
```

- **Looks like the stage:** the page is drawn by `@cs/renderer` `StagePage` (through
  `ScaledCanvas`, so PDF views rasterize at the display resolution); the editor adds a
  transparent layer in screen px (outlines, 8 resize handles, guide lines, grid). While a text box
  is edited, a `<LyricsEditor placement="box">` sits exactly on it (0.00 px line/chord offset vs
  StagePage, browser test) and the page under it leaves that box's lines out.
- **Controlled** like `LyricsEditor`: whole page in, whole page out (canvas elements merged into
  one canvas block, text boxes in canonical span form; other blocks kept). `onChange` fires once
  per committed edit (a drag at its end, every text change while editing), never on load. A
  `value` that differs from the last emitted one replaces content, selection and undo history.
- **Geometry:** integer canvas px; every move/resize keeps elements inside the canvas, at least
  8 px (`MIN_ELEMENT_PX`). Elements already outside (older data) are pulled in when moved.
- **Element indexes** (selection, handle API, `data-cs-index`) are positions in the page's canvas
  elements. Array order never changes except by deletion; stacking is `z` (ties: array order),
  exactly as StagePage draws.

| Action | Mouse / keys |
| --- | --- |
| Select | click; Shift+click adds/removes; click on empty canvas or Escape clears; Ctrl/⌘+A all; Tab moves through elements (back to front) and selects |
| Move | drag (snaps; hold Alt for free placement); arrow keys 1 px, Shift+arrow one grid step (consecutive presses = one undo step) |
| Resize | 8 handles (single selection); Shift keeps the aspect ratio – images keep it by default and Shift frees them; Alt+arrow keys resize by 1 px (Shift: grid step) |
| Snap | toolbar toggle (default on): grid, canvas edges/centre, other elements' edges/centres; element/canvas lines win over the grid and show a guide line |
| Layers | toolbar: bring forward / send backward / to front / to back (`z` rewritten to 0..n-1 in the new order; a no-op changes nothing) |
| Duplicate / delete | Ctrl/⌘+D (offset one grid step) / Delete or Backspace |
| Clipboard | Ctrl/⌘+C, X, V (see below) |
| Undo / redo | Ctrl/⌘+Z / Ctrl/⌘+Y or Ctrl/⌘+Shift+Z (session history, 200 steps; a drag is one step, a text editing session is one step) |
| Edit text | double-click or Enter on a text box: lyrics editing (voices, bold, chords, same shortcuts); Escape or a click outside ends it; clicks in `.cs-editor-toolbar` / `.cs-canvas-toolbar` / `[data-cs-canvas-keep-editing]` do not |

- **Add (handle):** `addTextBox()` (600 px wide, two chord lines high, centred, starts editing);
  `addImage({asset, width, height})`: the image at its natural pixel size (1 image px = 1 canvas
  px), centred, scaled down at its aspect ratio only when it is larger than the canvas, never
  scaled up (owner, 2026-12-11; a side below 8 px grows to 8 px at the aspect ratio);
  `addPdfView({asset, page, pageSize?, fit?})`: fitted into the canvas at the page's aspect
  ratio (A4 portrait when no page size is given), centred. New elements go in front. All return
  the new index. Toolbar buttons (only when the host passes `onAddImage` / `onAddPdf`): "Add
  image…" and "Add PDF page…" (the ellipsis: the host opens a picker first).
- **Clipboard:** copy writes the elements as JSON under the private type
  `application/x-centerstage-canvas+json` (format `cs.canvas-elements/1`) and, for other programs,
  only the text of copied text boxes as `text/plain` (never HTML). An in-memory copy (shared by all
  canvas editors of the app) backs it up. Paste prefers the private type, then the in-memory copy
  if the plain text still matches it, then plain text from other programs as a **new text box**
  (one line per line break). Pasted JSON is validated like a stored element (u32 geometry,
  size > 0, known kinds, line rules, 64-hex asset hashes, PDF view fields) and refused otherwise.
  Repeated pastes are offset by one grid step; cut + paste puts the element back in place.
- **Handle:** `focus`, `getDocument`, `getState` (selection, editing, canUndo/canRedo/canPaste,
  snap, showGrid, gridSize, readOnly, textEditorReady), `subscribe`, `select`, `editText`,
  `stopEditing`, `addTextBox`, `addImage`, `addPdfView`, `duplicate`, `remove`, `copy`, `cut`,
  `paste` (in-memory copy), `arrange(op)`, `undo`, `redo`, `setSnap`, `setShowGrid`,
  `textEditor()` (the text box's `LyricsEditorHandle` while editing; `CanvasToolbar` shows a
  `LyricsToolbar` for it).
- **Accessibility:** the canvas is a focusable group with a localized label and a hidden usage
  hint (`aria-describedby`); every element is a focusable button (`aria-pressed` = selected) with
  a localized label ("Text box 1: <first line>", "Image 2", "PDF view 3, page 1").
- **Strings:** all from the editor's i18n table (en/de/fr/it/es; fr/it/es drafts).
- **Pure modules** (exported, unit-tested): `canvasGeometry` (clamp, move, resize, fit,
  natural size),
  `canvasSnap`, `canvasLayers`, `canvasHistory`, `canvasModel`, `canvasClipboard`.

## Tests

```sh
npx vitest run packages/editor          # unit tests (part of the gate)
npm run e2e:install -w @cs/editor        # once: Playwright Chromium + WebKit into .pw-browsers/
npm run e2e -w @cs/editor                # browser tests: Chromium, installed Edge, WebKit
npm run size -w @cs/editor               # bundle size (gzip)
npm run licenses -w @cs/editor           # runtime licence list, fails unless all MIT
```

The browser tests are **not part of the gate** (they need downloaded browsers and a Vite build).
They run the editor in a test page with the desktop's release CSP, next to the real `StagePage`,
and compare pixels (pixelmatch, scale 1) and chord/line geometry (scales 0.5 and 1).
`e2e/canvas.pw.ts` drives `<CanvasEditor>` (`?mode=canvas`) with real pointer, keyboard and
clipboard input: selection, snapping and guides, clamping, resizing, layers, duplicate/delete,
copy/cut/paste (incl. text from other programs), text editing, add actions, read-only.
`PLAYWRIGHT_BROWSERS_PATH` overrides the browser folder.

## Licences (runtime, `npm run licenses`)

All **MIT**: @tiptap/core, @tiptap/pm, @tiptap/react, @tiptap/extension-text,
@tiptap/extension-bold, @tiptap/extensions (3.35.2; no Tiptap Pro); prosemirror-model 1.25.13,
-state 1.4.4, -view 1.44.2, -transform 1.12.8, -commands 1.7.2, -history 1.5.3, -keymap 1.2.3,
-inputrules 1.7.0, -gapcursor 1.4.1, -dropcursor 1.8.4, -schema-list 1.6.1, -tables 1.8.5,
-changeset 2.4.7 (installed via @tiptap/pm, not bundled); orderedmap, rope-sequence, w3c-keyname,
fast-equals, use-sync-external-store; installed as optional peers of @tiptap/react but not
bundled: @tiptap/extension-bubble-menu / -floating-menu, @floating-ui/*; react / react-dom 19.3.1,
scheduler. `@cs/renderer` brings its own (pdf.js Apache-2.0, Arimo OFL-1.1).

Dev only: @playwright/test 1.65.2 (Apache-2.0), pixelmatch 8.0.0 (ISC), pngjs 7.0.0 (MIT),
vite 8.4.0 (MIT), @types/react(-dom) (MIT).
