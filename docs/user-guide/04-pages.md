# 4. Pages

A **page** is exactly one screen on the stage display. A song arrangement is a list of pages: for
example verse 1 on page 1, the chorus on page 2. There are three kinds of pages:

- **Lyrics pages**: text with voice colours, bold text and chords above letters.
- **PDF pages**: a page of a PDF, for example sheet music.
- **Canvas pages**: a free layout of text boxes, images and PDF views.

Open an arrangement's pages from the song editor with **Pages…**.

![The page list of an arrangement](images/page-list.png)

## The page list

Each row shows the page number, its first line and a status:

- **Fits the stage**: the page can be shown on the stage.
- **Doesn't fit the stage**: something is too wide or too tall; shows that use this page cannot be
  loaded until it is fixed.
- **Draft on this computer**: you have unfinished changes.
- **Draft doesn't fit yet**, **Draft is out of date**.

Buttons per page: **Edit**, **Duplicate**, **Delete…**, **Move up**, **Move down**. At the top:
**New page**, **Add canvas page**, **Add PDF pages…**, **Import text…**, **Export as ChordPro…**,
**Replace PDF…**.

## Edit a lyrics page

1. Choose **New page** or **Edit** on an existing page.
2. Type the text. The page is shown as on the stage, scaled to your window. Anything beyond the
   edge is cut off and marked, just as it would be on stage.
3. Use the toolbar:
   - Voice buttons (**Default colour**, **Voice 1**, **Voice 2** …) colour the selected text. The
     names come from the band's voices (see [Voices](#voices)).
   - **B** makes text bold.
   - **Chord** adds a chord above the letter where the cursor is. Type the chord name and press
     Enter. You can also type the chord in square brackets, for example `[Am]`, in front of a
     letter. Double-click a chord to rename it.
4. Watch the line at the bottom: **Saving…**, **Saved 01:49 PM**. Your text is saved as a *draft
   on this computer* while you type, so nothing is lost if the program closes.
5. When the page is ready choose **Finish page**. The draft becomes the band's version, and, in a
   shared band, is sent at the next synchronization.

![The page editor](images/page-editor.png)

### The stage check

Every save runs the stage check. If the page does not fit, a list says why, for example "Line 3
is 40 px too wide", "The page is 120 px too tall: shorten it or move lines to another page", or
"Line 5: two chords overlap". Choose a problem to jump to its line. You can keep typing; the page
must fit before it can be finished.

If you choose **Finish page** and it does not fit, a dialog offers:

- **Fix it now** (recommended),
- **Keep as draft**: the last page that fits stays active for everyone,
- **Discard my changes…**: asks for confirmation and cannot be undone.

If the page changed elsewhere while you edited (for example by a synchronization), you see both
versions and choose **Keep mine…** or discard yours.

### Voices

**Settings → Voices** names the colour voices of the band (for example "Voice 1" might be "Lead
vocals"). Rename a voice in the field; Enter or leaving the field saves, Escape restores. The
colours come with the band data.

## Import text or a ChordPro file

You can bring in lyrics from a plain text file or a ChordPro file (`.txt`, `.cho`, `.chordpro`, `.chopro`, `.crd`, `.pro`; up to 1 MB).

1. In the page list choose **Import text…** and pick the file.
2. Centerstage proposes pages. The title says "Import “file”" and the subtitle names the
   arrangement. A format choice (Automatic, Plain text, ChordPro, "Read the file as") lets you correct a wrong
   guess. The characters are read as UTF-8 or Windows-1252 and the program tells you which.
3. Move the page breaks until the pages look right: **Add break**, **One line earlier**, **One
   line later**, **Remove break**. A page that is too long is marked as becoming a draft.
4. Under **Not imported or changed** read the notes (for example unknown directives, or chord
   lines that became chords above the next line).
5. If the file has song details, **Song details in the file** lets you **Apply** the title,
   artist, key, tempo or time signature to the song.
6. Choose where the new pages go: **After the last page**, **Before the first page**, or after a
   chosen page.
7. Choose **Import**.

**What you should see:** "Imported from “file”: 3 pages added to the library." Pages that do not
fit the stage yet are kept as drafts: open them and fix them. The import can be undone.

## Add PDF pages

Use this for sheet music or any PDF.

1. In the page list choose **Add PDF pages…**.
2. Choose a PDF that the band already has, or **Add a PDF file…** to pick a new one. A PDF
   becomes part of the band's data: all members get a copy. Only add files the band may use.
3. Enter **From page** and **To page**.
4. Choose how it **fits on the stage**: **Whole page visible**, or **Page width** (the bottom may
   be cut off).
5. Check the **Preview**.
6. Choose **Add n pages**.

PDF pages are canvas pages. You can edit them like other canvas pages.

### Replace a PDF with a newer version

1. Choose **Replace PDF…** (in the page list, or under **Settings → Sheets/PDFs**).
2. Pick the new PDF and map which new page replaces which old page in **Page mapping**. A page
   can stay on the old PDF with "None (stays on the old PDF)".
3. Check **Before** and **After** in the list of affected band pages.
4. Choose **Replace in n pages**. You can undo it.

Members' own versions that still use the old PDF are listed under **Members' own content**; their
owner moves them with **Move to new PDF…** (see [Members](06-members.md)).

## Canvas pages

A canvas page holds freely placed elements. Choose **Add canvas page** in the page list. The
toolbar adds:

- **Text box**: a new box in the middle of the page, ready for typing.
- **Add image…**: a PNG or JPEG, up to 20 MB (not GIF, WebP, HEIC, BMP or SVG). It is placed at its
  natural size and becomes part of the band's files.
- **Add PDF page…**: choose a band PDF and a page; a preview shows it before it is placed.

Move elements with the mouse (they snap to the page edges and to other elements), resize with the
handles, or use the keyboard: arrow keys move, Alt+arrows resize, Shift for bigger steps. Layer
with **Bring to front** and **Send to back**. **Duplicate**, **Delete**, copy, cut and paste work
on the selected element. Ctrl+Z and Ctrl+Y undo and redo inside the canvas.

The stage check also tests every element and names it ("Text box 1: …", "Image 2: …"): it must be
inside the frame, at least 8 × 8 pixels, and its file must be present.

## Drafts, finishing and discarding

- Drafts live on *your* computer until you choose **Finish page**. Other members see only
  finished pages.
- **Discard changes…** deletes the draft (confirmation needed) and goes back to the band's version.
- If you close Centerstage with an unfinished draft, it is offered again at the next start.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| "Doesn't fit the stage" | Open the page, read the problem list, shorten lines or split the page. |
| A character looks different | "These characters are not in the stage font": the stage uses another font for them. |
| "Not saved – retrying" | Your text is kept in the editor. Choose **Retry now**. If it keeps failing, check free disk space. |
| An image is refused | Use PNG or JPEG; under 20 MB, at most 16,384 pixels per side. |
| The import split pages oddly | Use the page-break buttons before choosing **Import**; nothing is imported until then. |
