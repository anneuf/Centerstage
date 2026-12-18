//! Centerstage management desktop – Tauri 2 shell (`cs-desktop`, M3.1).
//!
//! - One window (`main`), React UI from `../dist` (embedded by `tauri build`); the Vite dev
//!   server (`devUrl`) is only used by development builds (`cfg(dev)`), and a release build
//!   with `cfg(dev)` does not compile.
//! - IPC: only the app's own commands ([`commands`], list in `command_names.rs`), granted to
//!   the main window in `capabilities/main.json`. No Tauri plugins. See SECURITY.md.
//! - Navigation is locked to the app's own origin; new windows and downloads are refused.
//! - Data: the library DB in the OS app-data dir ([`library`]); never replaced automatically.
//!   [`library`] and [`assets`] are the shared application layer (`cs-app`, M3.2a, ADR-0005),
//!   re-exported here.
//! - One process per data dir ([`instance`]): a second start shows a short message and exits.
//!
//! - Import (M3.2b): preview first, then import the user's selection. The folder is chosen in a
//!   native dialog opened by Rust and kept in [`AppState`] together with the preview's
//!   revision ([`PendingImport`]); the webview only ever sees the preview and sends back a
//!   selection, never a path.
//! - Library editing (M3.2c): songs and arrangements through [`edit`] (`cs-app`), with
//!   revisions, undo and a trash; errors carry field details or the blocking usage.
//! - Band settings (M3.2e, ADR-0018): the band's key notation, an edit with undo like the others.
//! - Pages (M3.3c, ADR-0013): page list, autosaved local drafts and the fit gate through
//!   [`pages`] (`cs-app`); a page that does not fit comes back with its fit report.
//! - Text import (M3.3d, ADR-0013): the text/ChordPro file is chosen in a native dialog opened
//!   by Rust and read here (≤ 1 MiB); its bytes and the proposal are kept in [`AppState`]
//!   under a token ([`PendingTextImport`]). The webview sees the proposal and sends back only
//!   the token and its page breaks – never a path, bytes or lines.
//! - Canvas pages (M3.6c, ADR-0013): empty canvas pages and images (PNG/JPEG) chosen in a
//!   native dialog opened by Rust (`add_image`), like PDFs (`add_pdf`); the webview names an
//!   image by its hash only.
//! - ChordPro export (M3.7b, ADR-0013): the target file is chosen in a native save dialog opened
//!   by Rust (`export_chordpro`); the webview gets the file name and the export warnings only.
//! - Teleprompter (M3.7c, ADR-0014 M3.7c amendment): a second window (`teleprompter`, created
//!   in code by [`open_teleprompter_window`] with the same hardening as the main window) shows
//!   a show of the library with the stage's rules (`cs_app::teleprompter`). Its own capability
//!   (`capabilities/teleprompter.json`) grants only the teleprompter commands it needs.
//! - Members and personal content (M3.9b, ADR-0007 M3.9a amendment): the members list and
//!   each member's personal versions through [`members`] and [`personal`] (`cs-app`); until M4
//!   the desktop user picks the member they edit for. The teleprompter opens a show "as" a
//!   member and its window reads the member's personal layer (`teleprompter_personal_layer`).
//! - Release smoke mode (M3.8a): `cs-desktop --smoke-test <dir>` runs the normal start on
//!   `<dir>/data`, imports `<dir>/repo`, waits until the UI asked for its data, writes
//!   `<dir>/smoke-result.json` and exits ([`smoke`]). Command line only, in every build; no IPC
//!   surface.
//!
//! - Band sharing (M4.5b, ADR-0019): Git host sign-in in the system browser ([`browser`], the
//!   loopback listener is `cs-host`'s), "Share this band", "Join a band", invites, "Sync now",
//!   the sync status and the diagnostics through [`sharing`] (`cs-app`, `cs-host`). Signed-in
//!   accounts are listed in `host-accounts.json` in the data dir (no tokens; tokens are in the
//!   OS credential store).
//!
//! Debug builds only (compiled out of release builds, see README.md):
//! `CS_DESKTOP_DATA_DIR=<dir>` uses another data dir; `CS_DESKTOP_DEBUG_IMPORT=<repo dir>`
//! imports a band repository at start; `CS_DESKTOP_DEBUG_PICK_FOLDER=<repo dir>` answers the
//! import's folder dialog with that folder (for screenshots and smoke tests without the dialog);
//! `CS_DESKTOP_DEBUG_PICK_FILE=<pointer file>` answers the file dialogs of the text import, of
//! `add_pdf` and of `add_image` with the path written in that file (read on every pick; empty =
//! cancelled); `CS_DESKTOP_DEBUG_SAVE_FILE=<pointer file>` answers the ChordPro export's save
//! dialog the same way; `CS_DESKTOP_DEBUG_FAKE_HOST=<dir>` replaces the Git hosts by the fake host
//! of [`fake_host`] (band libraries in local bare repositories below `<dir>`; screenshots).

