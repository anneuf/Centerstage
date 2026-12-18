# Management desktop – security baseline and IPC surface (M3.1, M3.1b, M3.2b, M3.2c, M3.2e, M3.3c, M3.3g, M3.3d, M3.3h, M3.4b, M3.5b, M3.6c, M3.7b, M3.7c, M3.8a, M3.9b, M4.5b, M4.5c)

Input for the security review of backlog step 3.1 ("security review finds no broad fs/shell
access"). Covers the Tauri 2 shell `cs-desktop` (`src-tauri/`) and its React UI (`src/`). Status:
2026-12-05, Tauri 2.13.0. M3.1b (same day): app identifier `de.centerstage.desktop`,
single-instance guard (no IPC surface), five UI locales for the import dialog title – no new
command, permission or plugin. M3.2b (2026-12-07): the import became preview → selection; the
command `import_band_repository` was replaced by `preview_band_import`, `refresh_band_import` and
`import_band_selected` (see [IPC surface](#ipc-surface-every-command)); still no path from the
webview. M3.2c (2026-12-07): 14 library-editing commands (songs, arrangements, usage, undo,
trash) – typed arguments, IDs parsed by `cs-app`, text inputs bounded; errors gained an optional
`details` field (see [Library editing](#library-editing-m32c)). M3.2e (2026-12-07): two band
settings commands (`band_settings`, `set_band_key_notation`; ADR-0018) – same pattern as the
editing commands (revision, undo entry, band-scoped, typed enum argument); `list_bands` entries
carry the band's `keyNotation` (see [Band settings](#band-settings-m32e)). M3.3c (2026-12-08):
ten page commands (pages, drafts, the fit gate; ADR-0013) – same pattern, plus a 1 MiB bound on
the page document, which travels as JSON text and is parsed in Rust; `does_not_fit` errors carry
the fit report in `details` (see [Pages](#pages-drafts-and-the-fit-gate-m33c)). The UI now
bundles the Tiptap editor (`@cs/editor`) and the Arimo font files (`@cs/renderer`); no new
permission, plugin or CSP source. M3.3g (2026-12-08): `rename_voice` (the name of one voice of
the band's palette; same pattern as `set_band_key_notation`, see [Band settings](#band-settings-m32e)).
M3.3d (2026-12-08): four text import commands (`propose_text_import`, `repropose_text_import`,
`repaginate_text_import`, `import_text_pages`; ADR-0013) – the text file is chosen in a native
dialog opened by Rust and read there (≤ 1 MiB); the proposal stays in Rust under a token, the
webview sends back only the token and page breaks (see [Text import](#text--chordpro-import-m33d)).
No new permission beyond the four `allow-*`, no plugin, no CSP change. M3.3h (2026-12-09):
`create_band`, `rename_band` (a local band from nothing, its name; same pattern as the band
settings commands, see [Band settings](#band-settings-m32e)). M3.4b (2026-12-09): 22 set and
show commands (lists, details, create/rename/duplicate/delete, entries and slots, reorder, the
show's stage check) – same pattern as the editing commands (see [Sets and shows](#sets-and-shows-m34b));
`delete_song`/`delete_arrangement` no longer refuse songs used by sets (the entries are removed
in the same undoable step, ADR-0017 amendment M3.4a). M3.5b (2026-12-09): seven PDF commands
(`add_pdf` with a native file dialog opened by Rust, `add_pdf_pages`, `preview_pdf_replacement`,
`replace_pdf`, `asset_list`, `unreferenced_assets`, `asset_bytes`; ADR-0007) – PDFs are named by
their hash within one band, the webview never sends a path or bytes (see [PDFs](#pdfs-m35b)).
**CSP change:** `worker-src 'self'` (the pdf.js worker) and `connect-src 'self'` (pdf.js data
files from the app) for the PDF previews; the build now ships the pdf.js data folders under
`pdfjs/` (see [CSP](#csp)). M3.5b part 2 (2026-12-10): three commands to move **one member's**
personal content to a new PDF (`preview_personal_pdf_move`, `move_personal_pdf`,
`personal_on_replaced_pdfs`); `asset_bytes` now looks up the single asset record
(`Library::asset`, security review I5). M3.6c (2026-12-10): canvas pages – `create_canvas_page`
(an empty canvas page; same pattern as `create_page`) and `add_image` (a PNG/JPEG chosen in a
native file dialog opened by Rust, same pattern as `add_pdf`; see [Canvas pages and
images](#canvas-pages-and-images-m36c)). **No CSP change:** images on canvas pages are drawn from
bytes fetched over `asset_bytes` into a `<canvas>` (`createImageBitmap`), so `img-src` stays
`'self'` without `blob:`/`data:`. M3.7b (2026-12-11): `export_chordpro` – the **first command
that writes outside the app's data dir**: one `.cho` file at the path chosen in a native save
dialog opened by Rust (no path from the webview; a target inside the data dir is refused); see
[ChordPro export](#chordpro-export-m37b). No new permission beyond `allow-export-chordpro`, no
plugin, no CSP change. M3.7c (2026-12-11): the **desktop teleprompter** – a **second window**
(label `teleprompter`, page `teleprompter.html` of the same bundle) with **its own capability**
granting only the commands it needs, and ten commands (`teleprompter_*` wrappers of
`cs_app::teleprompter`, `open_teleprompter_window`, `teleprompter_fullscreen`); see
[Teleprompter](#teleprompter-m37c). Both windows get the same hardening (`lib.rs` `hardened`).
Still no `core:*` permission (the window polls its state instead of listening to events, and
fullscreen is an app command limited to the teleprompter window), no plugin, no CSP change.
M3.9b (2026-12-15): **members and personal content** – 19 commands wrapping `cs_app::members`
and `cs_app::personal` (members, a member's view of an arrangement, own versions with drafts and
the fit gate, content without a page, the PDF assignment), `teleprompter_open_as` (main window)
and `teleprompter_personal_layer` (**teleprompter window only**, added to its capability); see
[Members and personal content](#members-and-personal-content-m39b). Same pattern as the page
commands (IDs parsed after a length check, bodies as JSON text ≤ 1 MiB, revisions, one undo
entry per change). No path, no new plugin, no CSP change. Until band accounts exist (M4) the
desktop user picks the member they edit for; there is no per-member authorization yet.
M4.5b (2026-12-17): **band sharing** – 16 commands for Git host sign-in, "Share this band",
"Join a band", invites, the sync status and Diagnostics (ADR-0019), wrapping `cs_app::sharing`
and `cs-host`. Two new outside effects: the app **opens the system browser** (https only, URL
built in Rust) and **listens on a loopback port** during a browser sign-in. Tokens stay in Rust
(OS credential store); the webview never receives one. See
[Band sharing](#band-sharing-m45b). No plugin, no `core:*` permission, no CSP change (all host
traffic is made by Rust, not the webview).

## Trust model

- The **webview is treated as untrusted**: it renders only the bundled UI, but anything it sends
  over IPC is validated in Rust. It never gets a file path, URL, SQL or shell access.
- The **Rust side** owns the library DB (`cs-store`, ADR-0005/ADR-0010) and the asset files. It
  reads the file system only in three places: the app data dir, the folder the **user picked
  in a native dialog opened by Rust** (band import), and the one file the user picked in a
  native dialog opened by Rust (text import, M3.3d; read once, at most 1 MiB + 1 byte).
- Band data in the imported folder is untrusted input; `cs-repo-format` reads only layout paths,
  never follows symlinks, size-checks every file and refuses damaged repositories (write
  blockers); asset bytes are hashed and must match their SHA-256 name.

## Configuration (`src-tauri/tauri.conf.json`)

| Setting | Value | Why |
| --- | --- | --- |
| `app.withGlobalTauri` | `false` | no `window.__TAURI__`; the UI imports `invoke` from `@tauri-apps/api/core` |
| `app.windows` | one window, label `main`, `create: false` | created in `lib.rs` with the navigation lock below; the teleprompter window (label `teleprompter`, M3.7c) is created at runtime by `open_teleprompter_window` with the same hardening |
| `app.security.capabilities` | `["main", "teleprompter"]` | only `capabilities/main.json` and `capabilities/teleprompter.json` are active, one per window label |
| `app.security.csp` | see [CSP](#csp) | strict, no remote origins |
| `app.security.devCsp` | production CSP + `ws://localhost:1420` (Vite HMR) + `'unsafe-inline'` styles | dev server only (`tauri dev`), never in a release build |
| `app.security.freezePrototype` | `true` | `Object.prototype` frozen before the UI runs (prototype pollution) |
| `app.security.assetProtocol.enable` | `false` | no `asset:` protocol, no file scope |
| `app.security.dangerousDisableAssetCspModification` | `false` | Tauri adds hashes for its own init scripts to the CSP |
| `pattern` | default (brownfield) | isolation pattern not used (see open points) |
| `plugins` | none | no Tauri plugins at all (Cargo.toml and package.json) |
| `bundle.active` | `false` | no installer yet (M7) |
| `identifier` | `de.centerstage.desktop` | owner decision 2026-12-05; it names the app-data dir |

Tauri crate features: `wry`, `compression`, `common-controls-v6`, `x11`, `dbus` (Linux only) –
the defaults **without `dynamic-acl`** (no runtime capability changes). Not enabled:
`protocol-asset`, `devtools` (dev tools exist in debug builds only), `isolation`,
`macos-private-api`, `webview-data-url`, `tray-icon`, `unstable`.

### Window hardening (`src-tauri/src/lib.rs`)

Every window is built through `hardened(WebviewWindowBuilder)` (M3.7c): the main window from its
config entry, the teleprompter window from `WebviewUrl::App("teleprompter.html?band=<id>")`.
`tests/config.rs` checks that `lib.rs` has exactly these two builders and that both go through
`hardened`. When the teleprompter window already exists for another band, it is navigated to the
new band's page only if `is_app_url` accepts the URL.

- `on_navigation`: exactly one app origin per platform – `tauri://localhost` (macOS/Linux),
  `http://tauri.localhost` without a port (Windows); the other scheme is refused because it would
  reach the network (`*.localhost` = loopback; M3.1 security review, finding 2). The dev server
  `http://localhost:1420` only in `cfg(dev)` builds (`is_app_url`, unit-tested).
- `on_new_window`: always `Deny` (`window.open`, `target=_blank`).
- `on_download`: always refused.
- Release guard: `#[cfg(all(dev, not(debug_assertions)))] compile_error!` – a release binary
  that would load the UI from the dev server does not compile; release builds must use
  `tauri build` (embedded UI).

## CSP

Production (sent as an HTTP header by Tauri's custom protocol; Tauri appends a `sha256-` hash for
its own injected init script to `script-src`):

```text
default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self';
connect-src 'self' ipc: http://ipc.localhost; object-src 'none'; base-uri 'none';
form-action 'none'; frame-src 'none'; worker-src 'self'
```

- `connect-src ipc: http://ipc.localhost`: Tauri's IPC transport (`ipc://localhost` on
  macOS/Linux, `http://ipc.localhost` on Windows). No other origin.
- `connect-src 'self'` and `worker-src 'self'` (M3.5b, PDF previews): pdf.js runs its parser in
  a worker loaded from the app's own bundle (`pdf.worker.min.mjs`) and fetches its data files
  (standard fonts, cMaps, colour profiles) from `pdfjs/` of the app origin
  (`@cs/renderer/vite-plugin`, which also checks their licences and that no emitted script
  contains `eval`/`Function(`). The PDF bytes themselves come over IPC (`asset_bytes`), not by
  URL. pdf.js runs without scripting, XFA or the annotation layer (`@cs/renderer`). The wasm
  decoders (JBIG2, JPEG 2000, colour management) are shipped but WebAssembly cannot be compiled:
  the CSP has no `'wasm-unsafe-eval'`; pdf.js then uses its JavaScript fallbacks where it has
  them (not verified with such a PDF; open point).
- **Worker CSP (M3.5b security review M1):** Tauri attaches the CSP header to HTML responses
  only, and a dedicated worker is governed by its own script response's policy, not the
  page's. Observed in the debug app on Windows (WebView2, 2026-12-09), inside the running pdf.js
  worker (`/assets/pdf.worker.min-*.mjs`): `eval`, `WebAssembly.compile` and
  `fetch('https://example.com/')` all **worked, with no violation**. Fix: `lib.rs`
  (`on_web_resource_request` → `add_script_csp`) adds
  `default-src 'none'; script-src 'self'; connect-src 'self'` to every `.js`/`.mjs` response of
  the app that has no CSP yet (on a non-worker script it has no effect; Tauri's HTML CSP is
  never replaced). Re-checked the same way: `eval`, WebAssembly and the remote fetch are all
  **blocked** (`securitypolicyviolation` for `script-src` ×2 and `connect-src`), and the PDF
  previews still render. Pinned by `visual/shots.mjs pdf` (it attaches to the worker over CDP,
  with `allowUnsafeEvalBlockedByCSP: false`, and fails unless all three are blocked) and by the
  `lib.rs` unit test `app_scripts_get_their_own_csp`. The hook covers only the app's
  own protocol (Tauri does not run it for the dev server), so `tauri dev` workers stay
  unrestricted.
- No `unsafe-eval`, no `unsafe-inline`, no `data:`/`blob:`, no remote origin anywhere.
- Images on canvas pages (M3.6c) are not loaded by URL: the UI fetches the asset's bytes over
  `asset_bytes`, decodes them with `createImageBitmap` and draws them into a `<canvas>`
  (`src/canvasAssets.tsx`). `img-src 'self'` therefore needs no `blob:` or `data:`; a decode
  failure shows the renderer's "image unavailable" box.
- The Vite build inlines nothing (`assetsInlineLimit: 0`, no module-preload polyfill); styles are
  one CSS file; React sets inline styles only via CSSOM (allowed by CSP).
- Fonts: the Arimo `.woff2`/`.woff` files of `@cs/renderer` (OFL-1.1) are bundled and served
  from the app origin (`font-src 'self'`); no CDN. Everything else uses system fonts (M3.3c).
- The Tiptap editor is created with `injectCSS: false` (`@cs/editor`), so it adds no `<style>`
  element that `style-src 'self'` would block; its styles come from `editor.css` in the bundle.
- The dev CSP has the same `'self'` additions (plus `ws://localhost:1420`).
- The teleprompter window (M3.7c) loads `teleprompter.html` from the same custom protocol, so it
  gets the same CSP header and the same script CSP hook; no source was added for it. Its images
  and PDF previews use the same byte-over-IPC path (`teleprompter_asset_bytes`). Checked in the
  debug app by `visual/shots.mjs teleprompter` (inline script, `eval` and a remote `fetch` all
  blocked in that window).

Observed on Windows (WebView2, debug app with embedded UI, 2026-12-05): header as above plus the
Tauri hash; an injected inline `<script>` was blocked; `fetch('https://example.com/')` was
blocked by `connect-src`; `location.href = 'https://example.com/'` stayed on
`http://tauri.localhost/`; `window.open(...)` returned `null`; `window.__TAURI__` undefined;
`Object.isFrozen(Object.prototype)` true; no CSP violation from the app itself.

## Capability (`src-tauri/capabilities/main.json`)

```json
{
  "identifier": "main",
  "local": true,
  "windows": ["main"],
  "permissions": [
    "allow-app-info",
    "allow-list-bands",
    "allow-library-summary",
    "allow-list-songs",
    "allow-preview-band-import",
    "allow-refresh-band-import",
    "allow-import-band-selected",
    "allow-song-detail",
    "allow-create-song",
    "allow-update-song",
    "allow-song-usage",
    "allow-delete-song",
    "allow-create-arrangement",
    "allow-update-arrangement",
    "allow-duplicate-arrangement",
    "allow-arrangement-usage",
    "allow-delete-arrangement",
    "allow-undo-history",
    "allow-undo-edit",
    "allow-list-trash",
    "allow-purge-trash-item",
    "allow-band-settings",
    "allow-set-band-key-notation",
    "allow-rename-voice",
    "allow-create-band",
    "allow-rename-band",
    "allow-propose-text-import",
    "allow-repropose-text-import",
    "allow-repaginate-text-import",
    "allow-import-text-pages",
    "allow-page-list",
    "allow-create-page",
    "allow-duplicate-page",
    "allow-delete-page",
    "allow-reorder-pages",
    "allow-page-detail",
    "allow-save-draft",
    "allow-finish-page",
    "allow-discard-draft",
    "allow-page-drafts",
    "allow-set-list",
    "allow-set-detail",
    "allow-create-set",
    "allow-rename-set",
    "allow-duplicate-set",
    "allow-set-usage",
    "allow-delete-set",
    "allow-add-set-entry",
    "allow-update-set-entry",
    "allow-remove-set-entry",
    "allow-reorder-set-entries",
    "allow-show-list",
    "allow-show-detail",
    "allow-create-show",
    "allow-update-show",
    "allow-duplicate-show",
    "allow-delete-show",
    "allow-add-show-set",
    "allow-update-show-set",
    "allow-remove-show-set",
    "allow-reorder-show-sets",
    "allow-check-show",
    "allow-add-pdf",
    "allow-add-pdf-pages",
    "allow-preview-pdf-replacement",
    "allow-replace-pdf",
    "allow-asset-list",
    "allow-unreferenced-assets",
    "allow-asset-bytes",
    "allow-preview-personal-pdf-move",
    "allow-move-personal-pdf",
    "allow-personal-on-replaced-pdfs",
    "allow-create-canvas-page",
    "allow-add-image",
    "allow-export-chordpro",
    "allow-teleprompter-state",
    "allow-teleprompter-open",
    "allow-open-teleprompter-window",
    "allow-member-list",
    "allow-create-member",
    "allow-update-member",
    "allow-member-usage",
    "allow-delete-member",
    "allow-member-view",
    "allow-personal-items",
    "allow-personal-detail",
    "allow-create-personal",
    "allow-make-own-version",
    "allow-save-personal-draft",
    "allow-finish-personal",
    "allow-discard-personal-draft",
    "allow-personal-drafts",
    "allow-delete-personal",
    "allow-retarget-personal",
    "allow-unreferenced-personal",
    "allow-preview-pdf-assignment",
    "allow-assign-pdf",
    "allow-teleprompter-open-as",
    "allow-sharing-overview",
    "allow-sign-in",
    "allow-cancel-sign-in",
    "allow-sign-in-with-token",
    "allow-sign-out",
    "allow-open-host-page",
    "allow-band-sharing",
    "allow-share-band",
    "allow-cancel-band-setup",
    "allow-discard-band-setup",
    "allow-read-invite",
    "allow-find-invite-by-code",
    "allow-join-band",
    "allow-find-host-user",
    "allow-invite-member",
    "allow-invite-again",
    "allow-sync-now",
    "allow-auto-sync",
    "allow-remove-band-member",
    "allow-diagnostics"
  ]
}
```

- The `allow-*` permissions are generated by `tauri-build` from the command list in
  `src/command_names.rs` (`AppManifest::commands`, `build.rs`); a command not in that list has no
  permission and cannot be granted.
- **No `core:*` permission** (not even `core:default`): the UI uses no events, window, path, menu
  or app APIs. **No plugin permission.** No `remote` URLs, no other webviews.
- `main` gets every command except the seven that only the teleprompter window uses
  (`teleprompter_apply`, `_snapshot`, `_asset_bytes`, `_check`, `_reload`, `_close`,
  `_fullscreen`): the main window can ask for the state, open a show (show builder) and open the
  window, but never steps, reloads or closes a running show itself.

### Teleprompter capability (`src-tauri/capabilities/teleprompter.json`, M3.7c)

```json
{
  "identifier": "teleprompter",
  "local": true,
  "windows": ["teleprompter"],
  "permissions": [
    "allow-show-list",
    "allow-teleprompter-state",
    "allow-teleprompter-open",
    "allow-teleprompter-apply",
    "allow-teleprompter-snapshot",
    "allow-teleprompter-asset-bytes",
    "allow-teleprompter-check",
    "allow-teleprompter-reload",
    "allow-teleprompter-close",
    "allow-teleprompter-fullscreen",
    "allow-teleprompter-personal-layer"
  ]
}
```

The teleprompter window cannot edit, import, export or read anything beyond the show list and the
open show (no `asset_bytes`, no page or song commands). The union of both capabilities is
exactly the command list (`tests/config.rs`).

## IPC surface (every command)

All commands are `async` and run their work on a blocking worker thread. Arguments are typed
(serde); a malformed argument fails deserialization before the command runs. Errors are
`{ code, message, details? }` with `code` ∈ `invalid_argument`, `unknown_band`, `refused`,
`stale_preview`, `busy`, `failed`, `library_unavailable`, and for editing `invalid_input`,
`not_found`, `stale_record`, `in_use`, `undo_not_possible`, for pages `does_not_fit`, and for
the text import the refusals of the file `too_large`, `binary`, `invalid_encoding`, `empty`,
`too_many_lines`, `too_many_pages` (M3.3d), and for PDFs the refusals of the file `pdf_empty`,
`pdf_too_large`, `not_a_pdf`, `pdf_encrypted`, `pdf_malformed`, `pdf_unsupported` (M3.5b), and
for images `image_empty`, `image_too_large`, `not_an_image`, `image_unsupported`,
`image_malformed`, `image_dimensions_too_large` (M3.6c), and for the ChordPro export
`target_in_library` (M3.7b), and for member views `personal_not_loadable` (M3.9b).
`details` is present only for `invalid_input` (`{ "fields": [{ field, code, problem }] }`),
`in_use` (`{ "usage": { sets, shows, isDefaultArrangement, pageDrafts, drafts, arrangements,
pages, personalContents, personalDrafts?, deviceAccount? } }`; set and show names of the same
band; `drafts` names the pages with a draft, M3.3c; the last two block deleting a member, M3.9b) and `does_not_fit` (`{ "fitReport": { fits, problems: [{ code, path, block,
line, element, chord, otherChord, excessPx, detail }], missingGlyphs } }`, M3.3c) – pinned in `commands.rs` unit tests,
`tests/ipc.rs` and `src/ipc.test.ts`.

| Command (JS args) | Rust args | Reads | Writes | Notes |
| --- | --- | --- | --- | --- |
| `app_info()` | – | in-memory state | – | returns version, data dir path (display only), library open error, debug flag |
| `list_bands()` | – | library DB: `bands` | – | `[{ id, name, keyNotation }]`, sorted (`keyNotation`: `"english"` / `"german"`, ADR-0018) |
| `library_summary({ bandId })` | `band_id: String` → `BandId` (UUID parse) | library DB, band-scoped: songs, arrangements, pages, sets, shows, assets (counts) | – | unknown band → `unknown_band` |
| `list_songs({ bandId, query? })` | `band_id: String`, `query: Option<String>` (≤ 200 chars) | library DB, band-scoped: songs, arrangements | – | substring match on title/artist; no SQL is built from `query` (filtered in Rust) |
| `preview_band_import({ locale })` | `locale: "en" \| "de" \| "fr" \| "it" \| "es"` (enum `UiLocale`; only picks the dialog title) | the folder chosen in the **native folder dialog opened by Rust** (`rfd`, modal to the main window): layout paths of a `cs-repo v1` band repository via `cs-repo-format`; library DB (band-scoped records, to compare) | – (in memory: the chosen folder + the preview's revision, see below) | dialog cancelled → `{ status: "cancelled" }`; else `{ status: "preview", ...ImportPreview }` (items with status, change-summary codes, dependencies; labels and counts only, no lyrics/page content); refused on repository write blockers, unresolved `_conflicts`, invalid data |
| `refresh_band_import()` | – | the folder of the last preview (Rust state), as above | – (replaces the remembered revision) | after a `stale_preview` refusal; no preview yet → `invalid_argument`; no dialog |
| `import_band_selected({ selection })` | `selection: ImportSelection` = `{ revision: String, items: [{ id: String, resolution?: "take_incoming" \| "keep_local" \| "keep_both" }], copyTitleSuffix?: String }` (suffix ≤ 40 chars, else `invalid_argument` before anything is read) | the folder of the last preview (Rust state) | library DB (`save_library`, one transaction); asset files `<data_dir>/bands/<band_id>/assets/<sha256>` (temp + fsync + rename) | no preview → `invalid_argument`; `revision` ≠ the remembered preview's → `stale_preview`; folder or library changed since the preview (`cs-app` refusal) → `stale_preview`; the selection rules of `cs-app` (`import::select`: unknown/local-only/duplicate IDs, `keep_both` for non-songs, inconsistent selections) → `refused`; one import at a time (`busy`); records are inserted/updated, never deleted; changed records are only replaced with `take_incoming` |

No command accepts a path, URL, file name, SQL fragment, shell argument or arbitrary JSON.

### Library editing (M3.2c)

Thin wrappers of `cs_app::edit` (one SQLite transaction per edit; record, outbox row and undo
entry together, ADR-0017). Every command takes `bandId` and is band-scoped in `cs-app`: an ID of
another band is `not_found` (tested with the twin fixture, where both bands use the same record
IDs). IDs are parsed with `cs_app::library::parse_*_id` (canonical UUID, else
`invalid_argument`); `SongInput`/`ArrangementInput` are `deny_unknown_fields` structs.

| Command (JS args) | Writes | Notes |
| --- | --- | --- |
| `song_detail({ bandId, songId })` | – | song + arrangements with revisions |
| `create_song({ bandId, song, arrangementName })` | song + empty default arrangement | `arrangementName`: no length limit, counts towards the 1 MiB guard |
| `update_song({ bandId, songId, revision, song })` | song | `stale_record` if the revision differs |
| `song_usage({ bandId, songId })` | – | sets/shows using it, what would go to the trash |
| `delete_song({ bandId, songId, revision })` | song, arrangements, pages, personal content → trash | `in_use` with `details.usage` while a set uses it |
| `create_arrangement({ bandId, songId, arrangement })` | arrangement | |
| `update_arrangement({ bandId, arrangementId, revision, arrangement })` | arrangement | |
| `duplicate_arrangement({ bandId, arrangementId, name })` | arrangement + page copies | `name`: no length limit, counts towards the 1 MiB guard |
| `arrangement_usage({ bandId, arrangementId })` | – | |
| `delete_arrangement({ bandId, arrangementId, revision })` | arrangement, pages, personal content → trash; set entries choosing it removed (same step) | `in_use` for the default arrangement or page drafts |
| `undo_history({ bandId, limit? })` | – | `limit` 1–100 (default 20), else `invalid_argument` |
| `undo_edit({ bandId, entryId })` | the step's records (restore of a trash item too) | `undo_not_possible` if changed since |
| `list_trash({ bandId })` | – | |
| `purge_trash_item({ bandId, entryId })` | removes the trash entry for good | non-trash entries → `invalid_argument`; the UI confirms separately |

Input bounds (desktop IPC, checked before the library is touched). Free text has no length limit
(owner decision 2026-12-07): title, artist, notes, arrangement and duplicate names, so an imported
song never has to be shortened before it can be saved (cs-domain still limits the title to 200
chars; that error comes back as `invalid_input` for the field). Purely technical guard instead:
an edit request whose strings total more than 1 MiB (UTF-8) is rejected with `invalid_argument`
(no field details), far above any real song. Kept per-field bounds (`invalid_input` with field
details): key, BPM, time signature, key/BPM overrides ≤ 20 chars; ≤ 50 tags, each ≤ 200 chars
(the domain limits a tag to 50); `defaultArrangementId` ≤ 128; IDs and revision ≤ 128
(`invalid_argument`). Restore uses `undo_edit` (one
command for both) to keep the surface small.

### Band settings (M3.2e)

Thin wrappers of `cs_app::edit` like the editing commands: band-scoped, revision checked, one
SQLite transaction with the outbox row and the undo entry (ADR-0017). The band record is only ever
replaced, never created or deleted by an edit.

| Command (JS args) | Writes | Notes |
| --- | --- | --- |
| `band_settings({ bandId })` | – | `{ bandId, revision, name, locale, keyNotation, voicePalette }` (`voicePalette`: the band's voices `{ id, name, color }`, M3.3f; colours for the page editor) |
| `set_band_key_notation({ bandId, revision, keyNotation })` | the band record (`settings.key_notation`) | `keyNotation`: `"english"` \| `"german"` (enum `KeyInputNotation`, anything else fails deserialization); `stale_record` if the band changed since `revision` (also a revision of another band); no change → `undo: null`; undo entry action `update_band_settings` with `songId`/`songTitle` `null` and `bandName`; revision ≤ 128 chars, else `invalid_argument` |
| `rename_voice({ bandId, revision, voiceId, name })` (M3.3g) | the band record (`settings.voice_palette[i].name`; colour, ID, order unchanged) | `voiceId` ≤ 128 chars, then `cs_app::library::parse_voice_id`; `name` ≤ 1 KiB (UTF-8, technical bound – the domain has no limit), both else `invalid_argument` before the library is touched; trimmed by `cs-app`; blank → `invalid_input` (field `name`, code `empty`); unknown voice → `not_found`; `stale_record` as above; undo entry `update_band_settings` |

| `create_band({ band: { name, locale, keyNotation? } })` (M3.3h) | a new band record (new ID, default voice palette) + outbox row + undo entry `create_band` | `band`: `cs_app::bands::NewBand` (serde, unknown fields refused; `locale` one of the five codes; `keyNotation` `english` (default) / `german`); `name` ≤ 1 KiB (technical bound, the domain has none) else `invalid_argument` before the library is touched; blank → `invalid_input` (`name`/`empty`); names may repeat (bands are told apart by ID). Undo (`undo_edit` with the new band's ID) deletes the band only while it is empty and untouched, else `undo_not_possible` |
| `rename_band({ bandId, revision, name })` (M3.3h) | the band record (`name`) | as `rename_voice`: revision, 1 KiB bound, blank → `invalid_input`; `unknown_band`; undo entry `update_band_settings` |

Undo of a band settings change uses `undo_edit` (no new command). Band names appear in undo
entries (labels only).

### Pages, drafts and the fit gate (M3.3c)

Thin wrappers of `cs_app::pages` (ADR-0013 and its amendments; one SQLite transaction per change
with outbox row and undo entry, ADR-0017). Every command takes `bandId` and is band-scoped in
`cs-app` (twin fixture: a page ID of the other band is `not_found`). Page and arrangement IDs are
parsed in the desktop crate before the library is touched: ≤ 128 chars, then `cs-app`'s
`library::parse_page_id` / `parse_arrangement_id` (canonical UUID), else `invalid_argument`
("not a page ID"). The document is parsed into `cs_app::pages::PageDocument` (M3.3f). Revisions
≤ 128 chars.

| Command (JS args) | Writes | Notes |
| --- | --- | --- |
| `page_list({ bandId, arrangementId })` | – | pages in stage order: number, revision, layout, a one-line text preview (≤ 80 chars), `fits`, `hasDraft`, `draftFits`; IDs of drafts whose page is not in the list |
| `create_page({ bandId, arrangementId, position? })` | an empty page + the arrangement's page order | `position` 0-based (default: the end); past the end → `invalid_argument` (`cs-app`) |
| `duplicate_page({ bandId, pageId })` | a copy after the page + page order | |
| `delete_page({ bandId, pageId, revision })` | page → trash, page order | `in_use` with `details.usage.drafts` while a draft exists |
| `reorder_pages({ bandId, arrangementId, revision, order })` | the arrangement's page order | `order`: ≤ 10 000 IDs, each parsed; must be the same pages in a new order, else `invalid_argument` (`cs-app`) |
| `page_detail({ bandId, pageId })` | – | the library page (`cs.page` document), its fit report and the local draft if any |
| `save_draft({ bandId, pageId, baseRevision?, document })` | the local draft (never refused for content) | `document`: **JSON text ≤ 1 MiB (UTF-8 bytes)**, checked before parsing, then parsed as a `cs.page` document (`invalid_argument` otherwise); returns `savedAtMs` (`null`: equal to the library, no draft kept), `stale`, the fit report |
| `finish_page({ bandId, pageId, expectedRevision? })` | the page (and the arrangement for a draft-only page); the draft is removed | `does_not_fit` with `details.fitReport` (the draft stays); `stale_record` if the library page changed since `expectedRevision` |
| `discard_draft({ bandId, pageId })` | removes the local draft | the UI confirms first |
| `page_drafts({ bandId })` | – | every draft of the band: page, song/arrangement labels, `stale`, `fits`, `savedAtMs` |

Drafts are local to this computer (they are not band data until finished) and contain page text;
they live in the library database (`cs-store` table `page_drafts`) under the data dir, never
in the outbox or the band repository. The fit check
runs in Rust (`cs-app`), never trusting the UI's own layout.

### Sets and shows (M3.4b)

Thin wrappers of `cs_app::sets` (ADR-0017 amendment M3.4a), the same pattern as library
editing: band-scoped, IDs parsed by `cs_app::library::parse_{set,set_entry,show,show_slot}_id`,
revisions ≤ 128 chars, every write one journal step with an undo entry; `SetEntryInput` and
`ShowInput` are `deny_unknown_fields` structs.

| Command (JS args) | Writes | Notes |
| --- | --- | --- |
| `set_list({ bandId })`, `set_detail({ bandId, setId })` | – | entries with fit marks, durations `{ knownS, unknownCount }`, the shows using the set |
| `create_set({ bandId, name })`, `rename_set({ bandId, setId, revision, name })`, `duplicate_set({ bandId, setId, name })` | set | blank name → `invalid_input` (`name`/`empty`) |
| `set_usage({ bandId, setId })` | – | shows using it (delete confirmation) |
| `delete_set({ bandId, setId, revision })` | set → trash; its slots removed from every show (same step) | |
| `add_set_entry({ bandId, setId, revision, songId, entry, position? })`, `update_set_entry({ …, entryId, entry })`, `remove_set_entry({ …, entryId })`, `reorder_set_entries({ …, order })` | set | `entry`: `{ arrangementId?, keyOverride?, keyNotation?, bpmOverride?, note? }` |
| `show_list({ bandId })`, `show_detail({ bandId, showId })` | – | |
| `create_show({ bandId, show })`, `update_show({ bandId, showId, revision, show })`, `duplicate_show({ bandId, showId, name })`, `delete_show({ bandId, showId, revision })` | show (delete → trash) | `show`: `{ name, date?, venue?, notes? }`, `date` `YYYY-MM-DD` |
| `add_show_set({ bandId, showId, revision, setId, label?, position? })`, `update_show_set({ …, slotId, label? })`, `remove_show_set({ …, slotId })`, `reorder_show_sets({ …, order })` | show | |
| `check_show({ bandId, showId })` | – | the real snapshot build (`cs_snapshot`): `loadable`, unfit pages, error, warnings |

Input bounds (before the library is touched): texts of one request ≤ 1 MiB in total
(`invalid_argument`); key/BPM overrides and `date` ≤ 20 chars, `arrangementId` ≤ 128
(`invalid_input` with field details); `order` ≤ 10 000 IDs (each parsed, else
`invalid_argument`); `position` ≤ 10 000 (past the list → `invalid_argument` from `cs-app`).

### PDFs (M3.5b)

Wrappers of `cs_app::pdfs` (ADR-0007, ADR-0013). Every call is band-scoped; a PDF is named by
its SHA-256 hash (≤ 128 chars, 64 hex digits, else `invalid_argument` before anything is read);
another band's PDF is `not_found`. `PdfPagesInput` and `PdfReplacement` are
`deny_unknown_fields` structs.

| Command (JS args) | Reads | Writes | Notes |
| --- | --- | --- | --- |
| `add_pdf({ bandId, locale })` | the **one file chosen in the native file dialog opened by Rust** (`rfd`, modal to the main window; filters `.pdf` and all files; title and filter names in `locale`); size checked from the metadata, then read through `take(50 MiB + 1)` and checked (`cs_app::pdf::inspect`) | asset file `<data_dir>/bands/<band_id>/assets/<sha256>` (temp + fsync + rename), then the asset record + outbox row + undo entry `add_pdf` (one transaction) | `library_unavailable` before the dialog; cancelled → `{ status: "cancelled" }`; else `{ status: "added", value: { asset, alreadyPresent, fileRepaired }, undo }`; refusals `pdf_empty`, `pdf_too_large`, `not_a_pdf`, `pdf_encrypted`, `pdf_malformed`, `pdf_unsupported`; `busy` while an import runs; a PDF the band already has is not added again |
| `add_pdf_pages({ bandId, arrangementId, expectedRevision, input, position? })` | library DB | library pages (one per PDF page, canvas + one PDF view) + arrangement order, one undo entry `add_pdf_pages` | `input`: `{ asset, firstPage?, lastPage?, fit? }` (`fit`: `page` \| `width`); range errors `invalid_input`; `position` ≤ 10 000 |
| `preview_pdf_replacement({ bandId, request })` | library DB | – | `request`: `{ oldAsset, newAsset, arrangementId?, mapping?: [{ oldPage, newPage? }] }`, mapping ≤ 100 000 entries; lists band pages, members' personal content (read only) and blocking drafts |
| `replace_pdf({ bandId, request, expectedRevision })` | library DB | the band pages of the preview, one undo entry `replace_pdf` | `stale_record` if the preview changed; `in_use` (drafts) while a changing page has a draft; **personal content is never changed** (each member decides for their own, ADR-0007 amendment 2026-12-09) |
| `asset_list({ bandId })`, `unreferenced_assets({ bandId })` | library DB; asset folder (file sizes, file names) | – | reports only; nothing is ever deleted |
| `personal_on_replaced_pdfs({ bandId })` | library DB | – | members' personal PDF views still on a PDF that a band page of the same arrangement no longer shows, with `suggestedAssets` (the other PDFs on that arrangement's band pages); a report, nothing changes |
| `preview_personal_pdf_move({ bandId, request })` | library DB | – | `request`: `{ personalContentId, oldAsset, newAsset, mapping?: [{ oldPage, newPage? }] }` (`deny_unknown_fields`; ID ≤ 128 chars, hashes checked, mapping ≤ 100 000 entries); **one** personal content item, never a batch; unknown item or another band's → `not_found`; item not on `oldAsset` → `invalid_argument` |
| `move_personal_pdf({ bandId, request, expectedRevision })` | library DB | that one personal content item + outbox row, one undo entry `move_personal_pdf` (no entry when nothing changes) | `stale_record` if the preview changed; the UI says this changes that member's content and should be done by or with that member (no "move all", owner rule) |
| `asset_bytes({ bandId, hash })` | the band's asset record (single lookup, `Library::asset`), then its stored file **read once** through `take(min(recorded size, 50 MiB) + 1)` and returned only if size and SHA-256 match (`cs_app::assets::stream_verified`) | – | raw IPC response (≤ 50 MiB), for the renderer's PDF previews; unknown or another band's asset → `not_found`; missing/damaged file → `failed`; at most 3 reads at a time (`MAX_ASSET_READS`), else `busy` |

The UI gets file names, sizes, page counts and hashes, never a path: error messages of the PDF
commands that `cs-app` words with the chosen file or the asset folder (`not_found` "does not
exist", `failed`, `invalid_argument` "is not a file") are replaced by fixed path-free texts
(`commands::path_free`, security review I4); `asset_bytes` words its own errors without paths. Undoing `add_pdf` removes
the record but never the file (refused while anything uses the PDF).

### Canvas pages and images (M3.6c)

Wrappers of `cs_app::pages` / `cs_app::images` (ADR-0013 canvas amendment). Band-scoped like
the page and PDF commands; IDs parsed the same way before the library is touched.

| Command (JS args) | Reads | Writes | Notes |
| --- | --- | --- | --- |
| `create_canvas_page({ bandId, arrangementId, position? })` | library DB | an empty canvas page + the arrangement's page order, undo entry `create_page` | `Library::create_page_with_layout(…, Layout::Canvas)`; `position` as `create_page` |
| `add_image({ bandId, locale })` | the **one file chosen in the native file dialog opened by Rust** (`rfd`, modal to the main window; filters PNG/JPEG (`png`, `jpg`, `jpeg`, both cases) and all files; title and filter names in `locale`); size checked from the metadata, read bounded and checked by `cs_app::image` (PNG or JPEG, ≤ 20 MiB, ≤ 16 384 px per side, ≤ 50 megapixels) | asset file `<data_dir>/bands/<band_id>/assets/<sha256>` (temp + fsync + rename), then the asset record (with pixel size) + outbox row + undo entry `add_image` (one transaction) | `library_unavailable` before the dialog; locale checked before the dialog; cancelled → `{ status: "cancelled" }`; else `{ status: "added", value: { asset, alreadyPresent, fileRepaired }, undo }`; refusals `image_empty`, `image_too_large`, `not_an_image`, `image_unsupported`, `image_malformed`, `image_dimensions_too_large`; `busy` while an import runs; an image the band already has is not added again |

Canvas elements (text boxes, images, PDF views) travel inside the page document of `save_draft`
(the same 1 MiB JSON bound and Rust-side parsing); the fit gate checks them in Rust
(`element_outside_frame`, `element_too_small`, `unknown_asset`, `wrong_asset_type`,
`pdf_page_out_of_range`, text box problems) – an element can only name an asset of the same
band. Image bytes reach the UI only through `asset_bytes` (hash-named, verified). Messages of
`add_image` name no path (`commands::path_free`, as for `add_pdf`).

### ChordPro export (M3.7b)

Wrapper of `cs_app::chordpro_export` (ADR-0013 M3.7a amendment). Band-scoped; IDs parsed like
the page commands before the library is touched. Nothing in the library changes (no undo entry,
no outbox row).

| Command (JS args) | Reads | Writes | Notes |
| --- | --- | --- | --- |
| `export_chordpro({ bandId, arrangementId, locale })` | library DB: the arrangement, its song, its library pages, the band's page drafts (to warn about them) | **one file outside the data dir**: the path chosen in the **native save dialog opened by Rust** (`rfd`, modal to the main window; filter `*.cho`; title and filter name in `locale`; suggested name = `cs-app`'s sanitized `"<title> - <arrangement>.cho"`), written by `cs-app` `write_file_atomically` (temp file `.<name>.cs-tmp-<pid>-<n>` in the same folder, fsync, rename over the target; on failure the temp file is removed and the target is unchanged) | the arrangement is exported once **before** the dialog (`invalid_argument`, `unknown_band`, `not_found`, `library_unavailable` come before any dialog) and again after it (the current library state is written); cancelled → `{ status: "cancelled" }`; else `{ status: "exported", fileName, warnings: [{ code, page, count, text }] }` – `fileName` is the chosen file's name only, never its folder; a target whose (canonical) folder is inside the data dir (library DB, asset folders, `instance.lock`) → `target_in_library`, nothing written; write failures → `failed` with the I/O reason, the path removed from the message (`commands::export_error`) |

The overwrite question for an existing file is the OS save dialog's (rfd's default). The
webview never sends a path or file name and receives only the chosen file's name and the
warnings (codes, page numbers, counts, the first unexpressible chord symbol – band data of the
same trust level as the page list).

### Teleprompter (M3.7c)

Wrappers of `cs_app::teleprompter` (ADR-0014 "own teleprompter mode", ADR-0015). Band-scoped;
`bandId`/`showId` parsed before the library is touched; navigation rules are cs-live's (in
`cs-app`), never the webview's. Nothing reaches a stage or the network.

| Command (JS args) | Window | Reads | Writes | Notes |
| --- | --- | --- | --- | --- |
| `teleprompter_state({ bandId })` | main, teleprompter | the stored session (restored on first use after a start) | – (a restore may store a repaired state) | `TeleprompterState`; a session that cannot be restored comes back with `recovery: { code, snapshotId, message }` (no paths) |
| `teleprompter_open({ bandId, showId })` | main, teleprompter | library DB (the show, as for `check_show`), asset files | the snapshot + session (cs-app, one transaction) | `TeleprompterOpened`; a show the stage would refuse → `show_not_loadable` with `details.showCheck` (the `check_show` result); `not_found`, `unknown_band`; replaces an open show in any phase (the UI asks first while one is live or paused) |
| `teleprompter_apply({ bandId, action, expectedRevision })` | teleprompter | session | session (atomic) | `action` = `cs_live::Action` JSON (`{ action, args? }`, unknown actions fail deserialization); `expectedRevision: null` for pedal/keys, the shown revision for clicks; → `{ outcome, state }`. The UI sends page/song steps from keys and buttons, and (M3.7d) `goto`, `start_set` and `end_show` only from clicks with the shown revision (`end_show` after a confirmation); cs-live decides every one |
| `teleprompter_snapshot({ bandId, snapshotId })` | teleprompter | the stored snapshot | – | raw response (canonical `cs-snapshot v1` bytes); `snapshotId` must be 64 lowercase hex (`invalid_argument` before the library); another ID than the open one → `stale_record`; shares the `asset_bytes` read slots (`busy`) |
| `teleprompter_asset_bytes({ bandId, hash })` | teleprompter | an asset **the open snapshot uses**, verified like `asset_bytes` | – | raw response; hash parsed by `pdfs::parse_asset_hash`; other assets → `not_found`; same read slots |
| `teleprompter_check({ bandId })` | teleprompter | library DB (builds the show again), asset files (hashes) | – | `TeleprompterCheck`; never switches versions |
| `teleprompter_reload({ bandId, expectedSnapshotId })` | teleprompter | as `teleprompter_open` | snapshot + session | only when the open version is still `expectedSnapshotId` (else `stale_record`); `show_not_loadable` like open |
| `teleprompter_close({ bandId })` | teleprompter | – | session → `idle`, stored snapshot removed | the UI asks first |
| `open_teleprompter_window({ bandId, locale })` | main | `teleprompter_state` (unknown band refused before a window exists) | – | creates or focuses the `teleprompter` window (`hardened`, title in `locale`), navigating it to the band's page |
| `teleprompter_fullscreen({ on })` | teleprompter | – | – | `refused` for any other window label; → the new fullscreen state |

Closing the teleprompter window keeps the session (the next start or "Teleprompter" resumes it);
only `teleprompter_close` ends it. The window learns about steps made elsewhere by polling
`teleprompter_state` every 2 s and on focus (no event permission).

Wrappers of `cs_app::text_import` (ADR-0013 amendment M3.3d). Nothing is written before
`import_text_pages`; the file itself is never written or kept on disk by the app.

| Command (JS args) | Reads | Writes | Notes |
| --- | --- | --- | --- |
| `propose_text_import({ locale, format })` | the **one file chosen in the native file dialog opened by Rust** (`rfd`, modal to the main window; filters `.txt .cho .chordpro .chopro .crd .pro` and all files; title and filter names in `locale`) – opened once, read through `take(1 MiB + 1)` | – (memory: bytes, file name, proposal under a new token; replaces an older one) | `library_unavailable` before the dialog; cancelled → `{ status: "cancelled" }`; else `{ status: "proposal", token, fileName, format, encoding, lines, sourceLines, breaks, blockStarts, requestedBreaks, pages, notes, metadataSuggestions }`; larger than 1 MiB → `too_large`; `binary`, `invalid_encoding`, `empty`, `too_many_lines`, `too_many_pages` from `cs-app`; `format`: `"auto"` \| `"text"` \| `"chordpro"` (enum, else deserialization error) |
| `repropose_text_import({ token, format })` | the kept bytes (memory) | – (memory: a new token) | the user's format override; no dialog |
| `repaginate_text_import({ token, breaks })` | the kept lines (memory) | – | pages with the production fit report for the user's breaks |
| `import_text_pages({ bandId, arrangementId, expectedRevision, token, breaks, position? })` | the kept lines (memory) | library pages (those that fit) + arrangement page order, draft-only pages for the others (with their intended position), outbox rows, one undo entry `import_text` – one transaction (`cs-app`) | `stale_record` if the arrangement changed since `expectedRevision` (also another band's revision); `position` ≤ 10 000 here, past the page list → `invalid_argument` (`cs-app`); a successful import forgets the token |

Common rules: `token` ≤ 128 chars, else `invalid_argument`; no open import → `invalid_argument`;
another token (a newer file or format replaced it) → `stale_preview`. `breaks`: fewer than 200
(`MAX_IMPORT_PAGES`), checked here; order, range and "no page without text" are checked by
`cs-app` (`invalid_argument`). IDs and revision as for pages. The webview never sends a path,
file name, bytes or page lines; the lines it imports are exactly the ones Rust proposed. The
proposal (page text of the chosen file) is returned to the webview for the preview – the same
trust level as page text in the page editor. Metadata suggestions are never applied by the
import; the UI applies one only on request, through `update_song`.

**Pending text import.** One at a time in `AppState` (memory only): the file's bytes (≤ 1 MiB),
its name and the proposal, bound to a process-local counter token (`text-<n>`). Replaced by the
next proposal; kept after a cancel (no discard command, as for the band import).

**Pending import (M3.2b).** `preview_band_import` keeps the folder the user chose in the dialog
in `AppState` (memory only, one at a time, replaced by the next preview) together with the
preview's `revision`. `refresh_band_import` and `import_band_selected` use only that folder; the
webview identifies the preview by its revision and can neither name nor change the folder. A
successful import forgets it. The item IDs of a selection are parsed by `cs-app` and must be
items of that folder; the copy suffix ends up in song titles (validated by the domain rules).
The `stale_preview` code is derived from `cs-app`'s refusal text (`STALE_PREVIEW_PHRASES` in
`commands.rs`, pinned by `tests/ipc.rs`).

The UI language choice (Settings) needs **no command**: it lives in the webview's `localStorage`
of the app origin (key `cs.desktop.locale`, value one of the five locale codes; an unknown value
is ignored). The same holds for the personal key notation choice (M3.2d/M3.2e, ADR-0018): key
`cs.desktop.keyNotation`, value `band` (follow the band setting; also when missing or unknown),
`english` or `german`. The band's own setting is band data and changes only through
`set_band_key_notation`. Rationale (M3.1b): a `set_ui_locale` command plus a settings file would add IPC
surface and a file write for a value only the UI reads; the Rust side needs the language only
for the folder dialog title, which the UI passes as the typed `locale` argument of the import.

### Members and personal content (M3.9b)

Wrappers of `cs_app::members` and `cs_app::personal` (ADR-0007 and its M3.9a amendment). Every
command takes `bandId` and is band-scoped in `cs-app` (an ID of another band is `not_found`).
Member, personal content, page and arrangement IDs: ≤ 128 chars, then the `cs-app` parsers
(`invalid_argument`, "not a member ID" / "not a personal content ID"). Revisions ≤ 128 chars. A
`body` is the `@cs/contracts` `PersonalBody` (`richtext` / `chordpro` / `canvas` / `pdf_view`)
as **JSON text ≤ 1 MiB**, checked before parsing (`invalid_argument` otherwise). Targets are
`{ scope: "page", pageId }` or `{ scope: "song" }`; a page outside the arrangement →
`invalid_input` field `target` code `invalid`, a second item on the same target → code
`duplicate` (`cs-app`). All windows: main only, except `teleprompter_personal_layer`.

| Command (JS args) | Writes | Notes |
| --- | --- | --- |
| `member_list({ bandId })` | – | members with instruments, role, `active`, counts of own versions, unreferenced items and drafts |
| `create_member({ bandId, member })` | member + outbox, undo `create_member` | `member`: `{ displayName, instruments, role, active }` (`deny_unknown_fields`); total text ≤ 1 MiB (`invalid_argument`); ≤ 50 instruments, each ≤ 200 chars (`invalid_input`, field `instruments` / `instruments[i]`); name rules are `cs-app`'s |
| `update_member({ bandId, memberId, revision, member })` | member, undo `update_member` | also "Left the band" / "Back in the band" (`active`); `stale_record` |
| `member_usage({ bandId, memberId })` | – | `personalContents` (go to the trash), `personalDrafts` and `deviceAccount` (block) |
| `delete_member({ bandId, memberId, revision })` | member + all their items → trash, one undo `delete_member` | `in_use` with the usage while a draft exists or the member is this device's account |
| `member_view({ bandId, memberId, arrangementId })` | – | per stage page the source and the page the member sees (in the band page's frame), their items |
| `personal_items({ bandId, memberId })` | – | the member's items in all arrangements |
| `personal_detail({ bandId, personalContentId })` | – | library version, local draft, the page each is shown as, fit reports |
| `create_personal({ bandId, memberId, arrangementId, target, body })` | item + outbox, undo `create_personal_content` | fit gate: `does_not_fit` with `details.fitReport` |
| `make_own_version({ bandId, memberId, pageId })` | item (or a draft-only item if the copy does not fit) | copy of the band page's library version |
| `save_personal_draft({ bandId, personalContentId, baseRevision?, body })` | the local draft (device-local table, never in the outbox) | never refused for content; `stale` like page drafts |
| `finish_personal({ bandId, personalContentId, expectedRevision? })` | item, undo `update_personal_content` / `create_personal_content` | `does_not_fit`, `stale_record` change nothing |
| `discard_personal_draft({ bandId, personalContentId })` | removes the local draft | the UI confirms first |
| `personal_drafts({ bandId })` | – | items with a local draft |
| `delete_personal({ bandId, personalContentId, revision })` | item → trash, undo `delete_personal_content` | "Back to the band version", "Remove" of content without a page |
| `retarget_personal({ bandId, personalContentId, revision, target })` | item, undo `retarget_personal_content` | same arrangement only; `does_not_fit` with the fit report changes nothing |
| `unreferenced_personal({ bandId, memberId? })` | – | page items whose page left the arrangement |
| `preview_pdf_assignment({ bandId, request })` | – | `request`: `{ memberId, arrangementId, asset, pdfPages, firstPage, lastPage, mode, fit }` (`deny_unknown_fields`); IDs and hash checked, ≤ 10 000 PDF page numbers here; range, page numbers and the stage-page limit are `cs-app`'s |
| `assign_pdf({ bandId, request, expectedRevision })` | the items of the range, one undo `assign_pdf` | `stale_record` if the preview changed, `in_use` for a draft in the range |
| `teleprompter_open_as({ bandId, showId, memberId? })` | snapshot + personal layer + session | main window only; `memberId` `null` = the band's pages; `personal_not_loadable` if the member's view breaks a stage rule, `not_found` for an unknown member |
| `teleprompter_personal_layer({ bandId, layerId })` | – | **teleprompter window only**; raw response (`cs-snapshot-personal` JSON); `layerId` 64 lowercase hex (`invalid_argument` before the library); another layer than the session's → `stale_record`, no show open as a member → `not_found`; shares the asset read slots (`busy`) |

The teleprompter window gains read access to the open session's personal layer only – the
member's own versions for that show, the same trust level as the snapshot it already reads.
`teleprompter_check` reports `personal` (`none`, `current`, `changed`, `member_deleted`,
`not_loadable`, `unknown`) and the state carries `member` / `memberRecovery`.

### Band sharing (M4.5b)

Wrappers of `cs_app::sharing` (share, join, invites, sync of a linked band) and `cs-host`
(Gitea sign-in, accounts), in `src-tauri/src/sharing.rs`; ADR-0019. All are main-window only.
Long operations run on a blocking thread; there are no Tauri events – the UI polls
`band_sharing` (every 0.5 s while an operation runs, else every 20 s).

**Tokens never reach the webview.** No command takes or returns a stored token; results carry
host, login, full name, token kind (`oauth` / `pat`) and band names only. The single exception
in the other direction is `sign_in_with_token` (the ADR's fallback for servers without browser
sign-in): the pasted token goes webview → Rust once, is checked (≤ 512 chars, no whitespace,
`invalid_token`), verified against the host and stored in the credential store; it is never
logged, echoed or written to a file. The password field in the UI is cleared after use.
Error messages from `cs-host` are already redacted there (`redact.rs`); the UI shows its own
text per error code (`stop.*`, `error.*`), never the backend message.

**Credential store.** `cs_host::KeyringStore` (Windows Credential Manager, macOS Keychain,
Secret Service) when available; otherwise a memory store for this session only
(`credentialStore: "session_only"`, shown in the UI and Diagnostics: sign-in is needed again
after a restart). `host-accounts.json` in the data dir lists the signed-in accounts (host, user
ID, login, full name, client ID, token kind, server version) – **no token**; written atomically
(temp + rename).

**System browser** (`src-tauri/src/browser.rs`, the only module that starts a process; checked
by `tests/config.rs`). `open_https(url)` accepts only an absolute `https://` URL with a host and
without user info (`browser::checked`, unit-tested), then runs the platform URL handler with the
URL as a single argument, no shell: Windows `rundll32.exe url.dll,FileProtocolHandler <url>`,
macOS `/usr/bin/open <url>`, Linux `xdg-open <url>`; the child is reaped on a thread. URLs are
always built in Rust: the authorize URL from `cs-host`, the token page (`applications_page`) and
the library page from the parsed `HostAddress` / the band's stored remote. The webview only
names the target (`open_host_page({ target: { page: "applications", host } | { page: "library",
bandId } })`); it cannot pass a URL.

**Loopback listener** (`cs_host::signin`, RFC 8252). `sign_in` probes the host (OpenID
configuration must offer PKCE S256, else `unsupported_host`), binds `127.0.0.1:0` **before**
the browser opens, sends `state` (128 bit) and a PKCE S256 challenge (256-bit verifier), and
accepts only `GET /callback` with the matching `state` (other paths 404, wrong state 400; the
listener keeps waiting). Limits: 5 minutes (`sign_in_timed_out`), `cancel_sign_in` stops it
(`cancelled`), one sign-in at a time (`busy`). The listener closes when the wait ends. The
browser page after the redirect is plain text in the UI language (`UiLocale::sign_in_texts`).

| Command (JS args) | Writes | Input validation / notes |
| --- | --- | --- |
| `sharing_overview()` | – | accounts (no tokens), presets (none yet), credential store kind, a sign-in running; debug builds with the test host: its address |
| `sign_in({ host, clientId?, locale })` | credential store, `host-accounts.json` | `host`: ≤ 300 chars, `HostAddress::parse` (https only, no user info/query; `invalid_address`); `clientId` ≤ 200 chars, no control chars (`client_id_required` when missing and no preset); `locale` one of the five codes |
| `cancel_sign_in()` | – | sets the cancel flag of the running sign-in or device-flow wait |
| `sign_in_link()` (B.6) | – | read-only: the authorize URL of the waiting browser sign-in (`null` when none waits), so the user can copy it into another browser or a private window. It holds the client ID, the redirect address, `state` and the PKCE challenge, never the verifier or a token; useless without the verifier held in the Rust listener, and cleared when the sign-in ends |
| `start_device_sign_in({ host })` | – | GitHub only (device flow, M4.9b); host must be the github.com preset; `not_configured` while the built-in client ID is empty; returns the user code, verification page and expiry, never the device code |
| `open_device_page()` | – | opens the verification page of the running device sign-in through the https-only opener; the URL comes from Rust state (must be on the GitHub website origin), never from the UI |
| `wait_device_sign_in()` | stores the token in the OS store, adds the account entry | polls at the interval GitHub sets (honours `slow_down`), stops on expiry, denial or `cancel_sign_in` |
| `member_invitations({ bandId })` | – | band ID parsed, band must be shared; returns pending/expired invitation state per member, no tokens |
| `sign_in_with_token({ host, clientId?, token })` | credential store, `host-accounts.json` | as `sign_in`; token as above; verified with the host before it is stored; refused for github.com (device flow only, M4.9b) |
| `sign_out({ host, userId })` | removes the token and the account entry | `Account::sign_out` deletes the stored token; the host grant stays (Gitea has no revocation endpoint) – the UI offers "Withdraw access" (`open_host_page` applications); bands linked through it then show `sign_in_required` |
| `open_host_page({ target })` | – | tagged enum; host parsed as above; band ID parsed, band must be shared (`not_shared`); in test-host mode nothing is opened |
| `band_sharing({ bandId })` | – | remote (host, login, library name), recorded setup step, running operation with upload progress, sync status, page drafts that stay local |
| `share_band({ bandId, host, userId })` | band library on the host, local link | account must be signed in (`sign_in_required` with `details.host`); stops: `not_private` (never uploads to a public library), `name_taken`, `offline`, …; resumable after a stop |
| `cancel_band_setup({ bandId })` | stops / undoes the local part of a share or join | `stopping` while running; leaves the host library in place (reported as `leftOnHost`); M4.5c: a join is only **stopped** (record and downloaded data kept, `resumable: true`) |
| `discard_band_setup({ bandId })` (M4.5c) | removes the setup record and band library data downloaded for it that is not yet part of the band on this computer | band ID parsed; `busy` while the share/join runs; never touches the host; `resumable: true` in the result when the band itself stays local (download had finished) |
| `read_invite({ text })` | – | pasted text ≤ 4000 chars (`invalid_invite`); `Invite::find_in` / `InviteCode::parse` in `cs-app`; returns band, inviting member, host, login, age (`old` after 30 days); a host without a signed-in account is flagged `knownHost: false` and the UI asks for confirmation |
| `find_invite_by_code({ text, host, userId })` (M4.5c) | – | text must be a short code (`InviteCode::parse`, else `invalid_invite`); host parsed as for `sign_in`; account must be signed in (`sign_in_required`); `cs_app` `find_invite_by_code` lists the account's repositories (≤ 20 pages) and reads at most 200 `manifest.json` files of ≤ 64 KiB through the host API (path checked by `cs_host::api::check_file_path`), nothing is downloaded; `code_not_found` / `code_ambiguous`. Returns the invitation as a link (passed back to `join_band`; the UI never shows it) and what it says |
| `preview_join({ text, userId, host? })` (M4.9d) | – (read only: nothing is written locally, a GitHub invitation is not accepted) | text as for `join_band` (a code alone needs `host`); account must be signed in (`sign_in_required`) and at the invite's host (`host_mismatch`); `cs_app` `preview_join` asks the host for the library (or the account's received invitation); returns owner login, private/public, access (`visible`, `invitation_pending`, `invitation_expired`, `not_visible`) and whether the owner is a leader known here; the UI warns on public, unknown owner, no access, expired invitation. Host errors (offline, sign in again) are returned, not hidden |
| `join_band({ text, userId, member?, host? })` | downloads the band library, links it | text as above; a code alone needs `host` (else `invalid_argument`) and is resolved like `find_invite_by_code` first; `who_are_you` with `details.members` when the device account is ambiguous; `member` ≤ 128 chars, parsed |
| `find_host_user({ bandId, login })` | – | login ≤ 200 chars, then `cs_host::api::check_login`; band must be shared |
| `invite_member({ bandId, displayName, login, memberId? })` | member record (+ outbox), collaborator on the host, then a best-effort sync | name/login as above; returns link and short code |
| `invite_again({ bandId, memberId })` | – | the member must have an account at the band's host |
| `sync_now({ bandId })` | local library, host library, sync status | `cs_app::sharing::sync_linked_band_cancellable` with the session's cancel flag (records the attempt and its result, M4.5c); non-destructive (cs-sync keeps both versions on conflict). **Stop (M4.9d):** the UI calls `cancel_band_setup({ bandId })` while a manual sync runs; it sets the same flag (`stopping`), the sync stops at its next step and ends the transfer (code `cancelled` = "Stopped", not an error; only the attempt is recorded, no back-off); what it wrote is consistent and the next sync continues. Auto sync has no Stop in the UI |
| `auto_sync()` (M4.5c) | as `sync_now`, for each band that is due | no arguments; the UI calls it every 60 s, at start and on window focus; bands are due per `cs_app::sync_status::sync_due` (on start, 5 / 15 min, back-off 1–30 min after failures); one run at a time and `skipped: "busy"` while a share, join or sync runs (never two transfers at once); signed-out bands are skipped |
| `review_items({ bandId })` / `review_counts({ bandId })` (M4.6) | – | band ID parsed; read of the stored review state (`cs_app::review`): names, field, both versions with author and time, who removed what; no paths, no tokens |
| `resolve_versions({ bandId, itemId, choice, copyName? })` (M4.6) | record changes, outbox rows, undo entry and the resolution in one transaction (`cs_app::review`); a removed record goes to the trash | item ID = 64 hex characters; `choice` one of `keep_mine`, `keep_theirs`, `keep_both` (serde enum); copy name ≤ 200 chars, no control characters; idempotent (`alreadyResolved`); `in_use` / `not_found` / `refused` reported |
| `resolve_removals({ bandId, reviewId, choice })` (M4.6) | records the decision (+ outbox row); the next sync carries it out (`accept`: records to the trash; `restore`: records stay and are sent back) | review ID ≤ 128 chars of `[A-Za-z0-9_-]`; `choice` one of `accept`, `restore`; `false` when no such stop exists |
| `remove_band_member({ bandId, memberId, revision })` (M4.5c) | collaborator removed at the host, member record `active: false` (+ outbox), then a best-effort sync | IDs ≤ 128 chars, parsed; band must be shared and signed in; `cs_app` `remove_member` refuses this computer's own member (`refused`) and a changed member (`stale_record`); the member's record and content stay |
| `diagnostics()` | – | app/format versions, credential store kind, accounts (host, login, token kind, server version), per band host, library name, last sync/attempt, last error **code**, failures in a row (persisted, M4.5c); no token, no file path |

**Development TLS pins (M4.5c, debug builds only).** `CS_DEV_TLS_PIN=host[:port]=<sha256>[,…]`
(the SHA-256 of a self-signed development server's leaf certificate; not a secret) is read once
when the sharing state is created, by `cs_app::dev_tls::DevTls::from_env`, and applied to both
connections: the host API (`DevTls::tls_options` instead of `TlsOptions::system()`) and the Git
transport (`DevTls::git_transport`). A pin accepts exactly one certificate for exactly one
`host[:port]`; every other host is verified against the OS trust store. A malformed value is
not ignored: every host connection then fails with `tls`. **Release builds** never read the
variable (`from_env` returns no pins when `debug_assertions` is off) and `cs-host` / `cs-sync`
refuse pins in release builds on their own; release behaviour is unchanged (OS trust store
only). The webview cannot set or read it.

## Single-instance guard (M3.1b, security review finding 3)

- One process per data dir: at start (`AppState::open`, before the library is opened) the app
  takes an exclusive, non-blocking OS file lock on `<data_dir>/instance.lock`
  (`std::fs::File::try_lock`: `flock` on Linux/macOS, `LockFileEx` on Windows; no new
  dependency) and holds it for the process lifetime. The file holds the PID (information only).
- A second start finds the lock taken, prints the message to stderr, shows a native message box
  (rfd, already a dependency; text in one UI language, no data: the OS UI language via
  `sys-locale` if it is en/de/fr/it/es, else English (M3.1d)) and exits with code 0. It
  never opens the library, never creates a window or webview.
- **IPC impact: none.** No webview command, no permission, no Tauri plugin; no socket, named pipe,
  D-Bus name or window message between the processes. Consequence: the running window is not
  focused (that needs exactly such a channel). `tauri-plugin-single-instance` was not used: it
  is a plugin (the config tests forbid any) and it opens such a channel (D-Bus / named pipe /
  window messages) that another local process could also use.
- The lock is released by the OS when the process ends (also crash or power cut); a leftover
  `instance.lock` is reused. If the lock cannot be taken because of an I/O error (data dir not
  creatable, file system without locks), the app starts but **keeps the library closed** and
  shows the error (data commands return `library_unavailable`) – two processes never share the
  library or its asset folders.
- **Import temp cleanup is safe now:** `assets::remove_stale_temps` (start of every import)
  deletes `.<hash>.<pid>-<n>.cs-tmp` files in the band's asset folder. Only the lock holder writes
  below the data dir, and it runs one import at a time (`busy`), so every temp file found there
  belongs to an interrupted earlier process – never to a live import. (Before M3.1b a second
  instance could delete the first one's in-flight temps.)
- Scope: per data dir, i.e. per OS user (the app-data dir is per user). Debug builds with
  `CS_DESKTOP_DATA_DIR` lock that dir instead.

## Data locations

| What | Where |
| --- | --- |
| Library DB | `<app_data_dir>/library.sqlite3` (`app_data_dir` = Tauri `app_data_dir()`, e.g. `%APPDATA%\de.centerstage.desktop`, `~/.local/share/de.centerstage.desktop`, `~/Library/Application Support/de.centerstage.desktop`) |
| Instance lock | `<app_data_dir>/instance.lock` (single-instance guard; PID as text) |
| Asset bytes | `<app_data_dir>/bands/<band_id>/assets/<sha256>` (per band, content-addressed) |
| Host accounts | `<app_data_dir>/host-accounts.json` (M4.5b; signed-in accounts, no tokens) |
| Host tokens | OS credential store (`cs_host::KeyringStore`), or memory for the session |
| WebView data | managed by the OS webview (WebView2 user data folder etc.); holds only the UI language (`localStorage`) |

A library DB that fails to open (zero-length, damaged, newer schema) is reported in the UI and
**never replaced**; data commands then return `library_unavailable`.

## Debug-only hooks (compiled out of release builds)

The six `CS_DESKTOP_*` hooks are `#[cfg(debug_assertions)]` constants and code paths; a release
build contains neither the names nor the logic (checked: the `tauri build` release binary
contains no `CS_DESKTOP_*` string). `CS_DEV_TLS_PIN` (M4.5c) is read by `cs-app` only when
`debug_assertions` is on; release builds never read or apply it.

| Variable | Effect |
| --- | --- |
| `CS_DESKTOP_DATA_DIR=<dir>` | use `<dir>` instead of the app-data dir |
| `CS_DESKTOP_DEBUG_IMPORT=<repo dir>` | import that band repository at start (screenshots, smoke tests without the dialog) |
| `CS_DESKTOP_DEBUG_PICK_FOLDER=<repo dir>` | `preview_band_import` uses that folder instead of opening the dialog (M3.2b screenshots); read only in `lib.rs` (`debug_pick_folder`) |
| `CS_DESKTOP_DEBUG_PICK_FILE=<pointer file>` | `propose_text_import`, `add_pdf` (M3.5b) and `add_image` (M3.6c) read the path written in the pointer file instead of opening the dialog (empty = cancelled; read on every call, M3.3d/M3.5b/M3.6c screenshots); read only in `lib.rs` (`debug_pick_file`) |
| `CS_DESKTOP_DEBUG_SAVE_FILE=<pointer file>` | `export_chordpro` (M3.7b) writes to the path written in the pointer file instead of opening the save dialog (empty = cancelled; read on every call; the data-dir refusal still applies; `tests/ipc.rs` and the `chordpro` screenshots); read only in `lib.rs` (`debug_save_file`) |
| `CS_DEV_TLS_PIN=host[:port]=<sha256>[,…]` | M4.5c: certificate pins for a self-signed development Git server (see "Development TLS pins" above); read by `cs-app` (`dev_tls.rs`), not by this crate; release builds never read it (the name may still appear in the release binary as text of `cs-app`'s parse error) |
| `CS_DESKTOP_DEBUG_FAKE_HOST=<work dir>` | M4.5b: sharing uses the in-process test host (`src-tauri/src/fake_host.rs`, `https://band-host.example`, synthetic users, bare repositories below `<work dir>`) instead of real servers; no network, no browser, no keyring; `mode.txt` in the work dir scripts failures and delays for screenshots; read only in `lib.rs` (`debug_fake_host`) |

## Release smoke mode (M3.8a)

`cs-desktop --smoke-test <dir>` lets a build host prove that a **release** binary starts for
real (`scripts/smoke-release.mjs`, README.md). Unlike the debug hooks it exists in every build,
so it is kept as narrow as possible (`src-tauri/src/smoke.rs`, wired in `lib.rs` `run`):

- **Command line only.** It is parsed once from the process arguments in `run`; only exactly
  `--smoke-test <dir>` as the first argument, `<dir>` an existing absolute folder, starts it
  (anything else after the flag: exit code 2, no window; other arguments are ignored as before).
  No environment variable, command, permission, capability, plugin, event or config entry was
  added; the webview can neither start it, change it nor read its result. The app registers no
  URL scheme or file association, so nothing else can pass arguments to it either.
- **Own data only.** Data dir `<dir>/data` (never the app-data folder; its own single-instance
  lock, so it can run beside the real app), an optional band repository `<dir>/repo` imported at
  start (`Library::import_repository`, the same import the debug hook and the UI's import use,
  everything selected), result `<dir>/smoke-result.json` (temp file + rename). The result holds
  versions, OS/arch, the data dir path, band names/IDs and record counts, the names of the
  commands the UI called and step timings – no page content, no file paths of the band data.
- **Same start, same hardening.** `AppState::open`, the main window from `tauri.conf.json`
  through `hardened`, the embedded UI, CSP and ACL are the normal ones. Smoke additions: a
  page-load callback on the main window, and an invoke-handler wrapper that records the
  **command name** of each call before running the normal handler (Tauri checks the ACL before
  the handler, so only granted calls are recorded; arguments and answers are not looked at).
- **Always ends.** When the page has loaded and the UI has called `list_bands` (and, with a
  band, `library_summary` and `list_songs`), the app exits through the normal path after 1.5 s
  (`run_return`; the library is closed with its WAL checkpoint and that is recorded); failure or
  90 s without that → exit code 1. A smoke data dir held by another process fails the run
  without the "already running" message box.
- **Risk assessment.** Whoever can start the binary with arguments already runs code as that OS
  user and could start the app with any data; the mode gives such a caller nothing new (it
  writes only below the folder it was given). It cannot be triggered by band data, the webview
  or another process through the app.
- Tests: `smoke.rs` unit tests (argument parsing: exact flag, first position, absolute existing
  folder; the verdict needs every step; result format); `tests/config.rs`
  `the_smoke_mode_is_reachable_from_the_command_line_only` (arguments read once, in `run`; no
  other file, command or grant knows the mode; `smoke.rs` reads no environment or arguments).

## Tests that guard this baseline

- `src-tauri/tests/config.rs`: the release smoke mode is reachable from the command line only
  (M3.8a); `withGlobalTauri` off; one configured window (the teleprompter
  window is created at runtime); strict security settings;
  CSP directive by directive (no `unsafe*`, `*`, `data:`, `blob:`, remote origins); dev CSP adds
  only `ws://localhost:1420`; one capability file per window (M3.7c: `main`, `teleprompter`) whose
  `allow-<command>` grants together are exactly the command list, nothing with `:`; invoke handler list = command list; no
  `tauri-plugin*` crate, no `@tauri-apps/plugin-*` package, no broad Tauri features; debug hooks
  behind `#[cfg(debug_assertions)]`, environment read only in `lib.rs`; the release guard
  exists.
- `src-tauri/tests/ipc.rs` (Tauri mock runtime with the real config, capability and ACL): granted
  commands work on `main`; malformed arguments rejected; `plugin:window|close`,
  `plugin:webview|create_webview_window`, `plugin:event|listen`, `plugin:path|resolve_directory`,
  `plugin:app|version`, `plugin:fs|read_file`, `plugin:shell|execute`, `plugin:dialog|open`,
  `plugin:opener|open_url`, `plugin:http|fetch` and unknown commands denied; a window with another
  label and remote origins denied. Removing one permission from the capability makes the test
  fail (checked once by hand). M3.2b: preview → selection → import over IPC (JSON field names
  the UI relies on, auto-included dependencies, the preview is used up after an import); a
  selection from another preview and a library changed after the preview both come back as
  `stale_preview`, `refresh_band_import` then works; `take_incoming`/`keep_both` with the copy
  suffix; overlong suffix and malformed selections rejected; no preview → `invalid_argument`.
- M3.2c (`tests/ipc.rs`): every editing command over IPC with the JSON field names of details,
  arrangements, undo entries and usage; stale revisions, field-level `invalid_input`,
  `in_use` with set names, default-arrangement refusal, trash restore/purge, `undo_not_possible`,
  argument parsing and size bounds (nothing written), band isolation (twin fixture with shared
  IDs), `library_unavailable` for all 14.
- M3.2e (`tests/ipc.rs`): `band_settings` / `set_band_key_notation` over IPC (JSON field names,
  undo entry without song fields, `list_bands` follows), no-change → no undo entry, stale
  revision refused, undo restores English, undo of an older step after a later change refused,
  typed notation (`french`, `German`, `de`, `null`, missing → deserialization error), ID and
  revision bounds, unknown band, band isolation (twin fixture: the other band, its revision and
  its undo entries are untouched / `stale_record` / `not_found`), `library_unavailable` for both.
- M3.3g (`tests/ipc.rs`): `rename_voice` – name only (trimmed; colour, ID, order of every voice
  unchanged), undo entry and undo, stale revision, blank name (`invalid_input` on `name`),
  unknown voice (`not_found`), bounds (1 KiB name accepted, 1025 bytes, long/invalid voice ID,
  revision, band ID refused, nothing written), unknown band, band isolation (twin fixture),
  `library_unavailable`.
- M3.3c (`tests/ipc.rs`, `commands.rs` unit tests): list → create → edit (draft) → finish →
  delete over IPC with the JSON field names; an unfit draft stays a draft and `finish_page`
  returns `does_not_fit` with the exact `details.fitReport`; a re-import (`take_incoming`) makes
  a draft stale (`stale_record` on finish) and lists `unfitPages` in preview and report; bad page
  IDs, oversize/invalid documents and overlong orders are rejected before anything is written;
  band isolation with the twin fixture; `library_unavailable` for all ten. `src/ipc.test.ts`:
  argument shapes (document as JSON text) and `fitReport`/`drafts` details.
- M3.3d (`tests/ipc.rs`, `commands.rs` unit tests): a proposal (made through
  `AppState::propose_text`, what the dialog branch does) re-proposed as plain text and ChordPro
  (new token, the old one `stale_preview`), repaginated and imported over IPC with the JSON field
  names; fitting pages become library pages at the chosen position, the unfit one a draft-only
  page (`unlistedDrafts`, its fit report in `page_detail`); undo entry `import_text`, undo
  removes the library page and keeps the draft; the token is gone after the import. Bad breaks
  (out of range, empty page, unsorted, duplicate, 200), unknown/overlong tokens, positions past
  the list or > 10 000, a malformed format and revision are refused; a stale arrangement
  revision is `stale_record` with nothing written; band isolation (twin fixture);
  `library_unavailable` for all four (before the dialog). Unit tests: the read bound (exactly
  1 MiB accepted, 1 MiB + 1 → `too_large`, missing file → `failed`), the reason codes, the
  dialog texts in five locales. `src/ipc.test.ts`: argument shapes (token + breaks only).
- M3.3h (`tests/ipc.rs`): `create_band` into an empty library (JSON field names, trimmed name,
  locale/notation, optional notation, `list_bands` follows), blank name (`invalid_input` on
  `name`), malformed input (missing/unknown locale, unknown notation, extra field), 1 KiB bound
  (1024 accepted, 1025 `invalid_argument`); `rename_band` with undo entry, stale revision, blank
  name, bound, unknown band; undo of the rename, then of the creation (the band is gone); undo of
  a creation refused once the band has a song (`undo_not_possible`); `library_unavailable` for
  both.
- M3.4b (`tests/ipc.rs`): sets and shows over IPC with the JSON field names (create, rename,
  duplicate, entries added/changed/removed/reordered, a show with two slots, labels, reorder,
  durations with an unknown song), every step undone; stale revisions (`stale_record`); a
  `check_show` with an unfit library page (not loadable, the page listed); deleting a set used by
  a show removes the slot and restore brings it back; malformed/overlong arguments; band
  isolation (twin fixture, same IDs); `library_unavailable` for all 22.
- M3.5b (`tests/ipc.rs`, `commands.rs` unit tests): a synthetic PDF added (through
  `commands::add_pdf_path`, what `add_pdf` does after the dialog; JSON field names, undo entry
  with the asset), listed in `asset_list`/`unreferenced_assets`, its bytes back raw and equal
  through `asset_bytes`; the same PDF again → `alreadyPresent`, no undo entry; PDF pages 2–3
  with `fit: width` at position 0; undo of a used `add_pdf` refused; replacement previews with
  the default mapping (a view without a counterpart stays on the old PDF) and an explicit
  mapping, stale revision (`stale_record`), a blocking draft (`in_use` with the draft), apply
  and undo, undo of the PDF pages; the six `pdf_*` refusal codes (empty, text, encrypted, cut
  off, LZW object stream, sparse > 50 MiB) with nothing added; missing file, bad and unknown
  band; hash, range, position, mapping, revision and unknown-field bounds; band isolation (twin
  fixture: another band's PDF is `not_found` for pages, replacement and bytes);
  `library_unavailable` for all seven (before the dialog). Unit tests: dialog texts in five
  locales, hash parsing, the read slots (`busy` when full), path-free messages; IPC: a damaged
  stored file (same size, other bytes) → `failed` without a path, a missing chosen file
  without its path.
- M3.5b part 2 (`tests/ipc.rs`): a copy of `small` with two members' SYNTHETIC personal PDF
  views on one arrangement; nothing listed before the band replacement, both after it (with
  the new PDF among `suggestedAssets`, the old one not); member A's move previewed (JSON field
  names, `changes`, `keptViews`), a stale revision refused, moved (undo entry
  `move_personal_pdf` with the old PDF) – member B's item stays listed; B's view without a
  counterpart is kept by default and moves with an explicit mapping; undo lists A again;
  unknown item (`not_found`), overlong ID, bad hash, overlong mapping, unknown field, overlong
  revision refused; another band sees nothing (`[]`, `not_found`, also for `asset_bytes`);
  `library_unavailable` for all three. `tests/config.rs`: the CSP with `worker-src 'self'` and
  `connect-src 'self' ipc: …` exactly.
- M3.6c (`tests/ipc.rs`): a canvas page created over IPC (layout `canvas`, empty, fits, undo
  entry `create_page`), a draft with a text box, a synthetic image and a PDF view saved and
  finished (the image's bytes come back verified over `asset_bytes`; undoing `add_image` is
  refused while a page uses it); an unfit draft lists `element_too_small`,
  `element_outside_frame`, `unknown_asset`, `pdf_page_out_of_range` and `wrong_asset_type`, each
  naming its element, and `finish_page` refuses it with `does_not_fit`; the image refusal codes
  (empty, text, GIF, cut-off PNG, too many pixels, > 20 MiB sparse file, a PDF) with nothing
  added; an image added twice is `alreadyPresent` without an undo entry; argument bounds (IDs,
  position, locale); band isolation (another band's image in a page is `unknown_asset`, its
  canvas page `not_found`); `library_unavailable` for both commands. Unit test: image dialog
  texts in five locales.
- M3.7b (`tests/ipc.rs`): an arrangement exported through `commands::export_chordpro_path`
  (what the command does after the dialog): file name only, `{title:` first, one `{new_page}`
  per break, LF, no temp file left, the library and its undo history unchanged; the file read
  back by the text import gives the same page texts and imports as four pages; an existing file
  replaced; a local draft not exported (`draft_not_exported` with its page); refusals without
  the path in the message: targets in the data dir (DB, data dir, asset folder; nothing
  changed), a missing folder and a folder as target (`failed`), unknown arrangement, bad IDs,
  unknown band; arguments refused over IPC before the dialog (bad/overlong IDs, unknown
  arrangement and band, bad locale, missing fields); band isolation; `library_unavailable`. The
  command itself runs with the debug save hook in a **child test process** (the test re-runs
  itself with `CS_DESKTOP_DEBUG_SAVE_FILE` set, since tests cannot set the environment):
  cancelled, written (folder with a space, only the name returned), `target_in_library` and
  `failed` without the path. Unit tests: dialog texts in five locales, the result JSON, path
  removal from errors, the data-dir check (also through `..`). `tests/config.rs`: the fifth
  debug hook behind `#[cfg(debug_assertions)]`.
- M3.7c (`tests/ipc.rs`): a show run over IPC from both windows (idle → open from `main` →
  snapshot bytes once, stale snapshot ID → `stale_record`, asset bytes, pedal steps with
  `expectedRevision: null`, a stale click, boundary, blackout, pause, check `current` → show
  renamed → `changed`, reload with the shown ID, close); the position after closing and
  reopening the library; per-window grants (the main window is denied apply/snapshot/asset
  bytes/check/reload/close/fullscreen and nothing changes; the teleprompter window is denied a
  sample of library, editing, import, dialog and `asset_bytes` commands; other labels and remote
  origins are denied the teleprompter commands); argument checks before the library (bad IDs, snapshot IDs not
  64-lowercase-hex, unknown actions, bad hashes); `show_not_loadable` carries the same
  `ShowCheck` as `check_show`; `open_teleprompter_window` from `main`. `tests/config.rs`: two
  capabilities whose grants together are exactly the command list, each window's set fixed;
  every window built through `hardened`. Unit tests: window titles in five locales, the
  `showCheck` error details, snapshot ID parsing.
- M3.9b (`tests/ipc.rs`): members over IPC (add, "Left the band" = `active: false` with the
  content kept, a stale revision changes nothing, a blank name is a field error, usage then
  delete to the trash and undo); one member's own versions (make own version of a page, "new
  page without own version" on the others, a second item on the same target → `invalid_input`
  `target` `duplicate`, draft then fit gate – an unfit body stays a draft with `does_not_fit`
  and its report, a draft blocks "back to the band version", a song-wide item, back to the band
  version to the trash, the band page deleted → unreferenced, reassigned by `retarget_personal`,
  a page of another arrangement → `target` `invalid`); the PDF assignment (preview JSON, apply in
  one undo step, the same request unchanged, a stale revision refused, a range past the last
  page refused with its field); the teleprompter opened as a member from `main`, the layer read
  only by the teleprompter window (another layer ID → `stale_record`), the teleprompter window
  denied `teleprompter_open_as`, an unknown member refused with nothing changed; bounds before
  the library (unknown member form fields, > 50 instruments and overlong ones as field errors,
  a huge name, bodies > 1 MiB or not a body, wrong target shapes, bad hash, too many PDF pages,
  unknown assignment fields, layer IDs not 64-lowercase-hex, another band's IDs);
  `library_unavailable` for the member commands. `tests/config.rs`: the personal layer is a
  teleprompter-only grant. `visual/shots.mjs members`: the same flows through the UI in the
  debug app (Windows), every UI language at 900×600.
- `src-tauri/tests/library.rs`: import, re-import, repair, refusal leaves nothing behind, band
  isolation, zero-length DB not replaced.
- `src-tauri/src/lib.rs` unit test: navigation allow-list.
- `src-tauri/src/instance.rs` unit tests: a second lock on the same data dir is refused (two
  handles in one process, as with two processes) until the first is released; a leftover lock
  file does not block; other data dirs are independent; an uncreatable data dir is an I/O error;
  the message exists in all five languages, OS locale tags map to one of them or English. `tests/library.rs`: a second `AppState` on the same data
  dir is refused; a data dir that cannot be locked keeps the library closed.
- `src-tauri/src/commands.rs` unit tests + `tests/ipc.rs`: the preview accepts exactly the five
  locale codes (`xx`, `FR`, `en-US`, … rejected before any dialog); stale refusals map to
  `stale_preview`, other refusals and failures keep their code.
- Runtime (Windows, debug app, 2026-12-05): with the app running, a second start on the same
  data dir printed the message and showed only a message box (window class `#32770`, no Tauri
  window); after a clean exit a new start reused the leftover lock file.

- M4.5b: `src-tauri/tests/sharing.rs` runs sign-in, share, find/invite/invite again, offline
  and recovered sync, a member's join, "already here", sign-out → `sign_in_required`, a public
  library stopping the share, and cancel keeping the band local, all against the debug test
  host with the real `cs-app` code; Diagnostics checked to contain no token and no data path.
  Input bounds tested in `sharing.rs` unit tests and the integration test. `tests/config.rs`:
  the new commands are granted and handled, `browser.rs` is the only module that starts a
  process, `fake_host` is debug-only. `src/gitTerms.test.ts`: no Git terms in any locale.

## Known gaps / for the reviewer

- M4.5b: the browser sign-in against a real Gitea, `browser::open_https` on macOS/Linux and the
  OS keyring were not exercised by an automated run (the test host replaces them). GitHub and
  presets with client IDs are not built yet. M4.5c: the development TLS pin, `read_file` and
  the code lookup against a real Gitea were not run from the desktop (the test host replaces
  them; `cs-host` has its own tests). The loopback port is reachable by other local processes
  for up to 5 minutes; `state` + PKCE make a forged callback useless.

- The asset write path and the import are shared with the stage server (`crates/cs-app`,
  M3.2a); no copy is left.
- The import reads a user-chosen folder of untrusted band data; resource limits come from
  `cs-repo-format` (entry count, file sizes) and `cs-app` (record files ≤ 128 MiB in total per
  import; refusal messages list at most 20 issues); a very large repository still takes time (no
  progress or cancel yet).
- Import is not cancellable once the folder is chosen; the UI shows "importing".
- The pending preview folder stays in memory after the user cancels the preview screen (no
  `discard` command, to keep the surface small); it is only usable for a refresh or an import of
  that same folder, and the next preview replaces it.
- `stale_preview` relies on `cs-app`'s refusal wording; a typed refusal variant in `cs-app`
  would be sturdier (open point for the Rust engineer).
- `add_pdf`'s dialog branch, like the text import's, cannot run under the mock runtime; it ran
  in the debug app with `CS_DESKTOP_DEBUG_PICK_FILE` (`visual/shots.mjs pdf`).
- `add_image`'s dialog branch cannot run under the mock runtime either; it ran in the debug app
  with `CS_DESKTOP_DEBUG_PICK_FILE` (`visual/shots.mjs canvas`: cancelled, a refused text file
  named `.png`, a synthetic PNG). The rfd image dialog itself was not exercised automatically.
- `export_chordpro`'s save dialog itself (rfd: filter, suggested name, localized title, the
  overwrite question, whether Windows appends `.cho` to a name typed without it) was not
  exercised automatically; the command ran with `CS_DESKTOP_DEBUG_SAVE_FILE` (child test,
  `visual/shots.mjs chordpro`). The target check compares canonical folders: a symlink or
  junction pointing into the data dir resolves to it and is refused; a target whose folder does
  not exist is left to the write (which fails). The export writes where the user chose – any
  folder the OS user may write, as with any save dialog.
- Images on canvas pages are decoded by the webview (`createImageBitmap`) from bytes checked by
  `cs_app::image` (header, pixel limits); the decoder is the OS webview's.
- `asset_bytes` holds a PDF in memory (≤ 50 MiB, at most 3 at a time) for one preview; previews
  of large PDFs cost memory and time (no streaming). It finds the record with one lookup
  (`Library::asset`; security review I5, done in M3.5b part 2).
- `propose_text_import`'s dialog branch cannot run under the mock runtime either (and tests
  cannot set the environment hook: `unsafe_code` is forbidden); it ran in the debug app with
  `CS_DESKTOP_DEBUG_PICK_FILE` (`visual/shots.mjs textimport`). The rfd dialog itself (filters,
  localized title) was not exercised by an automated run.
- The pending text import keeps up to 1 MiB of the chosen file in memory until it is replaced
  or imported.
- `preview_band_import` itself (dialog path) cannot run under the mock runtime; its parts are
  tested separately (`AppState::preview_folder` = what the dialog branch does, the locale
  argument, `library_unavailable` before the dialog) and the whole path ran in the debug app
  with `CS_DESKTOP_DEBUG_PICK_FOLDER`.
- Window close with unsaved editor changes is not guarded (the in-app guard covers navigation,
  band switch and import); a close guard would need window-event permissions (`core:window`),
  which the capability deliberately does not grant. In the page editor at most the last 500 ms
  of typing (the autosave debounce) are at risk; everything before is already a draft.
- `undo_history`, `list_trash` return song/arrangement names of the band (labels only, no
  lyrics or page content).
- Isolation pattern (`pattern: isolation`) not used: there is no third-party script in the UI.
  Reconsider when the editor brings large dependencies (Tiptap/ProseMirror, M3.3). M3.3c: the
  editor is now bundled (Tiptap 3 / ProseMirror, MIT, from npm via `@cs/editor`); it is
  first-party bundled code, not a remote script, so the pattern is still not used – for the
  reviewer to confirm.
- Dev tools are available in debug builds (Tauri default); release builds have none.
- The teleprompter window's fullscreen toggle (`teleprompter_fullscreen`) and the window itself
  (`open_teleprompter_window`) ran only in the debug app on Windows (`visual/shots.mjs
  teleprompter`); the mock runtime does not create real windows. The window's state polling
  (2 s) means a step made from another place shows up with that delay; steps from the window
  itself update at once.
- `teleprompter_check` hashes the open show's asset files; the window runs it at start, on
  focus and after a new version only (not on every poll).
- WebView2 / WebKitGTK / WKWebView are OS components; their updates are outside the app.
- Linux and macOS: release builds started in the smoke mode on macOS and Linux (M3.8a, see
  README.md and NOTES.md); not clicked through there yet.
