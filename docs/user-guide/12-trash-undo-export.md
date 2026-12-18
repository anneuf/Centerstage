# 12. Trash, undo and export

## Undo

After most changes a notice appears at the top, for example "Page 5 of “Standard” (“Song”)
created" with **Undo**. Choose **Undo** to reverse that last library step, or press **Ctrl+Z**
when the cursor is not in a text field. After undoing you see "Undone: …".

Notes:

- Undo reverses *your* last step in the band's library. Inside the lyrics editor Ctrl+Z undoes
  typing; inside a canvas page it undoes canvas steps.
- If you have unsaved changes it says "Save or discard your changes first, then undo."
- If a step cannot be undone any more (because later changes depend on it) it explains why.

## Trash

Deleted songs, arrangements, pages, sets, shows and members go to the **Trash**. Open **Trash**
in the navigation.

![The trash](images/trash.png)

For each item you see what it was and when it was deleted. Choose:

- **Restore**: brings it back with everything that was deleted with it (for example a song and its
  arrangements and pages, and its place in sets and shows).
- **Delete for good…**: after a confirmation the item is removed for good. This cannot be undone.

Items stay in the trash until you delete them for good.

## Back up your data

There is no backup button in the beta. The easiest backup of a shared band is the band itself:
every member has a full copy, and the server has one as well. To keep a copy of everything on this
computer yourself, copy the **Library folder on this computer** (shown in **Settings**) while
Centerstage is closed.

## Export as ChordPro

You can write an arrangement to a ChordPro file to use in other programs.

1. Open the arrangement's pages (**Pages…**), choose **Export as ChordPro…** (also available in
   each arrangement row of the song editor).
2. Choose where to save. The suggested name is "Song title - Arrangement.cho".
3. Choose **Save**.

**What you should see:** "“file” was written." The file holds the song details and every page's
lyrics and chords, with pages separated by `{new_page}`. The notice lists what ChordPro cannot
hold: voice colours, bold text, images and PDF views on canvas pages, pages without text, and
unfinished drafts (the band's version is exported).

Exporting does not change anything in the library. You can read the file back with **Import
text…**.

## Troubleshooting

| Problem | What to do |
| --- | --- |
| Something I deleted is not in the trash | It may have been deleted for good (this cannot be undone). Check whether the item really was deleted rather than renamed, using the search in the library. |
| "Export cancelled. No file was written." | You closed the save dialog. |
| "The file could not be written." | Choose another folder; nothing in the library was changed. |