pub mod browser;
pub mod commands;
#[cfg(debug_assertions)]
pub mod fake_host;
pub mod instance;
pub mod sharing;
pub mod smoke;

pub use cs_app::{
    assets, bands, chordpro_export, edit, images, library, members, pages, pdfs, personal,
    personal_pdfs, sets, teleprompter, text_import,
};

mod command_names;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tauri::{
    AppHandle, Builder, Manager, RunEvent, Runtime, Url, WebviewUrl, WebviewWindowBuilder,
};

pub use command_names::COMMANDS;
use instance::{AlreadyRunning, InstanceLock, LockError};
use library::{Library, LibraryError};

// A release binary must never load the UI from the dev server.
#[cfg(all(dev, not(debug_assertions)))]
compile_error!(
    "release builds must embed the UI: build with `npm run tauri -w @cs/management-desktop -- build`"
);

/// Label of the main window (bound to `capabilities/main.json`).
pub const MAIN_WINDOW: &str = "main";

/// Label of the teleprompter window (M3.7c; bound to `capabilities/teleprompter.json`).
pub const TELEPROMPTER_WINDOW: &str = "teleprompter";

/// The teleprompter window's page in the bundled UI (a second Vite entry).
pub const TELEPROMPTER_PAGE: &str = "teleprompter.html";

/// Dev server origin (`build.devUrl` in tauri.conf.json); allowed only in `cfg(dev)` builds.
const DEV_HOST: &str = "localhost";
const DEV_PORT: u16 = 1420;

/// Debug-only: alternative data dir.
#[cfg(debug_assertions)]
pub const DEBUG_DATA_DIR_ENV: &str = "CS_DESKTOP_DATA_DIR";
/// Debug-only: band repository to import at start.
#[cfg(debug_assertions)]
pub const DEBUG_IMPORT_ENV: &str = "CS_DESKTOP_DEBUG_IMPORT";
/// Debug-only: folder returned instead of opening the import's folder dialog.
#[cfg(debug_assertions)]
pub const DEBUG_PICK_FOLDER_ENV: &str = "CS_DESKTOP_DEBUG_PICK_FOLDER";

/// Debug-only: a file whose content is the path the text import's file dialog answers with.
#[cfg(debug_assertions)]
pub const DEBUG_PICK_FILE_ENV: &str = "CS_DESKTOP_DEBUG_PICK_FILE";

/// Debug-only: a file whose content is the path the ChordPro export's save dialog answers with
/// (M3.7b).
#[cfg(debug_assertions)]
pub const DEBUG_SAVE_FILE_ENV: &str = "CS_DESKTOP_DEBUG_SAVE_FILE";

/// Debug-only: a folder for the fake Git host (M4.5b, [`fake_host`]); sharing, joining and
/// syncing then use it instead of real hosts.
#[cfg(debug_assertions)]
pub const DEBUG_FAKE_HOST_ENV: &str = "CS_DESKTOP_DEBUG_FAKE_HOST";

/// The text import being previewed (M3.3d): the file's bytes and name (for a format override),
/// the format the user asked for, and the proposal shown, under a token. The webview sends
/// back the token with its breaks; the lines come from here.
#[derive(Debug, Clone)]
pub struct PendingTextImport {
    pub token: String,
    pub bytes: Arc<Vec<u8>>,
    pub file_name: String,
    pub proposal: Arc<text_import::ImportProposal>,
}

/// The folder of the last import preview and the preview's revision (M3.2b). Set by the
/// preview commands (folder from the Rust-side dialog), read by the import of a selection;
/// the webview never supplies or sees the path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingImport {
    pub folder: PathBuf,
    /// [`library::ImportPreview::revision`] of the preview shown to the user.
    pub revision: String,
}

