// Screenshots of the desktop app's import preview (M3.2b), library editing (M3.2c) and page
// editing (M3.3c): a dev-only tool, NOT part of the gate.
//
// Starts the debug app (target/debug/cs-desktop.exe, UI embedded by `tauri build --debug`) with
// its debug-only hooks (CS_DESKTOP_DATA_DIR, CS_DESKTOP_DEBUG_IMPORT, CS_DESKTOP_DEBUG_PICK_FOLDER)
// and drives it over the WebView2 DevTools protocol. Captures only the app's webview
// (Page.captureScreenshot), never the desktop. Windows only (WebView2 is the only webview with
// CDP); elsewhere it says so and exits with 0.
//
// Data: synthetic fixtures only (tests/fixtures/repos). The "diverged" scenario is built by code
// from a copy of tests/fixtures/repos/small: the local library lacks a song, a set and the shows;
// the folder has edited songs and a set and lacks the spare set. Work files go to
// <os temp dir>/cs-desktop-shots/ and are recreated on every run.
//
// The "editing" scenario (M3.2c) starts with the `small` fixture imported and drives the song
// editor, arrangements, delete confirmations, undo (button and Ctrl+Z), the trash, the
// unsaved-changes guard and the stale-record path. "Changes elsewhere" are made through the app's
// own IPC from the DevTools session (window.__TAURI_INTERNALS__), the same commands the UI uses.
//
// The "notation" scenario (M3.2e, ADR-0018) starts with the `small` fixture imported, gives two
// songs the keys Bm and Bb (through the app's IPC) and shows the key column, the song editor and
// the settings while the personal choice follows the band (English, then German, then undone)
// and with an explicit personal choice; the settings in every UI language at 900×600.
//
// The "pages" scenario (M3.3c, ADR-0013) starts with the `small` fixture imported and drives the
// page list and the page editor of the song "Vindoro": a new page is typed (autosave), overflows,
// meets the fit dialog, is kept as a draft, fixed through the problem list and finished; pages are
// reordered by keyboard. Then a draft that does not fit meets an import of a folder (a copy of
// `small` whose first Vindoro page was changed elsewhere and no longer fits): the import preview
// and result list the unfit page, the draft goes stale, the editor shows both versions, and the
// draft is discarded. Every UI language, and fr/es at 900×600, without horizontal scroll.
//
// The "voices" scenario (M3.3g) starts with the `small` fixture imported and renames voices in
// Settings → band settings (German UI): Enter saves with the Undo notice, a blank name shows the
// field error and Escape restores it, a change elsewhere (stale) keeps the typed name, Ctrl+Z
// undoes, and the page editor's toolbar shows the new name; also at 900×600.
//
// The "textimport" scenario (M3.3d) starts with the `small` fixture imported and imports text
// files into the pages of "Vindoro" through "Import text…"; the file dialog is answered by the
// debug hook CS_DESKTOP_DEBUG_PICK_FILE (a pointer file naming the chosen file; empty =
// cancelled). The files are SYNTHETIC, written by this script: a ChordPro file with chords,
// sections, comments, metadata and directives that are not imported; a plain text chord sheet;
// a Windows-1252 file; a verse taller than a page plus a line too wide for the stage; a binary
// file. Breaks are moved (also by keyboard), snapped, added and removed, the format is
// overridden, metadata applied, the position chosen, pages imported and undone, a draft opened;
// every UI language at 900×600 without horizontal scroll.
//
// The "create" scenario (M3.3h) starts with an empty data dir: the welcome screen (every UI
// language at 900×600), create a band (blank name → field error; German notation), the empty
// band's library with the Undo notice, undo of the creation → welcome again, create again,
// "Create a band…" from the top bar (same-name hint, a second band selected), rename the band in
// Settings (Enter, Undo notice, the switcher follows; blank → field error, Escape restores), undo
// the rename. Synthetic band names only.
//
// The "sets" scenario (M3.4b) starts with the `pages` folder imported (`small` with Vindoro page
// 1 too wide) and German key notation as the personal choice: a new set with four songs through
// the searchable picker (one without a length: the total names it), keyboard reorder (focus
// follows), another arrangement and the key typed as "H" and BPM with a decimal comma for one
// entry, a second set, a show with date and venue, both sets added, a slot moved by keyboard
// and labelled, the stage check blocked by Vindoro's unfit page and its link to the page list,
// deleting a song used by the set (the dialog names sets and shows) and Undo bringing the entry
// back; the overview, show (with check) and set in every UI language at 900×600.
//
// The "pdf" scenario (M3.5b, ADR-0007) starts with the `small` fixture imported and adds PDF
// pages to "Vindoro" through "Add PDF pages…": the file dialog is answered by the debug hook
// CS_DESKTOP_DEBUG_PICK_FILE. The PDFs are SYNTHETIC, written by this script (a four-page and a
// two-page "sheet" with drawn text and staff lines; a text file named .pdf). Cancelled
// dialog, a refused file, a new PDF with stage-scale previews (pdf.js in the webview), range,
// fit and position, the pages in the list, Undo; then "Replace PDF…" on a PDF page of
// "Synthetic Song 7 (PDF)": the new version added, the default mapping (a page showing old
// pages 2–3 stays on the old PDF), members' own content listed as "members decide", an explicit
// mapping, apply. M3.5b part 2: the import adds two SYNTHETIC members' PDF views to Song 7, so
// after the replacement "Members' notes on old PDFs" lists them; Member Rao's item is moved (the
// suggested new PDF, before/after previews) with the Undo notice; Member Navuska's view has no
// counterpart (kept on the old PDF) until an explicit mapping; the move is undone; the list in
// Settings; the replacement is undone through IPC (`undo_edit`; the App's notice names the last
// action only). Settings → band → "Sheets/PDFs" with the unused PDFs (read-only); every UI
// language at 900×600 without horizontal scroll (replace, apply, members' list, move screen).
//
// The "canvas" scenario (M3.6c) starts with the `small` fixture imported and adds a canvas page
// to "Vindoro" ("Add canvas page"): a text box, an image through "Add image…" (the file dialog
// is answered by CS_DESKTOP_DEBUG_PICK_FILE; a SYNTHETIC 480×320 PNG drawn by this script, a text
// file named .png that is refused, a cancelled dialog; since M3.7a the image is placed at its
// natural size, centred: x 510, y 380, 480×320 on the 1500×1080 canvas), a PDF view of the
// fixture's chart-zun-1.pdf through "Add PDF page…" (page error, preview). The image is resized
// by its bottom handle and moved with real mouse drags (before the PDF view is added, which
// would cover it), sent to the back and the layer change undone with Ctrl+Z (the canvas
// editor's undo, not the library's); every step is checked in the autosaved draft over IPC. A
// text box too long for its box shows its element problem, "Finish page" opens the fit dialog,
// "Fix it now" selects the text box and Ctrl+Z makes the page fit; it is finished and the finish
// undone. The page (restored over IPC, with an unfit draft) in every UI language at 900×600
// without horizontal scroll: page list, editor (toolbar in one row, the editor area at least
// 200 px high with the longer "Add image…" / "Add PDF page…" labels), problem list, PDF view
// dialog.
//
// The "chordpro" scenario (M3.7b) starts with the `small` fixture imported and exports
// "Vindoro" (four lyrics pages) with "Export as ChordPro…": the save dialog is answered by the
// debug hook CS_DESKTOP_DEBUG_SAVE_FILE (a pointer file; empty = cancelled) with a file in the
// scenario's work folder. Cancelled; written (the file starts with `{title:` and has a
// `{new_page}` per page break, the notice names the file); after a local draft on page 2 and a
// canvas page with a text box and a PDF view (added over IPC), the export's warnings in the
// notice; a target inside the app's data folder refused; every UI language at 900×600 without
// horizontal scroll (the page list with the warnings notice).
//
// M3.7c adds the same export from the song editor's arrangement row to "chordpro".
//
// The "teleprompter" scenario (M3.7c) starts with the `small` fixture imported and runs the
// show "Show 1 Zarn" in the teleprompter window (a second WebView2 target, reached by
// `attachWindow`): started from the show builder, the window's CSP probed, paged by keys (short
// and long presses), clicks, blackout, pause, F11; the running show started again ("Continue");
// the app killed and started again on the same data dir (`relaunchApp`; the band's asset files
// removed meanwhile) and the position checked; the show renamed over IPC, the "changed" offer
// in every UI language at 1500×1080 and 900×600, the new version loaded, the show closed.
// M3.7d: the song list (GO TO by keyboard, START SET, disabled during a blackout), the banner
// details toggle, banner/stage heights at 900×600 checked in every language, END SHOW with
// its confirmation (a key afterwards changes nothing). M3.7e: the show controls right-aligned
// at 1500×1080, the "Show ended" overlay in every UI language at 900×600, closed from there.
//
// The "members" scenario (M3.9b) starts with the `small` fixture imported: the members screen
// (add a member, "Left the band", "Delete…" with what goes along and Undo, the delete dialog of
// a member with own versions); the song editor's "Edit for: Member Rao" → the member-mode page
// list (own version of page 3 from the fixture), "Make my own version" of page 1, edited in the
// page editor (draft, finish), "Back to the band version"; PDF pages 1–2 → stage pages 1–2 with
// the preview, assigned and undone in one step; an own version whose page is deleted (over IPC)
// in "Content without a page", assigned to page 1; the show in the teleprompter "as: Member
// Rao" (the window says whose view it shows); every UI language at 900×600 (members screen and
// member-mode list) without horizontal scroll.
//
// Usage: node apps/management-desktop/visual/shots.mjs <scenario|all> [--port N] [--out DIR]
//   scenarios: diverged, narrow, newband, nothing, editing, notation, pages, voices, textimport,
//   create, sets, pdf, canvas, chordpro, teleprompter, members, sharing, join, sync-status,
//   review, github
//   output: apps/management-desktop/visual/out/m3.2b/ (import), out/m3.2c/ (editing),
//   out/m3.2e/ (notation), out/m3.3c/ (pages), out/m3.3g/ (voices), out/m3.3d/ (textimport)
//   out/m3.3h/ (create), out/m3.4b/ (sets), out/m3.5b/ (pdf), out/m3.6c/ (canvas),
//   out/m3.7b/ (chordpro), out/m3.7c/ (teleprompter), out/m3.9b/ (members),
//   out/m4.5b/ (sharing, join, sync-status), out/m4.9b/ (github), or --out DIR
// Exit code 1 if a scenario fails. While a scenario emulates 900×600, the visible app window
// shows the UI in a 900×600 area at the top left (rest white); the runner clears the emulation
// (Emulation.clearDeviceMetricsOverride) when each scenario ends, also after a failure.
import { spawn } from "node:child_process";
import { Buffer } from "node:buffer";
import console from "node:console";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import process from "node:process";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const APP = path.resolve(HERE, "..");
const REPO = path.resolve(APP, "../..");
const FIXTURES = path.join(REPO, "tests", "fixtures", "repos");
const EXE = path.join(REPO, "target", "debug", "cs-desktop.exe");
// Outside the repository: the copied fixture JSON must not be seen by the workspace's prettier.
const WORK = path.join(os.tmpdir(), "cs-desktop-shots");
const SCENARIOS = [
  "diverged",
  "narrow",
  "newband",
  "nothing",
  "editing",
  "notation",
  "pages",
  "voices",
  "textimport",
  "create",
  "sets",
  "pdf",
  "canvas",
  "chordpro",
  "teleprompter",
  "members",
  "sharing",
  "join",
  "sync-status",
  "review",
  "github",
];
/** Output folder per scenario below visual/out/ (unless --out is given). */
const OUT_SUB = {
  editing: "m3.2c",
  notation: "m3.2e",
  pages: "m3.3c",
  voices: "m3.3g",
  textimport: "m3.3d",
  create: "m3.3h",
  sets: "m3.4b",
  pdf: "m3.5b",
  canvas: "m3.6c",
  chordpro: "m3.7b",
  teleprompter: "m3.7c",
  members: "m3.9b",
  sharing: "m4.5b",
  join: "m4.5b",
  "sync-status": "m4.5b",
  review: "m4.6",
  github: "m4.9b",
};

function usage(message) {
  if (message) console.error(message);
  console.error(
    `usage: node apps/management-desktop/visual/shots.mjs <${SCENARIOS.join("|")}|all> [--port N] [--out DIR]`,
  );
  process.exit(2);
}

function parseArgs(argv) {
  let scenario = null;
  let port = 9333;
  let out = null;
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--port") port = Number(argv[++i]);
    else if (a === "--out") out = path.resolve(argv[++i] ?? "");
    else if (scenario === null) scenario = a;
    else usage(`unexpected argument ${a}`);
  }
  if (scenario === null) usage();
  if (scenario !== "all" && !SCENARIOS.includes(scenario)) usage(`unknown scenario ${scenario}`);
  if (!Number.isInteger(port) || port < 1024 || port > 65000) usage("--port: 1024…65000");
  return { scenarios: scenario === "all" ? SCENARIOS : [scenario], port, out };
}

// ---------------------------------------------------------------------------------------------
// Synthetic scenario data

function readJson(p) {
  return JSON.parse(fs.readFileSync(p, "utf8"));
}

function writeJson(p, value) {
  fs.writeFileSync(p, JSON.stringify(value, null, 2) + "\n");
}

/** The file in `dir` whose name starts with the ID prefix `prefix`. */
function byPrefix(dir, prefix) {
  const name = fs.readdirSync(dir).find((n) => n.startsWith(prefix));
  if (name === undefined) throw new Error(`fixture changed: no ${prefix}* in ${dir}`);
  return path.join(dir, name);
}

/** Local library and band folder of the "diverged" scenario (copies of the `small` fixture). */
function buildDiverged(root) {
  const local = path.join(root, "local");
  const folder = path.join(root, "folder");
  for (const d of [local, folder]) {
    fs.rmSync(d, { recursive: true, force: true });
    fs.cpSync(path.join(FIXTURES, "small"), d, { recursive: true });
  }
  const rm = (p) => fs.rmSync(p, { recursive: true, force: true });
  // Local: without song "Velosa Dral" (and its arrangements and pages), set "Set 2" and the
  // shows (they use that set) – the folder brings them as new items.
  rm(byPrefix(path.join(local, "songs"), "15bc8b57"));
  for (const arrangement of ["82b2bb9d", "ccc77462"]) {
    rm(byPrefix(path.join(local, "arrangements"), arrangement));
    const pages = fs.readdirSync(path.join(local, "pages")).find((n) => n.startsWith(arrangement));
    if (pages !== undefined) rm(path.join(local, "pages", pages));
  }
  rm(byPrefix(path.join(local, "sets"), "92528061"));
  for (const f of fs.readdirSync(path.join(local, "shows"))) rm(path.join(local, "shows", f));
  // Folder: two songs and a set edited (changed items), the spare set gone (local only).
  const song1 = byPrefix(path.join(folder, "songs"), "56d237d6");
  writeJson(song1, {
    ...readJson(song1),
    bpm: 132,
    title: "Synthetic Song 1 (many pages, new mix)",
  });
  const song2 = byPrefix(path.join(folder, "songs"), "ffe03c3d");
  writeJson(song2, { ...readJson(song2), artist: "Synthetic Guest Artist" });
  const set1 = byPrefix(path.join(folder, "sets"), "d0616b7f");
  const s = readJson(set1);
  writeJson(set1, { ...s, name: "Set 1 Ovaskerin (summer)", entries: [...s.entries].reverse() });
  rm(byPrefix(path.join(folder, "sets"), "838106bd"));
  return { local, folder };
}

/** Arrangement "Standard" of the song "Vindoro" in `small` and its first page. */
const VINDORO_ARRANGEMENT = "6f0277b1";
const VINDORO_PAGE_1 = "087c9bed";
/** A synthetic line far wider than the stage (1497 px at 42 px Arimo). */
const TOO_WIDE = "Synthetic overflow line that runs far past the right edge of the stage ".repeat(
  2,
);

/** Band folder of the "pages" scenario: `small` with Vindoro page 1 changed (and too wide). */
function buildPagesFolder(root) {
  const folder = path.join(root, "folder");
  fs.rmSync(folder, { recursive: true, force: true });
  fs.cpSync(path.join(FIXTURES, "small"), folder, { recursive: true });
  const dir = byPrefix(path.join(folder, "pages"), VINDORO_ARRANGEMENT);
  const file = byPrefix(dir, VINDORO_PAGE_1);
  const page = readJson(file);
  const line = { chords: [], spans: [{ bold: false, text: TOO_WIDE.trim(), voice: null }] };
  const [first, ...rest] = page.document.blocks;
  writeJson(file, {
    ...page,
    document: { ...page.document, blocks: [{ ...first, lines: [line, ...first.lines] }, ...rest] },
  });
  return folder;
}

/** Windows-1252 bytes of `text` (only the characters used below). */
function cp1252(text) {
  const extra = { "–": 0x96, "’": 0x92, "€": 0x80 };
  return Buffer.from(
    [...text].map((ch) => {
      if (ch in extra) return extra[ch];
      const code = ch.codePointAt(0);
      if (code > 0xff) throw new Error(`not in the test's Windows-1252 table: ${ch}`);
      return code;
    }),
  );
}

/** The synthetic files of the "textimport" scenario (no real songs) and the pointer file. */
function buildTextFiles(root) {
  const dir = path.join(root, "files");
  fs.mkdirSync(dir, { recursive: true });
  const cho = [
    "{title: Synthetic Harbour}",
    "{artist: The Synthetics}",
    "{subtitle: A synthetic test song}",
    "{key: G}",
    "{tempo: 96}",
    "{time: 3/4}",
    "{capo: 2}",
    "# A comment in the file",
    "{c: Intro 2x}",
    "{start_of_verse: Verse 1}",
    "[G]Synthetic morning [D]over the bay",
    "[Em]Gulls of [C]paper drift away",
    "[G]Every line is [D]made up here",
    "[C]Nothing [D]real is [G]near",
    "{end_of_verse}",
    "",
    "{soc}",
    "[C]Sing a [G]synthetic line",
    "[D]Every [Em]word is mine",
    "[C]Sing it [G]once and [D]sing it [G]twice",
    "{eoc}",
    "",
    "{start_of_verse: Verse 2}",
    "[G]Second verse of [D]test text",
    "[Em]Written for the [C]screen",
    "[G]Lines that never [D]were a song",
    "[C]Only [D]in be[G]tween",
    "{end_of_verse}",
    "{chorus}",
    "{x_synthetic_extension: ignored}",
    "{new_page}",
    "{c: Outro, slow}",
    "[G]Last synthetic [D]line [G]",
    "",
  ].join("\n");
  fs.writeFileSync(path.join(dir, "synthetic-harbour.cho"), cho);
  const sheet = [
    "Synthetic Chord Sheet",
    "",
    "G        D          Em",
    "Walking down a synthetic road",
    "C            G          D",
    "Nothing on this page is real",
    "",
    "Am       C",
    "Plain text and chords above",
    "",
  ].join("\r\n");
  fs.writeFileSync(path.join(dir, "chord-sheet.txt"), sheet);
  fs.writeFileSync(
    path.join(dir, "western-1252.txt"),
    cp1252(
      "Synthetic Café – naïve façade\r\nÜber Straße und Brücke\r\nPrice: 5 € – that’s all\r\n",
    ),
  );
  const tall = [
    ...Array.from({ length: 30 }, (_, i) => `Synthetic tall verse line ${i + 1}`),
    // A form feed requests a page break: the too-wide line gets a page of its own.
    "",
    "A line far too wide for the stage: " + "synthetic words ".repeat(14),
    "",
  ].join("\n");
  fs.writeFileSync(path.join(dir, "tall-verse.txt"), tall);
  fs.writeFileSync(path.join(dir, "not-text.bin"), Buffer.from([0, 1, 2, 0, 0, 255, 0, 7]));
  const pointer = path.join(dir, "pick.txt");
  fs.writeFileSync(pointer, "");
  return { dir, pointer };
}

/** PDF string literal: backslash and parentheses escaped. */
const pdfString = (s) => `(${s.replace(/[\\()]/g, (c) => `\\${c}`)})`;

/**
 * A SYNTHETIC PDF (no real sheet music): `pages` A4 pages, each with a title, its page number,
 * five-line staves and a few made-up words, drawn with the standard font Helvetica (pdf.js draws
 * it with the bundled Arimo). Plain objects with an xref table: what cs-app's check reads.
 */
function syntheticPdf(title, pages) {
  const objects = [];
  const add = (body) => {
    objects.push(body);
    return objects.length;
  };
  const catalog = add("");
  const tree = add("");
  const font = add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
  const kids = [];
  for (let n = 1; n <= pages; n++) {
    const ops = ["0.1 0.1 0.1 RG 1.2 w"];
    for (let staff = 0; staff < 6; staff++) {
      const top = 640 - staff * 100;
      for (let l = 0; l < 5; l++) ops.push(`50 ${top - l * 8} m 545 ${top - l * 8} l S`);
      ops.push(`50 ${top} m 50 ${top - 32} l S 545 ${top} m 545 ${top - 32} l S`);
    }
    ops.push(
      `BT /F1 34 Tf 50 770 Td ${pdfString(title)} Tj ET`,
      `BT /F1 22 Tf 50 730 Td ${pdfString(`Synthetic page ${n} of ${pages}`)} Tj ET`,
      `BT /F1 16 Tf 50 60 Td ${pdfString("Made-up test sheet, not music")} Tj ET`,
    );
    const stream = ops.join("\n");
    const content = add(`<< /Length ${Buffer.byteLength(stream)} >>\nstream\n${stream}\nendstream`);
    kids.push(
      add(
        `<< /Type /Page /Parent ${tree} 0 R /MediaBox [0 0 595 842] ` +
          `/Resources << /Font << /F1 ${font} 0 R >> >> /Contents ${content} 0 R >>`,
      ),
    );
  }
  objects[catalog - 1] = `<< /Type /Catalog /Pages ${tree} 0 R >>`;
  objects[tree - 1] =
    `<< /Type /Pages /Kids [${kids.map((k) => `${k} 0 R`).join(" ")}] /Count ${pages} >>`;
  let out = "%PDF-1.4\n";
  const offsets = [];
  objects.forEach((body, i) => {
    offsets.push(Buffer.byteLength(out));
    out += `${i + 1} 0 obj\n${body}\nendobj\n`;
  });
  const xref = Buffer.byteLength(out);
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (const o of offsets) out += `${String(o).padStart(10, "0")} 00000 n \n`;
  out += `trailer\n<< /Size ${objects.length + 1} /Root ${catalog} 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(out, "latin1");
}

/**
 * Band folder of the "pdf" scenario: `small` plus two SYNTHETIC personal PDF views of two
 * members on "Synthetic Song 7 (PDF)" (old PDF pages 1 and 4 of `chart-zun-1.pdf`), so a band
 * replacement leaves members' notes on the old PDF (M3.5b part 2). Test data only.
 */
function buildPdfFolder(root) {
  const folder = path.join(root, "pdf-folder");
  fs.rmSync(folder, { recursive: true, force: true });
  fs.cpSync(path.join(FIXTURES, "small"), folder, { recursive: true });
  const band = readJson(path.join(folder, "band.json")).id;
  for (const [member, id, page] of [
    ["c0695288-6e44-7239-b484-a7b5f8407f0e", "019b0000-0000-7000-8000-00000000a001", 1],
    ["a696eb77-2220-7c5d-93f3-81796f610738", "019b0000-0000-7000-8000-00000000b002", 4],
  ]) {
    const dir = path.join(folder, "personal-content", member);
    fs.mkdirSync(dir, { recursive: true });
    writeJson(path.join(dir, `${id}.json`), {
      arrangement_id: "5f5e7137-0e7e-7269-9f0e-fad242212ce8",
      band_id: band,
      body: {
        content: {
          asset: "adbd9626bfcd52f7b4edce7ea264435d117d52611a482cd5007baf72f559d989",
          fit: "page",
          pdf_pages: [page],
          rotation: 0,
          zoom_percent: 100,
        },
        type: "pdf_view",
      },
      id,
      member_id: member,
      schema: "personal-content/1",
      scope: { page_id: "e4a1aab1-d216-7241-9693-e006f06672fa", type: "page" },
    });
  }
  return folder;
}

/** The synthetic PDFs of the "pdf" scenario and the pointer file. */
function buildPdfFiles(root) {
  const dir = path.join(root, "files");
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "synthetic-sheet-v1.pdf"), syntheticPdf("Synthetic Sheet", 4));
  fs.writeFileSync(
    path.join(dir, "synthetic-chart-v2.pdf"),
    syntheticPdf("Synthetic Chart (new version)", 2),
  );
  fs.writeFileSync(path.join(dir, "not-really.pdf"), "Just synthetic text, not a PDF\n");
  const pointer = path.join(dir, "pick.txt");
  fs.writeFileSync(pointer, "");
  return { dir, pointer };
}

/**
 * A SYNTHETIC PNG (no real picture): `w`×`h` RGB pixels, a colour gradient with a light disc and
 * diagonal stripes, so position, size and scaling are visible in screenshots. Written with zlib
 * (deflate + CRC-32) only.
 */
function syntheticPng(w, h) {
  const raw = Buffer.alloc((w * 3 + 1) * h);
  for (let y = 0; y < h; y++) {
    const row = y * (w * 3 + 1);
    raw[row] = 0; // filter: none
    for (let x = 0; x < w; x++) {
      const inDisc = (x - w * 0.62) ** 2 + (y - h * 0.45) ** 2 < (h * 0.28) ** 2;
      const stripe = Math.floor((x + y) / 24) % 2 === 0;
      const o = row + 1 + x * 3;
      raw[o] = inDisc ? 250 : Math.round(40 + (180 * x) / w);
      raw[o + 1] = inDisc ? 220 : stripe ? 90 : 60;
      raw[o + 2] = inDisc ? 120 : Math.round(200 - (150 * y) / h);
    }
  }
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(zlib.crc32(body) >>> 0);
    return Buffer.concat([len, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // colour type: RGB
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", zlib.deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/** The synthetic files of the "canvas" scenario (a PNG and a text file named .png), pointer file. */
function buildCanvasFiles(root) {
  const dir = path.join(root, "files");
  fs.mkdirSync(dir, { recursive: true });
  fs.writeFileSync(path.join(dir, "synthetic-picture.png"), syntheticPng(480, 320));
  fs.writeFileSync(path.join(dir, "not-an-image.png"), "Just synthetic text, not an image\n");
  const pointer = path.join(dir, "pick.txt");
  fs.writeFileSync(pointer, "");
  return { dir, pointer };
}

function scenarioData(name, root) {
  switch (name) {
    case "diverged":
    case "narrow": {
      const { local, folder } = buildDiverged(path.join(root, "repos"));
      return { importAtStart: local, pick: folder };
    }
    case "newband":
      return { importAtStart: null, pick: path.join(FIXTURES, "two-bands", "band-a") };
    case "nothing":
      return { importAtStart: path.join(FIXTURES, "small"), pick: path.join(FIXTURES, "small") };
    case "editing":
    case "notation":
    case "voices":
      return { importAtStart: path.join(FIXTURES, "small"), pick: null };
    case "create":
      return { importAtStart: null, pick: null };
    case "sets":
      // `small` with Vindoro page 1 too wide: the show check has an unfit library page.
      return { importAtStart: buildPagesFolder(path.join(root, "repos")), pick: null };
    case "textimport":
      return {
        importAtStart: path.join(FIXTURES, "small"),
        pick: null,
        pickFile: buildTextFiles(root).pointer,
      };
    case "pdf":
      return {
        importAtStart: buildPdfFolder(path.join(root, "repos")),
        pick: null,
        pickFile: buildPdfFiles(root).pointer,
      };
    case "canvas":
      return {
        importAtStart: path.join(FIXTURES, "small"),
        pick: null,
        pickFile: buildCanvasFiles(root).pointer,
      };
    case "chordpro": {
      // The save dialog is answered by the path written in this pointer file (empty = cancelled).
      const dir = path.join(root, "export");
      fs.mkdirSync(dir, { recursive: true });
      const saveFile = path.join(root, "save.txt");
      fs.writeFileSync(saveFile, "");
      return { importAtStart: path.join(FIXTURES, "small"), pick: null, saveFile };
    }
    case "teleprompter":
    case "members":
      return { importAtStart: path.join(FIXTURES, "small"), pick: null };
    case "sharing":
    case "join":
    case "sync-status":
    case "review":
    case "github": {
      // The debug-only test host (M4.5b): bare repositories below `fakehost/`, scripted by
      // `fakehost/mode.txt` (user=…, fail=offline|public, delay_ms=…, sign_in_ms=…).
      const fakeHost = path.join(root, "fakehost");
      fs.mkdirSync(fakeHost, { recursive: true });
      fs.writeFileSync(path.join(fakeHost, "mode.txt"), "user=alex\nsign_in_ms=2500\n");
      return { importAtStart: path.join(FIXTURES, "small"), pick: null, fakeHost };
    }
    case "pages":
      return {
        importAtStart: path.join(FIXTURES, "small"),
        pick: buildPagesFolder(path.join(root, "repos")),
      };
    default:
      throw new Error(`unknown scenario ${name}`);
  }
}

// ---------------------------------------------------------------------------------------------
// App + CDP

/** The binary is not the debug build with the embedded UI: no scenario can work. */
class WrongBuild extends Error {}

async function startApp(name, port) {
  const root = path.join(WORK, name);
  fs.rmSync(root, { recursive: true, force: true });
  fs.mkdirSync(root, { recursive: true });
  const data = scenarioData(name, root);
  const child = spawnApp(root, port, data);
  const ws = await connectPage(child, port, (url) => !url.includes("/teleprompter.html"));
  return { child, ws, root, port, extra: [] };
}

/** Starts the debug app on `root`'s data dir with the debug hooks of `data`. */
function spawnApp(root, port, data) {
  const env = {
    ...process.env,
    CS_DESKTOP_DATA_DIR: path.join(root, data.dataDir ?? "data"),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
    WEBVIEW2_USER_DATA_FOLDER: path.join(root, "webview"),
  };
  delete env.CS_DESKTOP_DEBUG_IMPORT;
  delete env.CS_DESKTOP_DEBUG_PICK_FOLDER;
  delete env.CS_DESKTOP_DEBUG_PICK_FILE;
  delete env.CS_DESKTOP_DEBUG_SAVE_FILE;
  delete env.CS_DESKTOP_DEBUG_FAKE_HOST;
  if (data.importAtStart) env.CS_DESKTOP_DEBUG_IMPORT = data.importAtStart;
  if (data.pick) env.CS_DESKTOP_DEBUG_PICK_FOLDER = data.pick;
  if (data.pickFile) env.CS_DESKTOP_DEBUG_PICK_FILE = data.pickFile;
  if (data.saveFile) env.CS_DESKTOP_DEBUG_SAVE_FILE = data.saveFile;
  if (data.fakeHost) env.CS_DESKTOP_DEBUG_FAKE_HOST = data.fakeHost;
  return spawn(EXE, [], { env, stdio: ["ignore", "inherit", "inherit"] });
}

/**
 * Connects to the app page whose URL `accept`s (the main window, or the teleprompter window
 * once it is open). Waits until the page has its real URL.
 */
async function connectPage(child, port, accept) {
  let target;
  let lastUrl = null;
  for (let i = 0; i < 100 && target === undefined; i++) {
    await sleep(300);
    if (child.exitCode !== null) throw new Error(`the app exited (code ${child.exitCode})`);
    try {
      const list = await (await globalThis.fetch(`http://127.0.0.1:${port}/json`)).json();
      const page = list.find((t) => t.type === "page" && accept(t.url));
      // The page starts as about:blank while the webview loads; wait for its real URL (a dev
      // build without the Vite server stays blank).
      lastUrl = page?.url ?? lastUrl;
      if (page !== undefined && page.url !== "about:blank") target = page;
    } catch {
      // Not listening yet.
    }
  }
  if (target === undefined) {
    child.kill();
    if (lastUrl === "about:blank") target = { url: lastUrl };
    else throw new Error(`no WebView2 DevTools target on port ${port}`);
  }
  // The embedded UI is served from the app origin; anything else (the Vite dev server of a
  // plain `cargo build`, an error page) means the wrong binary.
  if (!target.url.startsWith("http://tauri.localhost/")) {
    if (child.exitCode === null) child.kill();
    throw new WrongBuild(
      `the app shows ${target.url} instead of its embedded UI (a plain \`cargo build\` loads ` +
        "the Vite dev server). Build the debug app with the embedded UI: " +
        "npm run tauri -w @cs/management-desktop -- build --debug",
    );
  }
  const ws = new globalThis.WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve);
    ws.addEventListener("error", reject);
  });
  return ws;
}

