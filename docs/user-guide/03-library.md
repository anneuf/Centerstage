# 3. Your band and the library

The **library** holds everything of one band: songs, their arrangements, pages, sets, shows,
members and files (PDFs and images). You can have several bands on one computer; each stays
separate.

## Create a band

1. On the welcome screen choose **Create a band**, or at any time use **Create a band…** in the
   top bar.
2. Enter the **Band name**. If another band on this computer has the same name you see a note;
   that is allowed.
3. Choose the **Language of the band**. It is used on the band's stage display.
4. Choose **Create band**.

**What you should see:** the library with the message "This band has no songs yet" and the hint
"Create the first one with “New song”."

You can change the name and settings later in **Settings**. The band name is saved when you press
Enter or leave the field; Escape restores the old name.

### Key notation

In **Settings** you choose how keys are written on this computer: *International (B, Bb)* or
*German (H, B)*. Centerstage always stores keys in the international way, so a band can have
members with different habits. The band also has a **Key notation of the band** used on the stage
display.

## The library overview

**Library** shows counts for Songs, Arrangements, Pages, Sets, Shows and Files (PDF, images), then
the song list with Title, Artist, Key, BPM and the number of arrangements. Type in **Search
songs** (title or artist) to filter. The counter says, for example, "3 of 11 songs".

## Add a song

1. Choose **New song**.
2. Fill in the fields:
   - **Title** (required)
   - **Artist**
   - **Duration** as minutes:seconds, for example `3:45`
   - **Key**, for example `C`, `F#m`, `Bb`
   - **Tempo (BPM)**, 20 to 400, for example `92.5`
   - **Time signature**, for example `4/4` or `6/8`
   - **Tags**, separated by commas
   - **Notes**
3. Choose **Create song**.

A new song starts with one empty arrangement called "Standard". Fields that are not valid are
marked with a hint, and nothing is saved until you correct them.

**Edit a song:** choose its title in the list, change the fields and choose **Save changes**.
Enter in a field also saves. Leaving with unsaved changes asks you first ("Discard unsaved
changes?").

### If someone else changed the song

If the song was changed elsewhere while you were editing (for example by a synchronization),
Centerstage does not overwrite anything. It says so, and offers **Load the current version**.
The values you typed are kept under "Your values that were not saved" and you can choose **Apply
my values again** or **Discard my values**.

## Arrangements

An **arrangement** is one way to play a song, for example the normal version, an acoustic
version or a shorter live version. Each arrangement has its own pages and may have its own key
and tempo. A song always has a **Default** arrangement.

In the song editor, under **Arrangements**:

| Button | What it does |
| --- | --- |
| New arrangement | Adds an arrangement without pages. Give it a name; key and tempo are optional ("Leave empty to use the song's value"). |
| Edit | Change the name, key or tempo. |
| Duplicate | Creates a copy with all pages of the original. Members' own versions are not copied. |
| Delete… | Moves it to the trash after a check. |
| Pages… | Opens its pages ([chapter 4](04-pages.md)). |

The default arrangement cannot be deleted; choose another default arrangement first.

## Delete a song or arrangement

1. In the song editor choose **Delete song…** (or **Delete…** next to an arrangement).
2. The dialog checks where it is used, lists what will go to the trash (arrangements, pages,
   members' own versions) and which sets and shows are affected.
3. Choose **Move to trash**.

Nothing is gone for good: see [Trash and undo](12-trash-undo-export.md). A song whose pages have
unfinished drafts cannot be deleted until you finish or discard them.

## Import band data from a folder

Use this if you have band data from another Centerstage computer, saved as a folder.

1. Choose **Import band data…**.
2. Pick the folder in the dialog. Nothing is written yet.
3. A preview compares the folder with your library. Items are marked **New**, **Changed**,
   **Up to date** or **Only on this computer**.
4. For new items tick what to import. For changed items choose **Keep mine** (the default),
   **Take the folder's version**, or for songs **Keep both**.
5. Choose **Import selected**.

**What you should see:** a summary such as "Added: 3", "Kept your version: 2". An import never
deletes anything. If the folder changed after the preview, nothing is imported and you can choose
**Check the folder again**.

Normally you do not need this: a shared band arrives with
[Join a band…](09-sharing-inviting-joining.md#join-a-band).

## Troubleshooting

| Problem | What to do |
| --- | --- |
| "Please check the marked fields. Nothing was saved." | Correct the fields with a red hint (for example duration `3:45`, tempo between 20 and 400). |
| A song cannot be deleted | Read the reason in the dialog: default arrangement, or unsaved page drafts. |
| The import says nothing to import | Your library already has everything in that folder. |