/// Shared state of the commands.
pub struct AppState {
    data_dir: PathBuf,
    library: Mutex<Option<Arc<Library>>>,
    open_error: Option<String>,
    /// The last import preview (one at a time; a new preview replaces it).
    pending_import: Mutex<Option<PendingImport>>,
    /// The text import being previewed (one at a time; a new file or format replaces it).
    pending_text: Mutex<Option<PendingTextImport>>,
    /// Source of text import tokens (unique per process).
    text_tokens: AtomicU64,
    /// Band sharing: accounts, the running share/join/sync, sync status (M4.5b).
    sharing: Arc<sharing::SharingState>,
    /// Held for the process lifetime (single-instance guard); `None` only if it failed with an
    /// I/O error, and then the library is not opened either.
    _instance: Option<InstanceLock>,
}

impl AppState {
    /// Takes the single-instance lock of `data_dir`, then opens the library there.
    ///
    /// - Another process holds the lock → [`AlreadyRunning`] (nothing is opened).
    /// - The lock or the library cannot be opened → the failure is kept and shown by the UI
    ///   (the app still starts, data commands return `library_unavailable`, nothing is
    ///   replaced). Without the lock the library stays closed, so two processes never share
    ///   the library or its asset folders.
    pub fn open(data_dir: PathBuf) -> Result<Self, AlreadyRunning> {
        let sharing = match debug_fake_host() {
            Some(root) => fake_sharing(&data_dir, &root),
            None => sharing::SharingState::new(&data_dir),
        };
        Self::open_with(data_dir, sharing)
    }

    /// [`AppState::open`] with the fake Git host in `root` (debug builds; tests).
    #[cfg(debug_assertions)]
    pub fn open_with_fake_host(data_dir: PathBuf, root: &Path) -> Result<Self, AlreadyRunning> {
        let sharing = sharing::SharingState::with_fake_host(&data_dir, root);
        Self::open_with(data_dir, sharing)
    }

    fn open_with(
        data_dir: PathBuf,
        sharing: sharing::SharingState,
    ) -> Result<Self, AlreadyRunning> {
        let sharing = Arc::new(sharing);
        let lock = match InstanceLock::acquire(&data_dir) {
            Ok(lock) => lock,
            Err(LockError::AlreadyRunning) => return Err(AlreadyRunning),
            Err(e @ LockError::Io { .. }) => {
                return Ok(Self {
                    data_dir,
                    library: Mutex::new(None),
                    open_error: Some(e.to_string()),
                    pending_import: Mutex::new(None),
                    pending_text: Mutex::new(None),
                    text_tokens: AtomicU64::new(0),
                    sharing,
                    _instance: None,
                });
            }
        };
        Ok(match Library::open(&data_dir) {
            Ok(lib) => Self {
                data_dir,
                library: Mutex::new(Some(Arc::new(lib))),
                open_error: None,
                pending_import: Mutex::new(None),
                pending_text: Mutex::new(None),
                text_tokens: AtomicU64::new(0),
                sharing,
                _instance: Some(lock),
            },
            Err(e) => Self {
                data_dir,
                library: Mutex::new(None),
                open_error: Some(e.to_string()),
                pending_import: Mutex::new(None),
                pending_text: Mutex::new(None),
                text_tokens: AtomicU64::new(0),
                sharing,
                _instance: Some(lock),
            },
        })
    }

    /// Band sharing state (M4.5b).
    #[must_use]
    pub fn sharing(&self) -> &Arc<sharing::SharingState> {
        &self.sharing
    }

