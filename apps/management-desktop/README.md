# Management desktop app (`@cs/management-desktop`, crate `cs-desktop`)

Windows/macOS/Linux app to manage a band's songs, pages, sets and shows. Step M3.1 (backlog 3.1):
the Tauri 2 shell with narrow commands, CSP and capabilities, plus a first library screen
(band switcher, overview counts, song list with search, import of a band data folder).

Owner: frontend engineer (UI, shell); Rust engineer (application layer `crates/cs-app`,
re-exported here as `cs_desktop::library` and `cs_desktop::assets`).

- `src/` – React UI (Vite, TypeScript, i18n en/de/fr/it/es, ADR-0016)
- `src-tauri/` – Rust crate `cs-desktop` (Tauri 2.13.0, member of the root Cargo workspace)
- [SECURITY.md](SECURITY.md) – security baseline, CSP, capability, every IPC command
- [NOTES.md](NOTES.md) – decisions, open points, progress notes

## Run and build

From the repository root (Tauri CLI from npm, no global install):

```sh
npm ci
npm run tauri -w @cs/management-desktop -- dev                # dev server :1420 + debug app
npm run tauri -w @cs/management-desktop -- build --debug      # debug app with embedded UI
npm run tauri -w @cs/management-desktop -- build              # release app (target/release/cs-desktop[.exe])
npm run build -w @cs/management-desktop                       # UI only → dist/web/
cargo build -p cs-desktop                                     # debug binary; loads the UI from the dev server
cargo test -p cs-desktop                                      # Rust tests (library, IPC/ACL, config)
```

- `tauri build` builds the UI first (`beforeBuildCommand`) and embeds `dist/web/`. Bundling
  (installers) is off (`bundle.active: false`, M7).
- A plain `cargo build -p cs-desktop` is a development build (`cfg(dev)`): it shows the UI from
  `http://localhost:1420` (start `npm run dev -w @cs/management-desktop` first).
  **`cargo build --release -p cs-desktop` is refused on purpose** (compile error): a release
  binary must embed the UI – use `tauri build`.
- The gate (`node scripts/check.mjs`) lints and tests the crate with the rest of the workspace;
  it does not bundle.