/**
 * Connects to a second window of the running app (e.g. the teleprompter window, M3.7c); the
 * runner closes the connection when the scenario ends.
 */
async function attachWindow(app, pathPart, outDir) {
  const ws = await connectPage(app.child, app.port, (url) => url.includes(pathPart));
  app.extra.push(ws);
  return cdp(ws, outDir);
}

/**
 * Ends the app like a power cut (the process is killed, nothing is shut down) and starts it
 * again on the same webview profile, without any import hook (M3.7c restart); `data`: other
 * hooks (M4.5b: another data dir, the test host).
 * Returns the main window's connection; `app` follows the new process.
 */
async function relaunchApp(app, outDir, data = {}) {
  for (const ws of [app.ws, ...app.extra]) ws.close();
  app.extra = [];
  const exited = new Promise((resolve) => app.child.once("exit", resolve));
  app.child.kill();
  await Promise.race([exited, sleep(5000)]);
  await sleep(1000);
  // Another DevTools port: the killed webview may hold the old one for a moment.
  app.port += 50;
  app.child = spawnApp(app.root, app.port, data);
  app.ws = await connectPage(app.child, app.port, (url) => !url.includes("/teleprompter.html"));
  const c = cdp(app.ws, outDir);
  await c.waitFor(`document.querySelector(".topbar") !== null`, "the UI after the restart");
  await sleep(600);
  return c;
}

function cdp(ws, outDir) {
  let id = 0;
  const pending = new Map();
  /** CDP events seen so far (method → params[]), e.g. `Target.attachedToTarget`. */
  const events = new Map();
  ws.addEventListener("message", (e) => {
    const m = JSON.parse(e.data);
    if (m.id !== undefined && pending.has(m.id)) {
      pending.get(m.id)(m);
      pending.delete(m.id);
    } else if (m.method !== undefined) {
      events.set(m.method, [...(events.get(m.method) ?? []), m.params]);
    }
  });
  /** `sessionId`: a target attached with `flatten: true` (e.g. a worker). */
  const send = (method, params = {}, sessionId = undefined) =>
    new Promise((resolve, reject) => {
      const n = ++id;
      pending.set(n, (m) =>
        m.error ? reject(new Error(JSON.stringify(m.error))) : resolve(m.result),
      );
      ws.send(JSON.stringify({ id: n, method, params, ...(sessionId ? { sessionId } : {}) }));
    });
  const evaluate = async (expression) => {
    const r = await send("Runtime.evaluate", {
      expression,
      awaitPromise: true,
      returnByValue: true,
    });
    if (r.exceptionDetails)
      throw new Error(r.exceptionDetails.exception?.description ?? "evaluate failed");
    return r.result.value;
  };
  const shot = async (name) => {
    await sleep(250);
    // The app's webview only – never a screen capture.
    const { data } = await send("Page.captureScreenshot", { format: "png" });
    fs.writeFileSync(path.join(outDir, `${name}.png`), Buffer.from(data, "base64"));
    console.log(`  ${name}.png`);
  };
  const waitFor = async (expression, what) => {
    for (let i = 0; i < 75; i++) {
      if (await evaluate(expression)) return;
      await sleep(200);
    }
    throw new Error(`timeout waiting for ${what}`);
  };
  const js = JSON.stringify;
  const clickText = (selector, text) =>
    evaluate(`(() => {
      const el = [...document.querySelectorAll(${js(selector)})].find((e) => e.textContent.trim() === ${js(text)});
      if (!el) throw new Error("not found: " + ${js(text)});
      el.click();
      return true;
    })()`);
  const clickInItem = (label, inputSelector) =>
    evaluate(`(() => {
      const li = [...document.querySelectorAll(".import-item")].find((e) => e.querySelector(".item-label")?.textContent === ${js(label)});
      if (!li) throw new Error("no item " + ${js(label)});
      li.querySelector(${js(inputSelector)}).click();
      return true;
    })()`);
  const scrollTo = (selector) =>
    evaluate(`document.querySelector(${js(selector)}).scrollIntoView({ block: "start" }); true`);
  const setLocale = async (locale) => {
    await evaluate(
      `localStorage.setItem("cs.desktop.locale", ${js(locale)}); location.reload(); true`,
    );
    await sleep(800);
    await waitFor(`document.querySelector(".topbar") !== null`, "the UI after reload");
  };
  /** Fails if the page scrolls horizontally. */
  const checkNoPageScroll = async (what) => {
    const scrolls = await evaluate(
      `document.documentElement.scrollWidth > document.documentElement.clientWidth`,
    );
    if (scrolls) throw new Error(`${what}: the page scrolls horizontally`);
  };
  const openPreview = async () => {
    await waitFor(
      `!document.querySelector(".topbar button.primary").disabled`,
      "the import button",
    );
    await evaluate(`document.querySelector(".topbar button.primary").click(); true`);
    await waitFor(`document.querySelector(".import-preview") !== null`, "the preview");
    await sleep(300);
  };
  const cancelPreview = async () => {
    await evaluate(`document.querySelector(".import-footer button:not(.primary)").click(); true`);
    await sleep(300);
  };
  const key = async (key, code, vk, modifiers = 0) => {
    // Enter needs its text to activate the focused control.
    const text = key === "Enter" ? { text: "\r" } : {};
    for (const type of ["keyDown", "keyUp"]) {
      await send("Input.dispatchKeyEvent", {
        type,
        key,
        code,
        windowsVirtualKeyCode: vk,
        modifiers,
        ...(type === "keyDown" ? text : {}),
      });
    }
    await sleep(150);
  };
  /** Replaces the value of a text field like a user (React sees real input events). */
  const typeInto = async (selector, text) => {
    await evaluate(`(() => {
      const el = document.querySelector(${js(selector)});
      if (!el) throw new Error("no field " + ${js(selector)});
      el.focus();
      el.select();
      return true;
    })()`);
    await key("Backspace", "Backspace", 8);
    if (text !== "") await send("Input.insertText", { text });
    await sleep(100);
  };
  /** Calls a command of the app's own IPC (as the UI does). */
  const ipc = (cmd, args) =>
    evaluate(`window.__TAURI_INTERNALS__.invoke(${js(cmd)}, ${js(args ?? {})})`);
  const textIncludes = (text) => `document.body.textContent.includes(${js(text)})`;
  const clickLabel = (label) =>
    evaluate(`(() => {
      const el = document.querySelector(${js(`[aria-label="${label}"]`)});
      if (!el) throw new Error("no control " + ${js(label)});
      el.click();
      return true;
    })()`);
  return {
    send,
    events,
    evaluate,
    shot,
    key,
    typeInto,
    ipc,
    textIncludes,
    clickLabel,
    waitFor,
    clickText,
    clickInItem,
    scrollTo,
    setLocale,
    checkNoPageScroll,
    openPreview,
    cancelPreview,
  };
}

// ---------------------------------------------------------------------------------------------
// Scenarios

/** Scrolls the content area to the top. */
const toTop = (c) => c.evaluate(`document.querySelector(".content").scrollTop = 0; true`);

/**
 * M4.5b: helpers of the sharing scenarios. `mode` rewrites the test host's `mode.txt` (read on
 * every host call): `user=` who signs in, `fail=offline|public`, `delay_ms=`, `sign_in_ms=`.
 */
function sharingKit(c, root) {
  const js = JSON.stringify;
  const fakeHost = path.join(root, "fakehost");
  const nav = async (i, ready, what) => {
    await c.evaluate(`document.querySelectorAll(".sidebar button")[${i}].click(); true`);
    await c.waitFor(ready, what);
    await sleep(400);
  };
  return {
    fakeHost,
    mode: (text) => fs.writeFileSync(path.join(fakeHost, "mode.txt"), text),
    openSettings: () =>
      nav(4, `document.querySelector("#settings-title") !== null`, "the settings"),
    openMembers: () => nav(2, `document.querySelector(".member-list") !== null`, "the member list"),
    dialogButton: (text) => c.clickText("dialog[open] button", text),
    waitText: (text) => c.waitFor(c.textIncludes(text), js(text)),
    waitSync: (text) =>
      c.waitFor(
        `(document.querySelector(".sync-text")?.textContent ?? "").includes(${js(text)})`,
        `the sync status ${js(text)}`,
      ),
    syncNow: () => c.clickText(".sync-status button", "Synchronize now"),
    emulate: (width, height) =>
      c.send("Emulation.setDeviceMetricsOverride", {
        width,
        height,
        deviceScaleFactor: 1,
        mobile: false,
      }),
  };
}

/** Clicks the button with `text` in the open dialog. */
const inDialogButton = (c, text) => c.clickText("dialog[open] button", text);