    /// The data dir.
    #[must_use]
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// The open library (`None` after a failed open or after [`AppState::close`]).
    #[must_use]
    pub fn library(&self) -> Option<Arc<Library>> {
        self.library
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Why the library could not be opened.
    #[must_use]
    pub fn open_error(&self) -> Option<&str> {
        self.open_error.as_deref()
    }

    /// The last import preview's folder and revision.
    #[must_use]
    pub fn pending_import(&self) -> Option<PendingImport> {
        self.pending_import
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Remembers the folder and revision of the preview just shown (replaces an older one).
    pub fn remember_preview(&self, folder: PathBuf, revision: String) {
        *self
            .pending_import
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(PendingImport { folder, revision });
    }

    /// Forgets the pending preview if it is still the one with `revision` (after its import).
    pub fn finish_preview(&self, revision: &str) {
        let mut pending = self
            .pending_import
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if pending.as_ref().is_some_and(|p| p.revision == revision) {
            *pending = None;
        }
    }

    /// The text import being previewed.
    #[must_use]
    pub fn pending_text(&self) -> Option<PendingTextImport> {
        self.pending_text
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Proposes the import of a text file's `bytes` as `format` and remembers it under a new
    /// token (replacing an older text import). Pure: nothing is written.
    pub fn propose_text(
        &self,
        bytes: Vec<u8>,
        file_name: String,
        format: text_import::TextFormat,
    ) -> Result<PendingTextImport, text_import::TextImportError> {
        let proposal = text_import::propose(&bytes, Some(&file_name), format)?;
        Ok(self.remember_text(bytes, file_name, proposal))
    }

    /// Remembers a text import proposal under a new token (replacing an older one).
    pub fn remember_text(
        &self,
        bytes: Vec<u8>,
        file_name: String,
        proposal: text_import::ImportProposal,
    ) -> PendingTextImport {
        let n = self.text_tokens.fetch_add(1, Ordering::Relaxed) + 1;
        let pending = PendingTextImport {
            token: format!("text-{n}"),
            bytes: Arc::new(bytes),
            file_name,
            proposal: Arc::new(proposal),
        };
        *self
            .pending_text
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(pending.clone());
        pending
    }

    /// Forgets the text import if it is still the one with `token` (after its import).
    pub fn finish_text(&self, token: &str) {
        let mut pending = self
            .pending_text
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if pending.as_ref().is_some_and(|p| p.token == token) {
            *pending = None;
        }
    }

    /// Previews the import of `folder` and remembers it (blocking; the Rust-side equivalent of
    /// choosing `folder` in the dialog of `preview_band_import`, used by tests).
    pub fn preview_folder(&self, folder: &Path) -> Result<library::ImportPreview, LibraryError> {
        let lib = self
            .library()
            .ok_or_else(|| LibraryError::Failed("the library is not open".into()))?;
        let preview = lib.preview_import(folder)?;
        self.remember_preview(folder.to_path_buf(), preview.revision.clone());
        Ok(preview)
    }

    /// Closes the library (WAL checkpoint) once no command uses it any more; later commands
    /// get `library_unavailable`.
    pub fn close(&self) {
        if let Err(e) = self.close_library() {
            eprintln!("closing the library: {e}");
        }
    }

    /// [`AppState::close`] with its outcome: `Ok(true)` closed here (WAL checkpoint),
    /// `Ok(false)` nothing to close or a command still holds it (it closes when that command
    /// drops the last reference).
    pub fn close_library(&self) -> Result<bool, LibraryError> {
        let taken = self
            .library
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        match taken.and_then(|a| Arc::try_unwrap(a).ok()) {
            Some(lib) => lib.close().map(|()| true),
            None => Ok(false),
        }
    }
}

/// CSP of the app's own script responses (M3.5b security review M1). Tauri sends the page CSP
/// only with HTML; a dedicated worker (the pdf.js worker) is governed by its own script
/// response's CSP and would otherwise run unrestricted (checked at runtime: `eval`,
/// WebAssembly and a remote `fetch` all worked inside it). The worker needs nothing beyond its
/// own chunks from the app; data files come through the page. On a non-worker script the
/// header has no effect.
pub const SCRIPT_CSP: &str = "default-src 'none'; script-src 'self'; connect-src 'self'";

/// Adds [`SCRIPT_CSP`] to the response of a `.js` / `.mjs` path of the app (unless it already
/// has a CSP).
pub fn add_script_csp(path: &str, headers: &mut tauri::http::HeaderMap) {
    let path = path.to_ascii_lowercase();
    if (path.ends_with(".js") || path.ends_with(".mjs"))
        && !headers.contains_key(tauri::http::header::CONTENT_SECURITY_POLICY)
    {
        headers.insert(
            tauri::http::header::CONTENT_SECURITY_POLICY,
            tauri::http::HeaderValue::from_static(SCRIPT_CSP),
        );
    }
}

/// Whether the webview may navigate to `url`: only the app's own origin and, in development
/// builds, the dev server. The app origin is exactly one per platform: `http://tauri.localhost`
/// on Windows (`useHttpsScheme` is not set), `tauri://localhost` elsewhere. The other scheme
/// would go to the network (`*.localhost` = loopback), so it is refused (M3.1 security review).
#[must_use]
pub fn is_app_url(url: &Url, dev: bool) -> bool {
    let host = url.host_str();
    match url.scheme() {
        "tauri" if !cfg!(windows) => host == Some("localhost"),
        "http" if cfg!(windows) && host == Some("tauri.localhost") => url.port().is_none(),
        "http" if dev => host == Some(DEV_HOST) && url.port() == Some(DEV_PORT),
        _ => false,
    }
}

/// Debug builds: the folder of `CS_DESKTOP_DEBUG_PICK_FOLDER`, answered instead of the
/// import's folder dialog. Release builds: always `None`.
#[must_use]
pub fn debug_pick_folder() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os(DEBUG_PICK_FOLDER_ENV) {
        return Some(PathBuf::from(dir));
    }
    None
}

/// Debug builds: the path written in the file named by `CS_DESKTOP_DEBUG_PICK_FILE` (read on
/// every call, so a test can change it), answered instead of the text import's file dialog;
/// `Some(None)` = the dialog was cancelled (empty file). Release builds: always `None`.
#[must_use]
pub fn debug_pick_file() -> Option<Option<PathBuf>> {
    #[cfg(debug_assertions)]
    if let Some(pointer) = std::env::var_os(DEBUG_PICK_FILE_ENV) {
        return Some(read_pointer(Path::new(&pointer)));
    }
    None
}

/// Debug builds: the path written in the file named by `CS_DESKTOP_DEBUG_SAVE_FILE` (read on
/// every call), answered instead of the ChordPro export's save dialog (M3.7b); `Some(None)` =
/// the dialog was cancelled (empty file). Release builds: always `None`.
#[must_use]
pub fn debug_save_file() -> Option<Option<PathBuf>> {
    #[cfg(debug_assertions)]
    if let Some(pointer) = std::env::var_os(DEBUG_SAVE_FILE_ENV) {
        return Some(read_pointer(Path::new(&pointer)));
    }
    None
}

/// Debug builds: the fake Git host folder of `CS_DESKTOP_DEBUG_FAKE_HOST` (M4.5b). Release
/// builds: always `None`.
#[must_use]
pub fn debug_fake_host() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os(DEBUG_FAKE_HOST_ENV) {
        return Some(PathBuf::from(dir));
    }
    None
}

/// The sharing state with the fake host (debug builds); release builds never get here
/// ([`debug_fake_host`] is always `None` there).
fn fake_sharing(data_dir: &Path, root: &Path) -> sharing::SharingState {
    #[cfg(debug_assertions)]
    {
        sharing::SharingState::with_fake_host(data_dir, root)
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = root;
        sharing::SharingState::new(data_dir)
    }
}

/// The path written in a debug pointer file (`None`: empty or unreadable = cancelled).
#[cfg(debug_assertions)]
fn read_pointer(pointer: &Path) -> Option<PathBuf> {
    let target = std::fs::read_to_string(pointer).unwrap_or_default();
    let target = target.trim();
    (!target.is_empty()).then(|| PathBuf::from(target))
}

/// The navigation lock and CSP hook every window of the app gets: only the app's own origin
/// ([`is_app_url`]), no new windows, no downloads, [`SCRIPT_CSP`] on the app's scripts.
pub fn hardened<'a, R: Runtime, M: Manager<R>>(
    builder: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    builder
        .on_navigation(|url| is_app_url(url, cfg!(dev)))
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .on_web_resource_request(|request, response| {
            add_script_csp(request.uri().path(), response.headers_mut());
        })
}