- The UI build (`npm run build`, also `tauri build`'s `beforeBuildCommand`) runs `tsc -b` first:
  the workspace packages it imports (`@cs/stage-view`, `@cs/renderer`, …) export their `dist/`,
  which a fresh checkout does not have yet (M3.8a).

### Release smoke test (M3.8a)

`scripts/smoke-release.mjs` builds the **release** app and starts it twice in its release-safe
smoke mode (`cs-desktop --smoke-test <dir>`, see SECURITY.md): run 1 imports a copy of the
synthetic fixture `tests/fixtures/repos/small`, opens the main window, waits until the UI has
loaded and asked for its data (`list_bands`, `library_summary`, `list_songs`) and quits through
the normal exit path; run 2 starts again on the same data dir without the fixture and expects
the same band and counts. Each run writes `smoke-result.json` (versions, window/page/library
steps, counts, the commands the UI called, timings); the script checks it, also that the binary
contains no `CS_DESKTOP_` string (debug hooks compiled out), and writes a summary to
`target/smoke-release-<platform>.json`. The app window shows for about two seconds per run;
nothing is captured from the screen. Not part of the gate.

```sh
# Windows (Git Bash or PowerShell), repository root, D:\ with an uppercase drive letter
node apps/management-desktop/scripts/smoke-release.mjs            # build + both runs
node apps/management-desktop/scripts/smoke-release.mjs --bundle   # also nsis + msi (unsigned)
# macOS (a logged-in GUI session is needed for the window; works over ssh then)
export PATH=$HOME/.cargo/bin:/opt/homebrew/bin:$PATH
node apps/management-desktop/scripts/smoke-release.mjs --bundle   # app + dmg (unsigned); run 2 uses the .app
# Linux without a desktop session: virtual X server and a D-Bus session bus (without the bus
# GTK waits about 25 s for D-Bus before the app starts; the run still passes)
. ~/.cargo/env
dbus-run-session -- xvfb-run -a -s "-screen 0 1920x1080x24" \
  node apps/management-desktop/scripts/smoke-release.mjs --bundles deb
#   options: --skip-build (use target/release as it is), --bundles a,b, --keep (keep the temp
#   folder), --timeout SECONDS (per run, default 150)
```

- `--bundle` turns bundling on for that build only (`--config` with `bundle.active: true`; the
  checked-in config keeps it off until M7). No signing or notarisation. On Windows the Tauri
  CLI downloads NSIS, `nsis_tauri_utils` and WiX into `%LOCALAPPDATA%\tauri` on first use.
- A build host needs `npm ci` first; the script runs nothing else (no `cargo` step of its own).
- The smoke mode can also be run by hand: `target/release/cs-desktop --smoke-test <absolute
  folder>` (exit code 0 = passed; the result in `<folder>/smoke-result.json`).

Platform notes:

- **Windows:** WebView2 runtime (part of Windows 11). Tested 2026-12-05; release build, `nsis` +
  `msi` bundles (unsigned) and the release smoke test 2026-12-11 (M3.8a).
- **Linux:** needs the WebKitGTK 4.1 dev packages (`libwebkit2gtk-4.1-dev`, brings GTK 3)
  and `libdbus-1-dev` (Tauri feature `dbus`), `build-essential`, `pkg-config`. Release build,
  `.deb` bundle and the release smoke test passed on Linux (Debian 13, under Xvfb) 2026-12-11
  (M3.8a); not clicked through on a Linux desktop yet.
- **macOS:** Xcode command line tools. Release build, `.app` + `.dmg` bundles (unsigned)
  and the release smoke test passed on macOS 27.2.1 (arm64) 2026-12-11 (M3.8a); not
  clicked through yet. No signing (M7).
- App identifier `de.centerstage.desktop` (owner decision 2026-12-05; it also names the data
  folder).

## Data location

The library lives on the device (ADR-0005, ADR-0014), in the OS app-data folder of the app
identifier, shown in the app under *Settings*:

| OS | Folder |
| --- | --- |
| Windows | `%APPDATA%\de.centerstage.desktop\` |
| Linux | `~/.local/share/de.centerstage.desktop/` |
| macOS | `~/Library/Application Support/de.centerstage.desktop/` |

Inside: `library.sqlite3` (cs-store, WAL; all bands, band-scoped),
`bands/<band_id>/assets/<sha256>` (PDFs, images) and `instance.lock` (single-instance guard, see
below). A library that cannot be opened is reported, never replaced.

### One app per computer user (single-instance guard)

Centerstage runs once per data folder. A second start shows a short message ("Centerstage is
already running", in the system language if it is one of the five UI languages, else in
English, because the second process does not know the language chosen in the first) and exits without opening the library; the open window is **not**
brought to the front (that would need a channel between the two processes). The guard is an OS
file lock on `instance.lock`, held while the app runs and released by the OS when it ends, also
after a crash; a leftover file never blocks the start. Details: SECURITY.md.

## Languages

English, German, French, Italian, Spanish (ADR-0016; French, Italian and Spanish are drafts that
need a native-speaker review before a release to band members). The UI follows the OS language if
it is one of the five, otherwise English; *Settings → Language* overrides it and is remembered on
this computer (webview `localStorage`, key `cs.desktop.locale`).

## Importing band data

*Import band data…* opens the native folder dialog (run by the Rust side); choose a band
repository folder (`cs-repo v1`, e.g. `tests/fixtures/repos/small`). Nothing is written yet: the
**import preview** (M3.2b) compares the folder with the library, grouped into band settings,
members, songs, sets and shows, each item marked *new*, *changed*, *up to date* or *only on this
computer*:

- new items: a checkbox (default: import); new items that a selected item needs come along
  automatically and say so;
- changed items: *Keep mine* (default), *Take the folder's version*, or for songs *Keep both*
  (the folder's version as a copy with " (imported)" in the title, localized); the localized
  change summary says what differs;
- up to date / only on this computer: listed, folded away; an import never deletes anything.

*Import selected* imports the choice and shows what happened (added, replaced, copied, kept,
automatic additions). The default choice is the old behaviour: add everything new, keep every
local version. If the folder or the library changed after the preview, the import is refused
(nothing written) and *Check the folder again* previews the same folder again, keeping the
choices where the items did not change. Damaged repositories, unresolved sync conflicts or
invalid data are refused already at the preview.

## Editing songs and arrangements (M3.2c)

Choose a song title in the library to edit it, or *New song*. Changes are saved with *Save
changes* (Enter in a field also saves). Every edit can be undone with *Undo* in the notice or
Ctrl+Z (Cmd+Z) when the cursor is not in a text field. Deleted songs and arrangements go to the
*Trash*, where they can be restored or deleted for good (asked separately). A song's default
arrangement and anything with unsaved page drafts cannot be deleted. Deleting a song or
arrangement used in sets removes it from those sets too (the dialog names the sets and shows;
Undo or a restore puts it back).
If a song changed elsewhere (e.g. an import) while you edited it, nothing is overwritten: load
the current version and apply your values again. Leaving the editor with unsaved changes asks
first.

## Bands (M3.3h)

Without a band the app opens on a welcome screen with two choices: *Create a band* and *Import
band data…*. Creating a band asks for its name, its language (the stage display's; default: the
app's language) and its key notation (default International); a name another band already has
is allowed (a hint says so). The new band is selected and its empty library explains the next
steps (*New song*, and *Import text…* in a song's pages). *Undo* (or Ctrl+Z) removes a new band
again while it is still empty; the app then shows another band or the welcome screen. Later,
*Create a band…* in the top bar adds more bands; *Settings → Band settings* has the band name
(Enter or leaving the field saves, Escape restores, with Undo). Sharing a band with its members
comes later (M4).

## Sets and shows (M3.4b)

*Sets & Shows* lists the band's shows (date, venue, number of sets, duration) and sets (songs,
duration, shows using them). A **set** is a list of songs: *Add songs…* searches the library and
adds a song with its arrangement (default: follow the song's default arrangement); *Change…*
picks another arrangement, a key and BPM for this set (in the key notation in effect, e.g. *H*
in German notation) and a note; *Up*/*Down* (or dragging with the mouse) change the order;
*Remove* takes a song out. A **show** has a name, date, venue and notes and a list of sets, each
with an optional label for the stage (e.g. *Encore*); a set can be in several shows. Durations
add up the known song lengths and name the songs without one – nothing is estimated. Marks show
songs whose pages do not fit the stage or have a local draft. *Check for stage* checks a show
exactly as the stage display will load it and lists the pages that block it (with a link to the
page editor) and notes that do not block. Every change can be undone; deleted sets and shows go
to the trash. Deleting a set used by shows removes it from them (the dialog names them).

## Sheets and PDFs (M3.5b)

*Add PDF pages…* in a page list adds pages that show a PDF sheet: choose one of the band's PDFs
or *Add a PDF file…* (a file dialog; PDFs up to 50 MB, not password-protected). A note reminds
you that a PDF becomes part of the band data (every member's devices get a copy) and that only
sheets the band may share belong there. Choose the PDF pages (from/to), how they fit the stage
(*Whole page visible* or *Page width*) and where they go; small stage previews show the pages
before anything is added. Each PDF page becomes one stage page; *Undo* removes them again.

*Replace PDF…* (on a PDF page, or *Settings → Band settings → Sheets/PDFs*) puts a new version
of a sheet into the band's pages: choose or add the new PDF, then which new page each old page
becomes (by default the same page number; *None* keeps it on the old PDF). The screen shows
every band page that uses the old PDF with a before/after preview, marks pages that stay on the
old PDF, lists members' own content that uses it (members decide about their own content; it is
not changed here) and pages with an unsaved draft (finish or discard them first). *Replace*
applies it as one step that can be undone. Nothing is deleted: the old PDF stays in the band
data. *Sheets/PDFs* in the settings lists the band's PDFs with their use and the PDFs nobody
uses (read-only).

After a replacement, *Members' notes on old PDFs* lists members' own content that still shows
the old PDF (member, song, arrangement, page, old PDF); the same list is in *Sheets/PDFs*.
*Move to new PDF…* moves **one** member's item: the new PDF is preselected (the one just used,
or one the band pages show now), the page mapping works as above, a before/after preview shows
each of the member's views and marks those that stay on the old PDF. Moving changes that
member's content, so do it by or with that member; there is no "move all". *Undo* takes a move
back.

## Voice names (M3.3g)

*Settings → Band settings → Voices* lists the band's voices with their colour. Each name can be
changed (names only; colours come with the band data): Enter or leaving the field saves, Escape
restores the saved name. A blank name is refused at the field. Like other band edits, the change
can be undone (*Undo* or Ctrl+Z); if the band changed elsewhere meanwhile, the settings reload
and the typed name stays in its field to be saved again. The lyrics editor's toolbar shows the
new names.

## Editing pages (M3.3c)

In the song editor, *Pages…* next to an arrangement opens its page list: every page with its
number, its first line, and whether it fits the stage (or has a draft that does not fit yet, or a
draft that is out of date). Create, duplicate, delete (the trash; refused while the page has a
draft) and reorder pages with *Move up* / *Move down* (keyboard: Tab to the button, Enter; the
focus stays on the moved page).

*Edit* opens the lyrics editor with the band's voice colours (the default palette if the band
has none), bold and chords (`@cs/editor`). The page is shown whole, scaled to the window; like
on stage, anything past the frame is cut off and a red edge marks where (with a note). In small
windows only the editor area scrolls; the toolbar, the save status and the actions stay in view.
Text is saved as a **draft on this computer** while you type (500 ms after the
last key, on leaving the editor and before any navigation); the status line says *Saving…*,
*Saved hh:mm* or *Not saved – retrying* (with *Retry now*). Nothing typed is thrown away: a
failed save keeps the text and retries.

The stage check runs on every save; its problems are listed below the editor and each one jumps
to its line. *Finish page* (also leaving the editor, going to the previous/next page, switching
band or importing) makes the draft the band's version – only if it fits. If it does not, a
dialog offers *Fix it now* (default), *Keep as draft* or *Discard my changes…* (confirmed). If
the page was changed elsewhere meanwhile (an import), the editor shows both versions and asks:
*Keep mine…* (confirmed; replaces the band's version) or *Discard mine…*. Ctrl+Z inside the
editor undoes typing; outside it undoes the band's last library step as before.

Imports list pages that do not fit the stage (preview and result); they are imported anyway and
marked in the page list.

## Canvas pages (M3.6c)

*Add canvas page* in a page list creates an empty canvas page and opens it. A canvas page holds
freely placed elements: text boxes (with voices, bold and chords like the lyrics editor), images
and PDF views. The toolbar adds them:

- *Text box*: a new box in the middle of the page, ready for typing (Escape ends typing).
- *Add image…*: a file dialog for a PNG or JPEG (up to 20 MB, 16,384 px per side, 50
  megapixels; not GIF, WebP, HEIC, BMP or SVG). The image becomes part of the band data (like a
  PDF) and is placed in the middle of the page at its natural size (one image pixel = one page
  pixel), scaled down only if it is larger than the page (M3.7a). Refused files say why; nothing
  is added.
- *Add PDF page…*: choose one of the band's PDFs (or *Add a PDF file…*) and a page; a stage
  preview shows the page before it is placed.

Elements are moved and resized with the mouse (snapping to the page and other elements; images
keep their aspect ratio) or the keyboard (arrow keys move, Alt+arrows resize, Shift for bigger
steps), and layered with *Bring to front* / *Send to back* and the steps between; *Duplicate*,
*Delete*, copy, cut and paste work on the selection. Ctrl+Z / Ctrl+Y inside the canvas undo and
redo canvas steps (not the band's library steps). PDF pages added with *Add PDF pages…* are canvas
pages too and are edited the same way.

Autosave, the save status, *Finish page*, the fit dialog and changes made elsewhere work as for
lyrics pages. The stage check also checks every element: elements past the edge of the stage,
too small, text that does not fit its box, a missing file, a file of the wrong type or a PDF page
the PDF does not have. Each problem names its element (*Text box 1: …*); choosing it selects the
element, and *Fix it now* in the fit dialog selects the first one. In small windows the canvas
toolbar is one row that scrolls sideways.

## ChordPro export (M3.7b)

*Export as ChordPro…* in a page list (and, since M3.7c, in each arrangement row of the song
editor, with the notice below the arrangements) writes the arrangement's pages to a ChordPro file
(`.cho`, UTF-8): a save dialog suggests *"<song title> - <arrangement>.cho"*. The file has the
song details (title, arrangement name as subtitle, artist, key, tempo, time, length) and every
page's lyrics with chords; pages are separated by `{new_page}`, so *Import text…* reads the file
back to the same pages. The notice names the written file and lists what the file does not
carry, page by page: voice colours and bold (a fully bold line becomes a ChordPro comment),
chords ChordPro cannot hold, images and PDF views of canvas pages (their text boxes are written as
plain lines), pages without text, and pages with unfinished changes on this computer (the band's
version is exported; finish the page first to export your changes). Exporting changes nothing in
the library, so there is nothing to undo. A folder of the app's own library is refused. Format
details: `crates/cs-app/README.md`, section "ChordPro export".

## Teleprompter (M3.7c)

The desktop shows a show of its own library in a **teleprompter window** – no stage, no network;
nothing is ever sent to a stage. *Start teleprompter* on a show (Sets & Shows → the show) opens
the show on its first page in the window; *Teleprompter* in the top bar opens the window on what
it showed last. The window uses the stage layout (the stage view's renderer) and the stage's
rules (ADR-0006): the first *Next* starts the show on page 1, there is no wrap past the first or
last page (a short hint says so), during a blackout a pedal step only turns the screen on again,
and pages do not move while paused.

- **Keys** (like the stage's foot switch): PageDown or → = next page, PageUp or ← = previous
  page; hold the key (≥ 0.6 s) for the next or previous song. One step runs at a time, one more
  waits, further presses are dropped. Buttons for the same steps, *Pause*/*Resume*, *Blackout*,
  *Fullscreen* (also F11; Escape leaves it) and *Close show…*.
- **Songs…** (M3.7d) lists the show's sets and songs, the current song marked and focused:
  choosing a song shows its first page, *Start this set* its set's first song (also from
  *ready*, which starts the show). During a blackout the list says to turn the screen on first.
  **End show…** (running or paused) asks first; the keys can never end a show. After the end a
  **"Show ended"** box covers the dimmed last page with *Close show…* (focused; M3.7e); the keys
  show "The show has ended". Rejected or stale clicks show a hint.
- **Banners** (M3.7d) are one line each with their buttons; *Details* opens the full text.
- **Position survives everything:** every step is saved before it is shown (cs-app, one SQLite
  transaction). Closing the window, quitting the app or a power cut keeps the show and the
  position; only *Close show…* (with a confirmation) ends it.
- **The library changes, the show does not jump:** at start, on focus and for every new version
  the window compares the open version with the library. A changed show offers *Load the new
  version* (the position is kept where possible); a show that cannot be loaded now or was
  deleted keeps the open version and says so. Missing or damaged files are listed (their pages
  show a placeholder).
- **Starting a show while one runs** asks first (same show: continue where it is or start
  again; another show: replace it). A stored session that cannot be restored shows the reason
  and the show list to open one again.
- The window has its **own capability** (see `SECURITY.md`): it can read the show list and run
  the teleprompter, nothing else. State changes from elsewhere reach it within 2 s (polling).

## Members and their own versions (M3.9b)

*Members* in the navigation lists the band's members (name, instruments, role, how many own
versions they have, how many without a page or unfinished). *Add member*, *Change*, and
**Left the band** – the normal way out: the member and all their content stay, marked "Left the
band" (*Back in the band* undoes it). *Delete…* is secondary: the dialog names how many own
versions go to the trash with the member and can be undone (it is refused while the member has
unfinished own versions on this computer). Until band accounts exist (M4), the desktop user
picks the member they edit for (ADR-0007, M3.9a amendment).

- **Edit for: Band / <member>** in the song editor and the page list: with a member chosen,
  *Pages…* opens the **member-mode page list** – per stage page a preview of what the member
  sees, in the band page's frame, and where it comes from (*Own version*, *Own version for the
  whole song*, *Band's page*; marks for fit, unfinished changes and "new page without own
  version").
- *Make my own version* copies the band page; *Edit my version* opens it in the normal lyrics or
  canvas editor with autosaved drafts, the stage check and the fit gate (*Finish page*), and the
  stale protection – the texts speak of the own version, not the band's. *Back to the band
  version…* moves the own version to the trash (Undo). *Own version for the whole song* starts
  from the first page.
- **PDF pages…** assigns PDF page(s) to stage pages from–to (every page the same PDF pages, or
  one each); *Show what changes* previews what is created or replaced, *Assign* applies it in one
  undo step.
- **Content without a page** (members screen and the member-mode list): own versions whose band
  page was deleted are never removed automatically; *Assign to a page…* (refused with the reason
  if it does not fit that page, nothing changes) or *Remove…* (trash, Undo).
- **Teleprompter as a member:** *as: Band / <member>* next to *Start teleprompter*; the window
  shows "View: <member>" and draws each page through the member's own versions (in the band
  page's frame). If the member is deleted or their versions cannot be restored, the show runs
  with the band's pages and the window says so; changes to their own versions offer *Load the new
  version*.

## Importing text (M3.3d)

*Import text…* in a page list opens a file dialog (text and ChordPro files: `.txt`, `.cho`,
`.chordpro`, `.chopro`, `.crd`, `.pro`, or any file up to 1 MB). The import screen shows the
proposed pages as small stage previews, each marked *Fits the stage* or *Doesn't fit the stage*
with its problems. Between pages, each page break can move one text line earlier or later, be
removed, or snap to the start of a block when it splits one; *Add break* splits a page before a
chosen line. Every change is checked again with the stage check. The screen also shows how the
file was read (format, with *Read the file as* to override it, and the character encoding),
everything that was not imported (ChordPro directives, comments, …) with its line, and song
details found in the file, each with *Apply* (copies the value into the song; can be undone;
a subtitle is only shown). Choose where the new pages go (after the last page, before the first,
or after page *n*) and *Import*: pages that fit go to the library, the others become drafts on
this computer, listed below the pages to be fixed in the editor. *Undo* in the notice (or Ctrl+Z)
removes the imported library pages; drafts stay. Nothing is saved before *Import*; leaving after moving page breaks asks first. Keys in the
song details are shown and applied in the key notation in effect.

### Debug-only import and data folder (compiled out of release builds)

```sh
# Git Bash on Windows; any shell elsewhere
CS_DESKTOP_DATA_DIR=/tmp/cs-desktop-data \
CS_DESKTOP_DEBUG_IMPORT=tests/fixtures/repos/small \
  target/debug/cs-desktop
```

- `CS_DESKTOP_DATA_DIR`: use this folder instead of the app-data folder (keeps test data out of
  the real library).
- `CS_DESKTOP_DEBUG_IMPORT`: import this band repository at start; the result is printed to
  stderr.
- `CS_DESKTOP_DEBUG_PICK_FOLDER`: *Import band data…* previews this folder instead of opening
  the dialog (screenshots of the preview screen).
- `CS_DESKTOP_DEBUG_PICK_FILE`: *Import text…*, *Add a PDF file…* and *Add image…* (canvas
  pages) read the file named in this pointer file instead of opening the dialog (an empty
  pointer file = cancelled; read on every click).
- `CS_DESKTOP_DEBUG_SAVE_FILE`: *Export as ChordPro…* writes to the path named in this pointer
  file instead of opening the save dialog (an empty pointer file = cancelled; read on every
  click; M3.7b).
- `CS_DESKTOP_DEBUG_FAKE_HOST`: band sharing (M4.5b) uses an in-process test server
  (`https://band-host.example`, users `alex`, `sam`, `kim`) whose band libraries live below this
  folder – no network, no browser, no OS keyring. `mode.txt` in the folder scripts it (one
  `key=value` per line: `user=<login>` who signs in, `fail=offline|public`, `delay_ms=<n>`,
  `sign_in_ms=<n>`). Two app instances with different `CS_DESKTOP_DATA_DIR` and the same folder
  act as two computers of one band.

All six exist only in debug builds (`#[cfg(debug_assertions)]`).

### Screenshot

Screenshots of the debug app go to `visual/out/` (git-ignored). On Windows, WebView2 accepts
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<port>`; a Chrome DevTools Protocol
client can then call `Page.captureScreenshot` on the app page (captures only the app's webview,
nothing else on the screen).

**Import preview screenshots (`visual/shots.mjs`, dev-only, not part of the gate, Windows only):**

```sh
npm run tauri -w @cs/management-desktop -- build --debug   # debug app with the embedded UI
node apps/management-desktop/visual/shots.mjs all           # or: diverged | narrow | newband | nothing | editing | notation | pages | voices | textimport | create | sets | pdf | canvas | chordpro | teleprompter | members | sharing | join | sync-status
#   options: --port N (DevTools port, default 9333; one port per scenario from there), --out DIR
```

- Starts `target/debug/cs-desktop.exe` per scenario with the debug-only hooks
  (`CS_DESKTOP_DATA_DIR`, `CS_DESKTOP_DEBUG_IMPORT`, `CS_DESKTOP_DEBUG_PICK_FOLDER`,
  `CS_DESKTOP_DEBUG_PICK_FILE`, `CS_DESKTOP_DEBUG_SAVE_FILE`, `CS_DESKTOP_DEBUG_FAKE_HOST`) and drives it
  over WebView2 CDP; output `visual/out/m3.2b/*.png` (`editing`: `visual/out/m3.2c/`,
  `notation`: `visual/out/m3.2e/`, `pages`: `visual/out/m3.3c/`, `voices`: `visual/out/m3.3g/`,
  `textimport`: `visual/out/m3.3d/`, `create`: `visual/out/m3.3h/`, `sets`: `visual/out/m3.4b/`,
  `pdf`: `visual/out/m3.5b/`, `canvas`: `visual/out/m3.6c/`, `chordpro`: `visual/out/m3.7b/`,
  `teleprompter`: `visual/out/m3.7c/`, `members`: `visual/out/m3.9b/`, `sharing`, `join`,
  `sync-status`: `visual/out/m4.5b/`),
  work files (data dirs, scenario
  folders) in `<OS temp dir>/cs-desktop-shots/`, recreated on every run. Webview captures only.
- Synthetic data only: the scenarios use `tests/fixtures/repos` (`diverged`/`narrow`: local
  library and band folder built by the script from copies of `small` with songs, sets and shows
  removed or edited; `newband`: `two-bands/band-a` into an empty library; `nothing`: `small`
  twice; `pages`: `small`, and a copy of it whose first "Vindoro" page was changed and made too
  wide; `textimport`: `small` and text files written by the script – a ChordPro file, a plain
  text chord sheet, a Windows-1252 file, a verse taller than a page and a binary file, all
  synthetic; `canvas`: `small`, a 480×320 PNG drawn by the script and a text file named `.png`;
  `chordpro`: `small`, exported files written to the scenario's work folder; `teleprompter`:
  `small`; `members`: `small`; `sharing`, `join`, `sync-status`: `small` and the test host).
- Checks while it runs (a failure exits with 1): no horizontal page scroll in any language and
  at 900×600, the stale path (folder edited after the preview → refused → *Check the folder
  again* keeps the choices → import), arrow keys inside a radio group; `pages`: autosave, fit
  dialog focus, kept draft and its marks, fix via the problem list, finish, keyboard reorder with
  focus following, Ctrl+Z inside the editor stays in the editor, the import's unfit list, the stale
  draft (both versions, discard), page counts and marks after each step; `canvas`: each
  element, move, resize, layer and undo step in the autosaved draft (IPC), image and PDF view
  drawn, Ctrl+Z in the canvas leaves the library undo alone, the element problem, *Fix it now*
  selecting the element, finish and its undo, the editor area at least 200 px high at 900×600,
  the new image at natural size (x 510, y 380, 480×320); `chordpro`: cancel writes nothing, the
  written file starts with `{title:` and has one `{new_page}` per page break, the notice names
  the file, a local draft and a canvas page's text box and PDF view show as warnings (the draft
  is not exported), a target in the data folder is refused without its path, the notice with
  warnings in every language at 900×600, the same export from the song editor's arrangement row;
  `teleprompter`: the main window may not step, close or go fullscreen; *Start teleprompter*
  opens the second window (CDP connects to it as a second target); its CSP blocks an inline
  script, `eval` and a remote `fetch`; keys (short and long presses) move as ADR-0006 says
  (first Next stays on page 1, boundary hint, next song), a click carries the revision, blackout
  and pause behave as on stage, F11 toggles fullscreen; starting the running show again asks and
  *Continue* keeps the position; the app is **killed** and started again on the same data dir
  (asset files removed meanwhile): *Teleprompter* shows the same position and revision with the
  asset warning; a renamed show is offered, not loaded, until *Load the new version* (position
  kept); the window in every language at 1500×1080 and 900×600 (no sideways scroll, all controls
  inside, stage area ≥ 200 px); *Close show…* asks, then the show list. M3.7d: the song list
  (current song marked and focused, Escape closes it without a step, GO TO by keyboard,
  START SET, every jump disabled during a blackout), the banner details toggle, at 900×600 in
  every language at most 100 px of banners and at least 330 px of stage (heights logged),
  *End show…* (cancel keeps it running, confirm ends it, a key afterwards changes nothing).
  M3.7e: the show controls end at the toolbar's right edge at 1500×1080 in every language; the
  "Show ended" box (focus on its *Close show…*, page dimmed) inside the stage area at 900×600 in
  every language; the show is closed from that box.
- A failing scenario leaves `FAILED.png` (what the webview showed) in its output folder.
- A plain `cargo build -p cs-desktop` binary loads the UI from the Vite dev server; the script
  detects that and asks for the `tauri build --debug` binary. On Linux/macOS it exits without
  doing anything (no CDP in WebKitGTK/WKWebView).