const RUN = {
  // M4.9b: GitHub sign-in with a code. The test host signs in with the device flow
  // (`device_flow=1`): GitHub itself says "not set up in this version yet" while the build has
  // no GitHub app; the code screen, cancel and "declined" run against the test host; then share
  // a band and invite a member whose invitation is pending, then expired ("Invite again").
  async github(c, root) {
    const k = sharingKit(c, root);
    k.mode("user=alex\nsign_in_ms=60000\ndevice_flow=1\ndevice_expires_s=840\n");
    await c.setLocale("en");
    await k.waitSync("Only on this computer");
    await k.openSettings();
    await c.scrollTo(".accounts");
    await c.clickText(".accounts button", "Sign in…");
    await k.waitText("Sign in to a server");
    await c.clickText(".sign-in label.radio", "GitHub");
    await k.waitText("GitHub shows you a short code");
    await c.shot("github-01-sign-in");
    await c.clickText(".sign-in button", "Get a code from GitHub");
    await k.waitText("GitHub sign-in is not set up in this version yet.");
    await c.shot("github-02-not-configured");
    // The test host with the same flow: the code screen.
    await c.clickText(".sign-in label.radio", "Our own server");
    await c.clickText(".sign-in button", "Get a code from GitHub");
    await c.waitFor(`document.querySelector(".device-code") !== null`, "the code");
    const code = await c.evaluate(`document.querySelector(".device-code").textContent`);
    if (code !== "WDJB-MJHT") throw new Error(`unexpected code ${code}`);
    await sleep(1500);
    await c.shot("github-03-device-code");
    await c.clickText(".device-flow button", "Cancel");
    await k.waitText("Sign-in cancelled.");
    await c.shot("github-04-cancelled");
    k.mode("user=nobody\nsign_in_ms=400\ndevice_flow=1\n");
    await c.clickText(".sign-in button", "Get a code from GitHub");
    await k.waitText("Access was not allowed on GitHub.");
    await c.shot("github-05-denied");
    // Signed in: the account, then share the band and invite a member.
    k.mode("user=alex\nsign_in_ms=600\ndevice_flow=1\n");
    await c.clickText(".sign-in button", "Get a code from GitHub");
    await c.waitFor(`document.querySelector(".account-row") !== null`, "the account");
    await sleep(300);
    await c.shot("github-06-account");
    await c.scrollTo(".share-section");
    await c.clickText(".share-section button", "Share this band…");
    await c.waitFor(
      `document.querySelector("dialog[open] input[name=share-account]") !== null`,
      "the account choice",
    );
    k.mode("user=alex\ndelay_ms=600\n");
    await k.dialogButton("Share now");
    await k.waitText("Go to Members");
    k.mode("user=alex\n");
    await k.dialogButton("Go to Members");
    await c.waitFor(`document.querySelector(".member-host") !== null`, "the members' accounts");
    await k.syncNow();
    await k.waitSync("Up to date");
    await c.clickLabel("Invite “Member Rao”…");
    await c.waitFor(
      `document.querySelector("dialog[open] input[id$='-login']") !== null`,
      "the invite form",
    );
    await c.typeInto("dialog[open] input[id$='-login']", "sam");
    await k.dialogButton("Check");
    await k.waitText("Sam Drums (sam) on band-host.example. Is that them?");
    await k.dialogButton("Yes, invite them");
    await c.waitFor(`document.querySelector("dialog[open] .code-large") !== null`, "the invite");
    await k.dialogButton("Close");
    await k.waitText("Account: sam on band-host.example");
    // GitHub: the invitation waits for Sam.
    k.mode("user=alex\ninvitation=pending\ninvited=sam\n");
    await k.openSettings();
    await k.openMembers();
    await k.waitText("Invitation sent, not accepted yet on band-host.example");
    await sleep(300);
    await c.shot("github-07-invitation-pending");
    k.mode("user=alex\ninvitation=expired\ninvited=sam\n");
    await k.openSettings();
    await k.openMembers();
    await k.waitText("Invitation expired on band-host.example");
    await c.shot("github-08-invitation-expired");
    await c.setLocale("de");
    await k.openMembers();
    await k.waitText("auf band-host.example abgelaufen");
    await c.shot("github-09-invitation-expired-de");
    await c.setLocale("en");
  },
  async diverged(c, root) {
    await c.setLocale("en");
    await c.openPreview();
    await c.shot("preview-en-top");
    await c.checkNoPageScroll("en");
    await c.scrollTo("#group-sets");
    await c.shot("preview-en-sets");
    // Leave out the new song and set: the selected shows pull them in automatically.
    await c.clickInItem("Velosa Dral", "input[type=checkbox]");
    await c.clickInItem("Set 2 Nirb", "input[type=checkbox]");
    await c.clickInItem("Synthetic Song 1 (many pages, new mix)", "input[value=take_incoming]");
    await c.clickInItem("Zo Nirb Zarito", "input[value=keep_both]");
    await c.scrollTo("#group-songs");
    await c.shot("preview-en-choices-auto");
    await c.scrollTo("#group-sets");
    await c.shot("preview-en-choices-auto-sets");
    // The folder changes after the preview: the import is refused as stale.
    const song = byPrefix(path.join(root, "repos", "folder", "songs"), "ffe03c3d");
    writeJson(song, { ...readJson(song), notes: "Edited after the preview." });
    await c.clickText(".import-footer button", "Import selected");
    await c.waitFor(
      `document.body.textContent.includes("changed after the preview")`,
      "the stale error",
    );
    await c.evaluate(`document.querySelector(".content").scrollTop = 0; true`);
    await c.shot("preview-en-stale");
    await c.clickText("button", "Check the folder again");
    await c.waitFor(`document.body.textContent.includes("The preview was updated")`, "the refresh");
    await c.shot("preview-en-refreshed");
    const kept = await c.evaluate(
      `[...document.querySelectorAll("input[type=radio]:checked")].map((i) => i.value).join(",")`,
    );
    if (!kept.includes("take_incoming") || !kept.includes("keep_both")) {
      throw new Error(`choices not kept after the refresh: ${kept}`);
    }
    await c.clickText(".import-footer button", "Import selected");
    await c.waitFor(`document.querySelector(".import-preview") === null`, "the result");
    await sleep(500);
    await c.shot("result-en");
    // The remaining differences in the other languages.
    for (const locale of ["de", "fr", "it", "es"]) {
      await c.setLocale(locale);
      await c.openPreview();
      await c.shot(`preview-${locale}-top`);
      await c.checkNoPageScroll(locale);
      await c.scrollTo(".import-footer");
      await c.shot(`preview-${locale}-footer`);
      await c.cancelPreview();
    }
    // Keyboard: arrow key inside a radio group, focus ring visible.
    await c.setLocale("en");
    await c.openPreview();
    await c.evaluate(`document.querySelector("input[value=take_incoming]").focus(); true`);
    for (const type of ["keyDown", "keyUp"]) {
      await c.send("Input.dispatchKeyEvent", {
        type,
        key: "ArrowRight",
        code: "ArrowRight",
        windowsVirtualKeyCode: 39,
      });
    }
    await sleep(200);
    const focused = await c.evaluate(
      `document.activeElement.value + ":" + document.activeElement.checked`,
    );
    if (focused !== "keep_both:true") throw new Error(`arrow key in the radio group: ${focused}`);
    await c.shot("preview-en-keyboard-focus");
  },

  async narrow(c) {
    // Minimum window size (tauri.conf.json) with the longest languages.
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["fr", "es"]) {
      await c.setLocale(locale);
      await c.openPreview();
      await c.checkNoPageScroll(`${locale} 900x600`);
      await c.scrollTo("#group-songs");
      await c.shot(`preview-${locale}-900x600`);
      await c.cancelPreview();
    }
  },

  async newband(c) {
    await c.setLocale("de");
    await c.openPreview();
    await c.shot("preview-de-newband");
    await c.checkNoPageScroll("de");
    await c.clickText(".import-footer button", "Auswahl importieren");
    await c.waitFor(`document.querySelector(".import-preview") === null`, "the result");
    await sleep(500);
    await c.shot("result-de-newband");
  },

  async editing(c) {
    const T = c.textIncludes;
    const field = (id) => c.evaluate(`document.getElementById(${JSON.stringify(id)}).value`);
    const blur = () => c.evaluate(`document.activeElement?.blur(); true`);
    const ctrlZ = async () => {
      await blur();
      await c.key("z", "KeyZ", 90, 2);
    };
    const toTop = () => c.evaluate(`document.querySelector(".content").scrollTop = 0; true`);
    const openList = async () => {
      await c.clickText(".sidebar button", "Library");
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
    };
    await c.setLocale("en");
    await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
    await c.shot("library-en");
    const band = (await c.ipc("list_bands"))[0].id;

    // Create a song (labels above the inputs, required title, hints).
    await c.clickText("button", "New song");
    await c.waitFor(T("Create song"), "the new-song form");
    // New songs start with the defaults (owner, M3 gate 2026-12-11), editable and clearable.
    const prefilled = await c.evaluate(
      `["song-title", "song-duration", "song-key", "song-bpm", "song-timeSignature"].map((id) => document.getElementById(id).value).join("|")`,
    );
    if (prefilled !== "|4:00|Em|120|4/4") throw new Error(`new-song defaults: ${prefilled}`);
    await c.shot("editor-en-new-defaults");
    await c.typeInto("#song-title", "Synthetic Night Drive");
    await c.typeInto("#song-artist", "The Synthetics");
    await c.typeInto("#song-duration", "4:05");
    await c.typeInto("#song-bpm", "120.5");
    await c.typeInto("#song-timeSignature", "");
    await c.typeInto("#song-tags", "synthetic, test");
    await c.shot("editor-en-new");
    await c.clickText("button", "Create song");
    await c.waitFor(T("Edit “Synthetic Night Drive”"), "the created song");
    {
      const [row] = await c.ipc("list_songs", { bandId: band, query: "Synthetic Night Drive" });
      const created = await c.ipc("song_detail", { bandId: band, songId: row.id });
      const got = [created.durationS, created.key, created.bpm, created.timeSignature].join("|");
      // The kept default key, the typed values, the cleared time signature stored as none.
      if (got !== "245|Em|120.5|") throw new Error(`created song values: ${got}`);
    }
    await c.waitFor(`document.querySelector(".notice-with-action") !== null`, "the undo notice");
    await c.shot("editor-en-created-undo");
    await c.checkNoPageScroll("editor en");

    // Field errors from the backend, shown at the fields.
    await c.typeInto("#song-title", "");
    await c.typeInto("#song-bpm", "fast");
    await c.clickText("button", "Save changes");
    await c.waitFor(T("Please check the marked fields"), "the field errors");
    await toTop();
    await c.shot("editor-en-invalid");
    await c.typeInto("#song-title", "Synthetic Night Drive");
    await c.typeInto("#song-bpm", "121");
    await c.clickText("button", "Save changes");
    await c.waitFor(T("Song “Synthetic Night Drive” changed"), "the save");

    // Stale record: the song changes elsewhere while the user types; nothing is lost.
    const rows = await c.ipc("list_songs", { bandId: band, query: "Synthetic Night Drive" });
    const id = rows[0].id;
    await c.typeInto("#song-artist", "My typed artist");
    const d = await c.ipc("song_detail", { bandId: band, songId: id });
    await c.ipc("update_song", {
      bandId: band,
      songId: id,
      revision: d.revision,
      song: { title: "Synthetic Night Drive (changed elsewhere)", artist: d.artist, bpm: d.bpm },
    });
    await c.clickText("button", "Save changes");
    await c.waitFor(T("changed elsewhere after you opened it"), "the stale error");
    await toTop();
    await c.shot("editor-en-stale");
    if ((await field("song-artist")) !== "My typed artist") throw new Error("typed value lost");
    await c.clickText("button", "Load the current version");
    await c.waitFor(T("Your values that were not saved"), "the kept values");
    await toTop();
    await c.shot("editor-en-stale-reloaded");
    await c.clickText("button", "Apply my values again");
    if ((await field("song-artist")) !== "My typed artist") throw new Error("not re-applied");
    if ((await field("song-title")) !== "Synthetic Night Drive (changed elsewhere)") {
      throw new Error("the other change was reverted");
    }
    await c.clickText("button", "Save changes");
    await c.waitFor(T("No unsaved changes."), "the save after re-applying");

    // Arrangements: create, duplicate.
    await c.clickText("button", "New arrangement");
    await c.typeInto("#arrangement-name", "Acoustic");
    await c.clickText("button", "Create arrangement");
    await c.waitFor(
      `[...document.querySelectorAll(".arrangement-name")].some((e) => e.textContent === "Acoustic")`,
      "the new arrangement",
    );
    await c.clickLabel("Duplicate arrangement “Acoustic”");
    await c.waitFor(
      `document.getElementById("arrangement-name")?.value === "Acoustic (copy)"`,
      "the duplicate form",
    );
    await c.scrollTo(".arrangements");
    await c.shot("editor-en-duplicate-form");
    await c.clickText("button", "Create copy");
    await c.waitFor(
      `[...document.querySelectorAll(".arrangement-name")].some((e) => e.textContent === "Acoustic (copy)")`,
      "the copy",
    );
    await c.scrollTo(".arrangements");
    await c.shot("editor-en-arrangements");

    // Delete an arrangement (counts), undo with Ctrl+Z.
    await c.clickLabel("Delete arrangement “Acoustic (copy)”");
    await c.waitFor(T("This moves to the trash"), "the delete dialog");
    await c.shot("delete-en-arrangement");
    await c.clickText("dialog button", "Move to trash");
    await c.waitFor(
      T("“Acoustic (copy)” of “Synthetic Night Drive (changed elsewhere)” moved to the trash"),
      "the delete",
    );
    await ctrlZ();
    await c.waitFor(T("Undone: Arrangement “Acoustic (copy)”"), "Ctrl+Z");
    await c.waitFor(
      `[...document.querySelectorAll(".arrangement-name")].some((e) => e.textContent === "Acoustic (copy)")`,
      "the restored arrangement",
    );
    await toTop();
    await c.shot("editor-en-ctrlz-undone");

    // The default arrangement cannot be deleted; Escape closes the dialog.
    await c.clickLabel("Delete arrangement “Standard”");
    await c.waitFor(T("cannot be deleted"), "the blocked dialog");
    await c.shot("delete-en-default-blocked");
    await c.key("Escape", "Escape", 27);
    await c.waitFor(`document.querySelector("dialog[open]") === null`, "Escape closes the dialog");

    // Unsaved-changes guard.
    await c.typeInto("#song-notes", "Unsaved note");
    await c.clickText(".sidebar button", "Trash");
    await c.waitFor(T("Discard unsaved changes?"), "the guard");
    await c.shot("guard-en");
    await c.clickText("dialog button", "Keep editing");
    if ((await field("song-notes")) !== "Unsaved note") throw new Error("guard lost the note");
    await c.clickText(".sidebar button", "Library");
    await c.waitFor(T("Discard unsaved changes?"), "the guard again");
    await c.clickText("dialog button", "Discard changes");
    await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");

    // A fixture song is used by a set: the dialog names the sets it leaves (M3.4b: the delete
    // removes those entries in the same undoable step); cancelled here.
    await c.evaluate(`document.querySelector("table.songs .link-button").click(); true`);
    await c.waitFor(T("Delete song…"), "a fixture song");
    await c.clickText("button", "Delete song…");
    await c.waitFor(T("It is removed from these sets"), "the dialog naming the sets");
    await c.shot("delete-en-song-in-use");
    if (!(await c.evaluate(T("Move to trash")))) throw new Error("a song in sets offers no delete");
    await c.clickText("dialog button", "Cancel");
    await openList();

    // Delete the new song → trash → restore; delete again → purge dialog.
    const openSong = (title) =>
      c.evaluate(`(() => {
        const b = [...document.querySelectorAll("table.songs .link-button")].find((e) => e.textContent === ${JSON.stringify(title)});
        if (!b) throw new Error("no song " + ${JSON.stringify(title)});
        b.click();
        return true;
      })()`);
    const title = "Synthetic Night Drive (changed elsewhere)";
    const deleteSong = async () => {
      await openSong(title);
      await c.waitFor(T("Delete song…"), "the song");
      await c.clickText("button", "Delete song…");
      await c.waitFor(T("This moves to the trash"), "the delete dialog");
    };
    await deleteSong();
    await c.shot("delete-en-song");
    await c.clickText("dialog button", "Move to trash");
    await c.waitFor(
      `document.querySelector("table.songs") !== null && ${T("moved to the trash")}`,
      "the list after delete",
    );
    await c.shot("library-en-deleted-undo");
    await c.clickText(".sidebar button", "Trash");
    await c.waitFor(`document.querySelector(".trash-item") !== null`, "the trash");
    await c.shot("trash-en");
    await c.clickText(".trash-item button", "Restore");
    await c.waitFor(T("Restored: Song"), "the restore");
    await c.shot("trash-en-restored");
    await openList();
    await deleteSong();
    await c.clickText("dialog button", "Move to trash");
    await c.waitFor(
      `document.querySelector("table.songs") !== null && ${T("moved to the trash")}`,
      "the list after delete",
    );
    await c.clickText(".sidebar button", "Trash");
    await c.waitFor(`document.querySelector(".trash-item") !== null`, "the trash");
    await c.clickText(".trash-item button", "Delete for good…");
    await c.waitFor(T("Delete for good?"), "the purge dialog");
    await c.shot("purge-en");
    await c.clickText("dialog button", "Delete for good");
    await c.waitFor(T("Deleted for good: Song"), "the purge");
    await c.shot("trash-en-purged");

    // Undo not possible: the step's song was changed again later.
    await openList();
    await c.evaluate(`document.querySelector("table.songs .link-button").click(); true`);
    await c.waitFor(T("Delete song…"), "a fixture song");
    await c.typeInto("#song-notes", "First change");
    await c.clickText("button", "Save changes");
    await c.waitFor(`document.querySelector(".notice-with-action") !== null`, "the undo notice");
    const fid = (await c.ipc("undo_history", { bandId: band, limit: 1 }))[0].songId;
    const fd = await c.ipc("song_detail", { bandId: band, songId: fid });
    await c.ipc("update_song", {
      bandId: band,
      songId: fid,
      revision: fd.revision,
      song: {
        title: fd.title,
        artist: fd.artist,
        notes: "Second change elsewhere",
        bpm: fd.bpm,
        key: fd.key,
      },
    });
    await c.evaluate(`document.querySelector(".notice-with-action button").click(); true`);
    await c.waitFor(T("can no longer be undone"), "undo not possible");
    await toTop();
    await c.shot("undo-en-not-possible");

    // Other languages: editor, dialog, trash; no horizontal scroll.
    for (const locale of ["de", "fr", "it", "es"]) {
      await c.setLocale(locale);
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
      await c.evaluate(`document.querySelector("table.songs .link-button").click(); true`);
      await c.waitFor(`document.querySelector("#song-title") !== null`, "the editor");
      await sleep(300);
      await c.shot(`editor-${locale}`);
      await c.checkNoPageScroll(`editor ${locale}`);
      await c.evaluate(`document.querySelector(".form-actions .danger").click(); true`);
      await c.waitFor(`document.querySelector("dialog[open] .name-list") !== null`, "the dialog");
      await c.shot(`delete-${locale}-song-in-use`);
      await c.key("Escape", "Escape", 27);
      await c.evaluate(`document.querySelectorAll(".sidebar button")[2].click(); true`);
      await c.waitFor(`document.querySelector(".trash") !== null`, "the trash");
      await sleep(300);
      await c.shot(`trash-${locale}`);
      await c.checkNoPageScroll(`trash ${locale}`);
    }

    // Minimum window size with the longest languages; keyboard focus visible.
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["fr", "es"]) {
      await c.setLocale(locale);
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
      await c.evaluate(`document.querySelector("table.songs .link-button").click(); true`);
      await c.waitFor(`document.querySelector("#song-title") !== null`, "the editor");
      await sleep(300);
      await c.checkNoPageScroll(`editor ${locale} 900x600`);
      await c.scrollTo(".arrangements");
      await c.shot(`editor-${locale}-900x600-arrangements`);
      await c.evaluate(`document.querySelector(".arrangement .danger").click(); true`);
      await c.waitFor(
        `document.querySelector("dialog[open] .form-actions") !== null`,
        "the dialog",
      );
      await c.shot(`delete-${locale}-900x600`);
      await c.key("Escape", "Escape", 27);
    }
    await c.setLocale("en");
    await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
    await c.evaluate(`document.querySelector("table.songs .link-button").focus(); true`);
    await c.key("Tab", "Tab", 9, 8); // Shift+Tab back, then Tab forward: keyboard focus ring.
    await c.key("Tab", "Tab", 9);
    const focused = await c.evaluate(`document.activeElement.classList.contains("link-button")`);
    if (!focused) throw new Error("keyboard focus is not on the song title");
    await c.shot("library-en-keyboard-focus");
    await c.key("Enter", "Enter", 13);
    await c.waitFor(`document.querySelector("#song-title") !== null`, "Enter opens the song");
  },

  async notation(c) {
    const js = JSON.stringify;
    const nav = async (n) => {
      // Sidebar order: library, sets & shows, trash, settings (language independent).
      await c.evaluate(`document.querySelectorAll(".sidebar button")[${n}].click(); true`);
      await sleep(400);
    };
    const toLibrary = async () => {
      await nav(0);
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
    };
    const toSettings = async () => {
      await nav(3);
      await c.waitFor(`document.getElementById("bandKeyNotation") !== null`, "the band settings");
    };
    /** The key column of the songs with the given IDs. */
    const keysOf = (ids) =>
      c.evaluate(`(() => {
        const rows = [...document.querySelectorAll("table.songs tbody tr")];
        const titles = ${js(ids.map((x) => x.title))};
        return titles.map((t) => rows.find((r) => r.querySelector("th").textContent === t)?.children[2]?.textContent ?? "?").join(",");
      })()`);
    const expectKeys = async (songs, expected, what) => {
      const got = await keysOf(songs);
      if (got !== expected) throw new Error(`${what}: key column ${got}, expected ${expected}`);
    };
    /** Chooses `value` in a select like a user (React sees the change event). */
    const choose = (id, value) =>
      c.evaluate(`(() => {
        const el = document.getElementById(${js(id)});
        Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(el, ${js(value)});
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return true;
      })()`);

    // Start without a personal choice (follow the band), German UI.
    await c.evaluate(`localStorage.removeItem("cs.desktop.keyNotation"); true`);
    await c.setLocale("de");
    await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
    const bands = await c.ipc("list_bands");
    const band = bands[0].id;
    // Two songs get keys whose spelling differs in German (synthetic data, through the app's IPC).
    const rows = await c.ipc("list_songs", { bandId: band });
    const songs = [];
    for (const [row, key] of [
      [rows[0], "Bm"],
      [rows[1], "Bb"],
    ]) {
      const d = await c.ipc("song_detail", { bandId: band, songId: row.id });
      await c.ipc("update_song", {
        bandId: band,
        songId: row.id,
        revision: d.revision,
        song: {
          title: d.title,
          artist: d.artist,
          durationS: d.durationS,
          key,
          bpm: d.bpm,
          timeSignature: d.timeSignature,
          tags: d.tags,
          notes: d.notes,
        },
      });
      songs.push({ id: row.id, title: d.title });
    }
    await c.setLocale("de");
    await toLibrary();
    await expectKeys(songs, "Bm,Bb", "English band");
    await c.shot("library-de-band-english");

    // The band setting → German: every key follows; Undo offered like other edits.
    await toSettings();
    await c.shot("settings-de-band-english");
    await choose("bandKeyNotation", "german");
    await c.waitFor(c.textIncludes("Einstellungen der Band"), "the undo notice");
    await sleep(300);
    await c.shot("settings-de-band-german-undo");
    await toLibrary();
    await expectKeys(songs, "Hm,B", "German band");
    await c.shot("library-de-band-german");
    await c.evaluate(`document.querySelector("table.songs .link-button").click(); true`);
    await c.waitFor(`document.querySelector("#song-key") !== null`, "the song editor");
    await sleep(300);
    const shown = await c.evaluate(
      `document.getElementById("song-key").value + "|" + document.getElementById("song-keyNotation").value`,
    );
    if (shown !== "Hm|band") throw new Error(`editor of a German band: ${shown}`);
    await c.shot("editor-de-band-german");
    await c.evaluate(`document.querySelector(".editor-back, .back")?.click(); true`);
    await toLibrary();

    // Ctrl+Z undoes the band setting: back to English.
    await c.evaluate(`document.activeElement?.blur(); true`);
    await c.key("z", "KeyZ", 90, 2);
    await c.waitFor(c.textIncludes("Rückgängig gemacht"), "the undo");
    await sleep(500);
    await expectKeys(songs, "Bm,Bb", "after undo");
    await c.shot("library-de-band-undone");

    // A personal choice overrides the band setting on this computer.
    await toSettings();
    await choose("keyNotation", "german");
    await sleep(300);
    await c.shot("settings-de-personal-german");
    const stored = await c.evaluate(`localStorage.getItem("cs.desktop.keyNotation")`);
    if (stored !== "german") throw new Error(`personal choice stored as ${stored}`);
    await toLibrary();
    await expectKeys(songs, "Hm,B", "personal German, English band");
    await c.shot("library-de-personal-german");
    // Back to the band setting from the song editor's notation field (same three options).
    await c.evaluate(`document.querySelector("table.songs .link-button").click(); true`);
    await c.waitFor(`document.querySelector("#song-keyNotation") !== null`, "the song editor");
    await sleep(300);
    const options = await c.evaluate(
      `[...document.querySelectorAll("#song-keyNotation option")].map((o) => o.value + (o.selected ? "*" : "")).join(",")`,
    );
    if (options !== "band,english,german*") throw new Error(`editor notation options: ${options}`);
    await c.shot("editor-de-personal-german-options");
    await choose("song-keyNotation", "band");
    await sleep(300);
    const back = await c.evaluate(
      `localStorage.getItem("cs.desktop.keyNotation") + "|" + document.getElementById("song-key").value`,
    );
    if (back !== "band|Bm") throw new Error(`editor "same as the band": ${back}`);
    await c.shot("editor-de-band-from-editor");
    await toLibrary();
    await expectKeys(songs, "Bm,Bb", "back to the band setting");

    // The settings in every UI language, also at the minimum window size.
    for (const locale of ["en", "de", "fr", "it", "es"]) {
      await c.setLocale(locale);
      await toSettings();
      await c.shot(`settings-${locale}`);
      await c.checkNoPageScroll(`settings ${locale}`);
    }
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["fr", "es"]) {
      await c.setLocale(locale);
      await toSettings();
      await c.checkNoPageScroll(`settings ${locale} 900x600`);
      await c.shot(`settings-${locale}-900x600`);
    }
  },

  async pages(c) {
    const js = JSON.stringify;
    const T = c.textIncludes;
    const toTop = () => c.evaluate(`document.querySelector(".content").scrollTop = 0; true`);
    const SONG = "Vindoro";
    /** Library → song "Vindoro" → its only arrangement's pages (any UI language). */
    const openPages = async () => {
      await c.evaluate(`document.querySelectorAll(".sidebar button")[0].click(); true`);
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
      await c.evaluate(`(() => {
        const b = [...document.querySelectorAll("table.songs .link-button")].find((e) => e.textContent === ${js(SONG)});
        if (!b) throw new Error("no song " + ${js(SONG)});
        b.click();
        return true;
      })()`);
      await c.waitFor(
        `document.querySelector(".arrangement-actions button.primary") !== null`,
        "the song",
      );
      await c.evaluate(
        `document.querySelector(".arrangement-actions button.primary").click(); true`,
      );
      await c.waitFor(`document.querySelector(".page-list") !== null`, "the page list");
      await sleep(300);
    };
    /** Opens page `n` (1-based) from the list. */
    const openPage = async (n) => {
      await c.evaluate(
        `document.querySelectorAll(".page-list .page-row .page-actions button.primary")[${n - 1}].click(); true`,
      );
      await c.waitFor(`document.querySelector(".page-editor .ProseMirror") !== null`, "the editor");
      await sleep(500);
    };
    /** Caret at the end of the text, a new line, then typed text (real input events). */
    const typeNewLine = async (text) => {
      await c.evaluate(`document.querySelector(".page-editor .ProseMirror").focus(); true`);
      await c.key("End", "End", 35, 2); // Ctrl+End
      await c.key("Enter", "Enter", 13);
      await c.send("Input.insertText", { text });
      await sleep(100);
    };
    const waitSaved = (what) =>
      c.waitFor(`document.querySelector(".save-status.save-saved") !== null`, what);
    const editorText = () =>
      c.evaluate(`document.querySelector(".page-editor .stage-canvas-box .ProseMirror").innerText`);
    const rowMarks = (n) =>
      c.evaluate(
        `[...document.querySelectorAll(".page-list .page-row")][${n - 1}].querySelectorAll(".mark").length === 0 ? "" : [...[...document.querySelectorAll(".page-list .page-row")][${n - 1}].querySelectorAll(".mark")].map((m) => m.className.replace("mark mark-", "")).join(",")`,
      );
    const expectMarks = async (n, expected, what) => {
      const got = await rowMarks(n);
      if (got !== expected)
        throw new Error(`${what}: page ${n} marks ${got}, expected ${expected}`);
    };

    /** The canvas is clipped at the frame: the editor box never scrolls sideways (M3.3f). */
    const checkNoCanvasScroll = async (what) => {
      const scrolls = await c.evaluate(
        `(() => { const b = document.querySelector(".page-editor .stage-canvas-box"); return b.scrollWidth > b.clientWidth + 1 || b.scrollLeft > 0; })()`,
      );
      if (scrolls) throw new Error(`${what}: the editor box scrolls sideways`);
    };
    /** With the editor area at its top, the whole canvas is inside the window (M3.3f). */
    const checkCanvasVisible = async (what) => {
      const r = await c.evaluate(`(() => {
        document.querySelector(".page-editor .editor-scroll").scrollTop = 0;
        const f = document.querySelector(".page-editor .canvas-frame").getBoundingClientRect();
        const footer = document.querySelector(".page-editor .editor-footer").getBoundingClientRect();
        return { top: f.top, bottom: f.bottom, right: f.right, footer: footer.top, w: innerWidth, h: f.height };
      })()`);
      if (r.top < 0 || r.bottom > r.footer + 1 || r.right > r.w || r.h < 100) {
        throw new Error(`${what}: the canvas is not fully visible (${JSON.stringify(r)})`);
      }
    };

    await c.setLocale("en");
    await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
    const band = (await c.ipc("list_bands"))[0].id;
    await openPages();
    await c.shot("pages-en-list");
    await c.checkNoPageScroll("pages en");
    const before = await c.evaluate(`document.querySelectorAll(".page-list .page-row").length`);

    // Reorder by keyboard: focus "Move down" of page 1, Enter; focus follows the page.
    await c.evaluate(
      `document.querySelector(".page-list .page-row button[id$='-down']").focus(); true`,
    );
    const moved = await c.evaluate(`document.activeElement.id`);
    await c.key("Enter", "Enter", 13);
    await c.waitFor(T("Page moved to position 2."), "the move announcement");
    await sleep(300);
    const after = await c.evaluate(`document.activeElement.id`);
    if (after !== moved) throw new Error(`focus did not follow the moved page: ${after}`);
    await c.shot("pages-en-moved-keyboard");
    // Ctrl+Z outside the editor undoes the move (library undo).
    await c.evaluate(`document.activeElement?.blur(); true`);
    await c.key("z", "KeyZ", 90, 2);
    await c.waitFor(T("Undone:"), "Ctrl+Z of the move");
    await sleep(300);

    // A new page: type, autosave.
    await c.clickText("button", "New page");
    await c.waitFor(`document.querySelector(".page-editor .ProseMirror") !== null`, "the new page");
    await sleep(500);
    await c.evaluate(`document.querySelector(".page-editor .ProseMirror").focus(); true`);
    await c.send("Input.insertText", { text: "Synthetic first line of a new page" });
    await c.waitFor(
      T("Changes not saved yet…") +
        " || " +
        T("Saving…") +
        " || document.querySelector('.save-saved') !== null",
      "the pending state",
    );
    await waitSaved("the autosave");
    await c.shot("editor-en-saved");
    // Ctrl+Z inside the editor is the editor's undo: the typing goes, the library is untouched.
    const notices = `[...document.querySelectorAll(".notice")].map((n) => n.textContent).join("|")`;
    const history = async () => (await c.ipc("undo_history", { bandId: band, limit: 1 }))[0]?.id;
    const noticesBefore = await c.evaluate(notices);
    const historyBefore = await history();
    await c.send("Input.insertText", { text: " typo" });
    await c.key("z", "KeyZ", 90, 2);
    await sleep(300);
    const undone = await editorText();
    if (undone.includes("typo")) {
      throw new Error(`Ctrl+Z in the editor did not undo the typing: ${undone}`);
    }
    if ((await c.evaluate(notices)) !== noticesBefore || (await history()) !== historyBefore) {
      throw new Error("Ctrl+Z in the editor ran the library undo");
    }

    // Overflow: a line far wider than the stage.
    await typeNewLine(TOO_WIDE.trim());
    await waitSaved("the autosave of the long line");
    await c.waitFor(T("px too wide"), "the fit problem");
    await toTop();
    await checkNoCanvasScroll("overflow en");
    await c.waitFor(
      `document.querySelector(".canvas-frame.clipped-right") !== null`,
      "the overflow mark",
    );
    // The overflow line carries the editor's problem mark with the problem text (M3.3f).
    await c.waitFor(
      `(() => { const l = [...document.querySelectorAll(".page-editor .stage-canvas-box .cs-line")]; const last = l[l.length - 1]; return last?.classList.contains("cs-line-problem") && (last.getAttribute("data-problem-label") ?? "").includes("px too wide") && document.querySelectorAll(".page-editor .stage-canvas-box .cs-line-problem").length === 1; })()`,
      "the problem mark on the overflow line",
    );
    await c.shot("editor-en-overflow");
    await c.scrollTo(".fit-panel");
    await c.shot("editor-en-overflow-problems");
    await c.clickText("button", "Finish page");
    await c.waitFor(
      `document.querySelector("dialog[open][aria-labelledby='fit-dialog-title']") !== null`,
      "the fit dialog",
    );
    const fixFocused = await c.evaluate(`document.activeElement?.textContent`);
    if (fixFocused !== "Fix it now") throw new Error(`fit dialog focus: ${fixFocused}`);
    await c.shot("fit-dialog-en");
    await c.clickText("dialog button", "Keep as draft");
    await c.waitFor(`document.querySelector(".page-list") !== null`, "the list after keep");
    await sleep(300);
    const count = await c.evaluate(`document.querySelectorAll(".page-list .page-row").length`);
    if (count !== before + 1) throw new Error(`page count ${count}, expected ${before + 1}`);
    await expectMarks(count, "fits,draft,draftDoesNotFit", "kept draft");
    await c.scrollTo(".page-list .page-row:last-child");
    await c.shot("pages-en-draft-mark");

    // Reopen, jump to the problem, remove the long line, finish.
    await openPage(count);
    if (!(await editorText()).includes("Synthetic overflow line"))
      throw new Error("draft text lost");
    await c.evaluate(`document.querySelector(".fit-problems button").click(); true`);
    await sleep(300);
    await c.evaluate(`(() => {
      const lines = document.querySelectorAll(".page-editor .stage-canvas-box .ProseMirror .cs-line");
      const last = lines[lines.length - 1];
      const range = document.createRange();
      range.selectNodeContents(last);
      const sel = window.getSelection();
      sel.removeAllRanges();
      sel.addRange(range);
      return true;
    })()`);
    await sleep(300);
    await c.key("Backspace", "Backspace", 8);
    await c.key("Backspace", "Backspace", 8);
    await waitSaved("the autosave of the fix");
    await c.waitFor(T("Fits the stage."), "the fit");
    await c.waitFor(
      `document.querySelectorAll(".page-editor .cs-line-problem").length === 0`,
      "no problem marks once the page fits",
    );
    const fixed = await editorText();
    if (fixed.includes("overflow") || !fixed.includes("Synthetic first line of a new page")) {
      throw new Error(`unexpected text after the fix: ${fixed}`);
    }
    await toTop();
    await c.shot("editor-en-fixed");
    await c.clickText("button", "Finish page");
    await c.waitFor(`document.querySelector(".page-list") !== null`, "the list after finishing");
    await c.waitFor(T("saved for the band"), "the undo notice of the finish");
    await expectMarks(count, "fits", "finished page");
    await c.shot("pages-en-finished");

    // A draft that does not fit, then an import changes the same page elsewhere.
    await openPage(1);
    await typeNewLine(TOO_WIDE.trim());
    await waitSaved("the draft of page 1");
    // Import: the app's leave flow tries to finish the draft first – it does not fit.
    await c.evaluate(`document.querySelector(".topbar button.primary").click(); true`);
    await c.waitFor(
      `document.querySelector("dialog[open][aria-labelledby='fit-dialog-title']") !== null`,
      "the fit dialog on import",
    );
    await c.shot("fit-dialog-en-before-import");
    await c.clickText("dialog button", "Keep as draft");
    await c.waitFor(`document.querySelector(".import-preview") !== null`, "the preview");
    await sleep(300);
    await c.waitFor(`document.querySelector(".unfit-pages") !== null`, "the unfit pages");
    await c.scrollTo(".unfit-pages");
    await c.shot("preview-en-unfit");
    await c.clickInItem(SONG, "input[value=take_incoming]");
    await c.clickText(".import-footer button", "Import selected");
    await c.waitFor(`document.querySelector(".import-preview") === null`, "the result");
    await sleep(500);
    await toTop();
    await c.shot("result-en-unfit");
    if (!(await c.evaluate(T(`“${SONG}” – “Standard”, page 1`)))) {
      throw new Error("the result does not name the unfit page");
    }
    await openPages();
    await expectMarks(1, "doesNotFit,draft,draftDoesNotFit,stale", "page 1 after the import");
    await c.shot("pages-en-after-import");

    // The stale draft: both versions; leaving asks; discard mine.
    await openPage(1);
    await c.waitFor(`document.querySelector(".stale-panel") !== null`, "the stale panel");
    await c.waitFor(
      `document.querySelectorAll(".page-editor .ProseMirror").length === 2`,
      "both versions",
    );
    await toTop();
    await c.shot("editor-en-stale");
    await c.scrollTo(".editor-columns");
    await c.shot("editor-en-stale-versions");
    await c.clickText("button", "← Back to the pages");
    await c.waitFor(
      `document.querySelector("dialog[open][aria-labelledby='stale-dialog-title']") !== null`,
      "the stale dialog",
    );
    await c.shot("stale-dialog-en");
    await c.clickText("dialog button", "Discard mine…");
    await c.waitFor(
      `document.querySelector("dialog[open][aria-labelledby='discard-dialog-title']") !== null`,
      "the discard dialog",
    );
    await c.shot("discard-dialog-en");
    await c.clickText("dialog button", "Discard changes");
    await c.waitFor(`document.querySelector(".page-list") !== null`, "the list after discard");
    await sleep(300);
    await expectMarks(1, "doesNotFit", "page 1 after discarding the draft");
    await c.shot("pages-en-discarded");

    // Every UI language: list, editor, fit dialog (a draft of the unfit page 1), no scroll.
    const tour = async (locale, suffix) => {
      await c.setLocale(locale);
      await openPages();
      await c.checkNoPageScroll(`pages ${locale}${suffix}`);
      await c.shot(`pages-${locale}${suffix}`);
      await openPage(1);
      await c.checkNoPageScroll(`editor ${locale}${suffix}`);
      await checkCanvasVisible(`editor ${locale}${suffix}`);
      await c.shot(`editor-${locale}${suffix}`);
      await c.scrollTo(".fit-panel");
      await c.checkNoPageScroll(`editor ${locale}${suffix} (problems)`);
      await c.shot(`editor-${locale}${suffix}-problems`);
      await typeNewLine("Synthetic");
      await waitSaved(`the draft (${locale})`);
      await c.evaluate(`document.querySelector(".editor-footer button.primary").click(); true`);
      await c.waitFor(
        `document.querySelector("dialog[open][aria-labelledby='fit-dialog-title']") !== null`,
        `the fit dialog (${locale})`,
      );
      await c.shot(`fit-dialog-${locale}${suffix}`);
      // Fix it now: back in the editor; then discard the draft (confirmed).
      await c.evaluate(
        `document.querySelector("dialog[aria-labelledby='fit-dialog-title'] .primary").click(); true`,
      );
      await sleep(300);
      await c.evaluate(`document.querySelector(".editor-footer .danger").click(); true`);
      await c.waitFor(
        `document.querySelector("dialog[open][aria-labelledby='discard-dialog-title']") !== null`,
        `the discard dialog (${locale})`,
      );
      await c.evaluate(
        `document.querySelector("dialog[aria-labelledby='discard-dialog-title'] .danger").click(); true`,
      );
      await c.waitFor(
        `document.querySelector("dialog[open][aria-labelledby='discard-dialog-title']") === null && document.querySelector(".save-status.save-saved") === null`,
        `the discard (${locale})`,
      );
    };
    for (const locale of ["de", "fr", "it", "es"]) await tour(locale, "");
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["fr", "es"]) await tour(locale, "-900x600");
  },

  async voices(c) {
    const T = c.textIncludes;
    const nav = async (n) => {
      // Sidebar order: library, sets & shows, trash, settings (language independent).
      await c.evaluate(`document.querySelectorAll(".sidebar button")[${n}].click(); true`);
      await sleep(400);
    };
    const toSettings = async () => {
      await nav(3);
      await c.waitFor(`document.querySelector(".voice-row input") !== null`, "the voice names");
      await c.scrollTo(".voices");
    };
    const field = (i) => `document.querySelectorAll(".voice-row input")[${i}]`;
    const valueOf = (i) => c.evaluate(`${field(i)}.value`);
    const press = (key, code, vk, i) =>
      c.evaluate(`${field(i)}.focus(); true`).then(() => c.key(key, code, vk));
    const band = async () => (await c.ipc("list_bands"))[0].id;
    const storedName = async (i) =>
      (await c.ipc("band_settings", { bandId: await band() })).voicePalette[i].name;

    await c.setLocale("de");
    await toSettings();
    await c.shot("settings-de-voices");
    await c.checkNoPageScroll("settings de");
    const ids = await c.evaluate(
      `[...document.querySelectorAll(".voice-row input")].map((i) => i.id.replace("voice-name-", ""))`,
    );

    // Enter saves: Undo notice, the stored name.
    await c.typeInto(`#voice-name-${ids[0]}`, "Synthetic Leitstimme");
    await press("Enter", "Enter", 13, 0);
    await c.waitFor(T("Einstellungen der Band"), "the undo notice");
    if ((await storedName(0)) !== "Synthetic Leitstimme") throw new Error("rename not stored");
    await c.shot("settings-de-voice-renamed");

    // A blank name: field error, nothing stored; Escape restores the saved name.
    await c.typeInto(`#voice-name-${ids[1]}`, "");
    await press("Enter", "Enter", 13, 1);
    await c.waitFor(`${field(1)}.getAttribute("aria-invalid") === "true"`, "the field error");
    await c.shot("settings-de-voice-empty");
    await press("Escape", "Escape", 27, 1);
    await sleep(200);
    if ((await valueOf(1)) !== (await storedName(1))) throw new Error("Escape did not restore");

    // Stale: the band changes elsewhere while a name is typed; the typed name stays.
    await c.typeInto(`#voice-name-${ids[1]}`, "Synthetic Alt");
    const b = await band();
    const now = await c.ipc("band_settings", { bandId: b });
    await c.ipc("rename_voice", {
      bandId: b,
      revision: now.revision,
      voiceId: ids[2],
      name: "Synthetic changed elsewhere",
    });
    await press("Enter", "Enter", 13, 1);
    await c.waitFor(T("anderswo geändert"), "the stale notice");
    await c.waitFor(`${field(2)}.value === "Synthetic changed elsewhere"`, "the reloaded settings");
    if ((await valueOf(1)) !== "Synthetic Alt") throw new Error("typed name lost after stale");
    await toTop(c);
    await c.shot("settings-de-voice-stale");
    await press("Enter", "Enter", 13, 1);
    await c.waitFor(T("Einstellungen der Band"), "the save after stale");
    if ((await storedName(1)) !== "Synthetic Alt") throw new Error("second save not stored");

    // Ctrl+Z (outside a text field) undoes the last rename.
    await c.evaluate(`document.activeElement?.blur(); true`);
    await sleep(300);
    await c.key("z", "KeyZ", 90, 2);
    await c.waitFor(T("Rückgängig gemacht"), "the undo");
    await c.waitFor(`${field(1)}.value !== "Synthetic Alt"`, "the undone name");
    await c.shot("settings-de-voice-undone");

    // The page editor's toolbar shows the new name.
    const openEditor = async () => {
      await nav(0);
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
      await c.evaluate(`(() => {
        const b = [...document.querySelectorAll("table.songs .link-button")].find((e) => e.textContent === "Vindoro");
        b.click();
        return true;
      })()`);
      await c.waitFor(
        `document.querySelector(".arrangement-actions button.primary") !== null`,
        "the song",
      );
      await c.evaluate(
        `document.querySelector(".arrangement-actions button.primary").click(); true`,
      );
      await c.waitFor(`document.querySelector(".page-list") !== null`, "the page list");
      await c.evaluate(
        `document.querySelector(".page-list .page-actions button.primary").click(); true`,
      );
      await c.waitFor(
        `document.querySelector(".page-editor .cs-editor-toolbar") !== null`,
        "the editor",
      );
      await sleep(500);
    };
    await openEditor();
    const toolbar = await c.evaluate(
      `document.querySelector(".page-editor .cs-editor-toolbar").textContent`,
    );
    if (!toolbar.includes("Synthetic Leitstimme")) {
      throw new Error(`the toolbar does not show the new name: ${toolbar}`);
    }
    await c.shot("editor-de-renamed-voice");

    // Minimum window size.
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["de", "fr"]) {
      await c.setLocale(locale);
      await toSettings();
      await c.checkNoPageScroll(`settings ${locale} 900x600`);
      await c.shot(`settings-${locale}-voices-900x600`);
    }
    await openEditor();
    await c.checkNoPageScroll("editor fr 900x600");
    await c.shot("editor-fr-renamed-voice-900x600");
    const narrowToolbar = await c.evaluate(
      `document.querySelector(".page-editor .cs-editor-toolbar").textContent`,
    );
    if (!narrowToolbar.includes("Synthetic Leitstimme")) {
      throw new Error("the 900x600 toolbar does not show the new name");
    }
  },

  async textimport(c, root) {
    const js = JSON.stringify;
    const T = c.textIncludes;
    const files = path.join(root, "files");
    const pick = (name) =>
      fs.writeFileSync(path.join(files, "pick.txt"), name === null ? "" : path.join(files, name));
    const SONG = "Vindoro";
    const openPages = async () => {
      await c.evaluate(`document.querySelectorAll(".sidebar button")[0].click(); true`);
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
      await c.evaluate(`(() => {
        const b = [...document.querySelectorAll("table.songs .link-button")].find((e) => e.textContent === ${js(SONG)});
        if (!b) throw new Error("no song " + ${js(SONG)});
        b.click();
        return true;
      })()`);
      await c.waitFor(
        `document.querySelector(".arrangement-actions button.primary") !== null`,
        "the song",
      );
      await c.evaluate(
        `document.querySelector(".arrangement-actions button.primary").click(); true`,
      );
      await c.waitFor(`document.querySelector(".pages .section-head") !== null`, "the page list");
      await c.waitFor(
        `document.querySelector(".page-list") !== null || document.querySelector(".pages p") !== null`,
        "the pages",
      );
      await sleep(300);
    };
    const pageCount = () => c.evaluate(`document.querySelectorAll(".page-list .page-row").length`);
    /** "Import text…" (third button of the list head) with `file` chosen in the dialog hook. */
    const importText = async (file) => {
      pick(file);
      await c.evaluate(`document.querySelectorAll(".pages .section-head button")[2].click(); true`);
    };
    const openImport = async (file) => {
      await importText(file);
      await c.waitFor(
        `document.querySelector(".text-import .ti-page") !== null`,
        `import of ${file}`,
      );
      await sleep(500);
    };
    const idle = () =>
      c.waitFor(
        `!document.querySelector(".ti-format select").disabled`,
        "the import screen to settle",
      );
    const pages = () => c.evaluate(`document.querySelectorAll(".ti-page").length`);
    const previews = () =>
      c.evaluate(`document.querySelectorAll(".ti-preview .cs-stage-page").length`);
    const breakTexts = () =>
      c.evaluate(
        `[...document.querySelectorAll(".ti-break-text")].map((e) => e.textContent).join("|")`,
      );
    const select = (selector, value) =>
      c.evaluate(`(() => {
        const el = document.querySelector(${js(selector)});
        if (!el) throw new Error("no select " + ${js(selector)});
        Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(el, ${js(String(value))});
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return true;
      })()`);
    /** Fails unless every page shows a stage preview. */
    const checkPreviews = async (what) => {
      const [n, p] = [await pages(), await previews()];
      if (n === 0 || n !== p) throw new Error(`${what}: ${n} pages, ${p} previews`);
    };

    await c.setLocale("en");
    await openPages();
    const before = await pageCount();

    // Cancelled dialog: nothing happens but a notice.
    await importText(null);
    await c.waitFor(T("No file was chosen"), "the cancel notice");
    // Not a text file: refused with its reason.
    await importText("not-text.bin");
    await c.waitFor(T("The file is not a text file."), "the binary refusal");
    await c.shot("list-en-refused-binary");

    // ChordPro: pages as stage previews, notes, metadata.
    await openImport("synthetic-harbour.cho");
    await checkPreviews("cho");
    if (!(await c.evaluate(T("Automatic (ChordPro)")))) throw new Error("format not shown");
    for (const text of [
      "{capo: 2}",
      "A comment in the file",
      "{x_synthetic_extension: ignored}",
      "repeat the chorus",
      "songs have no subtitle field",
    ]) {
      if (!(await c.evaluate(T(text)))) throw new Error(`missing on the import screen: ${text}`);
    }
    await c.shot("textimport-en-cho");
    await c.checkNoPageScroll("text import en");
    await c.scrollTo(".ti-notes");
    await c.shot("textimport-en-notes");

    // Apply one metadata value (through update_song, with the App's undo notice).
    await c.scrollTo(".ti-meta");
    const applyButtons = await c.evaluate(`document.querySelectorAll(".ti-meta button").length`);
    if (applyButtons === 0) throw new Error("no metadata to apply");
    // The tempo (not the title: later steps find the song by its name).
    await c.evaluate(
      `document.querySelector('.ti-meta button[aria-label^="Apply Tempo"]').click(); true`,
    );
    await c.waitFor(
      `document.querySelectorAll(".ti-meta button").length === ${applyButtons - 1}`,
      "the applied value",
    );
    await c.waitFor(`document.querySelector(".notice-with-action") !== null`, "the undo notice");
    await c.shot("textimport-en-metadata-applied");

    // Breaks: one line later by keyboard (focus + Enter), the snap offer, snap, add, remove.
    const pagesBefore = await pages();
    const breaksBefore = await breakTexts();
    await toTop(c);
    await c.evaluate(
      `document.querySelectorAll(".ti-break")[0].querySelectorAll("button")[1].focus(); true`,
    );
    await c.key("Enter", "Enter", 13);
    await idle();
    await c.waitFor(`document.querySelector(".ti-snap") !== null`, "the snap offer");
    if ((await breakTexts()) === breaksBefore) throw new Error("the break did not move");
    await c.evaluate(
      `document.querySelectorAll(".ti-break")[0].scrollIntoView({ block: "center" }); true`,
    );
    await c.shot("textimport-en-break-in-block");
    await c.evaluate(`document.querySelector(".ti-snap button").click(); true`);
    await idle();
    await c.waitFor(`document.querySelector(".ti-snap") === null`, "the snapped break");
    // Breaks were changed: Back asks first (M3.3h follow-up); "Stay here" keeps the screen.
    await c.evaluate(`document.querySelector(".text-import .link-button").click(); true`);
    await c.waitFor(
      `document.querySelector("dialog[open][aria-labelledby='leave-import-title']") !== null`,
      "the leave question",
    );
    await c.shot("textimport-en-leave-question");
    await c.evaluate(`document.querySelector("dialog[open] button.primary").click(); true`);
    await c.waitFor(`document.querySelector("dialog[open]") === null`, "the closed question");
    if (!(await c.evaluate(`document.querySelector(".text-import") !== null`)))
      throw new Error("Stay here left the import");
    await c.evaluate(`document.querySelector(".ti-add-break button").click(); true`);
    await idle();
    await c.waitFor(
      `document.querySelectorAll(".ti-page").length === ${pagesBefore + 1}`,
      "the added break",
    );
    await checkPreviews("added break");
    await c.evaluate(
      `document.querySelectorAll(".ti-break")[0].scrollIntoView({ block: "center" }); true`,
    );
    await c.shot("textimport-en-break-added");
    await c.evaluate(
      `document.querySelectorAll(".ti-break")[0].querySelectorAll("button")[2].click(); true`,
    );
    await idle();
    await c.waitFor(
      `document.querySelectorAll(".ti-page").length === ${pagesBefore}`,
      "the removed break",
    );

    // Format override: plain text keeps the brackets and directives as text; back to automatic.
    await select(".ti-format select", "text");
    await idle();
    await c.waitFor(T("[G]Synthetic morning"), "the plain text reading");
    await toTop(c);
    await c.shot("textimport-en-as-plain-text");
    await select(".ti-format select", "auto");
    await idle();
    await c.waitFor(
      `!document.body.textContent.includes("[G]Synthetic morning")`,
      "ChordPro again",
    );

    // Position: before the first page; import; the list shows the result; undo.
    await c.scrollTo(".ti-finish");
    await c.evaluate(`document.querySelectorAll(".ti-position input")[1].click(); true`);
    await select(".ti-position select", 0);
    await c.shot("textimport-en-position");
    const expected = await pages();
    await c.evaluate(`document.querySelector(".ti-finish button.primary").click(); true`);
    await c.waitFor(
      `document.querySelector(".page-list") !== null && document.querySelector(".text-import") === null`,
      "the page list after the import",
    );
    await c.waitFor(
      `document.querySelectorAll(".page-list .page-row").length === ${before + expected}`,
      "the imported pages",
    );
    if (!(await c.evaluate(T("Imported from “synthetic-harbour.cho”"))))
      throw new Error("no result notice");
    const first = await c.evaluate(
      `document.querySelector(".page-list .page-preview").textContent`,
    );
    if (!first.includes("Intro 2x")) throw new Error(`the import is not first: ${first}`);
    await c.shot("list-en-imported");
    await c.evaluate(`document.querySelector(".notice-with-action button").click(); true`);
    await c.waitFor(
      `document.querySelectorAll(".page-list .page-row").length === ${before}`,
      "the undone import",
    );
    await c.shot("list-en-import-undone");

    // Plain text chord sheet: chord lines become chords (noted).
    await openImport("chord-sheet.txt");
    if (!(await c.evaluate(T("Automatic (Plain text)"))))
      throw new Error("plain text not detected");
    if (!(await c.evaluate(T("became chords on the next line"))))
      throw new Error("no chord line note");
    await checkPreviews("chord sheet");
    await c.shot("textimport-en-chord-sheet");
    await c.evaluate(`document.querySelector(".text-import .link-button").click(); true`);
    await c.waitFor(`document.querySelector(".text-import") === null`, "the list");

    // Windows-1252.
    await openImport("western-1252.txt");
    if (!(await c.evaluate(T("Windows-1252 (Western European)"))))
      throw new Error("encoding not shown");
    if (
      !(await c.evaluate(
        `document.querySelector(".ti-preview").textContent.includes("Café – naïve façade")`,
      ))
    )
      throw new Error("Windows-1252 text not decoded");
    await c.shot("textimport-en-windows-1252");
    await c.evaluate(`document.querySelector(".text-import .link-button").click(); true`);
    await c.waitFor(`document.querySelector(".text-import") === null`, "the list");

    // A verse taller than a page (split between lines) and a line too wide: one draft.
    await openImport("tall-verse.txt");
    await checkPreviews("tall verse");
    const unfit = await c.evaluate(`document.querySelectorAll(".ti-page.ti-unfit").length`);
    if ((await pages()) < 3 || unfit !== 1)
      throw new Error(`tall verse: ${await pages()} pages, ${unfit} unfit`);
    await c.evaluate(
      `document.querySelector(".ti-page.ti-unfit").scrollIntoView({ block: "start" }); true`,
    );
    await c.shot("textimport-en-tall-unfit");
    await c.scrollTo(".ti-finish");
    await c.shot("textimport-en-tall-summary");
    await c.evaluate(`document.querySelector(".ti-finish button.primary").click(); true`);
    await c.waitFor(`document.querySelector(".unlisted") !== null`, "the draft-only page");
    if (!(await c.evaluate(T("was kept as a draft")))) throw new Error("no draft notice");
    await toTop(c);
    await c.shot("list-en-imported-with-draft");
    await c.evaluate(`document.querySelector(".unlisted .page-actions button").click(); true`);
    await c.waitFor(
      `document.querySelector(".page-editor .ProseMirror") !== null`,
      "the draft in the editor",
    );
    await sleep(600);
    await c.shot("editor-en-imported-draft");

    // Every UI language at 900×600 (the ChordPro proposal), without horizontal scroll.
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["en", "de", "fr", "it", "es"]) {
      await c.setLocale(locale);
      await openPages();
      await openImport("synthetic-harbour.cho");
      await c.checkNoPageScroll(`text import ${locale} 900x600`);
      await c.shot(`textimport-${locale}-900x600`);
      await c.evaluate(
        `document.querySelectorAll(".ti-break")[0].scrollIntoView({ block: "start" }); true`,
      );
      await c.checkNoPageScroll(`text import breaks ${locale} 900x600`);
      await c.shot(`textimport-${locale}-900x600-break`);
      await c.scrollTo(".ti-finish");
      await c.shot(`textimport-${locale}-900x600-finish`);
    }
  },
  async create(c) {
    const T = c.textIncludes;
    const bands = () => c.ipc("list_bands");
    const dialogOpen = `document.querySelector("dialog[open][aria-labelledby='create-band-title']") !== null`;
    const submit = () =>
      c.evaluate(`document.querySelector("dialog[open] button[type=submit]").click(); true`);

    // The welcome screen in every UI language at 900×600.
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["de", "fr", "it", "es", "en"]) {
      await c.setLocale(locale);
      await c.waitFor(
        `document.querySelector(".welcome") !== null`,
        `the welcome screen (${locale})`,
      );
      await c.checkNoPageScroll(`welcome ${locale} 900x600`);
      await c.shot(`welcome-${locale}-900x600`);
    }
    await c.send("Emulation.clearDeviceMetricsOverride");
    await c.setLocale("en");
    await c.waitFor(`document.querySelector(".welcome") !== null`, "the welcome screen");
    await c.shot("welcome-en");

    // Create: a blank name is refused at the field; then a band with German notation.
    await c.evaluate(`document.querySelector(".welcome button.primary").click(); true`);
    await c.waitFor(dialogOpen, "the create dialog");
    await c.shot("create-en-dialog");
    await submit();
    await c.waitFor(
      `document.querySelector("#create-band-name").getAttribute("aria-invalid") === "true"`,
      "the field error",
    );
    await c.shot("create-en-blank-name");
    await c.typeInto("#create-band-name", "Synthetic Garage Band");
    await c.evaluate(`(() => {
      const el = document.querySelector("#create-band-notation");
      Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(el, "german");
      el.dispatchEvent(new Event("change", { bubbles: true }));
      return true;
    })()`);
    await submit();
    await c.waitFor(`document.querySelector(".empty-band") !== null`, "the empty band");
    await c.waitFor(T("Band “Synthetic Garage Band” created"), "the undo notice");
    const [first] = await bands();
    if (first?.name !== "Synthetic Garage Band" || first.keyNotation !== "german")
      throw new Error(`created band: ${JSON.stringify(first)}`);
    await c.shot("create-en-empty-band");

    // Undo the creation: the band is gone, the welcome screen is back.
    await c.evaluate(`document.querySelector(".notice-with-action button").click(); true`);
    await c.waitFor(`document.querySelector(".welcome") !== null`, "the welcome screen after undo");
    if ((await bands()).length !== 0) throw new Error("undo kept the band");
    await c.shot("create-en-undone");

    // Again, then a second band from the top bar (same name: a hint only).
    await c.evaluate(`document.querySelector(".welcome button.primary").click(); true`);
    await c.waitFor(dialogOpen, "the create dialog");
    await c.typeInto("#create-band-name", "Synthetic Garage Band");
    await submit();
    await c.waitFor(`document.querySelector(".empty-band") !== null`, "the empty band");
    await c.evaluate(
      `document.querySelector(".topbar-actions button:not(.primary):not(.topbar-teleprompter)").click(); true`,
    );
    await c.waitFor(dialogOpen, "the create dialog from the top bar");
    await c.typeInto("#create-band-name", "synthetic garage band");
    await c.waitFor(T("Another band on this computer has this name"), "the same-name hint");
    await c.shot("create-en-same-name");
    await c.typeInto("#create-band-name", "Synthetic Second Band");
    await submit();
    await c.waitFor(`document.querySelector("dialog[open]") === null`, "the closed dialog");
    await c.waitFor(
      `document.querySelector(".band-switcher select").selectedOptions[0]?.textContent === "Synthetic Second Band"`,
      "the second band selected",
    );
    if ((await bands()).length !== 2) throw new Error("expected two bands");
    await c.shot("create-en-second-band");

    // Rename in Settings: Enter saves with Undo; the switcher follows; blank → error, Escape.
    await c.evaluate(`document.querySelectorAll(".sidebar button")[3].click(); true`);
    await c.waitFor(`document.querySelector("#band-name") !== null`, "the band name field");
    await c.typeInto("#band-name", "Synthetic Renamed Band");
    await c.evaluate(`document.querySelector("#band-name").focus(); true`);
    await c.key("Enter", "Enter", 13);
    await c.waitFor(
      `document.querySelector(".band-switcher select").selectedOptions[0]?.textContent === "Synthetic Renamed Band"`,
      "the renamed band",
    );
    await c.waitFor(`document.querySelector(".notice-with-action") !== null`, "the undo notice");
    await c.shot("settings-en-band-renamed");
    await c.typeInto("#band-name", "");
    await c.evaluate(`document.querySelector("#band-name").focus(); true`);
    await c.key("Enter", "Enter", 13);
    await c.waitFor(
      `document.querySelector("#band-name").getAttribute("aria-invalid") === "true"`,
      "the blank name error",
    );
    await c.shot("settings-en-band-name-blank");
    await c.key("Escape", "Escape", 27);
    await c.waitFor(
      `document.querySelector("#band-name").value === "Synthetic Renamed Band"`,
      "Escape restores",
    );
    // The refused blank name replaced the Undo notice: Ctrl+Z (outside the field) undoes.
    await c.evaluate(`document.activeElement.blur(); true`);
    await c.key("z", "KeyZ", 90, 2);
    await c.waitFor(
      `document.querySelector(".band-switcher select").selectedOptions[0]?.textContent === "Synthetic Second Band"`,
      "the undone rename",
    );
    await c.shot("settings-en-band-rename-undone");

    // The top bar at 900×600 with the longest languages.
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["fr", "es", "de"]) {
      await c.setLocale(locale);
      await c.waitFor(`document.querySelector(".library") !== null`, "the library");
      await c.checkNoPageScroll(`library ${locale} 900x600`);
      // The top bar stays one row (the page editor needs the height at 900×600).
      const bar = await c.evaluate(
        `document.querySelector(".topbar").getBoundingClientRect().height`,
      );
      if (bar > 80) throw new Error(`top bar ${locale} 900x600 wraps (${bar}px high)`);
      await c.shot(`library-${locale}-900x600-empty-band`);
      await c.evaluate(
        `document.querySelector(".topbar-actions button:not(.primary):not(.topbar-teleprompter)").click(); true`,
      );
      await c.waitFor(dialogOpen, "the create dialog");
      await c.shot(`create-${locale}-900x600-dialog`);
      await c.key("Escape", "Escape", 27);
      await c.waitFor(`document.querySelector("dialog[open]") === null`, "the closed dialog");
    }
  },

  async sets(c) {
    const T = c.textIncludes;
    const js = JSON.stringify;
    const band = (await c.ipc("list_bands"))[0].id;
    const setByName = async (name) => {
      const row = (await c.ipc("set_list", { bandId: band })).find((s) => s.name === name);
      if (!row) throw new Error(`no set ${name}`);
      return c.ipc("set_detail", { bandId: band, setId: row.id });
    };
    const submit = () =>
      c.evaluate(`document.querySelector("dialog[open] button[type=submit]").click(); true`);
    const choose = (selector, value) =>
      c.evaluate(`(() => {
        const el = document.querySelector(${js(selector)});
        if (!el) throw new Error("no select " + ${js(selector)});
        Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(el, ${js(value)});
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return true;
      })()`);
    const openSetsShows = async () => {
      await c.evaluate(`document.querySelectorAll(".sidebar button")[1].click(); true`);
      await c.waitFor(`document.querySelector("#sets-title") !== null`, "Sets & Shows");
    };
    const addSong = async (search, title) => {
      await c.typeInto("#add-song-search", search);
      await c.evaluate(`(() => {
        const l = [...document.querySelectorAll(".song-choice")].find((e) => e.textContent.startsWith(${js(title)}));
        if (!l) throw new Error("no song " + ${js(title)});
        l.querySelector("input").click();
        return true;
      })()`);
      await c.waitFor(
        `document.querySelector("#add-song-arrangement") !== null && !document.querySelector("#add-song-arrangement").disabled`,
        `the arrangements of ${title}`,
      );
      await submit();
      await c.waitFor(T(`“${title}” added at the end of the set.`), `${title} added`);
    };

    // German key notation as the personal choice (display and input: H = B natural).
    await c.evaluate(`localStorage.setItem("cs.desktop.keyNotation", "german"); true`);
    await c.setLocale("en");
    await openSetsShows();
    await c.waitFor(`document.querySelectorAll(".sets table").length === 2`, "the overview");
    await c.shot("overview-en");

    // A new set with four songs: Vindoro (a page does not fit), one without a length.
    await c.clickText(".sets button", "New set…");
    await c.waitFor(`document.querySelector("#name-dialog-name") !== null`, "the name dialog");
    await c.typeInto("#name-dialog-name", "Synthetic Opener Set");
    await submit();
    await c.waitFor(T("Set “Synthetic Opener Set”"), "the new set");
    await c.clickText(".sets button", "Add songs…");
    await c.waitFor(`document.querySelector("#add-song-search") !== null`, "the song picker");
    await c.shot("add-song-en-picker");
    await addSong("vindoro", "Vindoro");
    await addSong("zo nirb", "Zo Nirb Zarito");
    await addSong("song 8", "Synthetic Song 8 (arrangements)");
    await c.typeInto("#add-song-search", "song 2");
    await c.shot("add-song-en-search");
    await addSong("song 2", "Synthetic Song 2");
    await c.clickText("dialog[open] button", "Close");
    await c.waitFor(`document.querySelector("dialog[open]") === null`, "the closed picker");
    let opener = await setByName("Synthetic Opener Set");
    if (opener.entries.length !== 4) throw new Error(`entries: ${opener.entries.length}`);
    if (opener.duration.unknownCount !== 1) throw new Error("expected one song without length");
    await c.waitFor(T("+ songs without length: 1"), "the duration total with an unknown");
    await c.waitFor(T("Does not fit the stage (pages 1)"), "the unfit mark");
    await c.shot("set-en-entries");

    // Reorder by keyboard: the first song (Vindoro) down twice.
    const vindoro = opener.entries[0].id;
    await c.evaluate(`document.querySelector("#row-${vindoro}-down").focus(); true`);
    await c.key("Enter", "Enter", 13);
    await c.waitFor(T("Moved to position 2."), "the first move");
    await c.waitFor(`document.activeElement?.id === "row-${vindoro}-down"`, "focus follows");
    await c.key("Enter", "Enter", 13);
    await c.waitFor(T("Moved to position 3."), "the second move");
    opener = await setByName("Synthetic Opener Set");
    if (opener.entries[2].id !== vindoro) throw new Error("keyboard reorder failed");
    await c.shot("set-en-reordered");

    // Song 8: another arrangement and the key B natural typed as "H" (German notation).
    const song8 = opener.entries.find((e) => e.songTitle.startsWith("Synthetic Song 8"));
    const detail8 = await c.ipc("song_detail", { bandId: band, songId: song8.songId });
    const other = detail8.arrangements.find((a) => a.id !== detail8.defaultArrangementId);
    if (!other) throw new Error("Synthetic Song 8 has one arrangement only");
    await c.evaluate(`document.querySelector("#row-${song8.id}-open").click(); true`);
    await c.waitFor(
      `document.querySelector("#entry-arrangement") !== null && !document.querySelector("#entry-arrangement").disabled`,
      "the entry dialog",
    );
    await choose("#entry-arrangement", other.id);
    await c.typeInto("#entry-key", "H");
    await c.typeInto("#entry-bpm", "96,5");
    await c.shot("entry-en-dialog-german-key");
    await submit();
    await c.waitFor(`document.querySelector("dialog[open]") === null`, "the saved entry");
    opener = await setByName("Synthetic Opener Set");
    const changed = opener.entries.find((e) => e.id === song8.id);
    if (
      changed.arrangementId !== other.id ||
      changed.keyOverride !== "B" ||
      changed.bpmOverride !== "96.5"
    )
      throw new Error(`entry not changed: ${JSON.stringify(changed)}`);
    await c.waitFor(T(`${other.name} · H · 96.5 BPM`), "the key shown as H");
    await c.shot("set-en-entry-changed");

    // A second set from the overview, then a show with both sets.
    await c.clickText(".sets button", "← Back to Sets & Shows");
    await c.waitFor(`document.querySelectorAll(".sets table").length === 2`, "the overview");
    await c.clickText(".sets button", "New set…");
    await c.waitFor(`document.querySelector("#name-dialog-name") !== null`, "the name dialog");
    await c.typeInto("#name-dialog-name", "Synthetic Encore Set");
    await submit();
    await c.waitFor(T("Set “Synthetic Encore Set”"), "the encore set");
    await c.clickText(".sets button", "Add songs…");
    await c.waitFor(`document.querySelector("#add-song-search") !== null`, "the song picker");
    await addSong("velosa", "Velosa Dral");
    await c.clickText("dialog[open] button", "Close");
    await c.clickText(".sets button", "← Back to Sets & Shows");
    await c.waitFor(`document.querySelectorAll(".sets table").length === 2`, "the overview");
    await c.clickText(".sets button", "New show…");
    await c.waitFor(`document.querySelector("#new-show-name") !== null`, "the show dialog");
    await c.typeInto("#new-show-name", "Synthetic Winter Show");
    await c.evaluate(`(() => {
      const el = document.querySelector("#show-date");
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(el, "2026-12-31");
      el.dispatchEvent(new Event("input", { bubbles: true }));
      return true;
    })()`);
    await c.typeInto("#new-show-venue", "Synthetic Hall");
    await c.shot("show-en-new-dialog");
    await submit();
    await c.waitFor(T("Show “Synthetic Winter Show”"), "the new show");
    const sets = await c.ipc("set_list", { bandId: band });
    for (const name of ["Synthetic Encore Set", "Synthetic Opener Set"]) {
      await choose("#add-set", sets.find((s) => s.name === name).id);
      await c.clickText(".sets button", "Add set");
      await c.waitFor(
        `[...document.querySelectorAll(".show-detail .entry-title")].some((e) => e.textContent === ${js(name)})`,
        `${name} in the show`,
      );
    }
    // The opener belongs first: move it up by keyboard; label the encore slot.
    const showId = (await c.ipc("show_list", { bandId: band })).find(
      (s) => s.name === "Synthetic Winter Show",
    ).id;
    let show = await c.ipc("show_detail", { bandId: band, showId });
    const openerSlot = show.sets[1].slotId;
    await c.evaluate(`document.querySelector("#row-${openerSlot}-up").focus(); true`);
    await c.key("Enter", "Enter", 13);
    await c.waitFor(T("Moved to position 1."), "the slot move");
    show = await c.ipc("show_detail", { bandId: band, showId });
    if (show.sets[0].slotId !== openerSlot) throw new Error("slot reorder failed");
    const encoreSlot = show.sets[1].slotId;
    await c.typeInto(`#slot-label-${encoreSlot}`, "Encore");
    await c.key("Enter", "Enter", 13);
    await c.waitFor(T("Encore (Synthetic Encore Set)"), "the slot label");
    await c.waitFor(T("+ songs without length: 1"), "the show total with an unknown");
    await c.shot("show-en-slots");

    // The stage check: Vindoro's unfit page blocks; its link opens the page list.
    await c.clickText(".sets button", "Check for stage");
    await c.waitFor(T("The stage cannot load this show yet."), "the check result");
    await c.waitFor(T("“Vindoro” – "), "the unfit page");
    await c.scrollTo(".check");
    await c.shot("show-en-check-blocked");
    await c.evaluate(`document.querySelector(".check-page button").click(); true`);
    await c.waitFor(`document.querySelector("#pages-title") !== null`, "the page list");
    await c.shot("show-en-check-open-pages");

    // Delete a song used by sets: the dialog names the sets and shows; Undo brings it back.
    await c.evaluate(`document.querySelectorAll(".sidebar button")[0].click(); true`);
    await c.waitFor(`document.querySelector("#song-search") !== null`, "the library");
    await c.clickText(".songs button", "Zo Nirb Zarito");
    await c.waitFor(
      `[...document.querySelectorAll("button")].some((b) => b.textContent.trim() === "Delete song…")`,
      "the song editor",
    );
    await c.clickText("button", "Delete song…");
    await c.waitFor(T("It is removed from these sets"), "the delete dialog with sets");
    await c.waitFor(T("Synthetic Opener Set"), "the set named");
    await c.shot("delete-en-song-in-sets");
    await c.clickText("dialog[open] button", "Move to trash");
    await c.waitFor(`document.querySelector(".notice-with-action") !== null`, "the Undo notice");
    opener = await setByName("Synthetic Opener Set");
    if (opener.entries.length !== 3) throw new Error("the set entry was not removed");
    await c.evaluate(`document.querySelector(".notice-with-action button").click(); true`);
    await c.waitFor(T("Undone:"), "the undo");
    opener = await setByName("Synthetic Opener Set");
    if (opener.entries.length !== 4) throw new Error("undo did not bring the entry back");
    await openSetsShows();
    await c.waitFor(T("Synthetic Opener Set"), "the overview");
    await c.clickText(".sets button", "Synthetic Opener Set");
    await c.waitFor(T("Zo Nirb Zarito"), "the entry back in the set");
    await c.shot("set-en-entry-restored");

    // Every UI language at 900×600: the show (with its check) and the set, no horizontal scroll.
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["de", "fr", "it", "es", "en"]) {
      await c.setLocale(locale);
      await openSetsShows();
      await c.waitFor(T("Synthetic Winter Show"), "the overview");
      await c.checkNoPageScroll(`overview ${locale} 900x600`);
      await c.shot(`overview-${locale}-900x600`);
      await c.clickText(".sets button", "Synthetic Winter Show");
      await c.waitFor(`document.querySelector(".show-detail") !== null`, "the show");
      await c.evaluate(`document.querySelector(".check button.primary").click(); true`);
      await c.waitFor(`document.querySelector(".check-result") !== null`, "the check");
      await c.checkNoPageScroll(`show ${locale} 900x600`);
      await c.shot(`show-${locale}-900x600`);
      await c.scrollTo(".check");
      await c.shot(`show-${locale}-900x600-check`);
      await c.evaluate(
        `document.querySelector(".show-detail .page-actions button.primary").click(); true`,
      );
      await c.waitFor(`document.querySelector(".set-detail") !== null`, "the set");
      await c.checkNoPageScroll(`set ${locale} 900x600`);
      await c.shot(`set-${locale}-900x600`);
    }
  },

  async pdf(c, root) {
    const js = JSON.stringify;
    const T = c.textIncludes;
    const files = path.join(root, "files");
    const pick = (name) =>
      fs.writeFileSync(path.join(files, "pick.txt"), name === null ? "" : path.join(files, name));
    const choose = (selector, value) =>
      c.evaluate(`(() => {
        const el = document.querySelector(${js(selector)});
        if (!el) throw new Error("no select " + ${js(selector)});
        Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(el, ${js(String(value))});
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return true;
      })()`);
    const openPages = async (song) => {
      await c.evaluate(`document.querySelectorAll(".sidebar button")[0].click(); true`);
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
      await c.evaluate(`(() => {
        const b = [...document.querySelectorAll("table.songs .link-button")].find((e) => e.textContent === ${js(song)});
        if (!b) throw new Error("no song " + ${js(song)});
        b.click();
        return true;
      })()`);
      await c.waitFor(
        `document.querySelector(".arrangement-actions button.primary") !== null`,
        "the song",
      );
      await c.evaluate(
        `document.querySelector(".arrangement-actions button.primary").click(); true`,
      );
      await c.waitFor(`document.querySelector(".page-list") !== null`, "the page list");
      await sleep(300);
    };
    const pageCount = () => c.evaluate(`document.querySelectorAll(".page-list .page-row").length`);
    /** Undoes the newest `replace_pdf` through IPC (the App's notice names the last action). */
    const undoReplacement = async () => {
      const band = (await c.ipc("list_bands"))[0].id;
      const entry = (await c.ipc("undo_history", { bandId: band, limit: 10 })).find(
        (e) => e.action === "replace_pdf",
      );
      if (!entry) throw new Error("no replace_pdf in the undo history");
      await c.ipc("undo_edit", { bandId: band, entryId: entry.id });
    };
    /** "Add PDF pages…" (fourth button of the list head). */
    const openAddDialog = async () => {
      await c.evaluate(`document.querySelectorAll(".pages .section-head button")[3].click(); true`);
      await c.waitFor(`document.querySelector("dialog[open] .pdf-add") !== null`, "the dialog");
      await c.waitFor(`document.querySelector("dialog[open] .pdf-choices") !== null`, "the PDFs");
    };
    /** Real PDF pages drawn by pdf.js (a canvas in every preview of `scope`). */
    const previewsDrawn = (scope) =>
      c.waitFor(
        `(() => {
          const p = [...document.querySelectorAll(${js(`${scope} .pdf-preview`)})];
          return p.length > 0 && p.every((x) => x.querySelector("canvas") !== null);
        })()`,
        `PDF previews in ${scope}`,
      );
    const choosePdf = async (name) => {
      await c.waitFor(
        `[...document.querySelectorAll(".pdf-choices .pdf-name")].some((e) => e.textContent === ${js(name)})`,
        `the PDF ${name}`,
      );
      return c.evaluate(`(() => {
        const l = [...document.querySelectorAll(".pdf-choices label")].find((e) => e.querySelector(".pdf-name").textContent === ${js(name)});
        if (!l) throw new Error("no PDF " + ${js(name)});
        l.querySelector("input").click();
        return true;
      })()`);
    };
    const addFile = () => c.clickText(".pdf-source button", "Add a PDF file…");
    /**
     * Security review M1 (M3.5b): the pdf.js worker gets its own CSP (a worker does not inherit
     * the page's). Inside the running worker: `eval`, WebAssembly and a remote fetch must be
     * blocked by CSP (a `securitypolicyviolation` for each). Attaches over CDP (flat sessions).
     */
    const probeWorker = async () => {
      await c.send("Target.setAutoAttach", {
        autoAttach: true,
        waitForDebuggerOnStart: false,
        flatten: true,
      });
      let worker;
      for (let i = 0; i < 50 && worker === undefined; i++) {
        worker = (c.events.get("Target.attachedToTarget") ?? []).find(
          (e) => e.targetInfo.type === "worker",
        );
        if (worker === undefined) await sleep(200);
      }
      if (worker === undefined) throw new Error("no pdf.js worker to probe");
      const probe = `(async () => {
        const r = { url: self.location.href, violations: [] };
        self.addEventListener("securitypolicyviolation", (e) => r.violations.push(e.effectiveDirective));
        try { r.eval = String((0, eval)("1 + 1")); } catch (e) { r.eval = "blocked"; }
        try { await WebAssembly.compile(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0])); r.wasm = "allowed"; }
        catch (e) { r.wasm = "blocked"; }
        try { await fetch("https://example.com/", { mode: "no-cors" }); r.fetch = "allowed"; }
        catch (e) { r.fetch = "blocked"; }
        await new Promise((ok) => setTimeout(ok, 200));
        return JSON.stringify(r);
      })()`;
      const r = await c.send(
        "Runtime.evaluate",
        // CDP lets evaluated code use eval despite CSP unless told not to.
        {
          expression: probe,
          awaitPromise: true,
          returnByValue: true,
          allowUnsafeEvalBlockedByCSP: false,
        },
        worker.sessionId,
      );
      const result = JSON.parse(r.result.value);
      console.log(`  worker CSP probe: ${JSON.stringify(result)}`);
      const v = new Set(result.violations);
      const ok =
        result.eval === "blocked" &&
        result.wasm === "blocked" &&
        result.fetch === "blocked" &&
        v.has("script-src") &&
        v.has("connect-src");
      if (!ok)
        throw new Error(`the pdf.js worker is not restricted by CSP: ${JSON.stringify(result)}`);
    };
    const band = (await c.ipc("list_bands"))[0].id;
    const assets = () => c.ipc("asset_list", { bandId: band });

    // --- Add PDF pages to Vindoro -------------------------------------------------------------
    await c.setLocale("en");
    await openPages("Vindoro");
    const before = await pageCount();
    await openAddDialog();
    await c.shot("add-en-dialog");
    pick(null);
    await addFile();
    await c.waitFor(T("No PDF file was chosen."), "the cancel notice");
    pick("not-really.pdf");
    await addFile();
    await c.waitFor(T("The file is not a PDF."), "the refusal");
    await c.shot("add-en-refused");
    if ((await assets()).some((a) => a.originalName === "not-really.pdf"))
      throw new Error("a refused file was added");
    pick("synthetic-sheet-v1.pdf");
    await addFile();
    await c.waitFor(T("“synthetic-sheet-v1.pdf” was added to the band's PDFs."), "the new PDF");
    await c.waitFor(T("Add 4 pages"), "the new PDF chosen with all pages");
    await previewsDrawn("dialog[open]");
    await probeWorker();
    await c.shot("add-en-new-pdf");
    // Pages 2–3, page width, before the first page.
    await c.typeInto("dialog[open] .pdf-range-fields .form-field:nth-child(1) input", "2");
    await c.typeInto("dialog[open] .pdf-range-fields .form-field:nth-child(2) input", "3");
    await c.waitFor(T("Add 2 pages"), "the range");
    await c.evaluate(`document.querySelectorAll("dialog[open] .pdf-fit input")[1].click(); true`);
    await c.evaluate(
      `document.querySelector("dialog[open] .ti-position-after input").click(); true`,
    );
    await choose("dialog[open] .ti-position-after select", 0);
    await previewsDrawn("dialog[open]");
    await c.shot("add-en-range-width-start");
    // A wrong range is refused in place.
    await c.typeInto("dialog[open] .pdf-range-fields .form-field:nth-child(1) input", "4");
    await c.waitFor(T("Choose pages from 1 to 4"), "the range error");
    await c.shot("add-en-range-error");
    await c.typeInto("dialog[open] .pdf-range-fields .form-field:nth-child(1) input", "2");
    await c.waitFor(T("Add 2 pages"), "the range again");
    await c.evaluate(`document.querySelector("dialog[open] button[type=submit]").click(); true`);
    await c.waitFor(`document.querySelector("dialog[open]") === null`, "the dialog to close");
    await c.waitFor(T("2 PDF pages added."), "the pages");
    await c.waitFor(T("PDF “synthetic-sheet-v1.pdf”, page 2"), "the PDF page in the list");
    if ((await pageCount()) !== before + 2) throw new Error("not two more pages");
    await c.waitFor(`document.querySelector(".notice-with-action") !== null`, "the Undo notice");
    await c.shot("pages-en-pdf-added");
    await c.checkNoPageScroll("page list with PDF pages");
    // Undo (the App's notice): the arrangement is back to its pages.
    await c.evaluate(`document.querySelector(".notice-with-action button").click(); true`);
    await c.waitFor(T("Undone:"), "the undo");
    await c.waitFor(
      `document.querySelectorAll(".page-list .page-row").length === ${before}`,
      "the pages removed",
    );
    await c.shot("pages-en-pdf-undone");

    // --- Replace a PDF used by "Synthetic Song 7 (PDF)" ----------------------------------------
    await openPages("Synthetic Song 7 (PDF)");
    await c.waitFor(T("PDF “chart-zun-1.pdf”"), "the PDF pages of the fixture");
    await c.shot("pages-en-song7");
    await c.evaluate(`(() => {
      const b = [...document.querySelectorAll(".page-list button")].find((e) => e.textContent === "Replace PDF…");
      if (!b) throw new Error("no Replace PDF button");
      b.click();
      return true;
    })()`);
    await c.waitFor(`document.querySelector(".pdf-replace") !== null`, "the replace screen");
    pick("synthetic-chart-v2.pdf");
    await addFile();
    await c.waitFor(T("“synthetic-chart-v2.pdf” was added"), "the new version");
    await c.waitFor(`document.querySelector(".pdf-mapping") !== null`, "the mapping");
    await c.waitFor(T("Stays on the old PDF"), "a view staying on the old PDF");
    await previewsDrawn(".pdf-replace-pages");
    await c.shot("replace-en-default");
    await c.checkNoPageScroll("replace");
    // The whole band (not only this arrangement): members' own content is listed, not changed.
    await c.evaluate(`document.querySelector(".pdf-scope input").click(); true`);
    await c.waitFor(T("Members' own content"), "members' content listed");
    await previewsDrawn(".pdf-replace-pages");
    await c.scrollTo(".pdf-replace-pages");
    await c.shot("replace-en-pages");
    await c.scrollTo(".pdf-personal");
    await c.shot("replace-en-personal");
    // Old page 3 → new page 2: nothing stays on the old PDF.
    await choose('select[aria-label="New page for old page 3"]', 2);
    await c.waitFor(T("PDF views staying on the old PDF: 0."), "the explicit mapping");
    await previewsDrawn(".pdf-replace-pages");
    await toTop(c);
    await c.scrollTo(".pdf-mapping");
    await c.shot("replace-en-mapped");
    await c.evaluate(
      `document.querySelector(".pdf-replace .form-actions button.primary").click(); true`,
    );
    await c.waitFor(`document.querySelector(".pdf-replace") === null`, "the replace screen closed");
    await c.waitFor(T("replaced in the band's pages"), "the Undo notice");

    // --- M3.5b part 2: members' notes still on the old PDF, one member at a time ---------------
    await c.waitFor(`document.querySelector(".pdf-personal-old table") !== null`, "members' notes");
    await c.waitFor(T("The band pages now show the new PDF"), "the intro");
    if (await c.evaluate(`document.body.textContent.toLowerCase().includes("move all")`))
      throw new Error("a batch move must not exist");
    await c.shot("personal-en-after-replace");
    await c.checkNoPageScroll("members' notes after the replacement");
    const RAO = "Move the notes of Member Rao on “Synthetic Song 7 (PDF)” to a new PDF";
    const NAVUSKA = "Move the notes of Member Navuska on “Synthetic Song 7 (PDF)” to a new PDF";
    const hasLabel = (label) =>
      c.evaluate(`document.querySelector(${js(`[aria-label="${label}"]`)}) !== null`);
    await c.clickLabel(RAO);
    await c.waitFor(`document.querySelector(".pdf-move") !== null`, "the move screen");
    await c.waitFor(T("This changes the own content of Member Rao"), "the member warning");
    await c.waitFor(T("shown by the band pages now"), "the suggested PDF");
    await c.waitFor(T("Views staying on the old PDF: 0."), "the move preview");
    await previewsDrawn(".pdf-move .pdf-replace-pages");
    await c.shot("move-en-rao");
    await c.checkNoPageScroll("move");
    await c.scrollTo(".pdf-move .pdf-mapping");
    await c.shot("move-en-rao-views");
    await c.evaluate(
      `document.querySelector(".pdf-move .form-actions button.primary").click(); true`,
    );
    await c.waitFor(T("now use “synthetic-chart-v2.pdf”"), "the move");
    await c.waitFor(T("moved off PDF “chart-zun-1.pdf”"), "the Undo notice of the move");
    if (await hasLabel(RAO)) throw new Error("Member Rao's item is still listed");
    if (!(await hasLabel(NAVUSKA))) throw new Error("Member Navuska's item was touched");
    await c.shot("personal-en-moved");
    // Member Navuska's view shows old page 4: no counterpart in a two-page PDF, kept.
    await c.clickLabel(NAVUSKA);
    await c.waitFor(`document.querySelector(".pdf-move") !== null`, "the move screen");
    await c.waitFor(T("Stays on the old PDF"), "the kept view");
    await c.waitFor(T("nothing would change"), "nothing to move");
    if (
      !(await c.evaluate(
        `document.querySelector(".pdf-move .form-actions button.primary").disabled`,
      ))
    )
      throw new Error("a move that changes nothing can be applied");
    await c.scrollTo(".pdf-move .pdf-mapping");
    await c.shot("move-en-navuska-kept");
    await choose('.pdf-move select[aria-label="New page for old page 4"]', 2);
    await c.waitFor(T("Views staying on the old PDF: 0."), "the explicit mapping");
    await previewsDrawn(".pdf-move .pdf-replace-pages");
    await c.scrollTo(".pdf-move .pdf-mapping");
    await c.shot("move-en-navuska-mapped");
    await c.evaluate(`document.querySelector(".pdf-move .link-button").click(); true`);
    await c.waitFor(`document.querySelector(".pdf-personal-old table") !== null`, "the list");
    // Undo Member Rao's move (the App's notice): listed again.
    await c.evaluate(`document.querySelector(".notice-with-action button").click(); true`);
    await c.waitFor(T("Undone:"), "the undo");
    await c.waitFor(`document.querySelector(${js(`[aria-label="${RAO}"]`)}) !== null`, "Rao again");
    await c.shot("personal-en-move-undone");
    await c.clickText(".pdf-personal-old .form-actions button", "Done");
    await c.waitFor(`document.querySelector(".page-list") !== null`, "the page list");
    await c.waitFor(T("PDF “synthetic-chart-v2.pdf”"), "the pages on the new PDF");
    await c.shot("pages-en-replaced");
    // The same list in Settings → Sheets/PDFs (all old PDFs).
    await c.evaluate(`document.querySelectorAll(".sidebar button")[3].click(); true`);
    await c.waitFor(`document.querySelector(".pdf-personal-old table") !== null`, "settings list");
    await c.scrollTo(".pdf-personal-old");
    await c.shot("settings-en-personal");
    await undoReplacement();
    await openPages("Synthetic Song 7 (PDF)");
    await c.waitFor(T("PDF “chart-zun-1.pdf”"), "the pages back on the old PDF");
    await c.shot("pages-en-replace-undone");

    // --- Settings: the band's PDFs, unused ones read-only ----------------------------------------
    await c.evaluate(`document.querySelectorAll(".sidebar button")[3].click(); true`);
    await c.waitFor(`document.querySelector(".pdf-table") !== null`, "the PDF list");
    await c.waitFor(T("synthetic-chart-v2.pdf"), "the unused PDF");
    await c.scrollTo(".pdf-assets");
    await c.shot("settings-en-pdfs");
    await c.clickLabel("Replace “chart-vemo-2.pdf”");
    await c.waitFor(`document.querySelector(".pdf-replace") !== null`, "the replace screen");
    await choosePdf("synthetic-sheet-v1.pdf");
    await c.waitFor(`document.querySelector(".pdf-mapping") !== null`, "the mapping");
    await previewsDrawn(".pdf-replace-pages");
    await c.shot("settings-en-replace");
    await c.clickText(".pdf-replace .form-actions button", "Cancel");
    await c.waitFor(`document.querySelector(".pdf-table") !== null`, "the PDF list again");

    // --- Every UI language at 900×600 ----------------------------------------------------------
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["de", "fr", "it", "es", "en"]) {
      await c.setLocale(locale);
      await openPages("Vindoro");
      await openAddDialog();
      await choosePdf("synthetic-sheet-v1.pdf");
      await previewsDrawn("dialog[open]");
      await c.checkNoPageScroll(`add ${locale} 900x600`);
      await c.shot(`add-${locale}-900x600`);
      await c.evaluate(
        `document.querySelector("dialog[open] .form-actions button:not(.primary)").click(); true`,
      );
      await c.waitFor(`document.querySelector("dialog[open]") === null`, "the dialog to close");
      await openPages("Synthetic Song 7 (PDF)");
      await c.waitFor(`[...document.querySelectorAll(".page-list button")].length > 0`, "the list");
      await c.waitFor(
        `document.querySelectorAll(".page-row").length > 0 && document.querySelector(".page-preview") !== null && [...document.querySelectorAll(".page-preview")].some((e) => e.textContent.includes("chart-zun-1.pdf"))`,
        "PDF rows",
      );
      await c.shot(`pages-${locale}-900x600`);
      await c.evaluate(`(() => {
        const row = [...document.querySelectorAll(".page-row")].find((r) => r.querySelector(".page-preview").textContent.includes("chart-zun-1.pdf"));
        const buttons = [...row.querySelectorAll(".page-actions button")];
        buttons[buttons.length - 2].click();
        return true;
      })()`);
      await c.waitFor(`document.querySelector(".pdf-replace") !== null`, "the replace screen");
      await choosePdf("synthetic-chart-v2.pdf");
      await c.evaluate(`document.querySelector(".pdf-scope input").click(); true`);
      await c.waitFor(`document.querySelector(".pdf-personal") !== null`, "the whole band");
      await previewsDrawn(".pdf-replace-pages");
      await c.checkNoPageScroll(`replace ${locale} 900x600`);
      await c.shot(`replace-${locale}-900x600`);
      await c.scrollTo(".pdf-replace-pages");
      await c.shot(`replace-${locale}-900x600-pages`);
      await c.scrollTo(".pdf-personal");
      await c.shot(`replace-${locale}-900x600-personal`);
      // Apply (old page 3 → new page 2: no band page of Song 7 stays on the old PDF, so the
      // members' views are listed): members' notes, then one item's move screen; undone through
      // IPC.
      await toTop(c);
      await choose(".pdf-mapping tbody tr:nth-child(3) select", 2);
      await c.waitFor(
        `document.querySelector(".pdf-replace .pdf-summary")?.textContent.includes(": 0.")`,
        "the explicit mapping",
      );
      await c.evaluate(
        `document.querySelector(".pdf-replace .form-actions button.primary").click(); true`,
      );
      await c.waitFor(
        `document.querySelector(".pdf-personal-old table") !== null`,
        "members' notes",
      );
      await c.checkNoPageScroll(`members' notes ${locale} 900x600`);
      await c.shot(`personal-${locale}-900x600`);
      await c.evaluate(`document.querySelector(".pdf-personal-old tbody button").click(); true`);
      await c.waitFor(
        `document.querySelector(".pdf-move .pdf-summary") !== null`,
        "the move preview",
      );
      await previewsDrawn(".pdf-move .pdf-replace-pages");
      await c.checkNoPageScroll(`move ${locale} 900x600`);
      await c.shot(`move-${locale}-900x600`);
      await c.scrollTo(".pdf-move .pdf-replace-pages");
      await c.shot(`move-${locale}-900x600-views`);
      await c.evaluate(`document.querySelector(".pdf-move .link-button").click(); true`);
      await c.waitFor(`document.querySelector(".pdf-personal-old table") !== null`, "the list");
      await c.evaluate(
        `document.querySelector(".pdf-personal-old .form-actions button.primary").click(); true`,
      );
      await c.waitFor(`document.querySelector(".page-list") !== null`, "the list again");
      await undoReplacement();
      await c.evaluate(`document.querySelectorAll(".sidebar button")[3].click(); true`);
      await c.waitFor(`document.querySelector(".pdf-table") !== null`, "the PDF list");
      await c.scrollTo(".pdf-assets");
      await c.checkNoPageScroll(`settings ${locale} 900x600`);
      await c.shot(`settings-${locale}-900x600-pdfs`);
    }
  },

  async canvas(c, root) {
    const js = JSON.stringify;
    const T = c.textIncludes;
    const files = path.join(root, "files");
    const pick = (name) =>
      fs.writeFileSync(path.join(files, "pick.txt"), name === null ? "" : path.join(files, name));
    const band = (await c.ipc("list_bands"))[0].id;
    const arrangementId = path.basename(
      byPrefix(path.join(FIXTURES, "small", "arrangements"), VINDORO_ARRANGEMENT),
      ".json",
    );
    const pageList = () => c.ipc("page_list", { bandId: band, arrangementId });
    /** Library → song "Vindoro" → its arrangement's pages (any UI language). */
    const openPages = async () => {
      await c.evaluate(`document.querySelectorAll(".sidebar button")[0].click(); true`);
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
      await c.evaluate(`(() => {
        const b = [...document.querySelectorAll("table.songs .link-button")].find((e) => e.textContent === "Vindoro");
        if (!b) throw new Error("no song Vindoro");
        b.click();
        return true;
      })()`);
      await c.waitFor(
        `document.querySelector(".arrangement-actions button.primary") !== null`,
        "the song",
      );
      await c.evaluate(
        `document.querySelector(".arrangement-actions button.primary").click(); true`,
      );
      await c.waitFor(`document.querySelector(".page-list") !== null`, "the page list");
      await sleep(300);
    };
    const editorReady = async () => {
      await c.waitFor(
        `document.querySelector(".page-editor .cs-canvas-editor") !== null`,
        "the canvas editor",
      );
      await sleep(500);
    };
    /** Opens the page `pageId` from the list (any UI language). */
    const openPage = async (pageId) => {
      const index = (await pageList()).pages.findIndex((p) => p.id === pageId);
      if (index < 0) throw new Error(`page ${pageId} is not in the list`);
      await c.evaluate(
        `document.querySelectorAll(".page-list .page-row .page-actions button.primary")[${index}].click(); true`,
      );
      await editorReady();
    };
    const detail = (pageId) => c.ipc("page_detail", { bandId: band, pageId });
    const elementsOf = (page) => page?.document.blocks.flatMap((b) => b.elements ?? []) ?? [];
    /** Polls the autosaved draft until `pred(elements)` holds (the autosave is debounced). */
    const waitDraft = async (pageId, pred, what) => {
      let last = null;
      for (let i = 0; i < 75; i++) {
        last = elementsOf((await detail(pageId)).draft?.page);
        if (pred(last)) return last;
        await sleep(200);
      }
      throw new Error(`timeout waiting for the draft: ${what} (${js(last)})`);
    };
    /** A viewport point on canvas element `i` that hits that element (not one above it). */
    const pointOn = (i) =>
      c.evaluate(`(() => {
        const el = document.querySelector('.page-editor .cs-canvas-element[data-cs-index="${i}"]');
        if (!el) throw new Error("no element ${i}");
        const r = el.getBoundingClientRect();
        const steps = [0.5, 0.3, 0.7, 0.15, 0.85, 0.05, 0.95];
        for (const fy of steps) {
          for (const fx of steps) {
            const x = r.left + r.width * fx, y = r.top + r.height * fy;
            if (document.elementFromPoint(x, y) === el) return { x, y };
          }
        }
        throw new Error("element ${i} is covered");
      })()`);
    const centerOf = (selector) =>
      c.evaluate(`(() => {
        const r = document.querySelector(${js(selector)}).getBoundingClientRect();
        return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
      })()`);
    /** A real mouse drag (pointer events in the webview) in small steps. */
    const drag = async (from, dx, dy) => {
      const mouse = (type, x, y, extra = {}) =>
        c.send("Input.dispatchMouseEvent", { type, x, y, button: "left", ...extra });
      await mouse("mouseMoved", from.x, from.y, { button: "none" });
      await mouse("mousePressed", from.x, from.y, { buttons: 1, clickCount: 1 });
      for (let s = 1; s <= 8; s++)
        await mouse("mouseMoved", from.x + (dx * s) / 8, from.y + (dy * s) / 8, { buttons: 1 });
      await mouse("mouseReleased", from.x + dx, from.y + dy, { buttons: 0, clickCount: 1 });
      await sleep(300);
    };
    const imageDrawn = () =>
      c.waitFor(
        `document.querySelector('.page-editor .desktop-image[data-image-state="ready"] canvas') !== null`,
        "the image drawn from its bytes",
      );
    /** The PDF view is drawn by pdf.js: a second canvas next to the image's. */
    const pdfDrawn = () =>
      c.waitFor(
        `document.querySelectorAll(".page-editor .cs-canvas-page canvas").length >= 2`,
        "the PDF view drawn",
      );
    const selected = (i) =>
      c.evaluate(
        `document.querySelector('.page-editor .cs-canvas-element[data-cs-index="${i}"]')?.classList.contains("cs-canvas-selected") === true`,
      );
    const kinds = (els) => els.map((e) => e.kind.type).join(",");
    const boxText = (els) =>
      els[0].kind.lines.map((l) => l.spans.map((s) => s.text).join("")).join("\n");
    const LONG =
      " plus synthetic words that run far past the right edge of this small text box".repeat(2);
    /** The canvas editor's own undo (Ctrl+Z inside the editor, never the library undo). */
    const canvasUndo = async () => {
      await c.evaluate(`document.querySelector(".page-editor .cs-canvas-editor").focus(); true`);
      await c.key("z", "KeyZ", 90, 2);
      await sleep(300);
    };

    // --- A new canvas page --------------------------------------------------------------------
    await c.setLocale("en");
    await openPages();
    const before = new Set((await pageList()).pages.map((p) => p.id));
    await c.shot("pages-en-list");
    await c.clickText("button", "Add canvas page");
    await editorReady();
    const created = (await pageList()).pages.filter((p) => !before.has(p.id));
    if (created.length !== 1 || created[0].layout !== "canvas")
      throw new Error(`not one new canvas page: ${js(created)}`);
    const pageId = created[0].id;
    await c.shot("editor-en-empty");
    await c.checkNoPageScroll("canvas editor en");

    // --- A text box ---------------------------------------------------------------------------
    await c.evaluate(`document.querySelector(".page-editor .cs-canvas-add-text").click(); true`);
    await c.waitFor(
      `document.querySelector(".page-editor .cs-canvas-text-edit .ProseMirror") !== null`,
      "the text box editor",
    );
    await c.evaluate(
      `document.querySelector(".page-editor .cs-canvas-text-edit .ProseMirror").focus(); true`,
    );
    await c.send("Input.insertText", { text: "Synthetic box text" });
    await sleep(200);
    await c.key("Escape", "Escape", 27);
    await waitDraft(
      pageId,
      (els) => kinds(els) === "text_box" && boxText(els) === "Synthetic box text",
      "the text box",
    );

    // --- An image: cancelled, refused, added ---------------------------------------------------
    const addImage = () =>
      c.evaluate(`document.querySelector(".page-editor .cs-canvas-add-image").click(); true`);
    pick(null);
    await addImage();
    await c.waitFor(T("No image was chosen."), "the cancel notice");
    pick("not-an-image.png");
    await addImage();
    await c.waitFor(T("The file is not a PNG or JPEG image."), "the refusal");
    await c.shot("editor-en-image-refused");
    pick("synthetic-picture.png");
    await addImage();
    await c.waitFor(T("“synthetic-picture.png” was added to the band's files"), "the image");
    await imageDrawn();
    const withImage = await waitDraft(
      pageId,
      (els) => kinds(els) === "text_box,image",
      "the image element",
    );
    // Placed at its natural size, centred on the 1500×1080 canvas (M3.7a: 1 image px = 1 canvas
    // px, only scaled down when larger than the canvas): x 510, y 380, 480×320.
    const img = withImage[1];
    if (img.x !== 510 || img.y !== 380 || img.w !== 480 || img.h !== 320)
      throw new Error(`image placed at ${js(img)}, expected x 510, y 380, 480×320`);
    await c.shot("editor-en-image");

    // --- Move and resize --------------------------------------------------------------------------
    // The new image sits in the middle at its natural size: first smaller by the bottom handle
    // (the aspect ratio is kept), then moved. Before the PDF view is added: that view fills the
    // canvas height in the middle and would cover the whole image.
    await c.evaluate(
      `document.querySelector('.page-editor .cs-canvas-element[data-cs-index="1"]').focus(); true`,
    );
    await c.waitFor(
      `document.querySelector('.page-editor .cs-canvas-element[data-cs-index="1"].cs-canvas-selected') !== null && document.querySelector(".page-editor .cs-canvas-handle-s") !== null`,
      "the image selected",
    );
    await drag(await centerOf(".page-editor .cs-canvas-handle-s"), 0, -50);
    const resized = await waitDraft(
      pageId,
      (els) =>
        els[1].w < withImage[1].w && els[1].h < withImage[1].h && els[1].y === withImage[1].y,
      "the resized image",
    );
    if (Math.abs(resized[1].w / resized[1].h - 1.5) > 0.05)
      throw new Error(`the image lost its aspect ratio while resized: ${js(resized[1])}`);
    await drag(await pointOn(1), 40, 30);
    const moved = await waitDraft(
      pageId,
      (els) => els[1].x > resized[1].x && els[1].y > resized[1].y && els[1].w === resized[1].w,
      "the moved image",
    );
    if (!(await selected(1))) throw new Error("the dragged image is not selected");
    await c.shot("editor-en-moved-resized");

    // --- A PDF view -----------------------------------------------------------------------------
    await c.evaluate(`document.querySelector(".page-editor .cs-canvas-add-pdf").click(); true`);
    await c.waitFor(`document.querySelector("dialog[open] .pdf-view-add") !== null`, "the dialog");
    await c.waitFor(`document.querySelector("dialog[open] .pdf-choices") !== null`, "the PDFs");
    await c.evaluate(`(() => {
      const l = [...document.querySelectorAll("dialog[open] .pdf-choices label")].find((e) => e.querySelector(".pdf-name").textContent === "chart-zun-1.pdf");
      if (!l) throw new Error("no PDF chart-zun-1.pdf");
      l.querySelector("input").click();
      return true;
    })()`);
    await c.waitFor(
      `document.querySelector("dialog[open] .pdf-view-page input") !== null`,
      "the page field",
    );
    await c.typeInto("dialog[open] .pdf-view-page input", "99");
    await c.waitFor(
      `document.querySelector("dialog[open] .pdf-view-page.invalid") !== null && document.querySelector("dialog[open] button[type=submit]").disabled`,
      "the page error",
    );
    await c.shot("pdf-view-en-page-error");
    await c.typeInto("dialog[open] .pdf-view-page input", "2");
    await c.waitFor(
      `(() => { const p = [...document.querySelectorAll("dialog[open] .pdf-preview")]; return p.length > 0 && p.every((x) => x.querySelector("canvas") !== null); })()`,
      "the PDF preview",
    );
    await c.shot("pdf-view-en-dialog");
    await c.evaluate(`document.querySelector("dialog[open] button[type=submit]").click(); true`);
    await c.waitFor(`document.querySelector("dialog[open]") === null`, "the dialog to close");
    await c.waitFor(T("A view of page 2 of “chart-zun-1.pdf” was placed on the page."), "notice");
    await pdfDrawn();
    const three = await waitDraft(
      pageId,
      (els) => kinds(els) === "text_box,image,pdf_view",
      "the PDF view",
    );
    if (three[2].kind.pdf_pages.join() !== "2") throw new Error("the PDF view shows another page");
    await c.shot("editor-en-three-elements");

    // --- Layer, undo -----------------------------------------------------------------------------
    // The image's stacking order: it starts above the text box (below the PDF view); "To back"
    // puts it below both. Selected again by keyboard focus (the new PDF view was selected).
    await c.evaluate(
      `document.querySelector('.page-editor .cs-canvas-element[data-cs-index="1"]').focus(); true`,
    );
    await c.waitFor(
      `document.querySelector('.page-editor .cs-canvas-element[data-cs-index="1"].cs-canvas-selected') !== null`,
      "the image selected again",
    );
    const zBefore = moved[1].z;
    await c.evaluate(`document.querySelector(".page-editor .cs-canvas-back").click(); true`);
    await waitDraft(
      pageId,
      (els) => els[1].z < els[0].z && els[1].z < els[2].z,
      "the image at the back",
    );
    await c.shot("editor-en-image-back");
    // Ctrl+Z inside the editor: the layer change goes, the library undo is untouched.
    const historyBefore = (await c.ipc("undo_history", { bandId: band, limit: 1 }))[0]?.id;
    await canvasUndo();
    await waitDraft(pageId, (els) => els[1].z === zBefore, "the layer change undone");
    if ((await c.ipc("undo_history", { bandId: band, limit: 1 }))[0]?.id !== historyBefore)
      throw new Error("Ctrl+Z in the canvas editor ran the library undo");

    // --- A fit problem: the text box overflows ------------------------------------------------
    await c.evaluate(
      `document.querySelector('.page-editor .cs-canvas-element[data-cs-index="0"]').focus(); true`,
    );
    await c.key("Enter", "Enter", 13);
    await c.waitFor(
      `document.querySelector(".page-editor .cs-canvas-text-edit .ProseMirror") !== null`,
      "the text box editor again",
    );
    await c.evaluate(
      `document.querySelector(".page-editor .cs-canvas-text-edit .ProseMirror").focus(); true`,
    );
    await c.key("End", "End", 35, 2); // Ctrl+End
    await c.send("Input.insertText", { text: LONG });
    await sleep(200);
    await c.key("Escape", "Escape", 27);
    await waitDraft(pageId, (els) => boxText(els).includes("plus synthetic"), "the long text");
    await c.waitFor(T("Text box 1: line 1 is"), "the element's fit problem");
    await c.shot("editor-en-problem");
    await c.scrollTo(".fit-panel");
    await c.shot("editor-en-problem-list");
    await c.clickText("button", "Finish page");
    await c.waitFor(
      `document.querySelector("dialog[open][aria-labelledby='fit-dialog-title']") !== null`,
      "the fit dialog",
    );
    await c.shot("fit-dialog-en");
    await c.clickText("dialog button", "Fix it now");
    await c.waitFor(`document.querySelector("dialog[open]") === null`, "the dialog to close");
    // "Fix it now" selects the element with the problem.
    await c.waitFor(
      `document.querySelector('.page-editor .cs-canvas-element[data-cs-index="0"]')?.classList.contains("cs-canvas-selected") === true`,
      "the text box selected",
    );
    await c.shot("editor-en-fix-selected");
    await canvasUndo();
    await waitDraft(pageId, (els) => boxText(els) === "Synthetic box text", "the text undone");
    await c.waitFor(T("Fits the stage."), "the fit");

    // --- Finish, then Undo ----------------------------------------------------------------------
    await c.clickText("button", "Finish page");
    await c.waitFor(`document.querySelector(".page-list") !== null`, "the list after finishing");
    await c.waitFor(T("saved for the band"), "the undo notice of the finish");
    const finished = await detail(pageId);
    if (
      finished.draft !== null ||
      kinds(elementsOf(finished.library)) !== "text_box,image,pdf_view"
    )
      throw new Error("the finished page is not the library version");
    const finishedDoc = finished.library.document;
    await c.shot("pages-en-canvas-finished");
    await c.evaluate(`document.querySelector(".notice-with-action button").click(); true`);
    await c.waitFor(T("Undone:"), "the undo");
    for (let i = 0; i < 50; i++) {
      if (elementsOf((await detail(pageId)).library).length === 0) break;
      if (i === 49) throw new Error("the undo did not restore the empty page");
      await sleep(200);
    }
    await c.shot("pages-en-canvas-undone");

    // --- Every UI language at 900×600: the finished page plus an unfit draft -------------------
    let d = await detail(pageId);
    if (d.draft !== null) await c.ipc("discard_draft", { bandId: band, pageId });
    d = await detail(pageId);
    await c.ipc("save_draft", {
      bandId: band,
      pageId,
      baseRevision: d.revision,
      document: js(finishedDoc),
    });
    await c.ipc("finish_page", { bandId: band, pageId, expectedRevision: d.revision });
    d = await detail(pageId);
    const unfit = JSON.parse(js(finishedDoc));
    const box = unfit.blocks.flatMap((b) => b.elements ?? [])[0];
    box.kind.lines[0].spans[0].text += LONG;
    await c.ipc("save_draft", {
      bandId: band,
      pageId,
      baseRevision: d.revision,
      document: js(unfit),
    });
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["en", "de", "fr", "it", "es"]) {
      await c.setLocale(locale);
      await openPages();
      await c.checkNoPageScroll(`page list ${locale} 900x600`);
      await c.shot(`pages-${locale}-900x600`);
      await openPage(pageId);
      await imageDrawn();
      await pdfDrawn();
      await c.waitFor(
        `document.querySelector(".fit-panel .fit-problems button") !== null`,
        "the element problem",
      );
      await c.checkNoPageScroll(`canvas editor ${locale} 900x600`);
      // The toolbar stays one row: the page keeps room in the editor area.
      const room = await c.evaluate(
        `document.querySelector(".page-editor .editor-scroll").clientHeight`,
      );
      if (room < 200) throw new Error(`canvas editor ${locale} 900x600: only ${room} px high`);
      await c.shot(`editor-${locale}-900x600`);
      await c.scrollTo(".fit-panel");
      await c.checkNoPageScroll(`fit panel ${locale} 900x600`);
      await c.shot(`editor-${locale}-900x600-problems`);
      await c.evaluate(`document.querySelector(".page-editor .cs-canvas-add-pdf").click(); true`);
      await c.waitFor(`document.querySelector("dialog[open] .pdf-view-add") !== null`, "dialog");
      await c.waitFor(`document.querySelector("dialog[open] .pdf-choices") !== null`, "PDFs");
      await c.evaluate(`document.querySelector("dialog[open] .pdf-choices input").click(); true`);
      await c.waitFor(
        `(() => { const p = [...document.querySelectorAll("dialog[open] .pdf-preview")]; return p.length > 0 && p.every((x) => x.querySelector("canvas") !== null); })()`,
        "the PDF preview",
      );
      await c.checkNoPageScroll(`PDF view dialog ${locale} 900x600`);
      await c.shot(`pdf-view-${locale}-900x600`);
      await c.key("Escape", "Escape", 27);
      await c.waitFor(`document.querySelector("dialog[open]") === null`, "the dialog to close");
    }
  },

  async chordpro(c, root) {
    const js = JSON.stringify;
    const T = c.textIncludes;
    const out = path.join(root, "export");
    const saveTo = (file) => fs.writeFileSync(path.join(root, "save.txt"), file ?? "");
    const band = (await c.ipc("list_bands"))[0].id;
    const arrangementId = path.basename(
      byPrefix(path.join(FIXTURES, "small", "arrangements"), VINDORO_ARRANGEMENT),
      ".json",
    );
    const pageList = () => c.ipc("page_list", { bandId: band, arrangementId });
    /** Library → song "Vindoro" → its arrangement's pages (any UI language). */
    const openPages = async () => {
      await c.evaluate(`document.querySelectorAll(".sidebar button")[0].click(); true`);
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
      await c.evaluate(`(() => {
        const b = [...document.querySelectorAll("table.songs .link-button")].find((e) => e.textContent === "Vindoro");
        if (!b) throw new Error("no song Vindoro");
        b.click();
        return true;
      })()`);
      await c.waitFor(
        `document.querySelector(".arrangement-actions button.primary") !== null`,
        "the song",
      );
      await c.evaluate(
        `document.querySelector(".arrangement-actions button.primary").click(); true`,
      );
      await c.waitFor(`document.querySelector(".page-list") !== null`, "the page list");
      await sleep(300);
    };
    /** "Export as ChordPro…" (the last action above the page list, any UI language). */
    const exportButton = `document.querySelector(".pages .section-head button:last-of-type")`;
    const clickExport = async () => {
      await c.waitFor(`!${exportButton}.disabled`, "the export action");
      await c.evaluate(`${exportButton}.click(); true`);
    };
    /** The written file: starts with `{title:`, one `{new_page}` per page break. */
    const checkFile = (file, pages) => {
      if (!fs.existsSync(file)) throw new Error(`${file} was not written`);
      const text = fs.readFileSync(file, "utf8");
      if (!text.startsWith("{title:")) throw new Error(`${file} does not start with {title:`);
      const breaks = text.split("\n").filter((l) => l === "{new_page}").length;
      if (pages > 1 && breaks !== pages - 1)
        throw new Error(`${file}: ${breaks} {new_page} lines for ${pages} pages`);
      if (text.includes("\r")) throw new Error(`${file} has CR line endings`);
      return text;
    };

    // --- Cancelled, then written ----------------------------------------------------------------
    await c.setLocale("en");
    await openPages();
    const pages = (await pageList()).pages;
    if (pages.length < 2) throw new Error(`Vindoro has ${pages.length} pages, expected several`);
    if (!(await c.evaluate(`${exportButton}.textContent === "Export as ChordPro…"`)))
      throw new Error("no “Export as ChordPro…” action above the page list");
    await c.shot("pages-en-list");
    saveTo(null);
    await clickExport();
    await c.waitFor(T("Export cancelled. No file was written."), "the cancel notice");
    if (fs.readdirSync(out).length !== 0) throw new Error("a cancelled export wrote a file");
    const target = path.join(out, "Vindoro - Standard.cho");
    saveTo(target);
    await clickExport();
    await c.waitFor(T("“Vindoro - Standard.cho” was written."), "the export notice");
    const first = checkFile(target, pages.length);
    await c.checkNoPageScroll("export notice en");
    await c.shot("pages-en-exported");
    // Nothing in the library changed: same pages, no undo entry for the export.
    if (js((await pageList()).pages) !== js(pages)) throw new Error("the export changed the pages");

    // --- Warnings: a local draft on page 2, a canvas page with a text box and a PDF view --------
    const page2 = pages[1].id;
    let d = await c.ipc("page_detail", { bandId: band, pageId: page2 });
    const draftDoc = {
      schema: "cs.page/1",
      blocks: [
        {
          type: "lyrics",
          lines: [
            { spans: [{ text: "Synthetic draft line", voice: null, bold: false }], chords: [] },
          ],
        },
      ],
    };
    await c.ipc("save_draft", {
      bandId: band,
      pageId: page2,
      baseRevision: d.revision,
      document: js(draftDoc),
    });
    const pdf = (await c.ipc("asset_list", { bandId: band })).find(
      (a) => a.originalName === "chart-zun-1.pdf",
    );
    if (!pdf) throw new Error("no chart-zun-1.pdf in the fixture");
    const created = await c.ipc("create_canvas_page", { bandId: band, arrangementId });
    const canvasId = created.value.pageId;
    d = await c.ipc("page_detail", { bandId: band, pageId: canvasId });
    const canvasDoc = {
      schema: "cs.page/1",
      blocks: [
        {
          type: "canvas",
          elements: [
            {
              x: 60,
              y: 60,
              w: 700,
              h: 200,
              z: 0,
              kind: {
                type: "text_box",
                lines: [
                  { spans: [{ text: "Synthetic box", voice: null, bold: false }], chords: [] },
                ],
              },
            },
            {
              x: 900,
              y: 40,
              w: 500,
              h: 700,
              z: 1,
              kind: {
                type: "pdf_view",
                asset: pdf.hash,
                pdf_pages: [1],
                fit: "page",
                rotation: 0,
                zoom_percent: 100,
              },
            },
          ],
        },
      ],
    };
    await c.ipc("save_draft", {
      bandId: band,
      pageId: canvasId,
      baseRevision: d.revision,
      document: js(canvasDoc),
    });
    await c.ipc("finish_page", { bandId: band, pageId: canvasId, expectedRevision: d.revision });
    const n = pages.length + 1;
    await openPages();
    const warned = path.join(out, "with-warnings.cho");
    saveTo(warned);
    await clickExport();
    await c.waitFor(T("“with-warnings.cho” was written."), "the export notice with warnings");
    for (const text of [
      "Not everything is in the file:",
      "Page 2 has unfinished changes on this computer: the band's version was exported.",
      `Page ${n} is a canvas page: its text box was written as plain lines.`,
      `Page ${n}: a PDF view is not in the file.`,
    ])
      await c.waitFor(T(text), `the warning “${text}”`);
    const text = checkFile(warned, n);
    if (text.includes("Synthetic draft line")) throw new Error("the draft was exported");
    if (!text.includes("Synthetic box")) throw new Error("the canvas text box is missing");
    if (!text.startsWith(first.slice(0, first.indexOf("{new_page}"))))
      throw new Error("page 1 differs between the two exports");
    await c.checkNoPageScroll("export warnings en");
    await c.shot("pages-en-warnings");

    // --- A target inside the app's data folder is refused --------------------------------------
    const inside = path.join(root, "data", "inside.cho");
    saveTo(inside);
    await clickExport();
    await c.waitFor(T("This folder belongs to the app's library."), "the refusal");
    if (fs.existsSync(inside)) throw new Error("the export wrote into the data folder");
    if (await c.evaluate(T(root))) throw new Error("the refusal shows the path");
    await c.shot("pages-en-refused");

    // --- The same export from the song editor's arrangement row (M3.7c) -----------------------
    await c.evaluate(`document.querySelectorAll(".sidebar button")[0].click(); true`);
    await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
    await c.clickText("table.songs .link-button", "Vindoro");
    await c.waitFor(`document.querySelector(".arrangement-export") !== null`, "the row's export");
    const fromEditor = path.join(out, "from-editor.cho");
    saveTo(fromEditor);
    await c.evaluate(`document.querySelector(".arrangement-export").click(); true`);
    await c.waitFor(
      `document.querySelector(".arrangement-notice")?.textContent.includes("“from-editor.cho” was written.")`,
      "the export notice in the song editor",
    );
    checkFile(fromEditor, n);
    await c.checkNoPageScroll("song editor export en");
    await c.shot("editor-en-exported");

    // --- Every UI language at 900×600: the notice with the warnings ----------------------------
    await c.send("Emulation.setDeviceMetricsOverride", {
      width: 900,
      height: 600,
      deviceScaleFactor: 1,
      mobile: false,
    });
    for (const locale of ["en", "de", "fr", "it", "es"]) {
      await c.setLocale(locale);
      await openPages();
      await c.checkNoPageScroll(`page list ${locale} 900x600`);
      const file = path.join(out, `Vindoro ${locale}.cho`);
      saveTo(file);
      await clickExport();
      await c.waitFor(
        `document.querySelector(".pages .notice-success") !== null && ${T(`Vindoro ${locale}.cho`)}`,
        `the export notice (${locale})`,
      );
      checkFile(file, n);
      const lines = await c.evaluate(
        `document.querySelectorAll(".pages .notice-success .notice-lines p").length`,
      );
      if (lines < 5) throw new Error(`${locale}: only ${lines} lines in the export notice`);
      await c.checkNoPageScroll(`export notice ${locale} 900x600`);
      await c.shot(`pages-${locale}-900x600-exported`);
    }
  },

  async teleprompter(c0, root, app, dir) {
    /** 900×600 limits for the compact banners (M3.7c before: 240 px banners, 221 px stage). */
    const BANNERS_MAX = 100;
    const STAGE_MIN = 330;
    const js = JSON.stringify;
    let c = c0;
    const band = (await c.ipc("list_bands"))[0].id;
    const SHOW = "Show 1 Zarn";
    const RENAMED = "Synthetic Renamed Show";
    const show = (await c.ipc("show_list", { bandId: band })).find((s) => s.name === SHOW);
    if (!show) throw new Error(`no show ${SHOW} in the fixture`);
    const state = () => c.ipc("teleprompter_state", { bandId: band });
    const pos = (s) => js(s.position);
    const openShow = async (name) => {
      await c.evaluate(`document.querySelectorAll(".sidebar button")[1].click(); true`);
      await c.waitFor(`document.querySelector("#sets-title") !== null`, "Sets & Shows");
      await c.waitFor(
        `[...document.querySelectorAll(".sets .link-button")].some((e) => e.textContent.trim() === ${js(name)})`,
        `the show ${name} in the list`,
      );
      await c.clickText(".sets .link-button", name);
      await c.waitFor(
        `document.querySelector(".show-teleprompter button") !== null`,
        "the show with its teleprompter button",
      );
    };
    /** A key held for `ms` (short press: page, long press ≥ 600 ms: song). */
    const press = async (w, key, vk, ms = 120) => {
      const code = key;
      await w.send("Input.dispatchKeyEvent", {
        type: "keyDown",
        key,
        code,
        windowsVirtualKeyCode: vk,
      });
      await sleep(ms);
      await w.send("Input.dispatchKeyEvent", {
        type: "keyUp",
        key,
        code,
        windowsVirtualKeyCode: vk,
      });
      await sleep(400);
    };
    const PAGE_DOWN = ["PageDown", 34];
    const PAGE_UP = ["PageUp", 33];
    const RIGHT = ["ArrowRight", 39];
    const LEFT = ["ArrowLeft", 37];
    /** Waits until the engine's state satisfies `ok` (read from the main window). */
    const waitState = async (ok, what) => {
      for (let i = 0; i < 50; i++) {
        const s = await state();
        if (ok(s)) return s;
        await sleep(150);
      }
      throw new Error(`timeout waiting for ${what}: ${js(await state())}`);
    };
    const status = (w, text) =>
      w.waitFor(
        `document.querySelector(".tp-status")?.textContent === ${js(text)}`,
        `the status “${text}”`,
      );
    /** The stage layout is drawn (the model and the snapshot are there). */
    const drawn = (w) =>
      w.waitFor(
        `document.querySelector(".tp-stage-view")?.getAttribute("aria-busy") === "false" && document.querySelector(".tp-stage-view").children.length > 0`,
        "the stage layout",
      );
    const hintIs = (w, text) =>
      w.waitFor(
        `document.querySelector(".tp-hint")?.textContent === ${js(text)}`,
        `the hint “${text}”`,
      );
    const emulate = (w, width, height) =>
      w.send("Emulation.setDeviceMetricsOverride", {
        width,
        height,
        deviceScaleFactor: 1,
        mobile: false,
      });
    /** M3.7e: above 1100 px the show controls end at the toolbar's right edge. */
    const checkShowButtonsRight = async (what) => {
      const gap = await tp.evaluate(`(() => {
        const bar = document.querySelector(".tp-toolbar");
        const right = bar.getBoundingClientRect().right - parseFloat(getComputedStyle(bar).paddingRight);
        const last = [...document.querySelectorAll(".tp-buttons-show button")].pop();
        return Math.round(right - last.getBoundingClientRect().right);
      })()`);
      if (Math.abs(gap) > 1)
        throw new Error(`${what}: the show controls end ${gap}px left of the right edge`);
    };
    /** Nothing in the window scrolls sideways and every toolbar control is inside it. */
    const checkFits = async (w, what) => {
      await w.checkNoPageScroll(what);
      const out = await w.evaluate(`(() => {
        const W = document.documentElement.clientWidth, H = document.documentElement.clientHeight;
        return [...document.querySelectorAll(".tp-toolbar button")].filter((b) => {
          const r = b.getBoundingClientRect();
          return r.left < 0 || r.right > W + 0.5 || r.bottom > H + 0.5 || r.top < 0;
        }).map((b) => b.textContent);
      })()`);
      if (out.length > 0)
        throw new Error(`${what}: controls outside the window: ${out.join(", ")}`);
      const stage = await w.evaluate(
        `document.querySelector(".tp-stage")?.getBoundingClientRect().height ?? 0`,
      );
      if (stage < 200) throw new Error(`${what}: the stage area is only ${stage}px high`);
    };

    // --- Idle; the main window may not step or close a show ------------------------------------
    if ((await state()).phase !== "idle") throw new Error("the teleprompter is not idle at start");
    for (const [cmd, args] of [
      [
        "teleprompter_apply",
        { bandId: band, action: { action: "next_page" }, expectedRevision: null },
      ],
      ["teleprompter_close", { bandId: band }],
      ["teleprompter_fullscreen", { on: true }],
    ]) {
      const denied = await c
        .ipc(cmd, args)
        .then(() => false)
        .catch(() => true);
      if (!denied) throw new Error(`${cmd} works from the main window`);
    }

    // --- Start from the show builder ------------------------------------------------------------
    await c.setLocale("en");
    await openShow(SHOW);
    await c.shot("main-en-show-start");
    await c.evaluate(`document.querySelector(".show-teleprompter button").click(); true`);
    let tp = await attachWindow(app, "/teleprompter.html", dir);
    await c.waitFor(
      c.textIncludes(`“${SHOW}” is open in the teleprompter window.`),
      "the start notice",
    );
    await status(tp, `${SHOW} · ready`);
    await drawn(tp);
    const opened = await state();
    if (opened.phase !== "prepared") throw new Error(`phase after open: ${opened.phase}`);
    const first = opened.position;

    // The window gets the app's CSP: inline script, eval and a remote fetch are blocked.
    const probe = await tp.send("Runtime.evaluate", {
      expression: `(async () => {
        const r = { violations: [] };
        document.addEventListener("securitypolicyviolation", (e) => r.violations.push(e.effectiveDirective));
        window.__inline = "blocked";
        const s = document.createElement("script");
        s.textContent = "window.__inline = 'ran'";
        document.head.append(s);
        r.inline = window.__inline;
        try { r.eval = String((0, eval)("1 + 1")); } catch (e) { r.eval = "blocked"; }
        try { await fetch("https://example.com/", { mode: "no-cors" }); r.fetch = "allowed"; }
        catch (e) { r.fetch = "blocked"; }
        await new Promise((ok) => setTimeout(ok, 200));
        return JSON.stringify(r);
      })()`,
      awaitPromise: true,
      returnByValue: true,
      allowUnsafeEvalBlockedByCSP: false,
    });
    const csp = JSON.parse(probe.result.value);
    console.log(`  teleprompter window CSP probe: ${js(csp)}`);
    if (csp.inline !== "blocked" || csp.eval !== "blocked" || csp.fetch !== "blocked")
      throw new Error(`the teleprompter window is not restricted by CSP: ${js(csp)}`);
    await tp.shot("tp-en-prepared");

    // --- Keys: the first Next starts the show on page 1 (ADR-0006), then pages and songs ------
    await press(tp, ...PAGE_DOWN);
    let s = await waitState((x) => x.phase === "live", "live after the first Next");
    if (pos(s) !== js(first)) throw new Error(`the first Next moved: ${pos(s)}`);
    await press(tp, ...PAGE_UP);
    await hintIs(tp, "First page of the show");
    await tp.shot("tp-en-first-page-hint");
    await press(tp, ...PAGE_DOWN);
    await waitState((x) => x.position.page === first.page + 1, "page 2");
    await press(tp, ...RIGHT);
    await waitState((x) => x.position.page === first.page + 2, "page 3 (arrow key)");
    await press(tp, ...LEFT);
    await waitState((x) => x.position.page === first.page + 1, "back to page 2");
    await press(tp, PAGE_DOWN[0], PAGE_DOWN[1], 900);
    s = await waitState(
      (x) => x.position.entry_index === first.entry_index + 1 && x.position.page === first.page,
      "the next song (long press)",
    );
    await status(tp, `${SHOW} · running`);
    await drawn(tp);
    await tp.shot("tp-en-live-next-song");

    // Clicks carry the shown revision (Synthetic Song 2 has one page: Next goes to the song
    // after it).
    const before = s;
    await tp.evaluate(`document.querySelector(".tp-next_page").click(); true`);
    s = await waitState(
      (x) =>
        x.revision > before.revision &&
        x.position.entry_index === before.position.entry_index + 1 &&
        x.position.page === first.page,
      "a clicked Next",
    );
    await tp.waitFor(
      `document.querySelector(".tp-status").dataset.revision === ${js(String(s.revision))}`,
      "the window at the new revision",
    );

    // Blackout: a pedal step only switches it off (ADR-0006).
    await tp.evaluate(`document.querySelector(".tp-blackout").click(); true`);
    s = await waitState((x) => x.blackout, "blackout on");
    await status(tp, `${SHOW} · running · Screen dark`);
    await tp.shot("tp-en-blackout");
    const dark = pos(s);
    await press(tp, ...PAGE_DOWN);
    s = await waitState((x) => !x.blackout, "blackout off by the pedal");
    if (pos(s) !== dark) throw new Error("the pedal moved during the blackout");

    // Pause: page steps are refused with a hint; resume.
    await tp.evaluate(`document.querySelector(".tp-pause").click(); true`);
    s = await waitState((x) => x.phase === "paused", "paused");
    const paused = pos(s);
    await press(tp, ...PAGE_DOWN);
    await hintIs(tp, "Paused – choose Resume to go on");
    if (pos(await state()) !== paused) throw new Error("a page step moved while paused");
    await tp.shot("tp-en-paused");
    await tp.evaluate(`document.querySelector(".tp-pause").click(); true`);
    await waitState((x) => x.phase === "live", "resumed");

    // F11 toggles fullscreen (the window's own command), F11 again leaves it.
    await press(tp, "F11", 122);
    await tp.waitFor(
      `document.querySelector(".tp-fullscreen").getAttribute("aria-pressed") === "true"`,
      "fullscreen",
    );
    await press(tp, "F11", 122);
    await tp.waitFor(
      `document.querySelector(".tp-fullscreen").getAttribute("aria-pressed") === "false"`,
      "fullscreen off",
    );

    // Starting the same show again while it runs asks first; "Continue" keeps the position.
    const running = pos(await state());
    await c.evaluate(`document.querySelector(".show-teleprompter button").click(); true`);
    await c.waitFor(
      `document.querySelector("dialog[open][aria-labelledby='tp-open-dialog-title']") !== null`,
      "the open dialog",
    );
    await c.shot("main-en-confirm-same");
    await c.evaluate(`document.querySelector("dialog[open] button.primary").click(); true`);
    await c.waitFor(
      c.textIncludes(`The teleprompter window shows “${SHOW}” where it was.`),
      "continue notice",
    );
    if (pos(await state()) !== running) throw new Error("“Continue” moved the position");

    // --- M3.7d: the song list (GO TO / START SET) -------------------------------------------
    const gotoOpen = `document.querySelector("dialog[open][aria-labelledby='tp-goto-dialog-title']") !== null`;
    const openSongs = async () => {
      await tp.evaluate(`document.querySelector(".tp-songs").click(); true`);
      await tp.waitFor(gotoOpen, "the song list");
    };
    await openSongs();
    // The current song is marked once and has the focus (keyboard: Tab/Enter from there).
    const marked = await tp.evaluate(`(() => {
      const cur = [...document.querySelectorAll("dialog[open] [aria-current=true]")];
      return { count: cur.length, focused: cur[0] === document.activeElement, text: cur[0]?.textContent ?? "" };
    })()`);
    if (marked.count !== 1 || !marked.focused)
      throw new Error(`the current song is not marked and focused: ${js(marked)}`);
    await tp.shot("tp-en-songs");
    // Escape closes the list without a step.
    const beforeList = (await state()).revision;
    await press(tp, "Escape", 27);
    await tp.waitFor(`!(${gotoOpen})`, "the song list closed by Escape");
    if ((await state()).revision !== beforeList) throw new Error("closing the list made a step");
    // GO TO: the first song of the second show slot, by keyboard (focus it, Enter).
    await openSongs();
    await tp.evaluate(
      `document.querySelectorAll("dialog[open] .tp-goto-set")[1].querySelector(".tp-goto-song").focus(); true`,
    );
    await tp.key("Enter", "Enter", 13);
    await waitState(
      (x) => x.position.set_index === 1 && x.position.entry_index === 0 && x.position.page === 1,
      "GO TO the first song of the second set",
    );
    await tp.waitFor(`!(${gotoOpen})`, "the list closed after the jump");
    await drawn(tp);
    await tp.shot("tp-en-goto");
    // START SET: the third show slot.
    await openSongs();
    await tp.evaluate(
      `document.querySelectorAll("dialog[open] .tp-goto-start-set")[2].click(); true`,
    );
    s = await waitState(
      (x) => x.position.set_index === 2 && x.position.entry_index === 0 && x.position.page === 1,
      "START SET of the third set",
    );
    if (s.phase !== "live") throw new Error(`phase after START SET: ${s.phase}`);
    // During a blackout the list's targets are disabled (cs-live refuses jumps then).
    await tp.evaluate(`document.querySelector(".tp-blackout").click(); true`);
    await waitState((x) => x.blackout, "blackout for the list");
    await openSongs();
    const enabled = await tp.evaluate(
      `[...document.querySelectorAll("dialog[open] .tp-goto-song, dialog[open] .tp-goto-start-set")].filter((b) => !b.disabled).length`,
    );
    if (enabled !== 0) throw new Error(`${enabled} jumps enabled during the blackout`);
    await tp.waitFor(tp.textIncludes("The screen is dark. Turn it on first"), "the blackout note");
    await tp.shot("tp-en-songs-blackout");
    await press(tp, "Escape", 27);
    await tp.waitFor(`!(${gotoOpen})`, "the list closed");
    await tp.evaluate(`document.querySelector(".tp-blackout").click(); true`);
    await waitState((x) => !x.blackout, "screen on again");

    // --- Power cut: kill the app, a damaged asset file, start again ----------------------------
    const last = await state();
    const assets = path.join(root, "data", "bands", band, "assets");
    if (!fs.existsSync(assets)) throw new Error(`no asset folder ${assets}`);
    c = await relaunchApp(app, dir);
    for (const f of fs.readdirSync(assets)) fs.rmSync(path.join(assets, f), { force: true });
    const back = await state();
    if (back.phase !== "live" || pos(back) !== pos(last) || back.snapshotId !== last.snapshotId)
      throw new Error(`not restored after the restart: ${js(back)} vs ${js(last)}`);
    // "Teleprompter" in the top bar opens the window on the stored session.
    await c.waitFor(
      `document.querySelector(".topbar-teleprompter") !== null`,
      "the Teleprompter button",
    );
    await c.evaluate(`document.querySelector(".topbar-teleprompter").click(); true`);
    tp = await attachWindow(app, "/teleprompter.html", dir);
    await c.waitFor(c.textIncludes("The teleprompter window is open."), "the window notice");
    await status(tp, `${SHOW} · running`);
    await tp.waitFor(
      `document.querySelector(".tp-status").dataset.revision === ${js(String(last.revision))}`,
      "the restored revision",
    );
    await drawn(tp);
    // The show uses PDF pages; their files are gone now: a warning, nothing refused.
    await tp.waitFor(`document.querySelector(".tp-assets") !== null`, "the asset warning");
    await tp.shot("tp-en-restored-asset-warning");
    await press(tp, ...PAGE_DOWN);
    await waitState((x) => x.revision > last.revision, "a step after the restart");

    // --- The show changes in the library: offered, never loaded by itself ----------------------
    const detail = await c.ipc("show_detail", { bandId: band, showId: show.id });
    await c.ipc("update_show", {
      bandId: band,
      showId: show.id,
      revision: detail.revision,
      show: { name: RENAMED },
    });
    await tp.evaluate(`window.dispatchEvent(new Event("focus")); true`);
    await tp.waitFor(`document.querySelector(".tp-library-changed") !== null`, "the changed offer");
    const offered = await state();
    if (offered.snapshotId !== last.snapshotId)
      throw new Error("the new version was loaded by itself");
    await status(tp, `${SHOW} · running`);
    await tp.shot("tp-en-changed");

    // Every UI language: 1500×1080 (stage size) and 900×600, with the offer and the warning.
    // The details toggle first (en): the full text opens below the line and closes again.
    const toggle = `document.querySelector(".tp-library-changed .tp-banner-toggle")`;
    await tp.evaluate(`${toggle}.click(); true`);
    await tp.waitFor(
      `${toggle}.getAttribute("aria-expanded") === "true" && !document.querySelector(".tp-library-changed .tp-banner-details").hidden`,
      "the details",
    );
    await tp.shot("tp-en-changed-details");
    await tp.evaluate(`${toggle}.click(); true`);
    await tp.waitFor(`${toggle}.getAttribute("aria-expanded") === "false"`, "the details closed");
    for (const locale of ["en", "de", "fr", "it", "es"]) {
      await tp.evaluate(
        `localStorage.setItem("cs.desktop.locale", ${js(locale)}); location.reload(); true`,
      );
      await sleep(800);
      await tp.waitFor(
        `document.querySelector(".tp-library-changed") !== null`,
        `the offer (${locale})`,
      );
      await drawn(tp);
      for (const [w, h] of [
        [1500, 1080],
        [900, 600],
      ]) {
        await emulate(tp, w, h);
        await sleep(400);
        await checkFits(tp, `teleprompter ${locale} ${w}x${h}`);
        if (w === 1500) await checkShowButtonsRight(`teleprompter ${locale} ${w}x${h}`);
        const heights = await tp.evaluate(
          `(() => { const h = (q) => Math.round(document.querySelector(q)?.getBoundingClientRect().height ?? 0); return { banners: h(".tp-banners"), stage: h(".tp-stage"), toolbar: h(".tp-toolbar") }; })()`,
        );
        console.log(`  heights ${locale} ${w}x${h}: ${JSON.stringify(heights)}`);
        // M3.7d: two one-line banners (before: 240 px of banners, 221–272 px of stage).
        if (w === 900 && (heights.banners > BANNERS_MAX || heights.stage < STAGE_MIN))
          throw new Error(
            `${locale} 900x600: banners ${heights.banners} px, stage ${heights.stage} px`,
          );
        await tp.shot(`tp-${locale}-${w}x${h}-changed`);
      }
      await tp.send("Emulation.clearDeviceMetricsOverride");
    }
    await tp.evaluate(`localStorage.setItem("cs.desktop.locale", "en"); location.reload(); true`);
    await sleep(800);
    await tp.waitFor(
      `document.querySelector(".tp-library-changed button.primary") !== null`,
      "the offer",
    );

    // "Load the new version": same position, the new name.
    const kept = pos(await state());
    await tp.evaluate(`document.querySelector(".tp-library-changed button.primary").click(); true`);
    await status(tp, `${RENAMED} · running`);
    await tp.waitFor(tp.textIncludes("The new version is open."), "the reload notice");
    s = await state();
    if (s.snapshotId === offered.snapshotId) throw new Error("the reload kept the old version");
    if (pos(s) !== kept) throw new Error("the reload moved the position");
    await drawn(tp);
    await tp.shot("tp-en-reloaded");

    // --- M3.7d: END SHOW asks first; afterwards the keys do nothing ---------------------------
    const endOpen = `document.querySelector("dialog[open][aria-labelledby='tp-end-dialog-title']") !== null`;
    await tp.evaluate(`document.querySelector(".tp-end-show").click(); true`);
    await tp.waitFor(endOpen, "the end dialog");
    await tp.shot("tp-en-end-dialog");
    // Cancel (the default) ends nothing.
    await press(tp, "Escape", 27);
    await tp.waitFor(`!(${endOpen})`, "the end dialog cancelled");
    if ((await state()).phase !== "live") throw new Error("cancelling ended the show");
    await tp.evaluate(`document.querySelector(".tp-end-show").click(); true`);
    await tp.waitFor(endOpen, "the end dialog again");
    await tp.evaluate(`document.querySelector("dialog[open] button.danger").click(); true`);
    s = await waitState((x) => x.phase === "ended", "the show ended");
    await status(tp, `${RENAMED} · ended`);
    const ended = js(s);
    await press(tp, ...PAGE_DOWN);
    await hintIs(tp, "The show has ended");
    if (js(await state()) !== ended) throw new Error("a key changed the ended show");
    if (
      await tp.evaluate(`document.querySelector(".tp-end-show, .tp-pause, .tp-blackout") !== null`)
    )
      throw new Error("running controls offered after the end");
    // M3.7e: "Show ended" over the dimmed last page, its Close show focused.
    await tp.waitFor(
      `document.querySelector(".tp-ended") !== null && document.querySelector(".tp-stage-view.tp-dimmed") !== null`,
      "the show-ended overlay",
    );
    await tp.waitFor(
      `document.activeElement === document.querySelector(".tp-ended-close")`,
      "the focus on the overlay's Close show",
    );
    await tp.waitFor(tp.textIncludes("Show ended"), "the overlay title");
    await tp.shot("tp-en-ended");
    for (const locale of ["en", "de", "fr", "it", "es"]) {
      await tp.evaluate(
        `localStorage.setItem("cs.desktop.locale", ${js(locale)}); location.reload(); true`,
      );
      await sleep(800);
      await emulate(tp, 900, 600);
      await tp.waitFor(`document.querySelector(".tp-ended") !== null`, `the overlay (${locale})`);
      await drawn(tp).catch(() => undefined);
      await sleep(300);
      await checkFits(tp, `ended ${locale} 900x600`);
      const box = await tp.evaluate(`(() => {
        const s = document.querySelector(".tp-stage").getBoundingClientRect();
        const b = document.querySelector(".tp-ended-box").getBoundingClientRect();
        const c = document.querySelector(".tp-ended-close").getBoundingClientRect();
        return b.top >= s.top - 0.5 && b.bottom <= s.bottom + 0.5 && c.bottom <= s.bottom + 0.5 && b.left >= 0 && b.right <= innerWidth;
      })()`);
      if (!box)
        throw new Error(`${locale} 900x600: the show-ended box does not fit the stage area`);
      await tp.shot(`tp-${locale}-900x600-ended`);
      await tp.send("Emulation.clearDeviceMetricsOverride");
    }
    await tp.evaluate(`localStorage.setItem("cs.desktop.locale", "en"); location.reload(); true`);
    await sleep(800);
    await tp.waitFor(`document.querySelector(".tp-ended-close") !== null`, "the overlay (en)");

    // --- Close show (from the overlay): asks first, then idle with the show list -------------
    await tp.evaluate(`document.querySelector(".tp-ended-close").click(); true`);
    await tp.waitFor(
      `document.querySelector("dialog[open][aria-labelledby='tp-close-dialog-title']") !== null`,
      "the close dialog",
    );
    await tp.shot("tp-en-close-dialog");
    await tp.evaluate(`document.querySelector("dialog[open] button.danger").click(); true`);
    await waitState((x) => x.phase === "idle" && x.snapshotId === null, "idle after closing");
    await tp.waitFor(`document.querySelector(".tp-idle .tp-shows") !== null`, "the show list");
    await tp.waitFor(tp.textIncludes("The show was closed."), "the closed notice");
    await tp.shot("tp-en-idle");
    await emulate(tp, 900, 600);
    await sleep(300);
    await tp.checkNoPageScroll("idle 900x600");
    await tp.shot("tp-en-900x600-idle");
    await tp.send("Emulation.clearDeviceMetricsOverride");
  },

  async members(c, root, app, dir) {
    const js = JSON.stringify;
    const T = c.textIncludes;
    const band = (await c.ipc("list_bands"))[0].id;
    const SONG = "Vindoro";
    const SHOW = "Show 1 Zarn";
    const RAO = "Member Rao";
    const NEW = "Synthetic Member Quorl";
    /** Vindoro's only arrangement in the `small` fixture. */
    const ARRANGEMENT = "6f0277b1-6206-7ad6-ab64-4bef78007373";
    const members = () => c.ipc("member_list", { bandId: band });
    const memberByName = async (name) => {
      const m = (await members()).find((x) => x.displayName === name);
      if (!m) throw new Error(`no member ${name}`);
      return m;
    };
    const rao = await memberByName(RAO);
    const choose = (selector, value) =>
      c.evaluate(`(() => {
        const el = document.querySelector(${js(selector)});
        if (!el) throw new Error("no select " + ${js(selector)});
        Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value").set.call(el, ${js(value)});
        el.dispatchEvent(new Event("change", { bubbles: true }));
        return true;
      })()`);
    const dialogButton = (text) => c.clickText("dialog[open] button", text);
    const undo = async () => {
      await c.evaluate(`document.querySelector(".notice-with-action button").click(); true`);
      await sleep(800);
    };
    const openMembers = async () => {
      await c.evaluate(`document.querySelectorAll(".sidebar button")[2].click(); true`);
      await c.waitFor(`document.querySelector("#members-title") !== null`, "Members");
      await c.waitFor(`document.querySelector(".member-list") !== null`, "the member list");
      await sleep(300);
    };
    /** Library → Vindoro → "Edit for" = `memberId` → Pages (the member-mode list). */
    const openMemberPages = async (memberId) => {
      await c.evaluate(`document.querySelectorAll(".sidebar button")[0].click(); true`);
      await c.waitFor(`document.querySelector("table.songs") !== null`, "the song list");
      await c.evaluate(`(() => {
        const b = [...document.querySelectorAll("table.songs .link-button")].find((e) => e.textContent === ${js(SONG)});
        if (!b) throw new Error("no song " + ${js(SONG)});
        b.click();
        return true;
      })()`);
      await c.waitFor(
        `document.querySelector(".edit-for-select") !== null && !document.querySelector(".edit-for-select").disabled`,
        "the Edit for choice",
      );
      await choose(".edit-for-select", memberId);
      await sleep(200);
      await c.evaluate(
        `document.querySelector(".arrangement-actions button.primary").click(); true`,
      );
      await c.waitFor(
        `document.querySelector(".member-pages .member-page-list") !== null`,
        "the member's page list",
      );
      await sleep(500);
    };
    const rowSource = (n) =>
      c.evaluate(
        `[...document.querySelectorAll(".member-page-list > li")][${n - 1}].className.match(/source-(\\w+)/)[1]`,
      );
    const expectSource = async (n, expected, what) => {
      for (let i = 0; i < 25; i++) {
        if ((await rowSource(n)) === expected) return;
        await sleep(200);
      }
      throw new Error(`${what}: page ${n} source ${await rowSource(n)}, expected ${expected}`);
    };
    const emulate = (width, height) =>
      c.send("Emulation.setDeviceMetricsOverride", {
        width,
        height,
        deviceScaleFactor: 1,
        mobile: false,
      });

    // Members screen: Rao (admin, own versions), Palundro (left the band) last.
    await c.setLocale("en");
    await openMembers();
    await c.waitFor(T(RAO) + " && " + T("Member Palundro"), "the fixture's members");
    await c.shot("members-en");
    await c.checkNoPageScroll("members en");

    // Add a member.
    await c.evaluate(
      `document.querySelector(".members .section-head button.primary").click(); true`,
    );
    await c.waitFor(`document.querySelector(".member-form") !== null`, "the member form");
    await c.typeInto(".member-form .form-grid .field:nth-child(1) input", NEW);
    await c.typeInto(".member-form .form-grid .field:nth-child(2) input", "Theremin, Vocals");
    await c.shot("members-en-form");
    await c.evaluate(`document.querySelector(".member-form button[type=submit]").click(); true`);
    await c.waitFor(T(`Member “${NEW}” added`), "the undo notice of the new member");
    const added = await memberByName(NEW);
    if (js(added.instruments) !== js(["Theremin", "Vocals"]))
      throw new Error(`instruments: ${js(added.instruments)}`);

    // "Left the band" first: the member and their content stay.
    await c.clickLabel(`“${NEW}” left the band`);
    await c.waitFor(`document.querySelectorAll(".member-row.member-left").length === 2`, "left");
    if ((await memberByName(NEW)).active) throw new Error("still active after Left the band");
    await c.shot("members-en-left");

    // "Delete…" second: names what goes along, can be undone.
    await c.clickLabel(`Delete “${NEW}”…`);
    await c.waitFor(T("Their own versions go to the trash with them: 0."), "the delete dialog");
    await c.shot("members-en-delete");
    await dialogButton("Delete member");
    await c.waitFor(
      T(`Member “${NEW}” and their own versions moved to the trash`),
      "the delete's undo notice",
    );
    if ((await members()).some((m) => m.displayName === NEW)) throw new Error("not deleted");
    await undo();
    await c.waitFor(T(NEW), "the member back after Undo");
    if (!(await members()).some((m) => m.displayName === NEW)) throw new Error("undo failed");
    await c.shot("members-en-undo");

    // The delete dialog of a member with own versions (cancelled).
    await c.clickLabel(`Delete “${RAO}”…`);
    await c.waitFor(
      T(`Their own versions go to the trash with them: ${rao.personalContents}.`),
      "Rao's delete dialog",
    );
    await c.shot("members-en-delete-content");
    await dialogButton("Cancel");
    await sleep(300);

    // Song editor "Edit for: Rao" → the member-mode list: page 3 is Rao's PDF version.
    await openMemberPages(rao.id);
    await expectSource(3, "own_page", "fixture");
    await expectSource(1, "shared", "fixture");
    await c.shot("member-pages-en");
    await c.checkNoPageScroll("member pages en");

    // Make an own version of page 1, edit it (draft, finish), back to the band version.
    await c.clickLabel("Make an own version of page 1");
    await c.waitFor(T("Own version of page 1 created."), "the own version");
    await expectSource(1, "own_page", "after Make my own version");
    await c.shot("member-pages-en-own");
    await c.clickLabel("Edit the own version of page 1");
    await c.waitFor(`document.querySelector(".page-editor .ProseMirror") !== null`, "the editor");
    await sleep(500);
    await c.waitFor(T(`own version of ${RAO}`), "the own-version title");
    await c.evaluate(`document.querySelector(".page-editor .ProseMirror").focus(); true`);
    await c.key("End", "End", 35, 2);
    await c.key("Enter", "Enter", 13);
    await c.send("Input.insertText", { text: "Synthetic own line" });
    await c.waitFor(`document.querySelector(".save-status.save-saved") !== null`, "the draft");
    if ((await c.ipc("personal_drafts", { bandId: band })).length !== 1)
      throw new Error("no personal draft after the edit");
    await c.shot("member-editor-en");
    // The full page no longer fits with the extra line: the same fit gate as a band page.
    await c.clickText(".page-editor button", "Finish page");
    await c.waitFor(`document.querySelector("dialog[open]") !== null`, "the fit dialog");
    await c.waitFor(T("It cannot be saved as the own version yet."), "the own-version wording");
    await c.shot("member-editor-en-fit");
    await dialogButton("Fix it now");
    await sleep(300);
    // Replace the extra line by shortening the last line instead.
    await c.evaluate(`document.querySelector(".page-editor .ProseMirror").focus(); true`);
    await c.key("End", "End", 35, 2);
    await c.key("Home", "Home", 36, 8);
    await c.key("Backspace", "Backspace", 8);
    await c.key("Backspace", "Backspace", 8);
    await c.key("End", "End", 35, 2);
    await c.key("Home", "Home", 36, 8);
    await c.send("Input.insertText", { text: "Synthetic own line" });
    await c.waitFor(`document.querySelector(".save-status.save-saved") !== null`, "the draft");
    await sleep(600);
    await c.clickText(".page-editor button", "Finish page");
    await c.waitFor(
      `document.querySelector(".member-page-list") !== null`,
      "the list after finish",
    );
    if ((await c.ipc("personal_drafts", { bandId: band })).length !== 0)
      throw new Error("the draft is still there after finishing");
    const view = await c.ipc("member_view", {
      bandId: band,
      memberId: rao.id,
      arrangementId: ARRANGEMENT,
    });
    const item1 = view.items.find((i) => i.pageId === view.pages[0].pageId);
    if (!item1?.inLibrary || item1.hasDraft)
      throw new Error(`own version of page 1 not finished: ${js(item1)}`);
    await c.clickLabel("Page 1: back to the band version…");
    await c.waitFor(`document.querySelector("dialog[open]") !== null`, "the back dialog");
    await c.shot("member-pages-en-back");
    await dialogButton("Back to the band version");
    await expectSource(1, "shared", "after Back to the band version");

    // PDF pages → stage pages 1–2 (one each), preview, assign, undo in one step.
    await c.clickText(".member-song button", "PDF pages…");
    await c.waitFor(`document.querySelector("dialog[open]") !== null`, "the PDF dialog");
    await c.waitFor(
      `document.querySelector("dialog[open] select").value !== ""`,
      "the band's PDFs in the dialog",
    );
    // chart-zun-1.pdf (4 pages) of the fixture.
    await choose(
      "dialog[open] .form-grid .field:nth-child(1) select",
      "adbd9626bfcd52f7b4edce7ea264435d117d52611a482cd5007baf72f559d989",
    );
    await c.typeInto("dialog[open] .form-grid .field:nth-child(2) input", "1-2");
    await choose("dialog[open] .form-grid .field:nth-child(4) select", "2");
    await c.evaluate(
      `document.querySelectorAll("dialog[open] input[type=radio]")[1].click(); true`,
    );
    await c.clickText("dialog[open] button", "Show what changes");
    await c.waitFor(`document.querySelector("dialog[open] .assign-preview") !== null`, "preview");
    await c.waitFor(T("2 new, 0 replaced"), "the preview counts");
    await c.scrollTo("dialog[open] .assign-preview");
    await c.shot("assign-en-preview");
    await c.clickText("dialog[open] button", "Assign");
    await c.waitFor(T("PDF pages assigned: 2 new, 0 replaced."), "the assignment");
    await expectSource(1, "own_page", "after the assignment");
    await expectSource(2, "own_page", "after the assignment");
    await c.shot("member-pages-en-assigned");
    await undo();
    await expectSource(1, "shared", "after Undo of the assignment");
    await expectSource(2, "shared", "after Undo of the assignment");

    // Content without a page: Rao's own version of page 2, then page 2 is deleted.
    const made = await c.ipc("make_own_version", {
      bandId: band,
      memberId: rao.id,
      pageId: view.pages[1].pageId,
    });
    const page2 = (await c.ipc("page_list", { bandId: band, arrangementId: ARRANGEMENT })).pages[1];
    await c.ipc("delete_page", { bandId: band, pageId: page2.id, revision: page2.revision });
    const unref = await c.ipc("unreferenced_personal", { bandId: band, memberId: rao.id });
    if (!unref.some((i) => i.id === made.value.item.id))
      throw new Error(`not unreferenced after the page delete: ${js(unref)}`);
    await openMembers();
    await c.waitFor(T("Content without a page"), "the content without a page");
    await c.scrollTo(".unreferenced");
    await c.shot("members-en-unreferenced");
    // The fixture has content without a page of its own (Song 9); this one is Vindoro's.
    const vindoroRow = `[...document.querySelectorAll(".unreferenced-row")].find((r) => r.textContent.includes("(“${SONG}”)"))`;
    await c.evaluate(`${vindoroRow}.querySelector("button.primary").click(); true`);
    await c.waitFor(`document.querySelector("dialog[open]") !== null`, "the assign dialog");
    await c.waitFor(`!document.querySelector("dialog[open] select").disabled`, "its pages");
    await c.shot("members-en-unreferenced-assign");
    // Page 2's text does not fit page 1's frame: refused like finishing, nothing changes.
    await dialogButton("Assign");
    await c.waitFor(T("It does not fit that page on the stage. Nothing was changed."), "unfit");
    const noScroll = await c.evaluate(
      `(() => { const d = document.querySelector("dialog[open]"); return d.scrollWidth <= d.clientWidth; })()`,
    );
    if (!noScroll) throw new Error("the assign dialog scrolls sideways");
    await c.shot("members-en-unreferenced-does-not-fit");
    await dialogButton("Cancel");
    const still = await c.ipc("personal_detail", {
      bandId: band,
      personalContentId: made.value.item.id,
    });
    if (!still.item.unreferenced) throw new Error(`changed by a refused assign: ${js(still.item)}`);
    // Remove it instead (to the trash), then Undo brings it back.
    await c.evaluate(`${vindoroRow}.querySelector("button.danger").click(); true`);
    await c.waitFor(`document.querySelector("dialog[open]") !== null`, "the remove dialog");
    await dialogButton("Remove");
    await c.waitFor(`${vindoroRow} === undefined`, "removed");
    await undo();
    await c.waitFor(`${vindoroRow} !== undefined`, "back after Undo");
    // The fixture's own content without a page (Palundro, Song 9) fits page 1 there.
    const palundroRow = `[...document.querySelectorAll(".unreferenced-row")].find((r) => r.textContent.includes("Member Palundro"))`;
    await c.evaluate(`${palundroRow}.querySelector("button.primary").click(); true`);
    await c.waitFor(`!document.querySelector("dialog[open] select").disabled`, "its pages");
    await dialogButton("Assign");
    await c.waitFor(`${palundroRow} === undefined`, "assigned");
    await c.shot("members-en-unreferenced-assigned");

    // The show in the teleprompter "as: Rao": the window shows Rao's view.
    await c.evaluate(`document.querySelectorAll(".sidebar button")[1].click(); true`);
    await c.waitFor(`document.querySelector("#sets-title") !== null`, "Sets & Shows");
    await c.waitFor(
      `[...document.querySelectorAll(".sets .link-button")].some((e) => e.textContent.trim() === ${js(SHOW)})`,
      "the show",
    );
    await c.clickText(".sets .link-button", SHOW);
    await c.waitFor(`document.querySelector(".tp-as select") !== null`, "the as choice");
    await c.waitFor(`!document.querySelector(".tp-as select").disabled`, "the members in it");
    await choose(".tp-as select", rao.id);
    await c.shot("show-en-as-member");
    await c.evaluate(`document.querySelector(".show-teleprompter button").click(); true`);
    const tp = await attachWindow(app, "/teleprompter.html", dir);
    await tp.waitFor(
      `document.querySelector(".tp-view-as.tp-view-member")?.textContent === ${js(`View: ${RAO}`)}`,
      "the member view in the window",
    );
    await tp.waitFor(
      `document.querySelector(".tp-stage-view")?.getAttribute("aria-busy") === "false" && document.querySelector(".tp-stage-view").children.length > 0`,
      "the stage layout",
    );
    const st = await c.ipc("teleprompter_state", { bandId: band });
    if (st.member?.id !== rao.id) throw new Error(`teleprompter member: ${js(st.member)}`);
    await tp.shot("tp-en-as-member");

    // Every UI language at 900×600: the members screen and the member-mode list.
    await emulate(900, 600);
    for (const locale of ["en", "de", "fr", "it", "es"]) {
      await c.setLocale(locale);
      await openMembers();
      await c.checkNoPageScroll(`members ${locale}`);
      await c.shot(`members-${locale}-900x600`);
      await openMemberPages(rao.id);
      await c.checkNoPageScroll(`member pages ${locale}`);
      await c.shot(`member-pages-${locale}-900x600`);
    }
    await c.setLocale("en");
  },

  // M4.5b: "Share this band" with the test host: sign-in in the "browser", a stop (offline),
  // continue with visible steps, done → Members with the hosts' accounts, an invite with link
  // and code, the accounts and the diagnostics in the settings.
  async sharing(c, root) {
    const k = sharingKit(c, root);
    await c.setLocale("en");
    await k.waitSync("Only on this computer");
    await c.shot("sharing-01-local");
    // B.7: an unshared band's Members screen points to "Share this band…".
    await k.openMembers();
    await k.waitText("Share this band first to invite members.");
    await c.shot("sharing-01b-members-unshared");
    await k.openSettings();
    await c.scrollTo(".share-section");
    await c.shot("sharing-02-settings");
    await c.clickText(".share-section button", "Share this band…");
    await k.waitText("Sign in to the server your band will use.");
    await c.shot("sharing-03-sign-in");
    await k.dialogButton("Sign in with the browser");
    await k.waitText("Centerstage waits up to 5 minutes.");
    await c.shot("sharing-04-waiting");
    // B.6: the sign-in link can be copied into another browser (wrong account).
    await k.waitText("Copy sign-in link");
    await c.shot("sharing-04b-copy-link");
    await c.waitFor(
      `document.querySelector("dialog[open] input[name=share-account]") !== null`,
      "the signed-in account",
    );
    await sleep(300);
    await c.shot("sharing-05-account");
    // A clear stop: the server cannot be reached; nothing is lost, sharing can continue.
    k.mode("user=alex\nfail=offline\n");
    await k.dialogButton("Share now");
    await c.waitFor(
      `document.querySelector("dialog[open] .notice-error") !== null`,
      "the stop message",
    );
    await c.shot("sharing-06-stopped-offline");
    k.mode("user=alex\ndelay_ms=600\n");
    await k.dialogButton("Continue sharing");
    await c.waitFor(
      `document.querySelector("dialog[open] .step-current") !== null`,
      "a running step",
    );
    await sleep(900);
    await c.shot("sharing-07-progress");
    await k.waitText("Go to Members");
    await c.shot("sharing-08-done");
    k.mode("user=alex\n");
    await k.dialogButton("Go to Members");
    await c.waitFor(`document.querySelector(".member-host") !== null`, "the members' accounts");
    await k.waitSync("Up to date");
    await sleep(300);
    await c.shot("sharing-09-members");
    await c.clickLabel("Invite “Member Rao”…");
    await c.waitFor(
      `document.querySelector("dialog[open] input[id$='-login']") !== null`,
      "the invite form",
    );
    await c.typeInto("dialog[open] input[id$='-login']", "sam");
    await c.shot("sharing-10-invite-form");
    await k.dialogButton("Check");
    await k.waitText("Sam Drums (sam) on band-host.example. Is that them?");
    await c.shot("sharing-11-invite-confirm");
    await k.dialogButton("Yes, invite them");
    await c.waitFor(
      `document.querySelector("dialog[open] .code-large") !== null`,
      "the link and the code",
    );
    await sleep(300);
    await c.shot("sharing-12-invite-done");
    await k.dialogButton("Close");
    await k.waitText("Account: sam on band-host.example");
    await c.shot("sharing-13-members-invited");
    await k.openSettings();
    await c.scrollTo(".accounts");
    await c.shot("sharing-14-accounts");
    await c.scrollTo(".diagnostics");
    await c.shot("sharing-15-diagnostics");
    await toTop(c);
    await c.scrollTo(".share-section");
    await c.setLocale("de");
    await k.openSettings();
    await c.scrollTo(".share-section");
    await c.shot("sharing-16-settings-de");
    await c.setLocale("en");
  },

  // M4.5b/M4.5c: "Join a band" on a second computer (another data dir, the same test host): the
  // leader shares and invites over the app's IPC; the member pastes an old invitation from an
  // unknown server, confirms, signs in, starts, stops, continues and opens the band.
  async join(c, root, app, dir) {
    let k = sharingKit(c, root);
    /** The open dialog's text includes `text` (the welcome screen behind it has its own). */
    const inDialog = (text) =>
      `(document.querySelector("dialog[open]")?.textContent ?? "").includes(${JSON.stringify(text)})`;
    k.mode("user=alex\nsign_in_ms=0\n");
    const account = await c.ipc("sign_in", {
      host: "band-host.example",
      clientId: null,
      locale: "en",
    });
    const band = (await c.ipc("list_bands"))[0];
    await c.ipc("share_band", { bandId: band.id, host: account.host, userId: account.userId });
    const rao = (await c.ipc("member_list", { bandId: band.id })).find(
      (m) => m.displayName === "Member Rao",
    );
    if (!rao) throw new Error("fixture changed: no Member Rao");
    const made = await c.ipc("invite_member", {
      bandId: band.id,
      displayName: rao.displayName,
      login: "sam",
      memberId: rao.id,
    });
    if (!/issued=\d{4}-\d{2}-\d{2}/.test(made.link)) throw new Error("the link has no issue date");
    // The same invitation, made 77 days ago (the link is not signed; `issued` only warns).
    const oldLink = made.link.replace(/issued=\d{4}-\d{2}-\d{2}/, "issued=2026-10-01");
    // M4.5c: the leader's members screen offers "Remove…" for Rao (an account at the server),
    // secondary to "Left the band"; the confirmation says what goes and what stays.
    await c.setLocale("en");
    await k.openMembers();
    await c.waitFor(`document.querySelector(".member-remove") !== null`, "the remove action");
    await sleep(300);
    await c.shot("join-00a-members-remove");
    await c.clickLabel("Remove “Member Rao” from the band…");
    await k.waitText("loses access to the band's songs");
    await c.shot("join-00b-remove-confirm");
    await k.dialogButton("Cancel");
    const message = [
      "Hi Rao,",
      `join “${made.bandName}” in Centerstage: open Centerstage, choose “Join a band…” and paste this whole message.`,
      oldLink,
      `Code: ${made.code}`,
    ].join("\n");

    // ---- the member's computer
    k.mode("user=sam\nsign_in_ms=2500\n");
    c = await relaunchApp(app, dir, { dataDir: "member", fakeHost: k.fakeHost });
    k = sharingKit(c, root);
    await c.setLocale("en");
    await c.shot("join-01-start");
    await c.clickText(".topbar button", "Join a band…");
    await c.waitFor(`document.querySelector("dialog[open] textarea") !== null`, "the dialog");
    await c.typeInto("dialog[open] textarea", "Hello, here is the setlist for Friday.");
    await k.dialogButton("Read invitation");
    await c.waitFor(`document.querySelector("dialog[open] .notice-error") !== null`, "the refusal");
    await c.shot("join-02-not-an-invitation");
    await c.typeInto("dialog[open] textarea", message);
    await k.dialogButton("Read invitation");
    await k.waitText("Made on");
    await sleep(300);
    await c.shot("join-03-invitation");
    // A server without an account on this computer must be confirmed first (the test host is
    // known to debug builds, so this step may not appear).
    if (await c.evaluate(`document.querySelector("dialog[open] .unknown-host input") !== null`)) {
      await c.evaluate(`document.querySelector("dialog[open] .unknown-host input").click(); true`);
    }
    await k.waitText("Sign in to band-host.example with the account sam.");
    await c.shot("join-04-sign-in");
    await k.dialogButton("Sign in with the browser");
    await k.waitText("You join as sam on band-host.example.");
    await sleep(300);
    await c.shot("join-05-ready");
    k.mode("user=sam\ndelay_ms=1200\n");
    await c.evaluate(
      `document.querySelector("dialog[open] .form-actions button.primary").click(); true`,
    );
    await c.waitFor(
      `document.querySelector("dialog[open] .step-current") !== null`,
      "a running step",
    );
    await c.shot("join-06-progress");
    await k.dialogButton("Stop");
    await sleep(300);
    k.mode("user=sam\n");
    await c.waitFor(
      `${inDialog("was stopped")} || ${inDialog("Welcome to “")}`,
      "the stop or the end",
    );
    k.mode("user=sam\n");
    if (await c.evaluate(inDialog("was stopped"))) {
      // Stopped (M4.5c): what was copied stays; continue, or discard after a confirmation.
      await c.evaluate(`document.querySelector("dialog[open]").scrollTop = 0; true`);
      await sleep(300);
      await c.shot("join-07-stopped");
      if (await c.evaluate(inDialog("Discard…"))) {
        await k.dialogButton("Discard…");
        await k.waitText("this computer");
        await c.shot("join-07b-discard-confirm");
        await k.dialogButton("Keep");
        await c.waitFor(inDialog("was stopped"), "the stopped screen again");
      }
      await c.evaluate(
        `document.querySelector("dialog[open] .form-actions button.primary").click(); true`,
      );
    } else {
      console.log("  (joining finished before the stop arrived: no resume shot)");
    }
    await c.waitFor(inDialog("Welcome to “"), "the end of joining");
    await c.shot("join-08-done");
    await k.dialogButton("Open the band");
    await c.waitFor(`document.querySelector(".sync-status") !== null`, "the sync status");
    await sleep(800);
    await c.shot("join-09-band");
    // The same invitation again, in German: the band is already here.
    await c.setLocale("de");
    await c.clickText(".topbar button", "Einer Band beitreten…");
    await c.waitFor(`document.querySelector("dialog[open] textarea") !== null`, "the dialog");
    await c.typeInto("dialog[open] textarea", made.link);
    await k.dialogButton("Einladung lesen");
    await k.waitText("Diese Band ist schon auf diesem Computer.");
    await c.shot("join-10-already-here-de");
    await c.setLocale("en");
    // M4.5c: join with only the short code – searched with the signed-in account (the language
    // switch reloaded the UI, so the dialog may be closed already).
    if (await c.evaluate(`document.querySelector("dialog[open]") !== null`)) {
      await k.dialogButton("Close");
    }
    await c.clickText(".topbar button", "Join a band…");
    await c.waitFor(`document.querySelector("dialog[open] textarea") !== null`, "the dialog");
    await c.typeInto("dialog[open] textarea", "ABCDE-FGHJK");
    await k.dialogButton("Read invitation");
    await k.waitText("Look for the band with this account");
    await c.shot("join-11-code");
    await k.dialogButton("Find the band");
    await c.waitFor(`document.querySelector("dialog[open] .notice-error") !== null`, "not found");
    await c.shot("join-12-code-not-found");
    await c.typeInto("dialog[open] textarea", made.code);
    await k.dialogButton("Read invitation");
    await k.waitText("Look for the band with this account");
    await k.dialogButton("Find the band");
    await c.waitFor(`document.querySelector("dialog[open] .invite-facts") !== null`, "the band");
    await sleep(300);
    if (await c.evaluate(`document.querySelector("dialog[open]").textContent.includes("repo=")`)) {
      throw new Error("the invitation link's query is shown");
    }
    await c.shot("join-13-code-found");
  },

  // M4.5b: the sync status in the top bar: up to date, changes pending, offline, synchronizing,
  // signed out (needs attention); every UI language at 900×600; the diagnostics.
  async "sync-status"(c, root) {
    const k = sharingKit(c, root);
    k.mode("user=alex\nsign_in_ms=0\n");
    const account = await c.ipc("sign_in", {
      host: "band-host.example",
      clientId: null,
      locale: "en",
    });
    const band = (await c.ipc("list_bands"))[0];
    await c.ipc("share_band", { bandId: band.id, host: account.host, userId: account.userId });
    await c.setLocale("en");
    await c.waitFor(`document.querySelector(".sync-status button") !== null`, "the sync bar");
    await k.syncNow();
    await k.waitSync("Up to date");
    await c.shot("sync-01-synced");
    await c.ipc("create_member", {
      bandId: band.id,
      member: {
        displayName: "Synthetic Member Vell",
        instruments: [],
        role: "member",
        active: true,
      },
    });
    await c.setLocale("en");
    await k.waitSync("1 change pending");
    await c.shot("sync-02-pending");
    k.mode("user=alex\nfail=offline\n");
    await k.syncNow();
    await k.waitSync("Offline");
    await c.shot("sync-03-offline");
    k.mode("user=alex\ndelay_ms=1500\n");
    await k.syncNow();
    await c.waitFor(`document.querySelector(".sync-busy") !== null`, "synchronizing");
    await c.shot("sync-04-syncing");
    await k.waitSync("Up to date");
    k.mode("user=alex\n");
    await c.shot("sync-05-synced-again");
    await c.ipc("sign_out", { host: account.host, userId: account.userId });
    await k.syncNow();
    await c.waitFor(`document.querySelector(".sync-error") !== null`, "needs attention");
    await c.shot("sync-06-sign-in-required");
    await k.emulate(900, 600);
    for (const l of ["en", "de", "fr", "it", "es"]) {
      await c.setLocale(l);
      await c.waitFor(`document.querySelector(".sync-error") !== null`, `the status (${l})`);
      await c.checkNoPageScroll(l);
      await c.shot(`sync-07-${l}-900x600`);
    }
    await c.send("Emulation.clearDeviceMetricsOverride");
    await c.setLocale("en");
    await k.openSettings();
    await c.scrollTo(".diagnostics");
    await c.shot("sync-08-diagnostics");
  },

  // M4.6: "Review changes" between two computers (the leader's and a member's data dir, the same
  // test host). Phase 1: both change the same song title, song tempo and set name; the leader
  // reviews the three items (keep mine, keep theirs, keep both with a named copy). Phase 2: the
  // member removes 6 of 21 songs; the leader's synchronization stops before removing them
  // ("Many removals"); the leader accepts (to the trash). Phase 3: the member removes 4 more; the
  // leader restores them. Also 900×600 in German.
  async review(c, root, app, dir) {
    let k = sharingKit(c, root);
    const js = JSON.stringify;
    const host = "band-host.example";
    const signIn = (user) => {
      k.mode(`user=${user}\nsign_in_ms=0\n`);
      return c.ipc("sign_in", { host, clientId: null, locale: "en" });
    };
    /**
     * Restarts the app on the leader's (default) or the member's data dir and signs in. The app
     * synchronizes once at start (automatic sync): with `offline` the test host refuses it, so
     * edits made right after the start stay local until `signIn` (the host is back) – that is
     * how two computers change the same thing "at the same time".
     */
    const switchTo = async (user, dataDir, offline = false) => {
      k.mode(offline ? `user=${user}\nfail=offline\n` : `user=${user}\nsign_in_ms=0\n`);
      c = await relaunchApp(app, dir, { ...(dataDir ? { dataDir } : {}), fakeHost: k.fakeHost });
      k = sharingKit(c, root);
      return offline ? null : signIn(user);
    };
    const syncNow = async (band, expect) => {
      // The automatic sync of the start may still be running ("busy"): try again.
      let st = null;
      for (let i = 0; i < 40 && st === null; i++) {
        try {
          st = await c.ipc("sync_now", { bandId: band });
        } catch (e) {
          if (!String(e?.message ?? e).includes("busy")) throw e;
          await sleep(500);
        }
      }
      if (st === null) throw new Error("sync stayed busy");
      if (expect && st.state !== expect) {
        throw new Error(`sync state ${st.state} (${st.reason}), expected ${expect}`);
      }
      return st;
    };
    const patchSong = async (band, songId, patch) => {
      const d = await c.ipc("song_detail", { bandId: band, songId });
      await c.ipc("update_song", {
        bandId: band,
        songId,
        revision: d.revision,
        song: {
          title: d.title,
          artist: d.artist,
          durationS: d.durationS,
          key: d.key,
          bpm: d.bpm,
          timeSignature: d.timeSignature,
          tags: d.tags,
          notes: d.notes,
          ...patch,
        },
      });
    };
    const renameFirstSet = async (band, suffix) => {
      const first = (await c.ipc("set_list", { bandId: band }))[0];
      const d = await c.ipc("set_detail", { bandId: band, setId: first.id });
      await c.ipc("rename_set", {
        bandId: band,
        setId: d.id,
        revision: d.revision,
        name: `${d.name} (${suffix})`,
      });
    };
    const removeExtras = async (band, numbers) => {
      for (const n of numbers) {
        const [row] = await c.ipc("list_songs", { bandId: band, query: `Synthetic Extra ${n}` });
        const d = await c.ipc("song_detail", { bandId: band, songId: row.id });
        await c.ipc("delete_song", { bandId: band, songId: row.id, revision: d.revision });
      }
    };
    const extras = async (band) =>
      (await c.ipc("list_songs", { bandId: band, query: "Synthetic Extra" })).length;
    /** Clicks `text` in the review item whose text includes `has`. */
    const inItem = (has, text) =>
      c.evaluate(`(() => {
        const card = [...document.querySelectorAll("dialog[open] .review-item")].find((e) => e.textContent.includes(${js(has)}));
        if (!card) throw new Error("no review item: " + ${js(has)});
        const b = [...card.querySelectorAll("button")].find((e) => e.textContent.trim() === ${js(text)});
        if (!b) throw new Error("no button: " + ${js(text)});
        b.click();
        return true;
      })()`);
    const inDialog = (text) =>
      `(document.querySelector("dialog[open]")?.textContent ?? "").includes(${js(text)})`;
    const openReview = async (waitFor, label) => {
      await c.waitFor(
        `[...document.querySelectorAll(".sync-status button")].some((b) => b.textContent.trim() === ${js(label)})`,
        "the review button",
      );
      await c.clickText(".sync-status button", label);
      await c.waitFor(waitFor, "the review dialog");
      await sleep(300);
    };
    const closeReview = async (label) => {
      await c.clickText("dialog[open] .form-actions button", label);
      await c.waitFor(`document.querySelector("dialog[open]") === null`, "the closed dialog");
    };

    // ---- the leader shares the band and invites Rao (as "sam")
    const alex = await signIn("alex");
    const band = (await c.ipc("list_bands"))[0].id;
    await c.ipc("share_band", { bandId: band, host: alex.host, userId: alex.userId });
    for (let i = 1; i <= 10; i++) {
      await c.ipc("create_song", {
        bandId: band,
        song: { title: `Synthetic Extra ${i}` },
        arrangementName: "Default",
      });
    }
    const rao = (await c.ipc("member_list", { bandId: band })).find(
      (m) => m.displayName === "Member Rao",
    );
    if (!rao) throw new Error("fixture changed: no Member Rao");
    const made = await c.ipc("invite_member", {
      bandId: band,
      displayName: rao.displayName,
      login: "sam",
      memberId: rao.id,
    });
    await syncNow(band, "synced");

    // ---- the member joins and changes three things
    const sam = await switchTo("sam", "member");
    const joined = await c.ipc("join_band", { text: made.link, userId: sam.userId, member: null });
    if (joined.status !== "joined") throw new Error(`join: ${JSON.stringify(joined)}`);
    const real = (await c.ipc("list_songs", { bandId: band })).filter(
      (r) => !r.title.startsWith("Synthetic Extra"),
    );
    if (real.length < 2) throw new Error("fixture changed: fewer than two songs");
    const [songA, songB] = [real[0], real[1]];
    await patchSong(band, songA.id, { title: `${songA.title} (Sam)` });
    await patchSong(band, songB.id, { bpm: "140" });
    await renameFirstSet(band, "Sam");
    await syncNow(band, "synced");

    // ---- the leader changes the same three things and synchronizes: different versions
    await switchTo("alex", undefined, true);
    await patchSong(band, songA.id, { title: `${songA.title} (Alex)` });
    await patchSong(band, songB.id, { bpm: "100" });
    await renameFirstSet(band, "Alex");
    await signIn("alex");
    await syncNow(band, "needs_review");
    const found = await c.ipc("review_items", { bandId: band });
    if (found.versions.length !== 3) throw new Error(`items: ${found.versions.length}`);
    await c.setLocale("en");
    await k.waitSync("3 items have different versions");
    await c.shot("review-01-status");
    await openReview(
      `document.querySelectorAll("dialog[open] .review-item").length === 3`,
      "Review changes",
    );
    await c.shot("review-02-versions-en");
    // German at 900×600: the dialog scrolls inside, the page does not.
    await k.emulate(900, 600);
    await c.setLocale("de");
    await openReview(
      `document.querySelectorAll("dialog[open] .review-item").length === 3`,
      "Änderungen prüfen",
    );
    await c.checkNoPageScroll("de 900x600 versions");
    await c.shot("review-03-versions-de-900x600");
    await c.send("Emulation.clearDeviceMetricsOverride");
    await c.setLocale("en");
    await openReview(
      `document.querySelectorAll("dialog[open] .review-item").length === 3`,
      "Review changes",
    );

    // Keep mine (the song title), keep theirs (the tempo), keep both (the set, named copy).
    await inItem("What differs: title", "Keep mine");
    await c.waitFor(inDialog("Kept your version of"), "keep mine");
    await c.shot("review-04-kept-mine");
    await inItem("What differs: tempo", "Keep theirs");
    await c.waitFor(
      `document.querySelectorAll("dialog[open] .review-item").length === 1`,
      "keep theirs",
    );
    await c.evaluate(`(() => {
      const card = [...document.querySelectorAll("dialog[open] .review-item")].find((e) => e.textContent.includes("What differs: name"));
      card.querySelector("input").setAttribute("data-shot", "copy-name");
      return true;
    })()`);
    await c.typeInto("[data-shot=copy-name]", "Synthetic Set (Sam's version)");
    await c.shot("review-05-keep-both-name");
    await inItem("What differs: name", "Keep both");
    await c.waitFor(inDialog("Nothing to review"), "the empty list");
    await c.shot("review-06-resolved");
    // The decisions are in the library: my title, their tempo, a copy of the set.
    const a = await c.ipc("song_detail", { bandId: band, songId: songA.id });
    const b = await c.ipc("song_detail", { bandId: band, songId: songB.id });
    if (a.title !== `${songA.title} (Alex)`) throw new Error(`keep mine: ${a.title}`);
    if (b.bpm !== "140") throw new Error(`keep theirs: ${b.bpm}`);
    const sets = await c.ipc("set_list", { bandId: band });
    if (!sets.some((x) => x.name === "Synthetic Set (Sam's version)")) {
      throw new Error("keep both: no copy of the set");
    }
    // The dialog ran a synchronization after each decision; the band is up to date.
    await closeReview("Close");
    await c.setLocale("en");
    await k.waitSync("Up to date");
    await syncNow(band, "synced");

    // ---- the member removes 6 of 21 songs; the leader's sync stops before removing them
    await switchTo("sam", "member");
    await syncNow(band, "synced");
    await removeExtras(band, [1, 2, 3, 4, 5, 6]);
    await syncNow(band, "synced");
    await switchTo("alex");
    await syncNow(band, "needs_review");
    const stop = (await c.ipc("review_items", { bandId: band })).removals;
    if (stop === null || stop.removed.songs !== 6) {
      throw new Error(`removal stop: ${JSON.stringify(stop)}`);
    }
    await c.setLocale("en");
    await k.waitSync("Many removals from the band wait for your decision");
    await c.shot("review-07-removals-status");
    await openReview(inDialog("Many removals"), "Review changes");
    await c.shot("review-08-removals-en");
    await inDialogButton(c, "Accept the removal");
    await c.waitFor(inDialog("Decision saved"), "the decision");
    await c.shot("review-09-accepted");
    await closeReview("Close");
    for (let i = 0; i < 40 && (await extras(band)) !== 4; i++) await sleep(500);
    if ((await extras(band)) !== 4) throw new Error("accepted removals were not carried out");
    const trash = await c.ipc("list_trash", { bandId: band });
    if (trash.filter((e) => e.action === "delete_song").length < 6) {
      throw new Error("the removed songs are not in the trash");
    }

    // ---- the member removes 4 more; the leader restores them
    await switchTo("sam", "member");
    await syncNow(band, "synced");
    await removeExtras(band, [7, 8, 9, 10]);
    await syncNow(band, "synced");
    await switchTo("alex");
    await syncNow(band, "needs_review");
    await k.emulate(900, 600);
    await c.setLocale("de");
    await openReview(inDialog("Viele Löschungen"), "Änderungen prüfen");
    await c.checkNoPageScroll("de 900x600 removals");
    await c.shot("review-10-removals-de-900x600");
    await c.send("Emulation.clearDeviceMetricsOverride");
    await c.setLocale("en");
    await openReview(inDialog("Many removals"), "Review changes");
    await inDialogButton(c, "Restore them");
    await c.waitFor(inDialog("Decision saved"), "the decision");
    await c.shot("review-11-restored");
    await closeReview("Close");
    await sleep(1500);
    await syncNow(band);
    if ((await extras(band)) !== 4) throw new Error("restored songs are gone");
    await c.setLocale("en");
    await k.waitSync("Up to date");
    await c.shot("review-12-done");
  },

  async nothing(c) {
    await c.setLocale("en");
    await c.openPreview();
    await c.waitFor(`document.body.textContent.includes("Nothing to import")`, "the nothing state");
    await c.shot("preview-en-nothing");
    await c.evaluate(
      `document.querySelectorAll("details.other-items").forEach((d) => (d.open = true)); true`,
    );
    await c.shot("preview-en-nothing-open");
  },
};