/// The teleprompter page of `band` (path and query relative to the app origin). `band` is a
/// parsed band ID (a UUID), so the query needs no escaping.
#[must_use]
pub fn teleprompter_path(band: impl std::fmt::Display) -> String {
    format!("{TELEPROMPTER_PAGE}?band={band}")
}

/// Shows the teleprompter window for `band` (M3.7c): creates it (hardened like the main
/// window) or, if it is open, switches it to `band` when it shows another band, then brings
/// it to the front. Closing the window keeps the teleprompter session (it lives in the
/// library DB); nothing else about the window is remembered. `band`: a parsed band ID.
pub fn open_teleprompter_window<R: Runtime>(
    app: &AppHandle<R>,
    band: impl std::fmt::Display,
    title: &str,
) -> tauri::Result<()> {
    let band = band.to_string();
    let path = teleprompter_path(&band);
    if let Some(window) = app.get_webview_window(TELEPROMPTER_WINDOW) {
        let mut url = window.url()?;
        let wanted = format!("band={band}");
        if url.path() != format!("/{TELEPROMPTER_PAGE}") || url.query() != Some(wanted.as_str()) {
            url.set_path(&format!("/{TELEPROMPTER_PAGE}"));
            url.set_query(Some(&wanted));
            url.set_fragment(None);
            if is_app_url(&url, cfg!(dev)) {
                window.navigate(url)?;
            }
        }
        window.set_title(title)?;
        window.unminimize()?;
        window.show()?;
        window.set_focus()?;
        return Ok(());
    }
    hardened(WebviewWindowBuilder::new(
        app,
        TELEPROMPTER_WINDOW,
        WebviewUrl::App(PathBuf::from(path)),
    ))
    .title(title)
    .inner_size(1280.0, 760.0)
    .min_inner_size(640.0, 400.0)
    .build()?
    .set_focus()?;
    Ok(())
}

fn data_dir<R: Runtime>(app: &tauri::App<R>) -> tauri::Result<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os(DEBUG_DATA_DIR_ENV) {
        return Ok(PathBuf::from(dir));
    }
    app.path().app_data_dir()
}

#[cfg(debug_assertions)]
fn debug_import(state: &AppState) {
    let Some(repo) = std::env::var_os(DEBUG_IMPORT_ENV) else {
        return;
    };
    let Some(lib) = state.library() else {
        eprintln!("debug import skipped: the library is not open");
        return;
    };
    match lib.import_repository(Path::new(&repo)) {
        Ok(r) => eprintln!(
            "debug import: band {:?}: {} songs, {} arrangements, {} pages, {} sets, {} shows, \
             {} assets ({} files copied, {} present, {} repaired)",
            r.band.name,
            r.counts.songs,
            r.counts.arrangements,
            r.counts.pages,
            r.counts.sets,
            r.counts.shows,
            r.counts.assets,
            r.asset_files_copied,
            r.asset_files_present,
            r.asset_files_repaired
        ),
        Err(e) => eprintln!("debug import failed: {e}"),
    }
}

/// Registers the IPC commands (the same list as [`COMMANDS`]; a test compares them). Used by
/// [`run`] and by the tests with Tauri's mock runtime.
pub fn with_commands<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder.invoke_handler(command_handler())
}