// ---------------------------------------------------------------------------------------------

const { scenarios, port, out } = parseArgs(process.argv.slice(2));
if (process.platform !== "win32") {
  console.log(
    "shots.mjs: Windows only (WebView2 DevTools protocol); nothing to do on this platform.",
  );
  process.exit(0);
}
if (!fs.existsSync(EXE)) {
  console.error(
    `shots.mjs: ${path.relative(REPO, EXE)} is missing. Build the debug app with the embedded UI ` +
      "first: npm run tauri -w @cs/management-desktop -- build --debug",
  );
  process.exit(1);
}
let failed = 0;
for (const [i, name] of scenarios.entries()) {
  console.log(`${name}:`);
  const dir = out ?? path.join(HERE, "out", OUT_SUB[name] ?? "m3.2b");
  fs.mkdirSync(dir, { recursive: true });
  let app;
  try {
    app = await startApp(name, port + i);
    const c = cdp(app.ws, dir);
    await c.waitFor(`document.querySelector(".topbar") !== null`, "the UI");
    await sleep(600);
    await RUN[name](c, app.root, app, dir);
  } catch (e) {
    failed += 1;
    console.error(`  FAILED: ${e instanceof Error ? e.message : String(e)}`);
    // What the app showed when it failed (webview only), to debug the scenario.
    if (app !== undefined && !(e instanceof WrongBuild)) {
      await cdp(app.ws, dir)
        .shot("FAILED")
        .catch(() => undefined);
      for (const [n, ws] of app.extra.entries()) {
        if (ws.readyState !== 1) continue;
        await cdp(ws, dir)
          .shot(`FAILED-window-${n + 2}`)
          .catch(() => undefined);
      }
    }
    if (e instanceof WrongBuild) {
      app?.ws.close();
      break;
    }
  } finally {
    // Scenarios emulate 900×600 (Emulation.setDeviceMetricsOverride): the visible window then
    // draws the UI in a 900×600 area at the top left and the rest white. Clear it before the
    // session ends – also after a failure – so the window never stays in that state.
    for (const ws of app === undefined ? [] : [app.ws, ...app.extra]) {
      if (ws.readyState !== 1) continue;
      await Promise.race([
        cdp(ws, dir)
          .send("Emulation.clearDeviceMetricsOverride")
          .catch(() => undefined),
        sleep(2000),
      ]);
    }
    for (const ws of app?.extra ?? []) ws.close();
    app?.ws.close();
    app?.child.kill();
    await sleep(500);
  }
}
console.log(
  failed === 0
    ? `done: ${path.relative(REPO, out ?? path.join(HERE, "out"))}`
    : `${failed} scenario(s) failed`,
);
process.exit(failed === 0 ? 0 : 1);