/// The invoke handler of the IPC commands ([`COMMANDS`]).
fn command_handler<R: Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        commands::app_info,
        commands::list_bands,
        commands::library_summary,
        commands::list_songs,
        commands::preview_band_import,
        commands::refresh_band_import,
        commands::import_band_selected,
        commands::song_detail,
        commands::create_song,
        commands::update_song,
        commands::song_usage,
        commands::delete_song,
        commands::create_arrangement,
        commands::update_arrangement,
        commands::duplicate_arrangement,
        commands::arrangement_usage,
        commands::delete_arrangement,
        commands::undo_history,
        commands::undo_edit,
        commands::list_trash,
        commands::purge_trash_item,
        commands::band_settings,
        commands::set_band_key_notation,
        commands::rename_voice,
        commands::create_band,
        commands::rename_band,
        commands::propose_text_import,
        commands::repropose_text_import,
        commands::repaginate_text_import,
        commands::import_text_pages,
        commands::page_list,
        commands::create_page,
        commands::duplicate_page,
        commands::delete_page,
        commands::reorder_pages,
        commands::page_detail,
        commands::save_draft,
        commands::finish_page,
        commands::discard_draft,
        commands::page_drafts,
        commands::set_list,
        commands::set_detail,
        commands::create_set,
        commands::rename_set,
        commands::duplicate_set,
        commands::set_usage,
        commands::delete_set,
        commands::add_set_entry,
        commands::update_set_entry,
        commands::remove_set_entry,
        commands::reorder_set_entries,
        commands::show_list,
        commands::show_detail,
        commands::create_show,
        commands::update_show,
        commands::duplicate_show,
        commands::delete_show,
        commands::add_show_set,
        commands::update_show_set,
        commands::remove_show_set,
        commands::reorder_show_sets,
        commands::check_show,
        commands::add_pdf,
        commands::add_pdf_pages,
        commands::preview_pdf_replacement,
        commands::replace_pdf,
        commands::asset_list,
        commands::unreferenced_assets,
        commands::asset_bytes,
        commands::preview_personal_pdf_move,
        commands::move_personal_pdf,
        commands::personal_on_replaced_pdfs,
        commands::create_canvas_page,
        commands::add_image,
        commands::export_chordpro,
        commands::teleprompter_state,
        commands::teleprompter_open,
        commands::teleprompter_apply,
        commands::teleprompter_snapshot,
        commands::teleprompter_asset_bytes,
        commands::teleprompter_check,
        commands::teleprompter_reload,
        commands::teleprompter_close,
        commands::open_teleprompter_window,
        commands::teleprompter_fullscreen,
        commands::member_list,
        commands::create_member,
        commands::update_member,
        commands::member_usage,
        commands::delete_member,
        commands::member_view,
        commands::personal_items,
        commands::personal_detail,
        commands::create_personal,
        commands::make_own_version,
        commands::save_personal_draft,
        commands::finish_personal,
        commands::discard_personal_draft,
        commands::personal_drafts,
        commands::delete_personal,
        commands::retarget_personal,
        commands::unreferenced_personal,
        commands::preview_pdf_assignment,
        commands::assign_pdf,
        commands::teleprompter_open_as,
        commands::teleprompter_personal_layer,
        commands::sharing_overview,
        commands::sign_in,
        commands::cancel_sign_in,
        commands::sign_in_link,
        commands::start_device_sign_in,
        commands::open_device_page,
        commands::wait_device_sign_in,
        commands::member_invitations,
        commands::sign_in_with_token,
        commands::sign_out,
        commands::open_host_page,
        commands::band_sharing,
        commands::share_band,
        commands::cancel_band_setup,
        commands::discard_band_setup,
        commands::read_invite,
        commands::find_invite_by_code,
        commands::preview_join,
        commands::join_band,
        commands::find_host_user,
        commands::invite_member,
        commands::invite_again,
        commands::sync_now,
        commands::auto_sync,
        commands::review_items,
        commands::review_counts,
        commands::resolve_versions,
        commands::resolve_removals,
        commands::remove_band_member,
        commands::diagnostics,
    ]
}

/// Builds and runs the app (blocks until the last window closes).
///
/// `cs-desktop --smoke-test <dir>` (release-safe smoke mode, M3.8a, [`smoke`]): the same start
/// with the data dir `<dir>/data`, an import of `<dir>/repo`, a JSON result in `<dir>` and an
/// automatic exit. Command line only; the webview cannot reach it.
pub fn run() {
    let smoke = match smoke::parse_args(std::env::args_os()) {
        Ok(args) => args.map(smoke::SmokeProbe::<tauri::Wry>::new),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let context = tauri::generate_context!();
    let builder = match smoke.clone() {
        None => with_commands(Builder::default()),
        // Records the names of the commands the UI calls (after the ACL check), then runs them.
        Some(probe) => {
            let handler = command_handler();
            Builder::default().invoke_handler(move |invoke| {
                probe.saw_command(invoke.message.command());
                handler(invoke)
            })
        }
    };
    let setup_probe = smoke.clone();
    let app = builder
        .setup(move |app| {
            let dir = match &setup_probe {
                Some(probe) => {
                    probe.start(app.handle().clone());
                    probe.args().data_dir()
                }
                None => data_dir(app)?,
            };
            let Ok(state) = AppState::open(dir) else {
                if let Some(probe) = &setup_probe {
                    probe.fail("the smoke data dir is in use by another process");
                    std::process::exit(probe.finish());
                }
                // Second start (single-instance guard): tell the user, open nothing, exit.
                instance::report_already_running();
                std::process::exit(0);
            };
            #[cfg(debug_assertions)]
            debug_import(&state);
            if let Some(probe) = &setup_probe {
                probe.library_opened(state.library().as_deref(), state.open_error());
            }
            app.manage(state);
            let config = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == MAIN_WINDOW)
                .cloned()
                .ok_or("tauri.conf.json has no main window")?;
            let mut main = hardened(WebviewWindowBuilder::from_config(app.handle(), &config)?);
            if let Some(probe) = &setup_probe {
                let probe = Arc::clone(probe);
                main = main.on_page_load(move |_, payload| {
                    if payload.event() == tauri::webview::PageLoadEvent::Finished {
                        probe.page_loaded(payload.url().path());
                    }
                });
            }
            main.build()?;
            if let Some(probe) = &setup_probe {
                probe.window_created();
            }
            Ok(())
        })
        .build(context);
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            eprintln!("Centerstage could not start: {e}");
            if let Some(probe) = &smoke {
                probe.fail(format!("the app could not start: {e}"));
                std::process::exit(probe.finish());
            }
            std::process::exit(1);
        }
    };
    let Some(probe) = smoke else {
        app.run(|handle, event| {
            if let RunEvent::Exit = event
                && let Some(state) = handle.try_state::<AppState>()
            {
                state.close();
            }
        });
        return;
    };
    let exit_probe = Arc::clone(&probe);
    let _ = app.run_return(move |handle, event| {
        if let RunEvent::Exit = event
            && let Some(state) = handle.try_state::<AppState>()
        {
            match state.close_library() {
                Ok(closed) => exit_probe.library_closed(closed, None),
                Err(e) => exit_probe.library_closed(false, Some(e.to_string())),
            }
        }
    });
    std::process::exit(probe.finish());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_scripts_get_their_own_csp() {
        for path in [
            "/assets/pdf.worker.min-x.mjs",
            "/assets/index-x.js",
            "/A.JS",
        ] {
            let mut h = tauri::http::HeaderMap::new();
            add_script_csp(path, &mut h);
            assert_eq!(
                h.get(tauri::http::header::CONTENT_SECURITY_POLICY)
                    .map(|v| v.to_str().expect("ascii")),
                Some(SCRIPT_CSP),
                "{path}"
            );
        }
        for path in [
            "/index.html",
            "/assets/x.css",
            "/pdfjs/wasm/openjpeg.wasm",
            "/x.json",
        ] {
            let mut h = tauri::http::HeaderMap::new();
            add_script_csp(path, &mut h);
            assert!(h.is_empty(), "{path}");
        }
        // An existing CSP (Tauri's, for HTML) is never replaced.
        let mut h = tauri::http::HeaderMap::new();
        h.insert(
            tauri::http::header::CONTENT_SECURITY_POLICY,
            tauri::http::HeaderValue::from_static("default-src 'self'"),
        );
        add_script_csp("/x.js", &mut h);
        assert_eq!(h.len(), 1);
        assert_eq!(
            h[tauri::http::header::CONTENT_SECURITY_POLICY],
            "default-src 'self'"
        );
        assert!(!SCRIPT_CSP.contains("unsafe") && !SCRIPT_CSP.contains("http"));
    }

    fn url(s: &str) -> Url {
        s.parse().expect("url")
    }

    #[test]
    fn navigation_stays_on_the_app_origin() {
        let (own, other): (&[&str], &[&str]) = if cfg!(windows) {
            (
                &[
                    "http://tauri.localhost/",
                    "http://tauri.localhost/assets/x.js",
                ],
                &["tauri://localhost/", "https://tauri.localhost/"],
            )
        } else {
            (
                &["tauri://localhost/", "tauri://localhost/index.html"],
                &["http://tauri.localhost/", "https://tauri.localhost/"],
            )
        };
        for ok in own {
            assert!(is_app_url(&url(ok), false), "{ok}");
        }
        // The other platform's scheme reaches the network (loopback), never the app.
        for bad in other {
            assert!(!is_app_url(&url(bad), false), "{bad}");
            assert!(!is_app_url(&url(bad), true), "{bad} (dev)");
        }
        for bad in [
            "https://example.com/",
            "http://localhost:1420/",
            "http://tauri.localhost:8080/",
            "tauri://evil/",
            "file:///C:/Windows/",
            "http://tauri.localhost.example.com/",
            "data:text/html,hi",
            "javascript:alert(1)",
        ] {
            assert!(!is_app_url(&url(bad), false), "{bad}");
        }
        assert!(is_app_url(&url("http://localhost:1420/"), true));
        assert!(!is_app_url(&url("http://localhost:1421/"), true));
        assert!(!is_app_url(&url("https://localhost:1420/"), true));
    }
}
