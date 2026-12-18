//! The IPC surface: every `#[tauri::command]` the webview may call (M3.1, SECURITY.md).
//!
//! Rules: typed arguments only, no path, URL, SQL or shell argument from the webview; every
//! command is listed in `command_names.rs` (ACL manifest) and granted to the main window in
//! `capabilities/main.json`. The work runs on blocking worker threads, never on the UI thread.
//! Errors cross the boundary as [`CommandError`] (`{ code, message, details? }`).
//!
//! Library editing (M3.2c): thin wrappers of `cs_app::edit` – IDs parsed with the `cs-app`
//! parsers, short inputs bounded and the total text of a request capped
//! ([`MAX_EDIT_PAYLOAD_BYTES`]) here before anything is read or
//! written; validation, revisions, usage checks, undo and the trash are `cs-app`'s.
//!
//! Band settings (M3.2e, ADR-0018): `band_settings` / `set_band_key_notation`, the same pattern
//! (revision, undo entry, band-scoped); the notation is a typed enum (`"english"` / `"german"`).
//!
//! Pages (M3.3c, ADR-0013): thin wrappers of `cs_app::pages` – page list, create, duplicate,
//! delete, reorder, page detail, autosave drafts, the fit gate (`finish_page`, refused with
//! `does_not_fit` and the [`FitReport`] in the error details) and discarding drafts. Page IDs
//! are checked here (length, UUID); a page document arrives as JSON text bounded by
//! [`MAX_DOCUMENT_BYTES`] before it is parsed into the `cs.page` type.
//!
//! Sets and shows (M3.4b): thin wrappers of `cs_app::sets` – set and show lists and details,
//! create/rename/duplicate/delete, entries and slots (add, change, remove, reorder) and the
//! stage check of a show; orders and positions bounded by [`MAX_SET_ORDER`].
//!
//! PDFs (M3.5b, ADR-0007): thin wrappers of `cs_app::pdfs` – adding a PDF through the native
//! file dialog (`add_pdf`), PDF pages, replacing a PDF with a previewed mapping, the asset list
//! and unused assets, and `asset_bytes` (a band's verified PDF bytes for the previews).
//!
//! Canvas pages (M3.6c, ADR-0013 M3.6a/M3.6b amendments): `create_canvas_page` (an empty canvas
//! page through the same page lifecycle) and `add_image` (a PNG/JPEG chosen in the native file
//! dialog opened by Rust, `cs_app::images`); `asset_bytes` serves image bytes for the editor's
//! previews like PDF bytes.
//!
//! ChordPro export (M3.7b, ADR-0013 M3.7a amendment): `export_chordpro` writes an arrangement's
//! library pages to a `.cho` file chosen in the native save dialog opened by Rust
//! (`cs_app::chordpro_export`); the webview gets the file name and the warnings, never a path.
//!
//! Teleprompter (M3.7c, ADR-0014 M3.7c amendment): thin wrappers of `cs_app::teleprompter`
//! (state, open, apply a `cs_live::Action`, snapshot and asset bytes as raw responses, check,
//! reload, close), plus `open_teleprompter_window` (main window: shows the second window) and
//! `teleprompter_fullscreen` (teleprompter window only). A show the stage would refuse comes
//! back as `show_not_loadable` with the [`ShowCheck`] in the error details. Nothing is ever
//! sent to a stage.
//!
//! Members and personal content (M3.9b, ADR-0007 M3.9a amendment): thin wrappers of
//! `cs_app::members` and `cs_app::personal` – members (list, add, change incl. "left the band",
//! usage, delete), a member's view of an arrangement, own versions (create, make from a band
//! page, drafts, finish with the fit gate, discard, delete, retarget), content without a page
//! and the PDF assignment (preview, apply). `teleprompter_open_as` (main window) opens a show
//! for a member; `teleprompter_personal_layer` (teleprompter window only) returns the member's
//! personal layer as a raw response. A member view the stage would refuse comes back as
//! `personal_not_loadable`.
//!
//! Band sharing (M4.5b, ADR-0019): thin wrappers of [`crate::sharing`] – the signed-in host
//! accounts (`sharing_overview`, `sign_in` in the system browser with `cancel_sign_in`, the
//! token fallback `sign_in_with_token`, `sign_out`), `open_host_page` (a host page whose URL
//! is built in Rust), a band's sharing state (`band_sharing`), `share_band` /
//! `cancel_band_setup`, `read_invite` / `join_band`, `find_host_user`, `invite_member`,
//! `invite_again`, `sync_now` and `diagnostics`. No token ever reaches the webview; the only
//! secret that crosses the boundary is a personal access token pasted by the user (into Rust).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Runtime, State, WebviewWindow};

use crate::chordpro_export::ExportWarning;
use crate::edit::{
    ArrangementDetail, ArrangementInput, BandSettingsDetail, Edited, FieldError, KeyInputNotation,
    MAX_UNDO_STEPS, SongDetail, SongInput, UndoEntry, Usage,
};
use crate::images::ImageAdded;
use crate::library::{
    BandEntry, ImportPreview, ImportReport, ImportSelection, Library, LibraryError, LibrarySummary,
    SongRow, parse_arrangement_id, parse_band_id, parse_member_id,
    parse_page_id as parse_page_uuid, parse_personal_content_id, parse_set_entry_id, parse_set_id,
    parse_show_id, parse_show_slot_id, parse_song_id, parse_voice_id,
};
use crate::members::{MemberInput, MemberSummary};
use crate::pages::{
    DraftSaved, DraftSummary, FitReport, Layout, PageCreated, PageDetail, PageDocument, PageId,
    PageList,
};
use crate::pdfs::{
    AssetUse, PdfAdded, PdfPagesAdded, PdfPagesInput, PdfReplacement, ReplacementPreview,
    UnreferencedAssets, parse_asset_hash,
};
use crate::personal::{
    MemberId, MemberView, PdfAssignment, PdfAssignmentPreview, PersonalBody, PersonalContentId,
    PersonalDetail, PersonalDraftSaved, PersonalItem, PersonalTarget,
};
use crate::personal_pdfs::{PersonalMovePreview, PersonalOnReplacedPdf, PersonalPdfMove};
use crate::sets::{
    SetDetail, SetEntryInput, SetRow, SetUsage, ShowCheck, ShowDetail, ShowInput, ShowRow,
};
use crate::teleprompter::{
    Action, TeleprompterCheck, TeleprompterOpened, TeleprompterState, TeleprompterStep,
};
use crate::text_import::{
    ImportProposal, MAX_IMPORT_BYTES, MAX_IMPORT_PAGES, ProposedPage, TextFormat, TextImportError,
    TextImportPages, TextImported,
};
use crate::{
    AppState, PendingTextImport, TELEPROMPTER_WINDOW, assets, debug_pick_file, debug_pick_folder,
    debug_save_file, text_import,
};

/// Longest accepted title suffix for "keep both" copies (characters). The UI sends a short
/// localized text such as " (imported)"; the song title limit leaves room for it.
pub const MAX_COPY_SUFFIX_CHARS: usize = 40;

/// Technical guard: the total UTF-8 size of all texts in one edit request (title, artist,
/// notes, names, tags, …). Far above any real song; exceeding it is `invalid_argument`. Title,
/// artist, notes and names have no per-field limit here (owner decision 2026-12-07: no length
/// limit for notes and artist; the title keeps only the `cs-domain` rule of 200 characters).
pub const MAX_EDIT_PAYLOAD_BYTES: usize = 1 << 20;
/// Longest accepted tag (characters; `cs-domain` allows 50, this only bounds the work).
pub const MAX_TAG_CHARS: usize = 200;
/// Longest accepted key, BPM or time signature text (characters).
pub const MAX_SHORT_TEXT_CHARS: usize = 20;
/// Most tags per song.
pub const MAX_TAGS: usize = 50;
/// Longest accepted revision (a SHA-256 hex string has 64) or ID text.
pub const MAX_TOKEN_CHARS: usize = 128;
/// Default length of `undo_history` (at most [`MAX_UNDO_STEPS`]).
pub const DEFAULT_UNDO_HISTORY: u32 = 20;
/// Technical guard for one page document sent by the editor (UTF-8 bytes of its JSON text,
/// M3.3c). A full stage page of lyrics is a few kilobytes; exceeding it is `invalid_argument`
/// and nothing is written (the UI keeps the text and reports it).
pub const MAX_DOCUMENT_BYTES: usize = 1 << 20;
/// Most page IDs in one `reorder_pages` order (far above any real arrangement).
pub const MAX_PAGE_ORDER: usize = 10_000;

/// Structured part of a [`CommandError`] (M3.2c), externally tagged:
/// `{ "fields": [...] }` or `{ "usage": {...} }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorDetails {
    /// `invalid_input`: what failed, field by field (`field`, `code`, `problem`).
    Fields(Vec<FieldError>),
    /// `in_use`: the sets and shows (and drafts, default arrangement) that block a delete.
    Usage(Box<Usage>),
    /// `does_not_fit` (M3.3c): why the page cannot leave the editor (`fits`, `problems`,
    /// `missingGlyphs`).
    FitReport(Box<FitReport>),
    /// `show_not_loadable` (M3.7c): why the show cannot be opened in the teleprompter – the
    /// same check as `check_show` (`loadable`, `unfitPages`, `error`, `warnings`).
    ShowCheck(Box<ShowCheck>),
    /// `who_are_you` (M4.5b): the members a joining user may be.
    Members(Vec<cs_app::sharing::MemberCandidate>),
    /// `sign_in_required` (M4.5b): the host to sign in to (normalised address).
    Host(String),
    /// `large_download` (security T18): the size (KiB) the host reports for the band library.
    SizeKib(u64),
}

/// Error returned to the webview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    /// `invalid_argument`, `unknown_band`, `refused`, `stale_preview`, `busy`, `failed`,
    /// `library_unavailable`, and for editing `invalid_input`, `not_found`, `stale_record`,
    /// `in_use`, `undo_not_possible`, `does_not_fit`, and for the ChordPro export
    /// `target_in_library` (M3.7b), and for the teleprompter `show_not_loadable` (M3.7c).
    pub code: &'static str,
    pub message: String,
    /// Only for `invalid_input` (fields), `in_use` (usage), `does_not_fit` (fit report) and
    /// `show_not_loadable` (show check); absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<ErrorDetails>,
}

impl From<LibraryError> for CommandError {
    /// `cs-app` reports a stale import preview as its own variant
    /// ([`LibraryError::StalePreview`], code `stale_preview`), so the UI can offer to preview
    /// again. Field errors and the usage of a refused delete travel as [`ErrorDetails`].
    fn from(e: LibraryError) -> Self {
        let details = match &e {
            LibraryError::Invalid(fields) => Some(ErrorDetails::Fields(fields.clone())),
            LibraryError::InUse { usage, .. } => Some(ErrorDetails::Usage(usage.clone())),
            LibraryError::DoesNotFit { report, .. } => {
                Some(ErrorDetails::FitReport(report.clone()))
            }
            LibraryError::NotLoadable(check) => Some(ErrorDetails::ShowCheck(check.clone())),
            _ => None,
        };
        Self {
            code: e.code(),
            message: e.to_string(),
            details,
        }
    }
}

pub(crate) fn plain(code: &'static str, message: impl Into<String>) -> CommandError {
    CommandError {
        code,
        message: message.into(),
        details: None,
    }
}

fn invalid(message: impl Into<String>) -> CommandError {
    plain("invalid_argument", message)
}

fn stale(message: impl Into<String>) -> CommandError {
    plain("stale_preview", message)
}

fn failed(message: impl Into<String>) -> CommandError {
    plain("failed", message)
}

/// Facts about the app shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    /// Where the library lives (shown, never accepted back as an argument).
    pub data_dir: String,
    /// Why the library DB could not be opened (`None` = open).
    pub library_error: Option<String>,
    /// Debug build (dev tools, debug-only environment variables).
    pub debug_build: bool,
}

/// UI language (ADR-0016), for the texts the Rust side shows itself (the folder dialog title).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiLocale {
    En,
    De,
    Fr,
    It,
    Es,
}

impl UiLocale {
    /// Every UI locale.
    pub const ALL: [Self; 5] = [Self::En, Self::De, Self::Fr, Self::It, Self::Es];

    /// Title of the native folder dialog. fr/it/es: draft – native-speaker review required
    /// before release (ADR-0016).
    #[must_use]
    pub fn import_dialog_title(self) -> &'static str {
        match self {
            Self::En => "Choose a band data folder",
            Self::De => "Ordner mit Banddaten wählen",
            Self::Fr => "Choisir un dossier de données du groupe",
            Self::It => "Scegli una cartella con i dati della band",
            Self::Es => "Elegir una carpeta con datos de la banda",
        }
    }
}

impl UiLocale {
    /// Title of the text import's file dialog (M3.3d).
    #[must_use]
    pub fn text_dialog_title(self) -> &'static str {
        match self {
            Self::En => "Choose a text or ChordPro file",
            Self::De => "Text- oder ChordPro-Datei wählen",
            Self::Fr => "Choisir un fichier texte ou ChordPro",
            Self::It => "Scegli un file di testo o ChordPro",
            Self::Es => "Elegir un archivo de texto o ChordPro",
        }
    }

    /// Filter names of the text import's file dialog: text/ChordPro files, all files.
    #[must_use]
    pub fn text_dialog_filters(self) -> (&'static str, &'static str) {
        match self {
            Self::En => ("Text and ChordPro files", "All files"),
            Self::De => ("Text- und ChordPro-Dateien", "Alle Dateien"),
            Self::Fr => ("Fichiers texte et ChordPro", "Tous les fichiers"),
            Self::It => ("File di testo e ChordPro", "Tutti i file"),
            Self::Es => ("Archivos de texto y ChordPro", "Todos los archivos"),
        }
    }
}

impl UiLocale {
    /// The page the browser shows after a sign-in (M4.5b; the loopback listener answers with
    /// it). fr/it/es: draft – native-speaker review required before release (ADR-0016).
    #[must_use]
    pub fn sign_in_texts(self) -> crate::sharing::SignInTexts {
        let (success, failure) = match self {
            Self::En => (
                "You are signed in. You can close this page and return to Centerstage.",
                "Sign-in was not completed. You can close this page and return to Centerstage.",
            ),
            Self::De => (
                "Du bist angemeldet. Du kannst diese Seite schließen und zu Centerstage zurückkehren.",
                "Die Anmeldung wurde nicht abgeschlossen. Du kannst diese Seite schließen und zu Centerstage zurückkehren.",
            ),
            Self::Fr => (
                "Vous êtes connecté. Vous pouvez fermer cette page et revenir à Centerstage.",
                "La connexion n’a pas abouti. Vous pouvez fermer cette page et revenir à Centerstage.",
            ),
            Self::It => (
                "Accesso eseguito. Puoi chiudere questa pagina e tornare a Centerstage.",
                "L’accesso non è stato completato. Puoi chiudere questa pagina e tornare a Centerstage.",
            ),
            Self::Es => (
                "Has iniciado sesión. Puedes cerrar esta página y volver a Centerstage.",
                "No se completó el inicio de sesión. Puedes cerrar esta página y volver a Centerstage.",
            ),
        };
        crate::sharing::SignInTexts {
            success: success.to_owned(),
            failure: failure.to_owned(),
        }
    }
}

/// Result of [`preview_band_import`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum PreviewResult {
    /// The user closed the folder dialog; nothing happened.
    Cancelled,
    /// What importing the chosen folder would do, item by item (nothing written yet).
    Preview(Box<ImportPreview>),
}

/// The open library, or `library_unavailable`.
fn require_library(state: &AppState) -> Result<Arc<Library>, CommandError> {
    state.library().ok_or_else(|| {
        plain(
            "library_unavailable",
            state.open_error().unwrap_or("the library is not open"),
        )
    })
}

/// Runs `f` with the open library on a blocking worker thread.
async fn with_library<T, F>(state: &AppState, f: F) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce(&Library) -> Result<T, LibraryError> + Send + 'static,
{
    let library = require_library(state)?;
    tauri::async_runtime::spawn_blocking(move || f(&library))
        .await
        .map_err(|e| failed(format!("worker failed: {e}")))?
        .map_err(CommandError::from)
}

/// `app_info()`: version, data dir, library state. Reads nothing from disk.
#[tauri::command]
pub async fn app_info(state: State<'_, AppState>) -> Result<AppInfo, CommandError> {
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        data_dir: state.data_dir().display().to_string(),
        library_error: state.open_error().map(str::to_owned),
        debug_build: cfg!(debug_assertions),
    })
}

/// `list_bands()`: the bands in the library DB (read).
#[tauri::command]
pub async fn list_bands(state: State<'_, AppState>) -> Result<Vec<BandEntry>, CommandError> {
    with_library(&state, Library::list_bands).await
}

/// `library_summary(bandId)`: record counts of one band (read).
#[tauri::command]
pub async fn library_summary(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<LibrarySummary, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.summary(band)).await
}

/// `list_songs(bandId, query?)`: song rows of one band, optionally filtered (read).
#[tauri::command]
pub async fn list_songs(
    state: State<'_, AppState>,
    band_id: String,
    query: Option<String>,
) -> Result<Vec<SongRow>, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.list_songs(band, query.as_deref())).await
}

/// Previews `folder` on a worker thread and remembers it with the preview's revision.
async fn preview_and_remember(
    state: &AppState,
    folder: PathBuf,
) -> Result<ImportPreview, CommandError> {
    let dir = folder.clone();
    let preview = with_library(state, move |lib| lib.preview_import(&dir)).await?;
    state.remember_preview(folder, preview.revision.clone());
    Ok(preview)
}

/// `preview_band_import(locale)`: shows a native folder dialog (Rust side), reads the chosen
/// band repository folder and returns what importing it would do, item by item. Writes
/// nothing. The folder stays on the Rust side, bound to the preview's revision; the webview
/// never supplies a path.
#[tauri::command]
pub async fn preview_band_import<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, AppState>,
    locale: UiLocale,
) -> Result<PreviewResult, CommandError> {
    // Fail before the dialog if the library is not usable.
    require_library(&state)?;
    let Some(folder) = pick_folder(&window, locale.import_dialog_title()).await? else {
        return Ok(PreviewResult::Cancelled);
    };
    preview_and_remember(&state, folder)
        .await
        .map(|p| PreviewResult::Preview(Box::new(p)))
}

/// `refresh_band_import()`: previews the folder of the last preview again (after a
/// `stale_preview` refusal), without a dialog. Writes nothing.
#[tauri::command]
pub async fn refresh_band_import(
    state: State<'_, AppState>,
) -> Result<ImportPreview, CommandError> {
    require_library(&state)?;
    let pending = state
        .pending_import()
        .ok_or_else(|| invalid("no import preview is open; choose the folder again"))?;
    preview_and_remember(&state, pending.folder).await
}

/// `import_band_selected(selection)`: imports the selected items of the last preview's folder
/// (`cs-app` selection rules: changed items stay local unless resolved otherwise; nothing is
/// deleted). Refused with `stale_preview` if the selection belongs to another preview or the
/// folder or the library changed since.
#[tauri::command]
pub async fn import_band_selected(
    state: State<'_, AppState>,
    selection: ImportSelection,
) -> Result<ImportReport, CommandError> {
    if selection
        .copy_title_suffix
        .as_deref()
        .is_some_and(|s| s.chars().count() > MAX_COPY_SUFFIX_CHARS)
    {
        return Err(invalid(format!(
            "the title suffix for copies is longer than {MAX_COPY_SUFFIX_CHARS} characters"
        )));
    }
    require_library(&state)?;
    let pending = state
        .pending_import()
        .ok_or_else(|| invalid("no import preview is open; choose the folder again"))?;
    if pending.revision != selection.revision {
        return Err(stale(
            "the selection belongs to another preview; preview the import again",
        ));
    }
    let revision = pending.revision.clone();
    let report = with_library(&state, move |lib| {
        lib.import_selected(&pending.folder, &selection)
    })
    .await?;
    state.finish_preview(&revision);
    Ok(report)
}

// ---------------------------------------------------------------------------------------------
// Library editing (M3.2c)

fn chars(s: &str) -> usize {
    s.chars().count()
}

fn too_long(errors: &mut Vec<FieldError>, field: &str, value: Option<&str>, max: usize) {
    if let Some(v) = value
        && chars(v) > max
    {
        errors.push(FieldError {
            field: field.to_owned(),
            code: "too_long",
            problem: format!("at most {max} characters allowed, got {}", chars(v)),
        });
    }
}

fn fields_result(errors: Vec<FieldError>) -> Result<(), CommandError> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(LibraryError::Invalid(errors).into())
    }
}

/// Total UTF-8 bytes of `texts`.
fn payload_bytes<'a>(texts: impl IntoIterator<Item = Option<&'a str>>) -> usize {
    texts.into_iter().flatten().map(str::len).sum()
}

fn check_payload(bytes: usize) -> Result<(), CommandError> {
    if bytes > MAX_EDIT_PAYLOAD_BYTES {
        Err(invalid(format!(
            "the request is too large ({bytes} bytes of text, at most {MAX_EDIT_PAYLOAD_BYTES})"
        )))
    } else {
        Ok(())
    }
}

/// Bounds of a song form (before `cs-app` validates it): the total text size
/// (`invalid_argument`), then the short fields and tags field by field (`invalid_input` with
/// details, like `cs-app`'s own). Title, artist and notes have no per-field limit here.
pub fn check_song_input(input: &SongInput) -> Result<(), CommandError> {
    check_payload(payload_bytes(
        [
            Some(input.title.as_str()),
            input.artist.as_deref(),
            input.key.as_deref(),
            input.bpm.as_deref(),
            input.time_signature.as_deref(),
            input.notes.as_deref(),
            input.default_arrangement_id.as_deref(),
        ]
        .into_iter()
        .chain(input.tags.iter().map(|t| Some(t.as_str()))),
    ))?;
    let mut e = Vec::new();
    too_long(&mut e, "key", input.key.as_deref(), MAX_SHORT_TEXT_CHARS);
    too_long(&mut e, "bpm", input.bpm.as_deref(), MAX_SHORT_TEXT_CHARS);
    too_long(
        &mut e,
        "timeSignature",
        input.time_signature.as_deref(),
        MAX_SHORT_TEXT_CHARS,
    );
    too_long(
        &mut e,
        "defaultArrangementId",
        input.default_arrangement_id.as_deref(),
        MAX_TOKEN_CHARS,
    );
    if input.tags.len() > MAX_TAGS {
        e.push(FieldError {
            field: "tags".into(),
            code: "too_long",
            problem: format!("at most {MAX_TAGS} tags allowed, got {}", input.tags.len()),
        });
    } else {
        for (i, tag) in input.tags.iter().enumerate() {
            too_long(&mut e, &format!("tags[{i}]"), Some(tag), MAX_TAG_CHARS);
        }
    }
    fields_result(e)
}

/// Bounds of an arrangement form: total text size, key/BPM overrides. Name and notes have no
/// per-field limit here.
pub fn check_arrangement_input(input: &ArrangementInput) -> Result<(), CommandError> {
    check_payload(payload_bytes([
        Some(input.name.as_str()),
        input.key_override.as_deref(),
        input.bpm_override.as_deref(),
        input.notes.as_deref(),
    ]))?;
    let mut e = Vec::new();
    too_long(
        &mut e,
        "keyOverride",
        input.key_override.as_deref(),
        MAX_SHORT_TEXT_CHARS,
    );
    too_long(
        &mut e,
        "bpmOverride",
        input.bpm_override.as_deref(),
        MAX_SHORT_TEXT_CHARS,
    );
    fields_result(e)
}

/// A name sent on its own (new song's arrangement, duplicate): only the total size guard.
fn check_name(name: &str) -> Result<(), CommandError> {
    check_payload(name.len())
}

fn check_revision(revision: &str) -> Result<(), CommandError> {
    if chars(revision) > MAX_TOKEN_CHARS {
        Err(invalid("not a revision"))
    } else {
        Ok(())
    }
}

/// `song_detail(bandId, songId)`: a song with its arrangements and revisions (read).
#[tauri::command]
pub async fn song_detail(
    state: State<'_, AppState>,
    band_id: String,
    song_id: String,
) -> Result<SongDetail, CommandError> {
    let band = parse_band_id(&band_id)?;
    let song = parse_song_id(&song_id)?;
    with_library(&state, move |lib| lib.song_detail(band, song)).await
}

/// `create_song(bandId, song, arrangementName)`: a new song with an empty default
/// arrangement called `arrangementName` (the UI's localized "Standard").
#[tauri::command]
pub async fn create_song(
    state: State<'_, AppState>,
    band_id: String,
    song: SongInput,
    arrangement_name: String,
) -> Result<Edited<SongDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_song_input(&song)?;
    check_name(&arrangement_name)?;
    with_library(&state, move |lib| {
        lib.create_song(band, &song, &arrangement_name)
    })
    .await
}

/// `update_song(bandId, songId, revision, song)`: song metadata (incl. the default
/// arrangement); `stale_record` if the song changed since `revision` was loaded.
#[tauri::command]
pub async fn update_song(
    state: State<'_, AppState>,
    band_id: String,
    song_id: String,
    revision: String,
    song: SongInput,
) -> Result<Edited<SongDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_song_id(&song_id)?;
    check_revision(&revision)?;
    check_song_input(&song)?;
    with_library(&state, move |lib| {
        lib.update_song(band, id, &revision, &song)
    })
    .await
}

/// `song_usage(bandId, songId)`: what deleting the song would affect or what blocks it (read).
#[tauri::command]
pub async fn song_usage(
    state: State<'_, AppState>,
    band_id: String,
    song_id: String,
) -> Result<Usage, CommandError> {
    let band = parse_band_id(&band_id)?;
    let song = parse_song_id(&song_id)?;
    with_library(&state, move |lib| lib.song_usage(band, song)).await
}

/// `delete_song(bandId, songId, revision)`: song, arrangements, pages and personal content →
/// trash. `in_use` (with the usage) while a set uses it; `stale_record` if it changed.
#[tauri::command]
pub async fn delete_song(
    state: State<'_, AppState>,
    band_id: String,
    song_id: String,
    revision: String,
) -> Result<UndoEntry, CommandError> {
    let band = parse_band_id(&band_id)?;
    let song = parse_song_id(&song_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| lib.delete_song(band, song, &revision)).await
}

/// `create_arrangement(bandId, songId, arrangement)`: a new empty arrangement of a song.
#[tauri::command]
pub async fn create_arrangement(
    state: State<'_, AppState>,
    band_id: String,
    song_id: String,
    arrangement: ArrangementInput,
) -> Result<Edited<ArrangementDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let song = parse_song_id(&song_id)?;
    check_arrangement_input(&arrangement)?;
    with_library(&state, move |lib| {
        lib.create_arrangement(band, song, &arrangement)
    })
    .await
}

/// `update_arrangement(bandId, arrangementId, revision, arrangement)`: name, overrides, notes.
#[tauri::command]
pub async fn update_arrangement(
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
    revision: String,
    arrangement: ArrangementInput,
) -> Result<Edited<ArrangementDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_arrangement_id(&arrangement_id)?;
    check_revision(&revision)?;
    check_arrangement_input(&arrangement)?;
    with_library(&state, move |lib| {
        lib.update_arrangement(band, id, &revision, &arrangement)
    })
    .await
}

/// `duplicate_arrangement(bandId, arrangementId, name)`: a copy with its pages (new IDs).
#[tauri::command]
pub async fn duplicate_arrangement(
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
    name: String,
) -> Result<Edited<ArrangementDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_arrangement_id(&arrangement_id)?;
    check_name(&name)?;
    with_library(&state, move |lib| {
        lib.duplicate_arrangement(band, id, &name)
    })
    .await
}

/// `arrangement_usage(bandId, arrangementId)`: what deleting it would affect or what blocks
/// it (read).
#[tauri::command]
pub async fn arrangement_usage(
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
) -> Result<Usage, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_arrangement_id(&arrangement_id)?;
    with_library(&state, move |lib| lib.arrangement_usage(band, id)).await
}

/// `delete_arrangement(bandId, arrangementId, revision)`: arrangement, pages and personal
/// content → trash; `in_use` for the default arrangement or one chosen by a set entry.
#[tauri::command]
pub async fn delete_arrangement(
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
    revision: String,
) -> Result<UndoEntry, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_arrangement_id(&arrangement_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| {
        lib.delete_arrangement(band, id, &revision)
    })
    .await
}

/// `undo_history(bandId, limit?)`: undo entries (trash included), newest first; `limit`
/// 1–100, default 20 (read).
#[tauri::command]
pub async fn undo_history(
    state: State<'_, AppState>,
    band_id: String,
    limit: Option<u32>,
) -> Result<Vec<UndoEntry>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let limit = limit.unwrap_or(DEFAULT_UNDO_HISTORY);
    let limit = usize::try_from(limit)
        .ok()
        .filter(|l| (1..=MAX_UNDO_STEPS).contains(l))
        .ok_or_else(|| invalid(format!("limit must be 1–{MAX_UNDO_STEPS}")))?;
    with_library(&state, move |lib| lib.undo_history(band, limit)).await
}

/// `undo_edit(bandId, entryId)`: undoes an edit, or restores a trash item (same entry list);
/// `undo_not_possible` if the records changed after it.
#[tauri::command]
pub async fn undo_edit(
    state: State<'_, AppState>,
    band_id: String,
    entry_id: i64,
) -> Result<UndoEntry, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.undo(band, entry_id)).await
}

/// `list_trash(bandId)`: deleted songs and arrangements, newest first (read).
#[tauri::command]
pub async fn list_trash(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<Vec<UndoEntry>, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.deleted_items(band)).await
}

/// `purge_trash_item(bandId, entryId)`: removes a trash item for good (the UI confirms);
/// other undo entries are refused (`invalid_argument`).
#[tauri::command]
pub async fn purge_trash_item(
    state: State<'_, AppState>,
    band_id: String,
    entry_id: i64,
) -> Result<(), CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.purge_deleted(band, entry_id)).await
}

// ---------------------------------------------------------------------------------------------
// Band settings (M3.2e, ADR-0018)

/// `band_settings(bandId)`: the band's settings (name, locale, key notation) with the revision
/// for [`set_band_key_notation`] (read).
#[tauri::command]
pub async fn band_settings(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<BandSettingsDetail, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.band_settings(band)).await
}

/// `set_band_key_notation(bandId, revision, keyNotation)`: the band setting `key_notation`
/// (`"english"` / `"german"`); an edit with an undo entry (none if unchanged); `stale_record`
/// if the band record changed since `revision` was loaded.
#[tauri::command]
pub async fn set_band_key_notation(
    state: State<'_, AppState>,
    band_id: String,
    revision: String,
    key_notation: KeyInputNotation,
) -> Result<Edited<BandSettingsDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| {
        lib.set_band_key_notation(band, &revision, key_notation.into())
    })
    .await
}

/// Technical bound of a voice name at the IPC boundary (UTF-8 bytes; the domain has no limit,
/// owner 2026-12-08). Far above any real name.
pub const MAX_VOICE_NAME_BYTES: usize = 1024;

/// A voice ID from the UI: at most [`MAX_TOKEN_CHARS`], then `cs-app`'s voice ID rule.
fn parse_voice(s: &str) -> Result<crate::edit::VoiceId, CommandError> {
    if chars(s) > MAX_TOKEN_CHARS {
        return Err(invalid("not a voice ID"));
    }
    parse_voice_id(s).map_err(|_| invalid("not a voice ID"))
}

/// `rename_voice(bandId, revision, voiceId, name)` (M3.3g): renames one voice of the band's
/// palette – the name only (colour, ID and order unchanged); an edit with an undo entry
/// (`update_band_settings`). `stale_record` if the band changed since `revision`, `not_found`
/// for a voice the palette does not have, `invalid_input` (field `name`, code `empty`) for a
/// blank name; a name over [`MAX_VOICE_NAME_BYTES`] → `invalid_argument` before anything is read.
#[tauri::command]
pub async fn rename_voice(
    state: State<'_, AppState>,
    band_id: String,
    revision: String,
    voice_id: String,
    name: String,
) -> Result<Edited<BandSettingsDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_revision(&revision)?;
    let voice = parse_voice(&voice_id)?;
    if name.len() > MAX_VOICE_NAME_BYTES {
        return Err(invalid(format!(
            "the voice name is too long ({} bytes, at most {MAX_VOICE_NAME_BYTES})",
            name.len()
        )));
    }
    with_library(&state, move |lib| {
        lib.rename_voice(band, &revision, &voice, &name)
    })
    .await
}

// ---------------------------------------------------------------------------------------------
// Bands (M3.3h): create a local band, rename it

/// Technical bound of a band name at the IPC boundary (the domain sets no maximum).
pub const MAX_BAND_NAME_BYTES: usize = 1024;

fn check_band_name(name: &str) -> Result<(), CommandError> {
    if name.len() > MAX_BAND_NAME_BYTES {
        return Err(invalid(format!(
            "the band name is too long ({} bytes, at most {MAX_BAND_NAME_BYTES})",
            name.len()
        )));
    }
    Ok(())
}

/// `create_band({ band: { name, locale, keyNotation? } })` (M3.3h): a new, empty local band
/// (new ID, the default voice palette). `invalid_input` (field `name`, code `empty`) for a blank
/// name; a name over [`MAX_BAND_NAME_BYTES`] → `invalid_argument`. Undo entry `create_band`
/// (undo removes the band while it is still empty, else `undo_not_possible`).
#[tauri::command]
pub async fn create_band(
    state: State<'_, AppState>,
    band: crate::bands::NewBand,
) -> Result<Edited<BandSettingsDetail>, CommandError> {
    check_band_name(&band.name)?;
    with_library(&state, move |lib| lib.create_band(&band)).await
}

/// `rename_band({ bandId, revision, name })` (M3.3h): the band name; undo entry
/// `update_band_settings`. `stale_record`, `invalid_input` (`name`/`empty`) as for voices.
#[tauri::command]
pub async fn rename_band(
    state: State<'_, AppState>,
    band_id: String,
    revision: String,
    name: String,
) -> Result<Edited<BandSettingsDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_revision(&revision)?;
    check_band_name(&name)?;
    with_library(&state, move |lib| lib.rename_band(band, &revision, &name)).await
}

// ---------------------------------------------------------------------------------------------
// Text / ChordPro import (M3.3d, ADR-0013)
//
// The file is chosen in a native dialog opened here and read here (≤ 1 MiB); its bytes and the
// proposal stay in `AppState` under a token. The webview gets the proposal and sends back the
// token with its page breaks (validated by `cs-app`), never a path, bytes or lines.

/// Extensions offered by the file dialog (plus "all files").
pub const TEXT_IMPORT_EXTENSIONS: [&str; 6] = ["txt", "cho", "chordpro", "chopro", "crd", "pro"];

/// A text import proposal as the webview sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextProposal {
    /// Sent back with the breaks; replaced by a new file or format.
    pub token: String,
    /// The file's name (no folder).
    pub file_name: String,
    #[serde(flatten)]
    pub proposal: ImportProposal,
}

impl From<&PendingTextImport> for TextProposal {
    fn from(p: &PendingTextImport) -> Self {
        Self {
            token: p.token.clone(),
            file_name: p.file_name.clone(),
            proposal: (*p.proposal).clone(),
        }
    }
}

/// Result of [`propose_text_import`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum TextProposalResult {
    /// The user closed the file dialog; nothing happened.
    Cancelled,
    Proposal(Box<TextProposal>),
}

/// A text import refusal: the reason code of `cs-app` (`too_large`, `binary`,
/// `invalid_encoding`, `empty`, `too_many_lines`, `too_many_pages`); malformed breaks are
/// `invalid_argument`.
fn text_error(e: &TextImportError) -> CommandError {
    match e.code() {
        "invalid_input" => invalid(e.to_string()),
        code => plain(code, e.to_string()),
    }
}

/// Reads at most [`MAX_IMPORT_BYTES`] (+1 to detect a larger file) of `path`.
fn read_text_file(path: &Path) -> Result<(Vec<u8>, String), CommandError> {
    use std::io::Read;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let file =
        std::fs::File::open(path).map_err(|e| failed(format!("cannot read the file: {e}")))?;
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut bytes = Vec::new();
    file.take(MAX_IMPORT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| failed(format!("cannot read the file: {e}")))?;
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(text_error(&TextImportError::TooLarge {
            size: usize::try_from(size).unwrap_or(usize::MAX).max(bytes.len()),
            max: MAX_IMPORT_BYTES,
        }));
    }
    Ok((bytes, name))
}

/// The open text import with `token`: none → `invalid_argument`, another one (a newer file or
/// format replaced it) → `stale_preview`.
fn pending_text(state: &AppState, token: &str) -> Result<PendingTextImport, CommandError> {
    if chars(token) > MAX_TOKEN_CHARS {
        return Err(invalid("not a text import token"));
    }
    let pending = state
        .pending_text()
        .ok_or_else(|| invalid("no text import is open; choose the file again"))?;
    if pending.token != token {
        return Err(stale(
            "this text import was replaced by another file or format; use the current one",
        ));
    }
    Ok(pending)
}

/// Page breaks from the UI: at most [`MAX_IMPORT_PAGES`]; their order and range are checked by
/// `cs-app`.
fn check_breaks(breaks: &[usize]) -> Result<(), CommandError> {
    if breaks.len() >= MAX_IMPORT_PAGES {
        return Err(invalid(format!(
            "too many page breaks ({}, at most {})",
            breaks.len(),
            MAX_IMPORT_PAGES - 1
        )));
    }
    Ok(())
}

/// `propose_text_import({ locale, format })`: opens the file dialog (title in `locale`), reads
/// the chosen file and proposes pages and breaks as `format` (`auto`, `text`, `chordpro`).
/// Writes nothing; the proposal replaces an older text import.
#[tauri::command]
pub async fn propose_text_import<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, AppState>,
    locale: UiLocale,
    format: TextFormat,
) -> Result<TextProposalResult, CommandError> {
    // Fail before the dialog if the library is not usable.
    require_library(&state)?;
    let Some(path) = pick_text_file(&window, locale).await? else {
        return Ok(TextProposalResult::Cancelled);
    };
    let (bytes, name, proposal) = tauri::async_runtime::spawn_blocking(move || {
        let (bytes, name) = read_text_file(&path)?;
        let proposal =
            text_import::propose(&bytes, Some(&name), format).map_err(|e| text_error(&e))?;
        Ok::<_, CommandError>((bytes, name, proposal))
    })
    .await
    .map_err(|e| failed(format!("worker failed: {e}")))??;
    let pending = state.remember_text(bytes, name, proposal);
    Ok(TextProposalResult::Proposal(Box::new((&pending).into())))
}

/// `repropose_text_import({ token, format })`: the same file read again as `format` (the
/// user's format override), without a dialog. Returns a new token; writes nothing.
#[tauri::command]
pub async fn repropose_text_import(
    state: State<'_, AppState>,
    token: String,
    format: TextFormat,
) -> Result<TextProposal, CommandError> {
    // Without a usable library the import cannot finish: say so now.
    require_library(&state)?;
    let pending = pending_text(&state, &token)?;
    let bytes = Arc::clone(&pending.bytes);
    let name = pending.file_name.clone();
    let proposal = tauri::async_runtime::spawn_blocking(move || {
        text_import::propose(&bytes, Some(&name), format).map_err(|e| text_error(&e))
    })
    .await
    .map_err(|e| failed(format!("worker failed: {e}")))??;
    let next = state.remember_text((*pending.bytes).clone(), pending.file_name, proposal);
    Ok((&next).into())
}

/// `repaginate_text_import({ token, breaks })`: the pages of the open text import for the
/// user's breaks, with fit reports (preview while moving breaks). Writes nothing.
#[tauri::command]
pub async fn repaginate_text_import(
    state: State<'_, AppState>,
    token: String,
    breaks: Vec<usize>,
) -> Result<Vec<ProposedPage>, CommandError> {
    // Without a usable library the import cannot finish: say so now.
    require_library(&state)?;
    check_breaks(&breaks)?;
    let pending = pending_text(&state, &token)?;
    tauri::async_runtime::spawn_blocking(move || {
        text_import::repaginate(&pending.proposal.lines, &breaks).map_err(|e| text_error(&e))
    })
    .await
    .map_err(|e| failed(format!("worker failed: {e}")))?
}

/// `import_text_pages({ bandId, arrangementId, expectedRevision, token, breaks, position? })`:
/// creates the pages of the open text import with the user's breaks (ADR-0013 amendment
/// M3.3d: pages that fit → library pages at `position`, the others → draft-only pages); one
/// undo entry (`import_text`). `stale_record` if the arrangement changed since
/// `expectedRevision` (`PageList.arrangementRevision`); nothing is written then.
#[tauri::command]
pub async fn import_text_pages(
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
    expected_revision: String,
    token: String,
    breaks: Vec<usize>,
    position: Option<u32>,
) -> Result<Edited<TextImported>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let arrangement = parse_arrangement_id(&arrangement_id)?;
    check_revision(&expected_revision)?;
    check_breaks(&breaks)?;
    if position.is_some_and(|p| p as usize > MAX_PAGE_ORDER) {
        return Err(invalid("the position is past any page list"));
    }
    require_library(&state)?;
    let pending = pending_text(&state, &token)?;
    let input = TextImportPages {
        lines: pending.proposal.lines.clone(),
        breaks,
    };
    let done = with_library(&state, move |lib| {
        lib.import_text_pages(
            band,
            arrangement,
            &expected_revision,
            &input,
            position.map(|p| p as usize),
        )
    })
    .await?;
    state.finish_text(&token);
    Ok(done)
}

/// The text import's file dialog (or, in debug builds, the debug pick file).
async fn pick_text_file<R: Runtime>(
    window: &WebviewWindow<R>,
    locale: UiLocale,
) -> Result<Option<PathBuf>, CommandError> {
    if let Some(picked) = debug_pick_file() {
        return Ok(picked);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let parent = window.clone();
    let (texts, all) = locale.text_dialog_filters();
    let title = locale.text_dialog_title();
    window
        .run_on_main_thread(move || {
            let dialog = rfd::AsyncFileDialog::new()
                .set_title(title)
                .set_parent(&parent)
                .add_filter(texts, &TEXT_IMPORT_EXTENSIONS)
                .add_filter(all, &["*"])
                .pick_file();
            std::thread::spawn(move || {
                let _ = tx.send(tauri::async_runtime::block_on(dialog));
            });
        })
        .map_err(|e| failed(format!("cannot open the file dialog: {e}")))?;
    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .map_err(|e| failed(format!("file dialog failed: {e}")))?;
    Ok(picked.map(|h| h.path().to_path_buf()))
}

// ---------------------------------------------------------------------------------------------
// Pages (M3.3c, ADR-0013)
//
// Page IDs and the page document use the types `cs-app` re-exports (`library::parse_page_id`,
// `pages::PageId`, `pages::PageDocument`); no domain crate is linked here directly.

/// A page ID from the UI: at most [`MAX_TOKEN_CHARS`], then a canonical UUID.
fn parse_page_id(s: &str) -> Result<PageId, CommandError> {
    if chars(s) > MAX_TOKEN_CHARS {
        return Err(invalid("not a page ID"));
    }
    // Same message for both checks (the library's wording adds a prefix).
    parse_page_uuid(s).map_err(|_| invalid("not a page ID"))
}

/// A `cs.page` document sent as JSON text: at most [`MAX_DOCUMENT_BYTES`] (checked before
/// parsing), then parsed into the typed document (unknown block or element types, wrong field
/// types → `invalid_argument`). Its content is not judged here: drafts keep anything typed
/// (`cs-app` reports validation and fit problems instead of refusing them).
fn parse_document(json: &str) -> Result<PageDocument, CommandError> {
    if json.len() > MAX_DOCUMENT_BYTES {
        return Err(invalid(format!(
            "the page document is too large ({} bytes, at most {MAX_DOCUMENT_BYTES})",
            json.len()
        )));
    }
    serde_json::from_str(json).map_err(|e| invalid(format!("not a cs.page document: {e}")))
}

fn check_optional_revision(revision: Option<&str>) -> Result<(), CommandError> {
    revision.map_or(Ok(()), check_revision)
}

/// `page_list(bandId, arrangementId)`: the pages of an arrangement in order, with revisions,
/// preview text, fit and draft state (read).
#[tauri::command]
pub async fn page_list(
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
) -> Result<PageList, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_arrangement_id(&arrangement_id)?;
    with_library(&state, move |lib| lib.page_list(band, id)).await
}

/// `create_page(bandId, arrangementId, position?)`: a new empty lyrics page (a library page
/// that always fits) at `position` (0-based; absent = at the end).
#[tauri::command]
pub async fn create_page(
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
    position: Option<u32>,
) -> Result<Edited<PageCreated>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_arrangement_id(&arrangement_id)?;
    let position = position
        .map(usize::try_from)
        .transpose()
        .map_err(|_| invalid("not a page position"))?;
    with_library(&state, move |lib| lib.create_page(band, id, position)).await
}

/// `create_canvas_page(bandId, arrangementId, position?)`: a new empty canvas page (M3.6c:
/// default 1500×1080, one empty canvas block; a library page that always fits) at `position`
/// (0-based; absent = at the end). Undo entry `create_page`, like a lyrics page.
#[tauri::command]
pub async fn create_canvas_page(
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
    position: Option<u32>,
) -> Result<Edited<PageCreated>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_arrangement_id(&arrangement_id)?;
    let position = position
        .map(usize::try_from)
        .transpose()
        .map_err(|_| invalid("not a page position"))?;
    with_library(&state, move |lib| {
        lib.create_page_with_layout(band, id, position, Layout::Canvas)
    })
    .await
}

/// `duplicate_page(bandId, pageId)`: a copy of the page's library version (not its draft)
/// right after it.
#[tauri::command]
pub async fn duplicate_page(
    state: State<'_, AppState>,
    band_id: String,
    page_id: String,
) -> Result<Edited<PageCreated>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let page = parse_page_id(&page_id)?;
    with_library(&state, move |lib| lib.duplicate_page(band, page)).await
}

/// `delete_page(bandId, pageId, revision)`: page → trash; `in_use` (with `usage.drafts`) while
/// it has a local draft, `stale_record` if it changed since `revision`.
#[tauri::command]
pub async fn delete_page(
    state: State<'_, AppState>,
    band_id: String,
    page_id: String,
    revision: String,
) -> Result<UndoEntry, CommandError> {
    let band = parse_band_id(&band_id)?;
    let page = parse_page_id(&page_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| lib.delete_page(band, page, &revision)).await
}

/// `reorder_pages(bandId, arrangementId, revision, order)`: the new page order (every page of
/// the arrangement exactly once, else `invalid_argument`); `stale_record` if the arrangement
/// changed since `revision`.
#[tauri::command]
pub async fn reorder_pages(
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
    revision: String,
    order: Vec<String>,
) -> Result<Edited<PageList>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_arrangement_id(&arrangement_id)?;
    check_revision(&revision)?;
    if order.len() > MAX_PAGE_ORDER {
        return Err(invalid(format!(
            "the page order lists more than {MAX_PAGE_ORDER} pages"
        )));
    }
    let order = order
        .iter()
        .map(|p| parse_page_id(p))
        .collect::<Result<Vec<_>, _>>()?;
    with_library(&state, move |lib| {
        lib.reorder_pages(band, id, &revision, order.as_slice())
    })
    .await
}

/// `page_detail(bandId, pageId)`: the library version, the local draft (if any) and a fit
/// report for each; also finds a page that only exists as a draft (read).
#[tauri::command]
pub async fn page_detail(
    state: State<'_, AppState>,
    band_id: String,
    page_id: String,
) -> Result<PageDetail, CommandError> {
    let band = parse_band_id(&band_id)?;
    let page = parse_page_id(&page_id)?;
    with_library(&state, move |lib| lib.page_detail(band, page)).await
}

/// `save_draft(bandId, pageId, baseRevision?, document)`: autosave. Stores the edited
/// `cs.page` document (JSON text, ≤ [`MAX_DOCUMENT_BYTES`]) as the device-local draft and
/// returns after it is durable, with the draft's fit report. Never refused for its content;
/// never in the outbox, undo log, export or a snapshot.
#[tauri::command]
pub async fn save_draft(
    state: State<'_, AppState>,
    band_id: String,
    page_id: String,
    base_revision: Option<String>,
    document: String,
) -> Result<DraftSaved, CommandError> {
    let band = parse_band_id(&band_id)?;
    let page = parse_page_id(&page_id)?;
    check_optional_revision(base_revision.as_deref())?;
    let document = parse_document(&document)?;
    with_library(&state, move |lib| {
        lib.save_draft(band, page, base_revision.as_deref(), &document)
    })
    .await
}

/// `finish_page(bandId, pageId, expectedRevision?)`: the fit gate. A fitting draft becomes the
/// library version (undo entry `update_page`, or `create_page` for a draft-only page);
/// `does_not_fit` with the fit report in `details.fitReport`, `stale_record` if the library
/// version is not `expectedRevision` – in both cases nothing changes and the draft stays.
#[tauri::command]
pub async fn finish_page(
    state: State<'_, AppState>,
    band_id: String,
    page_id: String,
    expected_revision: Option<String>,
) -> Result<Edited<PageDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let page = parse_page_id(&page_id)?;
    check_optional_revision(expected_revision.as_deref())?;
    with_library(&state, move |lib| {
        lib.finish_page(band, page, expected_revision.as_deref())
    })
    .await
}

/// `discard_draft(bandId, pageId)`: drops the local draft (the UI confirms; it cannot be
/// undone). Returns whether there was one.
#[tauri::command]
pub async fn discard_draft(
    state: State<'_, AppState>,
    band_id: String,
    page_id: String,
) -> Result<bool, CommandError> {
    let band = parse_band_id(&band_id)?;
    let page = parse_page_id(&page_id)?;
    with_library(&state, move |lib| lib.discard_draft(band, page)).await
}

/// `page_drafts(bandId)`: every local draft of the band (stale state, fit at the last save;
/// e.g. unsaved pages after a restart) (read).
#[tauri::command]
pub async fn page_drafts(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<Vec<DraftSummary>, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.page_drafts(band)).await
}

/// Native folder dialog, modal to `window`. Built on the main thread and awaited on a helper
/// thread – the pattern of tauri-plugin-dialog 2.9.0 (works with the GTK main loop on Linux).
async fn pick_folder<R: Runtime>(
    window: &WebviewWindow<R>,
    title: &'static str,
) -> Result<Option<PathBuf>, CommandError> {
    // Debug builds: a folder from the environment instead of the dialog (screenshots).
    if let Some(dir) = debug_pick_folder() {
        return Ok(Some(dir));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            let dialog = rfd::AsyncFileDialog::new()
                .set_title(title)
                .set_parent(&parent)
                .pick_folder();
            std::thread::spawn(move || {
                let _ = tx.send(tauri::async_runtime::block_on(dialog));
            });
        })
        .map_err(|e| failed(format!("cannot open the folder dialog: {e}")))?;
    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .map_err(|e| failed(format!("folder dialog failed: {e}")))?;
    Ok(picked.map(|h| h.path().to_path_buf()))
}

// ---------------------------------------------------------------------------------------------
// Sets and shows (M3.4b, ADR-0017 amendment M3.4a)
//
// Thin wrappers of `cs_app::sets`: IDs parsed with the `cs-app` parsers, texts bounded by the
// edit payload guard, orders and positions bounded here; validation, revisions, undo, the
// delete rule (slots removed with a set) and the show check are `cs-app`'s.

/// Most IDs in one `reorder_set_entries` / `reorder_show_sets` order, and the largest
/// accepted position (far above any real set or show).
pub const MAX_SET_ORDER: usize = 10_000;

/// Bounds of a set entry form: total text size, key/BPM overrides, the arrangement ID.
pub fn check_set_entry_input(input: &SetEntryInput) -> Result<(), CommandError> {
    check_payload(payload_bytes([
        input.arrangement_id.as_deref(),
        input.key_override.as_deref(),
        input.bpm_override.as_deref(),
        input.note.as_deref(),
    ]))?;
    let mut e = Vec::new();
    too_long(
        &mut e,
        "arrangementId",
        input.arrangement_id.as_deref(),
        MAX_TOKEN_CHARS,
    );
    too_long(
        &mut e,
        "keyOverride",
        input.key_override.as_deref(),
        MAX_SHORT_TEXT_CHARS,
    );
    too_long(
        &mut e,
        "bpmOverride",
        input.bpm_override.as_deref(),
        MAX_SHORT_TEXT_CHARS,
    );
    fields_result(e)
}

/// Bounds of a show form: total text size and the date text.
pub fn check_show_input(input: &ShowInput) -> Result<(), CommandError> {
    check_payload(payload_bytes([
        Some(input.name.as_str()),
        input.date.as_deref(),
        input.venue.as_deref(),
        input.notes.as_deref(),
    ]))?;
    let mut e = Vec::new();
    too_long(&mut e, "date", input.date.as_deref(), MAX_SHORT_TEXT_CHARS);
    fields_result(e)
}

fn set_position(position: Option<u32>) -> Result<Option<usize>, CommandError> {
    match position {
        None => Ok(None),
        Some(p) if p as usize <= MAX_SET_ORDER => Ok(Some(p as usize)),
        Some(_) => Err(invalid("the position is past any set or show")),
    }
}

fn check_order_len(order: &[String]) -> Result<(), CommandError> {
    if order.len() > MAX_SET_ORDER {
        return Err(invalid(format!(
            "the order lists more than {MAX_SET_ORDER} items"
        )));
    }
    Ok(())
}

/// `set_list(bandId)`: the band's sets with entry count, duration and show count (read).
#[tauri::command]
pub async fn set_list(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<Vec<SetRow>, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.set_list(band)).await
}

/// `set_detail(bandId, setId)`: a set with its entries, durations, fit marks and shows (read).
#[tauri::command]
pub async fn set_detail(
    state: State<'_, AppState>,
    band_id: String,
    set_id: String,
) -> Result<SetDetail, CommandError> {
    let band = parse_band_id(&band_id)?;
    let set = parse_set_id(&set_id)?;
    with_library(&state, move |lib| lib.set_detail(band, set)).await
}

/// `create_set(bandId, name)`: a new empty set (`invalid_input` `name`/`empty` when blank).
#[tauri::command]
pub async fn create_set(
    state: State<'_, AppState>,
    band_id: String,
    name: String,
) -> Result<Edited<SetDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_name(&name)?;
    with_library(&state, move |lib| lib.create_set(band, &name)).await
}

/// `rename_set(bandId, setId, revision, name)`; `stale_record` if the set changed since.
#[tauri::command]
pub async fn rename_set(
    state: State<'_, AppState>,
    band_id: String,
    set_id: String,
    revision: String,
    name: String,
) -> Result<Edited<SetDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let set = parse_set_id(&set_id)?;
    check_revision(&revision)?;
    check_name(&name)?;
    with_library(&state, move |lib| {
        lib.rename_set(band, set, &revision, &name)
    })
    .await
}

/// `duplicate_set(bandId, setId, name)`: a copy with the same entries (new entry IDs).
#[tauri::command]
pub async fn duplicate_set(
    state: State<'_, AppState>,
    band_id: String,
    set_id: String,
    name: String,
) -> Result<Edited<SetDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let set = parse_set_id(&set_id)?;
    check_name(&name)?;
    with_library(&state, move |lib| lib.duplicate_set(band, set, &name)).await
}

/// `set_usage(bandId, setId)`: the shows using the set, for the delete confirmation (read).
#[tauri::command]
pub async fn set_usage(
    state: State<'_, AppState>,
    band_id: String,
    set_id: String,
) -> Result<SetUsage, CommandError> {
    let band = parse_band_id(&band_id)?;
    let set = parse_set_id(&set_id)?;
    with_library(&state, move |lib| lib.set_usage(band, set)).await
}

/// `delete_set(bandId, setId, revision)`: set → trash; its slots leave every show in the same
/// undoable step.
#[tauri::command]
pub async fn delete_set(
    state: State<'_, AppState>,
    band_id: String,
    set_id: String,
    revision: String,
) -> Result<UndoEntry, CommandError> {
    let band = parse_band_id(&band_id)?;
    let set = parse_set_id(&set_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| lib.delete_set(band, set, &revision)).await
}

/// `add_set_entry(bandId, setId, revision, songId, entry, position?)`: a song in the set
/// (`position` 0-based, absent = end).
#[tauri::command]
pub async fn add_set_entry(
    state: State<'_, AppState>,
    band_id: String,
    set_id: String,
    revision: String,
    song_id: String,
    entry: SetEntryInput,
    position: Option<u32>,
) -> Result<Edited<SetDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let set = parse_set_id(&set_id)?;
    let song = parse_song_id(&song_id)?;
    check_revision(&revision)?;
    check_set_entry_input(&entry)?;
    let position = set_position(position)?;
    with_library(&state, move |lib| {
        lib.add_set_entry(band, set, &revision, song, &entry, position)
    })
    .await
}

/// `update_set_entry(bandId, setId, revision, entryId, entry)`: arrangement choice,
/// key/BPM overrides, note.
#[tauri::command]
pub async fn update_set_entry(
    state: State<'_, AppState>,
    band_id: String,
    set_id: String,
    revision: String,
    entry_id: String,
    entry: SetEntryInput,
) -> Result<Edited<SetDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let set = parse_set_id(&set_id)?;
    let id = parse_set_entry_id(&entry_id)?;
    check_revision(&revision)?;
    check_set_entry_input(&entry)?;
    with_library(&state, move |lib| {
        lib.update_set_entry(band, set, &revision, id, &entry)
    })
    .await
}

/// `remove_set_entry(bandId, setId, revision, entryId)`.
#[tauri::command]
pub async fn remove_set_entry(
    state: State<'_, AppState>,
    band_id: String,
    set_id: String,
    revision: String,
    entry_id: String,
) -> Result<Edited<SetDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let set = parse_set_id(&set_id)?;
    let id = parse_set_entry_id(&entry_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| {
        lib.remove_set_entry(band, set, &revision, id)
    })
    .await
}

/// `reorder_set_entries(bandId, setId, revision, order)`: every entry ID exactly once.
#[tauri::command]
pub async fn reorder_set_entries(
    state: State<'_, AppState>,
    band_id: String,
    set_id: String,
    revision: String,
    order: Vec<String>,
) -> Result<Edited<SetDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let set = parse_set_id(&set_id)?;
    check_revision(&revision)?;
    check_order_len(&order)?;
    let order = order
        .iter()
        .map(|s| parse_set_entry_id(s))
        .collect::<Result<Vec<_>, _>>()?;
    with_library(&state, move |lib| {
        lib.reorder_set_entries(band, set, &revision, &order)
    })
    .await
}

/// `show_list(bandId)`: shows by date (undated last), with set count and duration (read).
#[tauri::command]
pub async fn show_list(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<Vec<ShowRow>, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.show_list(band)).await
}

/// `show_detail(bandId, showId)`: metadata and set slots with durations and fit marks (read).
#[tauri::command]
pub async fn show_detail(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
) -> Result<ShowDetail, CommandError> {
    let band = parse_band_id(&band_id)?;
    let show = parse_show_id(&show_id)?;
    with_library(&state, move |lib| lib.show_detail(band, show)).await
}

/// `create_show(bandId, show)`: `{ name, date?, venue?, notes? }`.
#[tauri::command]
pub async fn create_show(
    state: State<'_, AppState>,
    band_id: String,
    show: ShowInput,
) -> Result<Edited<ShowDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_show_input(&show)?;
    with_library(&state, move |lib| lib.create_show(band, &show)).await
}

/// `update_show(bandId, showId, revision, show)`: name, date, venue, notes.
#[tauri::command]
pub async fn update_show(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
    revision: String,
    show: ShowInput,
) -> Result<Edited<ShowDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_show_id(&show_id)?;
    check_revision(&revision)?;
    check_show_input(&show)?;
    with_library(&state, move |lib| {
        lib.update_show(band, id, &revision, &show)
    })
    .await
}

/// `duplicate_show(bandId, showId, name)`: a copy with the same (shared) sets in new slots.
#[tauri::command]
pub async fn duplicate_show(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
    name: String,
) -> Result<Edited<ShowDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_show_id(&show_id)?;
    check_name(&name)?;
    with_library(&state, move |lib| lib.duplicate_show(band, id, &name)).await
}

/// `delete_show(bandId, showId, revision)`: show → trash.
#[tauri::command]
pub async fn delete_show(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
    revision: String,
) -> Result<UndoEntry, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_show_id(&show_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| lib.delete_show(band, id, &revision)).await
}

/// `add_show_set(bandId, showId, revision, setId, label?, position?)`: a set slot.
#[tauri::command]
pub async fn add_show_set(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
    revision: String,
    set_id: String,
    label: Option<String>,
    position: Option<u32>,
) -> Result<Edited<ShowDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_show_id(&show_id)?;
    let set = parse_set_id(&set_id)?;
    check_revision(&revision)?;
    check_payload(label.as_deref().map_or(0, str::len))?;
    let position = set_position(position)?;
    with_library(&state, move |lib| {
        lib.add_show_set(band, id, &revision, set, label.as_deref(), position)
    })
    .await
}

/// `update_show_set(bandId, showId, revision, slotId, label?)`: the slot's label (blank =
/// none: the stage shows the set name).
#[tauri::command]
pub async fn update_show_set(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
    revision: String,
    slot_id: String,
    label: Option<String>,
) -> Result<Edited<ShowDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_show_id(&show_id)?;
    let slot = parse_show_slot_id(&slot_id)?;
    check_revision(&revision)?;
    check_payload(label.as_deref().map_or(0, str::len))?;
    with_library(&state, move |lib| {
        lib.update_show_set(band, id, &revision, slot, label.as_deref())
    })
    .await
}

/// `remove_show_set(bandId, showId, revision, slotId)`: the slot leaves the show (the set
/// stays in the library).
#[tauri::command]
pub async fn remove_show_set(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
    revision: String,
    slot_id: String,
) -> Result<Edited<ShowDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_show_id(&show_id)?;
    let slot = parse_show_slot_id(&slot_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| {
        lib.remove_show_set(band, id, &revision, slot)
    })
    .await
}

/// `reorder_show_sets(bandId, showId, revision, order)`: every slot ID exactly once.
#[tauri::command]
pub async fn reorder_show_sets(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
    revision: String,
    order: Vec<String>,
) -> Result<Edited<ShowDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_show_id(&show_id)?;
    check_revision(&revision)?;
    check_order_len(&order)?;
    let order = order
        .iter()
        .map(|s| parse_show_slot_id(s))
        .collect::<Result<Vec<_>, _>>()?;
    with_library(&state, move |lib| {
        lib.reorder_show_sets(band, id, &revision, &order)
    })
    .await
}

/// `check_show(bandId, showId)`: whether the stage could load the show (the real snapshot
/// build): blocking unfit pages or error, plus warnings (read).
#[tauri::command]
pub async fn check_show(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
) -> Result<ShowCheck, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_show_id(&show_id)?;
    with_library(&state, move |lib| lib.check_show(band, id)).await
}

// ---------------------------------------------------------------------------------------------
// PDFs (M3.5b, ADR-0007, ADR-0013)
//
// Thin wrappers of `cs_app::pdfs`. A PDF reaches the library only through the native file
// dialog on the Rust side (`add_pdf`; no path from the webview); everything else names a PDF
// by its asset hash, always within one band. `asset_bytes` hands a band's stored, verified PDF
// to the renderer (previews) as raw bytes.

/// Most entries in a replacement mapping (a PDF has at most 100 000 pages, `cs-app`).
pub const MAX_PDF_MAPPING: usize = 100_000;

/// Result of [`add_pdf`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum PdfAddResult {
    /// The user closed the file dialog; nothing happened.
    Cancelled,
    /// The PDF is in the band's assets (`value`), with its undo entry (`null` if the band
    /// already had it).
    Added(Box<Edited<PdfAdded>>),
}

impl UiLocale {
    /// Title of the PDF file dialog (M3.5b).
    #[must_use]
    pub fn pdf_dialog_title(self) -> &'static str {
        match self {
            Self::En => "Choose a PDF file",
            Self::De => "PDF-Datei wählen",
            Self::Fr => "Choisir un fichier PDF",
            Self::It => "Scegli un file PDF",
            Self::Es => "Elegir un archivo PDF",
        }
    }

    /// Filter names of the PDF file dialog: PDF files, all files.
    #[must_use]
    pub fn pdf_dialog_filters(self) -> (&'static str, &'static str) {
        match self {
            Self::En => ("PDF files", "All files"),
            Self::De => ("PDF-Dateien", "Alle Dateien"),
            Self::Fr => ("Fichiers PDF", "Tous les fichiers"),
            Self::It => ("File PDF", "Tutti i file"),
            Self::Es => ("Archivos PDF", "Todos los archivos"),
        }
    }
}

/// An asset hash from the UI: at most [`MAX_TOKEN_CHARS`], then 64 hex digits.
fn parse_hash(s: &str) -> Result<(), CommandError> {
    if chars(s) > MAX_TOKEN_CHARS {
        return Err(invalid("not an asset hash"));
    }
    parse_asset_hash(s)
        .map(|_| ())
        .map_err(|_| invalid("not an asset hash"))
}

fn check_pdf_pages_input(input: &PdfPagesInput) -> Result<(), CommandError> {
    parse_hash(&input.asset)
}

fn check_replacement(request: &PdfReplacement) -> Result<(), CommandError> {
    parse_hash(&request.old_asset)?;
    parse_hash(&request.new_asset)?;
    if let Some(a) = &request.arrangement_id {
        parse_arrangement_id(a)?;
    }
    if request.mapping.len() > MAX_PDF_MAPPING {
        return Err(invalid(format!(
            "the mapping lists more than {MAX_PDF_MAPPING} pages"
        )));
    }
    Ok(())
}

/// What [`add_pdf`] does with the chosen file (public for tests, which cannot drive the
/// dialog): checks and adds the PDF at `path` to the band's assets (`cs-app`
/// `add_pdf_file`, refusals keep their `pdf_*` code). Blocking.
pub fn add_pdf_path(
    state: &AppState,
    band_id: &str,
    path: &Path,
) -> Result<Edited<PdfAdded>, CommandError> {
    let band = parse_band_id(band_id)?;
    let library = require_library(state)?;
    library.add_pdf_file(band, path).map_err(path_free)
}

/// `add_pdf({ bandId, locale })`: opens the PDF file dialog (texts in `locale`), checks the
/// chosen file and adds it to the band's assets (undo entry `add_pdf`; a PDF the band already
/// has is not added again). Refusals: `pdf_empty`, `pdf_too_large`, `not_a_pdf`,
/// `pdf_encrypted`, `pdf_malformed`, `pdf_unsupported`; `busy` while an import runs.
#[tauri::command]
pub async fn add_pdf<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, AppState>,
    band_id: String,
    locale: UiLocale,
) -> Result<PdfAddResult, CommandError> {
    let band = parse_band_id(&band_id)?;
    let library = require_library(&state)?;
    let Some(path) = pick_pdf_file(&window, locale).await? else {
        return Ok(PdfAddResult::Cancelled);
    };
    let added = tauri::async_runtime::spawn_blocking(move || {
        library.add_pdf_file(band, &path).map_err(path_free)
    })
    .await
    .map_err(|e| failed(format!("worker failed: {e}")))??;
    Ok(PdfAddResult::Added(Box::new(added)))
}

/// `add_pdf_pages({ bandId, arrangementId, expectedRevision, input, position? })`: one library
/// page per PDF page of `input` (`{ asset, firstPage?, lastPage?, fit? }`) at `position`
/// (0-based, absent = end); one undo entry (`add_pdf_pages`). `expectedRevision` =
/// `PageList.arrangementRevision`.
#[tauri::command]
pub async fn add_pdf_pages(
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
    expected_revision: String,
    input: PdfPagesInput,
    position: Option<u32>,
) -> Result<Edited<PdfPagesAdded>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let arrangement = parse_arrangement_id(&arrangement_id)?;
    check_revision(&expected_revision)?;
    check_pdf_pages_input(&input)?;
    if position.is_some_and(|p| p as usize > MAX_PAGE_ORDER) {
        return Err(invalid("the position is past any page list"));
    }
    with_library(&state, move |lib| {
        lib.add_pdf_pages(
            band,
            arrangement,
            &expected_revision,
            &input,
            position.map(|p| p as usize),
        )
    })
    .await
}

/// `preview_pdf_replacement({ bandId, request })`: which band pages (and members' personal
/// content, listed only) show which PDF pages before and after replacing `request.oldAsset`
/// by `request.newAsset` with `request.mapping`. Writes nothing.
#[tauri::command]
pub async fn preview_pdf_replacement(
    state: State<'_, AppState>,
    band_id: String,
    request: PdfReplacement,
) -> Result<ReplacementPreview, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_replacement(&request)?;
    with_library(&state, move |lib| {
        lib.preview_pdf_replacement(band, &request)
    })
    .await
}

/// `replace_pdf({ bandId, request, expectedRevision })`: applies the previewed replacement to
/// the band pages (undo entry `replace_pdf`); `stale_record` if the preview changed, `in_use`
/// (with the drafts) while a page that would change has a local draft. Personal content is
/// not changed (each member decides for their own, ADR-0007 amendment 2026-12-09).
#[tauri::command]
pub async fn replace_pdf(
    state: State<'_, AppState>,
    band_id: String,
    request: PdfReplacement,
    expected_revision: String,
) -> Result<Edited<ReplacementPreview>, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_replacement(&request)?;
    check_revision(&expected_revision)?;
    with_library(&state, move |lib| {
        lib.replace_pdf(band, &request, &expected_revision)
    })
    .await
}

/// `asset_list({ bandId })`: every asset of the band with its uses and file state (read).
#[tauri::command]
pub async fn asset_list(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<Vec<AssetUse>, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.asset_list(band)).await
}

/// `unreferenced_assets({ bandId })`: assets nothing uses and asset files without a record
/// (read; nothing is ever deleted).
#[tauri::command]
pub async fn unreferenced_assets(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<UnreferencedAssets, CommandError> {
    let band = parse_band_id(&band_id)?;
    let library = require_library(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        library.unreferenced_assets(band).map_err(path_free)
    })
    .await
    .map_err(|e| failed(format!("worker failed: {e}")))?
}

// ---------------------------------------------------------------------------------------------
// Personal content on a new PDF (M3.5b part 2, ADR-0007 amendment 2026-12-09): one member's
// item at a time, never all at once (each member decides for their own content).

fn check_personal_move(request: &PersonalPdfMove) -> Result<(), CommandError> {
    if chars(&request.personal_content_id) > MAX_TOKEN_CHARS {
        return Err(invalid("not a personal content ID"));
    }
    parse_hash(&request.old_asset)?;
    parse_hash(&request.new_asset)?;
    if request.mapping.len() > MAX_PDF_MAPPING {
        return Err(invalid(format!(
            "the mapping lists more than {MAX_PDF_MAPPING} pages"
        )));
    }
    Ok(())
}

/// `preview_personal_pdf_move({ bandId, request })`: what moving one member's personal content
/// item from `request.oldAsset` to `request.newAsset` would do (`{ personalContentId,
/// oldAsset, newAsset, mapping? }`). Writes nothing.
#[tauri::command]
pub async fn preview_personal_pdf_move(
    state: State<'_, AppState>,
    band_id: String,
    request: PersonalPdfMove,
) -> Result<PersonalMovePreview, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_personal_move(&request)?;
    with_library(&state, move |lib| {
        lib.preview_personal_pdf_move(band, &request)
    })
    .await
}

/// `move_personal_pdf({ bandId, request, expectedRevision })`: applies a previewed move to that
/// one item (undo entry `move_personal_pdf`); `stale_record` if the preview changed.
#[tauri::command]
pub async fn move_personal_pdf(
    state: State<'_, AppState>,
    band_id: String,
    request: PersonalPdfMove,
    expected_revision: String,
) -> Result<Edited<PersonalMovePreview>, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_personal_move(&request)?;
    check_revision(&expected_revision)?;
    with_library(&state, move |lib| {
        lib.move_personal_pdf(band, &request, &expected_revision)
    })
    .await
}

/// `personal_on_replaced_pdfs({ bandId })`: members' personal content still showing a PDF the
/// band pages of its arrangement no longer show, with the likely new versions (read).
#[tauri::command]
pub async fn personal_on_replaced_pdfs(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<Vec<PersonalOnReplacedPdf>, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.personal_on_replaced_pdfs(band)).await
}

/// Most `asset_bytes` reads at the same time (each holds up to 50 MiB; security review L3).
pub const MAX_ASSET_READS: usize = 3;

/// A bounded number of concurrent reads; a slot is given back when its guard drops.
pub struct ReadSlots {
    used: std::sync::atomic::AtomicUsize,
    max: usize,
}

/// A taken [`ReadSlots`] slot.
pub struct ReadSlot<'a>(&'a ReadSlots);

impl ReadSlots {
    #[must_use]
    pub const fn new(max: usize) -> Self {
        Self {
            used: std::sync::atomic::AtomicUsize::new(0),
            max,
        }
    }

    /// A free slot, or `None` when all are taken.
    pub fn try_take(&self) -> Option<ReadSlot<'_>> {
        use std::sync::atomic::Ordering;
        self.used
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < self.max).then_some(n + 1)
            })
            .ok()
            .map(|_| ReadSlot(self))
    }
}

impl Drop for ReadSlot<'_> {
    fn drop(&mut self) {
        self.0
            .used
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

static ASSET_READS: ReadSlots = ReadSlots::new(MAX_ASSET_READS);

/// The bytes of asset `hash` of `band` (public for tests): only an asset the band has a
/// record of, read once from its stored file through a bound of the recorded size (at most
/// 50 MiB) and returned only if size and SHA-256 match. `not_found` for an unknown asset (or
/// another band's), `failed` for a missing or damaged file. Messages name no path. Blocking.
pub fn read_asset_bytes(
    library: &Library,
    band_id: &str,
    hash: &str,
) -> Result<Vec<u8>, CommandError> {
    let band = parse_band_id(band_id)?;
    parse_hash(hash)?;
    let hash = parse_asset_hash(hash).map_err(|_| invalid("not an asset hash"))?;
    // Single record of this band (security review I5).
    let asset = library
        .asset(band, &hash)
        .map_err(path_free)?
        .ok_or_else(|| plain("not_found", "the band has no such asset"))?;
    let expected = asset.size_bytes;
    let dir = assets::band_dir(library.data_dir(), band);
    let file = std::fs::File::open(assets::path_for(&dir, &hash))
        .map_err(|_| failed("the stored file of this asset is missing or cannot be read"))?;
    let capacity = usize::try_from(expected.min(assets::MAX_ASSET_BYTES)).unwrap_or(0);
    let mut bytes = Vec::with_capacity(capacity);
    let mut problem = None;
    assets::stream_verified(file, &hash, expected, |chunk| match chunk {
        Ok(c) => {
            bytes.extend_from_slice(&c);
            true
        }
        Err(_) => {
            problem = Some(());
            false
        }
    });
    if problem.is_some() || bytes.len() as u64 != expected {
        return Err(failed(
            "the stored file of this asset is damaged (size or content differs)",
        ));
    }
    Ok(bytes)
}

/// `asset_bytes({ bandId, hash })`: the verified bytes of one of the band's assets as a raw
/// IPC response (the renderer's PDF previews and the canvas editor's image previews, M3.6c;
/// at most 50 MiB, the asset limit). At most
/// [`MAX_ASSET_READS`] at a time, else `busy` (the renderer retries).
#[tauri::command]
pub async fn asset_bytes(
    state: State<'_, AppState>,
    band_id: String,
    hash: String,
) -> Result<tauri::ipc::Response, CommandError> {
    let library = require_library(&state)?;
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let _slot = ASSET_READS
            .try_take()
            .ok_or_else(|| plain("busy", "other files are being read; try again"))?;
        read_asset_bytes(&library, &band_id, &hash)
    })
    .await
    .map_err(|e| failed(format!("worker failed: {e}")))??;
    Ok(tauri::ipc::Response::new(bytes))
}

/// The error of a PDF command without file system paths (security review I4): `cs-app` names
/// the chosen file or the asset folder in some messages; the webview gets a fixed text for
/// those codes instead. `pdf_*` / `image_*` refusals and the other codes carry no path.
fn path_free(e: LibraryError) -> CommandError {
    let e = CommandError::from(e);
    let message = match e.code {
        "not_found" if e.message.contains("does not exist") => "the chosen file does not exist",
        "failed" => "the file or the band's asset folder cannot be read",
        "invalid_argument" if e.message.contains("is not a file") => {
            "the chosen item is not a file"
        }
        _ => return e,
    };
    CommandError {
        message: message.to_owned(),
        ..e
    }
}

/// The PDF file dialog (or, in debug builds, the debug pick file).
async fn pick_pdf_file<R: Runtime>(
    window: &WebviewWindow<R>,
    locale: UiLocale,
) -> Result<Option<PathBuf>, CommandError> {
    let (pdfs, all) = locale.pdf_dialog_filters();
    pick_one_file(
        window,
        locale.pdf_dialog_title(),
        pdfs,
        &["pdf", "PDF"],
        all,
    )
    .await
}

/// The image file dialog (M3.6c; or, in debug builds, the debug pick file).
async fn pick_image_file<R: Runtime>(
    window: &WebviewWindow<R>,
    locale: UiLocale,
) -> Result<Option<PathBuf>, CommandError> {
    let (images, all) = locale.image_dialog_filters();
    pick_one_file(
        window,
        locale.image_dialog_title(),
        images,
        &IMAGE_EXTENSIONS,
        all,
    )
    .await
}

/// One file from the native file dialog (modal to `window`; a filter for `extensions` and one
/// for all files), or the debug pick file in debug builds. `None` = cancelled.
async fn pick_one_file<R: Runtime>(
    window: &WebviewWindow<R>,
    title: &'static str,
    filter: &'static str,
    extensions: &'static [&'static str],
    all: &'static str,
) -> Result<Option<PathBuf>, CommandError> {
    if let Some(picked) = debug_pick_file() {
        return Ok(picked);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            let dialog = rfd::AsyncFileDialog::new()
                .set_title(title)
                .set_parent(&parent)
                .add_filter(filter, extensions)
                .add_filter(all, &["*"])
                .pick_file();
            std::thread::spawn(move || {
                let _ = tx.send(tauri::async_runtime::block_on(dialog));
            });
        })
        .map_err(|e| failed(format!("cannot open the file dialog: {e}")))?;
    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .map_err(|e| failed(format!("file dialog failed: {e}")))?;
    Ok(picked.map(|h| h.path().to_path_buf()))
}

// ---------------------------------------------------------------------------------------------
// Images on canvas pages (M3.6c, ADR-0013 M3.6a amendment)
//
// A thin wrapper of `cs_app::images`: the image reaches the library only through the native
// file dialog on the Rust side (no path or bytes from the webview); the editor then places it
// by its hash and pixel size. Previews read the bytes through `asset_bytes`.

/// Extensions of the image dialog's filter (PNG and JPEG, the only accepted types).
pub const IMAGE_EXTENSIONS: [&str; 6] = ["png", "PNG", "jpg", "JPG", "jpeg", "JPEG"];

/// Result of [`add_image`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ImageAddResult {
    /// The user closed the file dialog; nothing happened.
    Cancelled,
    /// The image is in the band's assets (`value`, with its pixel size), with its undo entry
    /// (`null` if the band already had it).
    Added(Box<Edited<ImageAdded>>),
}

impl UiLocale {
    /// Title of the image file dialog (M3.6c).
    #[must_use]
    pub fn image_dialog_title(self) -> &'static str {
        match self {
            Self::En => "Choose an image (PNG or JPEG)",
            Self::De => "Bild wählen (PNG oder JPEG)",
            Self::Fr => "Choisir une image (PNG ou JPEG)",
            Self::It => "Scegli un'immagine (PNG o JPEG)",
            Self::Es => "Elegir una imagen (PNG o JPEG)",
        }
    }

    /// Filter names of the image file dialog: images, all files.
    #[must_use]
    pub fn image_dialog_filters(self) -> (&'static str, &'static str) {
        match self {
            Self::En => ("Images (PNG, JPEG)", "All files"),
            Self::De => ("Bilder (PNG, JPEG)", "Alle Dateien"),
            Self::Fr => ("Images (PNG, JPEG)", "Tous les fichiers"),
            Self::It => ("Immagini (PNG, JPEG)", "Tutti i file"),
            Self::Es => ("Imágenes (PNG, JPEG)", "Todos los archivos"),
        }
    }
}

/// What [`add_image`] does with the chosen file (public for tests, which cannot drive the
/// dialog): checks and adds the image at `path` to the band's assets (`cs-app`
/// `add_image_file`; refusals keep their `image_*` / `not_an_image` code, messages name no
/// path). Blocking.
pub fn add_image_path(
    state: &AppState,
    band_id: &str,
    path: &Path,
) -> Result<Edited<ImageAdded>, CommandError> {
    let band = parse_band_id(band_id)?;
    let library = require_library(state)?;
    library.add_image_file(band, path).map_err(path_free)
}

/// `add_image({ bandId, locale })`: opens the image file dialog (texts in `locale`), checks the
/// chosen file (PNG or JPEG, ≤ 20 MiB, ≤ 16 384 px per side, ≤ 50 megapixels) and adds it to
/// the band's assets (undo entry `add_image`; an image the band already has is not added
/// again). Refusals: `image_empty`, `image_too_large`, `not_an_image`, `image_unsupported`,
/// `image_malformed`, `image_dimensions_too_large`; `busy` while an import runs.
#[tauri::command]
pub async fn add_image<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, AppState>,
    band_id: String,
    locale: UiLocale,
) -> Result<ImageAddResult, CommandError> {
    let band = parse_band_id(&band_id)?;
    let library = require_library(&state)?;
    let Some(path) = pick_image_file(&window, locale).await? else {
        return Ok(ImageAddResult::Cancelled);
    };
    let added = tauri::async_runtime::spawn_blocking(move || {
        library.add_image_file(band, &path).map_err(path_free)
    })
    .await
    .map_err(|e| failed(format!("worker failed: {e}")))??;
    Ok(ImageAddResult::Added(Box::new(added)))
}

// ---------------------------------------------------------------------------------------------
// ChordPro export (M3.7b, ADR-0013 M3.7a amendment)
//
// A thin wrapper of `cs_app::chordpro_export`: the target file is chosen in the native save
// dialog on the Rust side (no path from the webview), the library pages of one arrangement are
// written there atomically. The webview gets the chosen file's name (never its folder) and the
// export warnings. Nothing in the library changes, so there is no undo entry.

/// Extension of the export's save dialog filter.
pub const CHORDPRO_EXTENSIONS: [&str; 1] = ["cho"];

/// A successful export: the name of the written file (no folder) and what the file does not
/// carry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChordProExported {
    pub file_name: String,
    pub warnings: Vec<ExportWarning>,
}

/// Result of [`export_chordpro`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ChordProExportResult {
    /// The user closed the save dialog; nothing was written.
    Cancelled,
    /// The file was written.
    Exported(ChordProExported),
}

impl UiLocale {
    /// Title of the ChordPro export's save dialog (M3.7b).
    #[must_use]
    pub fn export_dialog_title(self) -> &'static str {
        match self {
            Self::En => "Export as ChordPro",
            Self::De => "Als ChordPro exportieren",
            Self::Fr => "Exporter en ChordPro",
            Self::It => "Esporta come ChordPro",
            Self::Es => "Exportar como ChordPro",
        }
    }

    /// Filter name of the ChordPro export's save dialog.
    #[must_use]
    pub fn export_dialog_filter(self) -> &'static str {
        match self {
            Self::En => "ChordPro files (*.cho)",
            Self::De => "ChordPro-Dateien (*.cho)",
            Self::Fr => "Fichiers ChordPro (*.cho)",
            Self::It => "File ChordPro (*.cho)",
            Self::Es => "Archivos ChordPro (*.cho)",
        }
    }
}

/// Whether `path` would be written inside `data_dir` (the library, its assets): refused, so a
/// save dialog can never replace the library DB or a stored asset. Compares canonical folders;
/// a folder that cannot be resolved is left to the write (which then fails).
fn inside_data_dir(data_dir: &Path, path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    match (
        std::fs::canonicalize(data_dir),
        std::fs::canonicalize(parent),
    ) {
        (Ok(data), Ok(parent)) => parent.starts_with(data),
        _ => false,
    }
}

/// The export's error without the chosen path: `cs-app` names the target file in its
/// `failed` message ("cannot write <path>: <io error>"); the webview gets the I/O reason only.
fn export_error(e: LibraryError, path: &Path) -> CommandError {
    let mut e = CommandError::from(e);
    let shown = path.display().to_string();
    let prefix = format!("cannot write {shown}: ");
    if let Some(reason) = e.message.strip_prefix(&prefix) {
        e.message = format!("the chosen file cannot be written: {reason}");
    }
    if !shown.is_empty() && e.message.contains(&shown) {
        e.message = "the chosen file cannot be written".to_owned();
    }
    e
}

/// What [`export_chordpro`] does with the chosen path (public for tests, which cannot drive the
/// dialog): writes the ChordPro export of the arrangement's library pages to `path`
/// (`cs-app` `export_chordpro_to_file`, temp file + rename; an existing file is replaced only
/// when the new one is complete). A target inside the app's data dir is refused
/// (`target_in_library`). Messages name no path. Blocking.
pub fn export_chordpro_path(
    state: &AppState,
    band_id: &str,
    arrangement_id: &str,
    path: &Path,
) -> Result<ChordProExported, CommandError> {
    parse_band_id(band_id)?;
    parse_arrangement_id(arrangement_id)?;
    let library = require_library(state)?;
    export_to(&library, state.data_dir(), band_id, arrangement_id, path)
}

fn export_to(
    library: &Library,
    data_dir: &Path,
    band_id: &str,
    arrangement_id: &str,
    path: &Path,
) -> Result<ChordProExported, CommandError> {
    let band = parse_band_id(band_id)?;
    let arrangement = parse_arrangement_id(arrangement_id)?;
    if inside_data_dir(data_dir, path) {
        return Err(plain(
            "target_in_library",
            "the chosen folder belongs to the app's library; choose another folder",
        ));
    }
    let export = library
        .export_chordpro_to_file(band, arrangement, path)
        .map_err(|e| export_error(e, path))?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(ChordProExported {
        file_name,
        warnings: export.warnings,
    })
}

/// `export_chordpro({ bandId, arrangementId, locale })`: the arrangement's library pages as a
/// ChordPro file. Checks the arrangement first (`not_found`, `unknown_band` before any dialog),
/// opens the save dialog (texts in `locale`, filter `*.cho`, suggested name
/// `"<title> - <arrangement>.cho"`), then writes the file. Cancelled → `{ status: "cancelled" }`;
/// else `{ status: "exported", fileName, warnings }`. Changes nothing in the library.
#[tauri::command]
pub async fn export_chordpro<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, AppState>,
    band_id: String,
    arrangement_id: String,
    locale: UiLocale,
) -> Result<ChordProExportResult, CommandError> {
    let band = parse_band_id(&band_id)?;
    let arrangement = parse_arrangement_id(&arrangement_id)?;
    let library = require_library(&state)?;
    let lib = Arc::clone(&library);
    let suggestion = tauri::async_runtime::spawn_blocking(move || {
        lib.export_chordpro(band, arrangement)
            .map(|e| e.file_name_suggestion)
    })
    .await
    .map_err(|e| failed(format!("worker failed: {e}")))??;
    let Some(path) = pick_save_file(&window, locale, suggestion).await? else {
        return Ok(ChordProExportResult::Cancelled);
    };
    let data_dir = state.data_dir().to_path_buf();
    let exported = tauri::async_runtime::spawn_blocking(move || {
        export_to(&library, &data_dir, &band_id, &arrangement_id, &path)
    })
    .await
    .map_err(|e| failed(format!("worker failed: {e}")))??;
    Ok(ChordProExportResult::Exported(exported))
}

/// The export's save dialog (modal to `window`, `*.cho` filter, `file_name` suggested), or the
/// debug save file in debug builds. `None` = cancelled.
async fn pick_save_file<R: Runtime>(
    window: &WebviewWindow<R>,
    locale: UiLocale,
    file_name: String,
) -> Result<Option<PathBuf>, CommandError> {
    if let Some(picked) = debug_save_file() {
        return Ok(picked);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            let dialog = rfd::AsyncFileDialog::new()
                .set_title(locale.export_dialog_title())
                .set_parent(&parent)
                .add_filter(locale.export_dialog_filter(), &CHORDPRO_EXTENSIONS)
                .set_file_name(file_name)
                .save_file();
            std::thread::spawn(move || {
                let _ = tx.send(tauri::async_runtime::block_on(dialog));
            });
        })
        .map_err(|e| failed(format!("cannot open the save dialog: {e}")))?;
    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten())
        .await
        .map_err(|e| failed(format!("save dialog failed: {e}")))?;
    Ok(picked.map(|h| h.path().to_path_buf()))
}

// ---------------------------------------------------------------------------------------------
// Teleprompter (M3.7c, ADR-0014 M3.7c amendment)
//
// Thin wrappers of `cs_app::teleprompter`: the engine runs in cs-app, the webview recognizes
// the pedal gestures and renders the returned `view` with the snapshot. Band-scoped; device-local
// only – nothing here writes band data or talks to a stage.

impl UiLocale {
    /// Title of the teleprompter window (M3.7c).
    #[must_use]
    pub fn teleprompter_title(self) -> &'static str {
        match self {
            Self::En => "Centerstage – Teleprompter",
            Self::De => "Centerstage – Teleprompter",
            Self::Fr => "Centerstage – Téléprompteur",
            Self::It => "Centerstage – Gobbo elettronico",
            Self::Es => "Centerstage – Teleprompter",
        }
    }
}

/// A snapshot ID is a SHA-256 in lowercase hex (`cs-snapshot v1`); anything else is refused
/// before the library is touched.
pub fn check_snapshot_id(s: &str) -> Result<(), CommandError> {
    if s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(())
    } else {
        Err(invalid("not a snapshot ID"))
    }
}

/// Runs a byte read with one of the [`MAX_ASSET_READS`] read slots shared with `asset_bytes`
/// (`busy` when all are taken; the window retries).
async fn read_with_slot<F>(state: &AppState, f: F) -> Result<tauri::ipc::Response, CommandError>
where
    F: FnOnce(&Library) -> Result<Vec<u8>, LibraryError> + Send + 'static,
{
    let library = require_library(state)?;
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let _slot = ASSET_READS
            .try_take()
            .ok_or_else(|| plain("busy", "other files are being read; try again"))?;
        f(&library).map_err(CommandError::from)
    })
    .await
    .map_err(|e| failed(format!("worker failed: {e}")))??;
    Ok(tauri::ipc::Response::new(bytes))
}

/// `teleprompter_state({ bandId })`: the band's teleprompter (restored from the library DB on
/// first use after a start): phase, position, revision, snapshot ID, show, `view`, recovery.
#[tauri::command]
pub async fn teleprompter_state(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<TeleprompterState, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.teleprompter_state(band)).await
}

/// `teleprompter_open({ bandId, showId })`: builds the show's snapshot as the stage would and
/// opens it on its first page (`prepared`), replacing an open show (the UI confirms first while
/// one is live or paused). Refused: `show_not_loadable` (details: the show check), `not_found`.
#[tauri::command]
pub async fn teleprompter_open(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
) -> Result<TeleprompterOpened, CommandError> {
    let band = parse_band_id(&band_id)?;
    let show = parse_show_id(&show_id)?;
    with_library(&state, move |lib| lib.teleprompter_open(band, show)).await
}

/// `teleprompter_apply({ bandId, action, expectedRevision })`: one `cs_live` action
/// (`{ "action": "next_page" }`, `{ "action": "blackout", "args": { "on": true } }`, …; an
/// unknown action fails in deserialization). `expectedRevision: null` for pedal/keyboard steps
/// (each press counts once), the shown revision for clicks (`stale` when the state moved).
#[tauri::command]
pub async fn teleprompter_apply(
    state: State<'_, AppState>,
    band_id: String,
    action: Action,
    expected_revision: Option<u64>,
) -> Result<TeleprompterStep, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| {
        lib.teleprompter_apply(band, action, expected_revision)
    })
    .await
}

/// `teleprompter_snapshot({ bandId, snapshotId })`: the open snapshot's canonical bytes
/// (`cs-snapshot v1` JSON) as a raw IPC response, fetched once per snapshot ID. `stale_record`
/// when `snapshotId` is not the open one, `not_found` while no show is open. Shares the read
/// slots of `asset_bytes`.
#[tauri::command]
pub async fn teleprompter_snapshot(
    state: State<'_, AppState>,
    band_id: String,
    snapshot_id: String,
) -> Result<tauri::ipc::Response, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_snapshot_id(&snapshot_id)?;
    read_with_slot(&state, move |lib| {
        lib.teleprompter_snapshot(band, &snapshot_id)
    })
    .await
}

/// `teleprompter_asset_bytes({ bandId, hash })`: the verified bytes of an asset the open
/// snapshot uses (PDF, image) as a raw IPC response; `not_found` for any other asset, `failed`
/// for a missing or damaged file (no path). Shares the read slots of `asset_bytes`.
#[tauri::command]
pub async fn teleprompter_asset_bytes(
    state: State<'_, AppState>,
    band_id: String,
    hash: String,
) -> Result<tauri::ipc::Response, CommandError> {
    let band = parse_band_id(&band_id)?;
    parse_hash(&hash)?;
    let hash = parse_asset_hash(&hash).map_err(|_| invalid("not an asset hash"))?;
    read_with_slot(&state, move |lib| lib.teleprompter_asset_bytes(band, &hash)).await
}

/// `teleprompter_check({ bandId })`: the open version against what the library builds now
/// (`current`, `changed`, `not_loadable` with the check, `show_deleted`, `none`) and the
/// snapshot's asset files. Reads only; never switches the version.
#[tauri::command]
pub async fn teleprompter_check(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<TeleprompterCheck, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.teleprompter_check(band)).await
}

/// `teleprompter_reload({ bandId, expectedSnapshotId })`: switches to the library's current
/// version of the open show on request (position kept where possible). `stale_record` when
/// the open snapshot is not the one the window showed.
#[tauri::command]
pub async fn teleprompter_reload(
    state: State<'_, AppState>,
    band_id: String,
    expected_snapshot_id: String,
) -> Result<TeleprompterOpened, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_snapshot_id(&expected_snapshot_id)?;
    with_library(&state, move |lib| {
        lib.teleprompter_reload(band, &expected_snapshot_id)
    })
    .await
}

/// `teleprompter_close({ bandId })`: closes the open show (`idle`; the stored snapshot is
/// removed, the show stays in the library). The UI confirms first.
#[tauri::command]
pub async fn teleprompter_close(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<TeleprompterState, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.teleprompter_close(band)).await
}

/// `open_teleprompter_window({ bandId, locale })`: shows the teleprompter window for the band
/// (creates it, or switches the open one to this band) and brings it to the front. The band
/// must exist (`unknown_band`); `locale` picks the window title.
#[tauri::command]
pub async fn open_teleprompter_window<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    band_id: String,
    locale: UiLocale,
) -> Result<(), CommandError> {
    let band = parse_band_id(&band_id)?;
    // Also restores the band's session, so the window starts from the stored state.
    with_library(&state, move |lib| lib.teleprompter_state(band)).await?;
    crate::open_teleprompter_window(&app, band, locale.teleprompter_title())
        .map_err(|e| failed(format!("cannot open the teleprompter window: {e}")))
}

/// `teleprompter_fullscreen({ on })`: puts the calling teleprompter window into or out of
/// fullscreen and returns whether it is fullscreen now. Only the teleprompter window may call
/// it (its capability; refused for any other window here as well).
#[tauri::command]
pub async fn teleprompter_fullscreen<R: Runtime>(
    window: WebviewWindow<R>,
    on: bool,
) -> Result<bool, CommandError> {
    if window.label() != TELEPROMPTER_WINDOW {
        return Err(plain(
            "refused",
            "only the teleprompter window can be fullscreen",
        ));
    }
    window
        .set_fullscreen(on)
        .map_err(|e| failed(format!("cannot change fullscreen: {e}")))?;
    window
        .is_fullscreen()
        .map_err(|e| failed(format!("cannot read fullscreen: {e}")))
}

// ---------------------------------------------------------------------------------------------
// Members and personal content (M3.9b, ADR-0007 M3.9a amendment)
//
// Thin wrappers of `cs_app::members` and `cs_app::personal`. Until band accounts exist on the
// device (M4) the desktop user picks the member they edit for; every call names the member or
// an item (which belongs to one). IDs are parsed with the `cs-app` parsers after a length
// check; member forms are bounded like the other edit forms; a personal body arrives as JSON
// text bounded by [`MAX_DOCUMENT_BYTES`] (like a page document); PDF assignments are bounded
// here before cs-app validates them.

/// Most instruments in one member form (far above any real member).
pub const MAX_INSTRUMENTS: usize = 50;
/// Most PDF page numbers in one PDF assignment (cs-app allows at most
/// [`crate::personal::MAX_ASSIGN_PAGES`] stage pages; a stage page may show several PDF pages).
pub const MAX_ASSIGN_PDF_PAGES: usize = 10_000;

fn parse_member(s: &str) -> Result<MemberId, CommandError> {
    if chars(s) > MAX_TOKEN_CHARS {
        return Err(invalid("not a member ID"));
    }
    parse_member_id(s).map_err(|_| invalid("not a member ID"))
}

fn parse_personal(s: &str) -> Result<PersonalContentId, CommandError> {
    if chars(s) > MAX_TOKEN_CHARS {
        return Err(invalid("not a personal content ID"));
    }
    parse_personal_content_id(s).map_err(|_| invalid("not a personal content ID"))
}

/// Bounds of a member form: total text size (`invalid_argument`), then the number and length of
/// the instruments (`invalid_input`, field `instruments` / `instruments[i]`).
pub fn check_member_input(input: &MemberInput) -> Result<(), CommandError> {
    check_payload(payload_bytes(
        std::iter::once(Some(input.display_name.as_str()))
            .chain(input.instruments.iter().map(|i| Some(i.as_str()))),
    ))?;
    let mut e = Vec::new();
    if input.instruments.len() > MAX_INSTRUMENTS {
        e.push(FieldError {
            field: "instruments".into(),
            code: "too_long",
            problem: format!(
                "at most {MAX_INSTRUMENTS} instruments allowed, got {}",
                input.instruments.len()
            ),
        });
    } else {
        for (i, instrument) in input.instruments.iter().enumerate() {
            too_long(
                &mut e,
                &format!("instruments[{i}]"),
                Some(instrument),
                MAX_TAG_CHARS,
            );
        }
    }
    fields_result(e)
}

/// A personal body sent as JSON text (`{ "type": "richtext", "content": … }`, the
/// `@cs/contracts` `PersonalBody`): at most [`MAX_DOCUMENT_BYTES`] (checked before parsing),
/// then parsed into the typed body. Its content is not judged here (drafts keep anything).
fn parse_body(json: &str) -> Result<PersonalBody, CommandError> {
    if json.len() > MAX_DOCUMENT_BYTES {
        return Err(invalid(format!(
            "the personal content is too large ({} bytes, at most {MAX_DOCUMENT_BYTES})",
            json.len()
        )));
    }
    serde_json::from_str(json).map_err(|e| invalid(format!("not a personal content body: {e}")))
}

/// Bounds of a PDF assignment before cs-app validates it (IDs, hash, number of PDF pages).
fn check_assignment(request: &PdfAssignment) -> Result<(), CommandError> {
    parse_member(&request.member_id)?;
    if chars(&request.arrangement_id) > MAX_TOKEN_CHARS {
        return Err(invalid("not an arrangement ID"));
    }
    parse_arrangement_id(&request.arrangement_id)?;
    parse_hash(&request.asset)?;
    if request.pdf_pages.len() > MAX_ASSIGN_PDF_PAGES {
        return Err(invalid(format!(
            "the assignment lists more than {MAX_ASSIGN_PDF_PAGES} PDF pages"
        )));
    }
    Ok(())
}

/// `member_list({ bandId })`: the band's members by name (inactive ones included), with their
/// personal content, unreferenced and draft counts (read).
#[tauri::command]
pub async fn member_list(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<Vec<MemberSummary>, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.member_list(band)).await
}

/// `create_member({ bandId, member })`: a new member (`{ displayName, instruments?, role?,
/// active? }`; unknown fields refused). Undo entry `create_member`.
#[tauri::command]
pub async fn create_member(
    state: State<'_, AppState>,
    band_id: String,
    member: MemberInput,
) -> Result<Edited<MemberSummary>, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_member_input(&member)?;
    with_library(&state, move |lib| lib.create_member(band, &member)).await
}

/// `update_member({ bandId, memberId, revision, member })`: name, instruments, role and
/// `active` ("Left the band" = `active: false`). Undo entry `update_member`; `stale_record` if
/// the member changed since `revision`.
#[tauri::command]
pub async fn update_member(
    state: State<'_, AppState>,
    band_id: String,
    member_id: String,
    revision: String,
    member: MemberInput,
) -> Result<Edited<MemberSummary>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_member(&member_id)?;
    check_revision(&revision)?;
    check_member_input(&member)?;
    with_library(&state, move |lib| {
        lib.update_member(band, id, &revision, &member)
    })
    .await
}

/// `member_usage({ bandId, memberId })`: what deleting the member takes to the trash
/// (`personalContents`) and what blocks it (`personalDrafts`, `deviceAccount`) (read).
#[tauri::command]
pub async fn member_usage(
    state: State<'_, AppState>,
    band_id: String,
    member_id: String,
) -> Result<Usage, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_member(&member_id)?;
    with_library(&state, move |lib| lib.member_usage(band, id)).await
}

/// `delete_member({ bandId, memberId, revision })`: the member and all their personal content →
/// trash in one undoable step (`delete_member`); `in_use` while a draft of theirs exists or the
/// member is this device's account.
#[tauri::command]
pub async fn delete_member(
    state: State<'_, AppState>,
    band_id: String,
    member_id: String,
    revision: String,
) -> Result<UndoEntry, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_member(&member_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| lib.delete_member(band, id, &revision)).await
}

/// `member_view({ bandId, memberId, arrangementId })`: per stage page what the member sees
/// (own page / own for the whole song / shared) and the page to render, plus their items in
/// the arrangement (read).
#[tauri::command]
pub async fn member_view(
    state: State<'_, AppState>,
    band_id: String,
    member_id: String,
    arrangement_id: String,
) -> Result<MemberView, CommandError> {
    let band = parse_band_id(&band_id)?;
    let member = parse_member(&member_id)?;
    let arrangement = parse_arrangement_id(&arrangement_id)?;
    with_library(&state, move |lib| {
        lib.member_view(band, member, arrangement)
    })
    .await
}

/// `personal_items({ bandId, memberId })`: every item of the member (all arrangements,
/// draft-only items included) (read).
#[tauri::command]
pub async fn personal_items(
    state: State<'_, AppState>,
    band_id: String,
    member_id: String,
) -> Result<Vec<PersonalItem>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let member = parse_member(&member_id)?;
    with_library(&state, move |lib| lib.personal_items(band, member)).await
}

/// `personal_detail({ bandId, personalContentId })`: one item with its library version, local
/// draft, the page each is shown as and their fit reports (read).
#[tauri::command]
pub async fn personal_detail(
    state: State<'_, AppState>,
    band_id: String,
    personal_content_id: String,
) -> Result<PersonalDetail, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_personal(&personal_content_id)?;
    with_library(&state, move |lib| lib.personal_detail(band, id)).await
}

/// `create_personal({ bandId, memberId, arrangementId, target, body })`: a new item for a page
/// (`{ scope: "page", pageId }`) or the whole song (`{ scope: "song" }`); `body` = the
/// `PersonalBody` as JSON text. Fit gate; undo entry `create_personal_content`.
#[tauri::command]
pub async fn create_personal(
    state: State<'_, AppState>,
    band_id: String,
    member_id: String,
    arrangement_id: String,
    target: PersonalTarget,
    body: String,
) -> Result<Edited<PersonalDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let member = parse_member(&member_id)?;
    let arrangement = parse_arrangement_id(&arrangement_id)?;
    let body = parse_body(&body)?;
    with_library(&state, move |lib| {
        lib.create_personal(band, member, arrangement, target, &body)
    })
    .await
}

/// `make_own_version({ bandId, memberId, pageId })`: "Make my own version" – a copy of the band
/// page's library version as the member's page item (a draft-only item if the copy does not fit
/// the personal frame: `inLibrary: false`, `undo: null`).
#[tauri::command]
pub async fn make_own_version(
    state: State<'_, AppState>,
    band_id: String,
    member_id: String,
    page_id: String,
) -> Result<Edited<PersonalDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let member = parse_member(&member_id)?;
    let page = parse_page_id(&page_id)?;
    with_library(&state, move |lib| lib.make_own_version(band, member, page)).await
}

/// `save_personal_draft({ bandId, personalContentId, baseRevision?, body })`: autosave of an
/// item being edited (device-local draft; never refused for its content).
#[tauri::command]
pub async fn save_personal_draft(
    state: State<'_, AppState>,
    band_id: String,
    personal_content_id: String,
    base_revision: Option<String>,
    body: String,
) -> Result<PersonalDraftSaved, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_personal(&personal_content_id)?;
    check_optional_revision(base_revision.as_deref())?;
    let body = parse_body(&body)?;
    with_library(&state, move |lib| {
        lib.save_personal_draft(band, id, base_revision.as_deref(), &body)
    })
    .await
}

/// `finish_personal({ bandId, personalContentId, expectedRevision? })`: the fit gate – the draft
/// becomes the library version (`update_personal_content`, or `create_personal_content` for a
/// draft-only item); `does_not_fit` / `stale_record` change nothing.
#[tauri::command]
pub async fn finish_personal(
    state: State<'_, AppState>,
    band_id: String,
    personal_content_id: String,
    expected_revision: Option<String>,
) -> Result<Edited<PersonalDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_personal(&personal_content_id)?;
    check_optional_revision(expected_revision.as_deref())?;
    with_library(&state, move |lib| {
        lib.finish_personal(band, id, expected_revision.as_deref())
    })
    .await
}

/// `discard_personal_draft({ bandId, personalContentId })`: drops the local draft (the UI
/// confirms). Returns whether there was one.
#[tauri::command]
pub async fn discard_personal_draft(
    state: State<'_, AppState>,
    band_id: String,
    personal_content_id: String,
) -> Result<bool, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_personal(&personal_content_id)?;
    with_library(&state, move |lib| lib.discard_personal_draft(band, id)).await
}

/// `personal_drafts({ bandId })`: every item with a local draft (read).
#[tauri::command]
pub async fn personal_drafts(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<Vec<PersonalItem>, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.personal_drafts(band)).await
}

/// `delete_personal({ bandId, personalContentId, revision })`: the item → trash ("Back to the
/// band version", "Remove" of unreferenced content); undo entry `delete_personal_content`.
#[tauri::command]
pub async fn delete_personal(
    state: State<'_, AppState>,
    band_id: String,
    personal_content_id: String,
    revision: String,
) -> Result<UndoEntry, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_personal(&personal_content_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| lib.delete_personal(band, id, &revision)).await
}

/// `retarget_personal({ bandId, personalContentId, revision, target })`: another page or the
/// whole song of the same arrangement (reassigning unreferenced content); undo entry
/// `retarget_personal_content`.
#[tauri::command]
pub async fn retarget_personal(
    state: State<'_, AppState>,
    band_id: String,
    personal_content_id: String,
    revision: String,
    target: PersonalTarget,
) -> Result<Edited<PersonalDetail>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let id = parse_personal(&personal_content_id)?;
    check_revision(&revision)?;
    with_library(&state, move |lib| {
        lib.retarget_personal(band, id, &revision, target)
    })
    .await
}

/// `unreferenced_personal({ bandId, memberId? })`: page items whose page left their
/// arrangement ("Content without a page"), of one member or all (read).
#[tauri::command]
pub async fn unreferenced_personal(
    state: State<'_, AppState>,
    band_id: String,
    member_id: Option<String>,
) -> Result<Vec<PersonalItem>, CommandError> {
    let band = parse_band_id(&band_id)?;
    let member = member_id.as_deref().map(parse_member).transpose()?;
    with_library(&state, move |lib| lib.unreferenced_personal(band, member)).await
}

/// `preview_pdf_assignment({ bandId, request })`: what assigning PDF page(s) to a range of stage
/// pages would create or replace (writes nothing).
#[tauri::command]
pub async fn preview_pdf_assignment(
    state: State<'_, AppState>,
    band_id: String,
    request: PdfAssignment,
) -> Result<PdfAssignmentPreview, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_assignment(&request)?;
    with_library(&state, move |lib| {
        lib.preview_pdf_assignment(band, &request)
    })
    .await
}

/// `assign_pdf({ bandId, request, expectedRevision })`: applies a previewed assignment in one
/// undo step (`assign_pdf`); `stale_record` if the preview changed, `in_use` for a draft in
/// the range.
#[tauri::command]
pub async fn assign_pdf(
    state: State<'_, AppState>,
    band_id: String,
    request: PdfAssignment,
    expected_revision: String,
) -> Result<Edited<PdfAssignmentPreview>, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_assignment(&request)?;
    check_revision(&expected_revision)?;
    with_library(&state, move |lib| {
        lib.assign_pdf(band, &request, &expected_revision)
    })
    .await
}

/// `teleprompter_open_as({ bandId, showId, memberId? })`: like `teleprompter_open`, "as" a member
/// (their personal layer is stored with the session); `memberId` absent/`null` = shared
/// content only. Extra refusals: `not_found` (no such member), `personal_not_loadable`.
#[tauri::command]
pub async fn teleprompter_open_as(
    state: State<'_, AppState>,
    band_id: String,
    show_id: String,
    member_id: Option<String>,
) -> Result<TeleprompterOpened, CommandError> {
    let band = parse_band_id(&band_id)?;
    let show = parse_show_id(&show_id)?;
    let member = member_id.as_deref().map(parse_member).transpose()?;
    with_library(&state, move |lib| {
        lib.teleprompter_open_as(band, show, member)
    })
    .await
}

/// `teleprompter_personal_layer({ bandId, layerId })`: the open personal layer's canonical bytes
/// (`cs-snapshot-personal` JSON) as a raw IPC response, fetched once per layer ID.
/// `stale_record` for another layer ID, `not_found` while no show is open as a member. Shares
/// the read slots of `asset_bytes`. Teleprompter window only.
#[tauri::command]
pub async fn teleprompter_personal_layer(
    state: State<'_, AppState>,
    band_id: String,
    layer_id: String,
) -> Result<tauri::ipc::Response, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_snapshot_id(&layer_id).map_err(|_| invalid("not a personal layer ID"))?;
    read_with_slot(&state, move |lib| {
        lib.teleprompter_personal_layer(band, &layer_id)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ui_locale_has_its_own_dialog_title() {
        let titles: std::collections::BTreeSet<&str> = UiLocale::ALL
            .iter()
            .map(|l| l.import_dialog_title())
            .collect();
        assert_eq!(titles.len(), UiLocale::ALL.len());
        assert!(titles.iter().all(|t| !t.trim().is_empty()));
        for (json, locale) in [
            ("\"en\"", UiLocale::En),
            ("\"de\"", UiLocale::De),
            ("\"fr\"", UiLocale::Fr),
            ("\"it\"", UiLocale::It),
            ("\"es\"", UiLocale::Es),
        ] {
            assert_eq!(serde_json::from_str::<UiLocale>(json).ok(), Some(locale));
        }
        assert!(serde_json::from_str::<UiLocale>("\"pt\"").is_err());
    }

    #[test]
    fn an_unloadable_show_carries_its_check_in_the_details() {
        let check = ShowCheck {
            show_id: "s1".into(),
            loadable: false,
            unfit_pages: Vec::new(),
            error: None,
            warnings: Vec::new(),
        };
        let e = CommandError::from(LibraryError::NotLoadable(Box::new(check)));
        assert_eq!(e.code, "show_not_loadable");
        let json = serde_json::to_value(&e).expect("json");
        assert_eq!(
            json["details"],
            serde_json::json!({ "showCheck": {
                "showId": "s1", "loadable": false, "unfitPages": [], "error": null, "warnings": [],
            } })
        );
    }

    #[test]
    fn snapshot_ids_are_lowercase_sha256_hex() {
        assert!(check_snapshot_id(&"0123456789abcdef".repeat(4)).is_ok());
        for bad in [
            String::new(),
            "a".repeat(63),
            "a".repeat(65),
            "A".repeat(64),
            "g".repeat(64),
            format!("../{}", "a".repeat(61)),
        ] {
            assert_eq!(
                check_snapshot_id(&bad).map_err(|e| e.code),
                Err("invalid_argument"),
                "{bad}"
            );
        }
    }

    #[test]
    fn every_ui_locale_has_a_teleprompter_window_title() {
        for l in UiLocale::ALL {
            assert!(l.teleprompter_title().starts_with("Centerstage – "));
        }
    }

    #[test]
    fn stale_previews_get_their_own_code_from_the_typed_error() {
        let stale = CommandError::from(LibraryError::StalePreview("changed".into()));
        assert_eq!(stale.code, "stale_preview");
        assert_eq!(stale.message, "import refused: changed");
        let other = CommandError::from(LibraryError::Refused("changed since the preview".into()));
        assert_eq!(other.code, "refused");
    }

    #[test]
    fn command_errors_carry_details_only_for_fields_and_usage() {
        // Without details the shape is unchanged: `{ code, message }`, no `details` key.
        let json = serde_json::to_value(CommandError::from(LibraryError::NotFound(
            "song x is not in this band".into(),
        )))
        .expect("json");
        assert_eq!(
            json,
            serde_json::json!({ "code": "not_found", "message": "song x is not in this band" })
        );
        let fields = CommandError::from(LibraryError::Invalid(vec![FieldError {
            field: "title".into(),
            code: "empty",
            problem: "must not be empty".into(),
        }]));
        assert_eq!(
            serde_json::to_value(&fields).expect("json"),
            serde_json::json!({
                "code": "invalid_input",
                "message": "invalid input: title: must not be empty",
                "details": { "fields": [
                    { "field": "title", "code": "empty", "problem": "must not be empty" }
                ] }
            })
        );
        let usage = Usage {
            sets: vec![crate::edit::NamedRef {
                id: "s1".into(),
                name: "Set 1".into(),
            }],
            pages: 3,
            ..Usage::default()
        };
        let in_use = CommandError::from(LibraryError::InUse {
            message: "in use".into(),
            usage: Box::new(usage),
        });
        assert_eq!(
            serde_json::to_value(&in_use).expect("json"),
            serde_json::json!({
                "code": "in_use",
                "message": "in use",
                "details": { "usage": {
                    "sets": [{ "id": "s1", "name": "Set 1" }],
                    "shows": [],
                    "isDefaultArrangement": false,
                    "pageDrafts": 0,
                    "arrangements": 0,
                    "pages": 3,
                    "personalContents": 0
                } }
            })
        );
    }

    #[test]
    fn edit_inputs_are_bounded_by_total_size_and_short_fields() {
        // No per-field limit for title, artist, notes, names (owner 2026-12-07).
        let long = SongInput {
            title: "t".repeat(5_000),
            artist: Some("a".repeat(50_000)),
            notes: Some("n".repeat(500_000)),
            ..SongInput::default()
        };
        assert_eq!(check_song_input(&long), Ok(()));
        let arrangement = ArrangementInput {
            name: "n".repeat(5_000),
            notes: Some("n".repeat(500_000)),
            ..ArrangementInput::default()
        };
        assert_eq!(check_arrangement_input(&arrangement), Ok(()));
        // The total text of one request is capped (technical guard).
        let huge = SongInput {
            title: "x".into(),
            notes: Some("n".repeat(MAX_EDIT_PAYLOAD_BYTES)),
            ..SongInput::default()
        };
        let err = check_song_input(&huge).expect_err("too large");
        assert_eq!((err.code, err.details), ("invalid_argument", None));
        let split = SongInput {
            title: "x".repeat(MAX_EDIT_PAYLOAD_BYTES / 2),
            artist: Some("a".repeat(MAX_EDIT_PAYLOAD_BYTES / 2 + 1)),
            ..SongInput::default()
        };
        assert_eq!(
            check_song_input(&split).map_err(|e| e.code),
            Err("invalid_argument")
        );
        // Multi-byte text counts in bytes.
        let wide = ArrangementInput {
            name: "ä".repeat(MAX_EDIT_PAYLOAD_BYTES / 2 + 1),
            ..ArrangementInput::default()
        };
        assert_eq!(
            check_arrangement_input(&wide).map_err(|e| e.code),
            Err("invalid_argument")
        );
        assert_eq!(check_name(&"s".repeat(MAX_EDIT_PAYLOAD_BYTES)), Ok(()));
        assert!(check_name(&"s".repeat(MAX_EDIT_PAYLOAD_BYTES + 1)).is_err());

        // Short fields and tags stay bounded field by field.
        let short = SongInput {
            title: "Song".into(),
            key: Some("k".repeat(MAX_SHORT_TEXT_CHARS + 1)),
            time_signature: Some("4".repeat(MAX_SHORT_TEXT_CHARS + 1)),
            tags: vec!["ok".into(), "x".repeat(MAX_TAG_CHARS + 1)],
            ..SongInput::default()
        };
        let err = check_song_input(&short).expect_err("too long");
        assert_eq!(err.code, "invalid_input");
        let Some(ErrorDetails::Fields(fields)) = err.details else {
            panic!("field details expected");
        };
        let names: Vec<&str> = fields.iter().map(|f| f.field.as_str()).collect();
        assert_eq!(names, ["key", "timeSignature", "tags[1]"]);
        assert!(fields.iter().all(|f| f.code == "too_long"));
        let many = SongInput {
            title: "Song".into(),
            tags: (0..=MAX_TAGS).map(|i| format!("t{i}")).collect(),
            ..SongInput::default()
        };
        assert!(check_song_input(&many).is_err());
        let overrides = ArrangementInput {
            name: "n".into(),
            key_override: Some("k".repeat(MAX_SHORT_TEXT_CHARS + 1)),
            bpm_override: Some("1".repeat(MAX_SHORT_TEXT_CHARS + 1)),
            ..ArrangementInput::default()
        };
        let err = check_arrangement_input(&overrides).expect_err("too long");
        let Some(ErrorDetails::Fields(fields)) = err.details else {
            panic!("field details expected");
        };
        let names: Vec<&str> = fields.iter().map(|f| f.field.as_str()).collect();
        assert_eq!(names, ["keyOverride", "bpmOverride"]);
        assert_eq!(check_revision(&"0".repeat(64)), Ok(()));
        assert_eq!(
            check_revision(&"0".repeat(MAX_TOKEN_CHARS + 1)).map_err(|e| e.code),
            Err("invalid_argument")
        );
    }

    #[test]
    fn a_page_that_does_not_fit_carries_its_fit_report() {
        let report = FitReport {
            fits: false,
            problems: vec![crate::pages::FitProblem {
                code: "line_too_wide",
                path: "page.document.blocks[0].lines[2]".into(),
                block: Some(0),
                line: Some(2),
                element: None,
                chord: None,
                other_chord: None,
                excess_px: Some(12),
                detail: "too wide".into(),
            }],
            missing_glyphs: vec!["☃".into()],
        };
        let err = CommandError::from(LibraryError::DoesNotFit {
            message: "does not fit".into(),
            report: Box::new(report),
        });
        assert_eq!(
            serde_json::to_value(&err).expect("json"),
            serde_json::json!({
                "code": "does_not_fit",
                "message": "does not fit",
                "details": { "fitReport": {
                    "fits": false,
                    "problems": [{
                        "code": "line_too_wide",
                        "path": "page.document.blocks[0].lines[2]",
                        "block": 0, "line": 2, "element": null, "chord": null,
                        "otherChord": null, "excessPx": 12, "detail": "too wide"
                    }],
                    "missingGlyphs": ["☃"]
                } }
            })
        );
    }

    #[test]
    fn page_ids_and_documents_are_bounded_and_parsed() {
        // The length bound comes first, then the canonical UUID rule of `cs-app`.
        assert!(parse_page_id("018f0000-0000-7000-8000-000000000001").is_ok());
        for bad in [
            "0".repeat(MAX_TOKEN_CHARS + 1),
            "not-a-uuid".into(),
            String::new(),
        ] {
            let err = parse_page_id(&bad).expect_err("bad page ID");
            assert_eq!(
                (err.code, err.message.as_str()),
                ("invalid_argument", "not a page ID")
            );
        }
        // The document: bounded in bytes before parsing, then typed.
        let doc = r#"{"schema":"cs.page/1","blocks":[{"type":"lyrics","lines":[]}]}"#;
        assert!(parse_document(doc).is_ok());
        let padded = format!("{doc}{}", " ".repeat(MAX_DOCUMENT_BYTES));
        let err = parse_document(&padded).expect_err("too large");
        assert_eq!((err.code, err.details), ("invalid_argument", None));
        let err = parse_document("{not json").expect_err("not json");
        assert_eq!(err.code, "invalid_argument");
        assert_eq!(check_optional_revision(None), Ok(()));
        assert!(check_optional_revision(Some(&"r".repeat(MAX_TOKEN_CHARS + 1))).is_err());
    }

    #[test]
    fn preview_results_are_tagged_by_status() {
        let json = serde_json::to_value(PreviewResult::Cancelled).expect("json");
        assert_eq!(json, serde_json::json!({ "status": "cancelled" }));
        let json = serde_json::to_value(TextProposalResult::Cancelled).expect("json");
        assert_eq!(json, serde_json::json!({ "status": "cancelled" }));
    }

    #[test]
    fn every_ui_locale_has_its_own_text_dialog_texts() {
        let titles: std::collections::BTreeSet<&str> = UiLocale::ALL
            .iter()
            .map(|l| l.text_dialog_title())
            .collect();
        assert_eq!(titles.len(), UiLocale::ALL.len());
        let filters: std::collections::BTreeSet<(&str, &str)> = UiLocale::ALL
            .iter()
            .map(|l| l.text_dialog_filters())
            .collect();
        assert_eq!(filters.len(), UiLocale::ALL.len());
    }

    #[test]
    fn every_ui_locale_has_its_own_pdf_dialog_texts() {
        let titles: std::collections::BTreeSet<&str> =
            UiLocale::ALL.iter().map(|l| l.pdf_dialog_title()).collect();
        assert_eq!(titles.len(), UiLocale::ALL.len());
        let filters: std::collections::BTreeSet<(&str, &str)> = UiLocale::ALL
            .iter()
            .map(|l| l.pdf_dialog_filters())
            .collect();
        assert_eq!(filters.len(), UiLocale::ALL.len());
        let json = serde_json::to_value(PdfAddResult::Cancelled).expect("json");
        assert_eq!(json, serde_json::json!({ "status": "cancelled" }));
    }

    #[test]
    fn every_ui_locale_has_its_own_image_dialog_texts() {
        let titles: std::collections::BTreeSet<&str> = UiLocale::ALL
            .iter()
            .map(|l| l.image_dialog_title())
            .collect();
        assert_eq!(titles.len(), UiLocale::ALL.len());
        let filters: std::collections::BTreeSet<(&str, &str)> = UiLocale::ALL
            .iter()
            .map(|l| l.image_dialog_filters())
            .collect();
        assert_eq!(filters.len(), UiLocale::ALL.len());
        for l in UiLocale::ALL {
            assert!(l.image_dialog_title().contains("PNG"), "{l:?}");
        }
        // PNG and JPEG only (the only types `cs-app` accepts), both spellings.
        assert!(
            IMAGE_EXTENSIONS
                .iter()
                .all(|e| ["png", "jpg", "jpeg"].contains(&e.to_ascii_lowercase().as_str()))
        );
        let json = serde_json::to_value(ImageAddResult::Cancelled).expect("json");
        assert_eq!(json, serde_json::json!({ "status": "cancelled" }));
    }

    #[test]
    fn every_ui_locale_has_its_own_export_dialog_texts() {
        let titles: std::collections::BTreeSet<&str> = UiLocale::ALL
            .iter()
            .map(|l| l.export_dialog_title())
            .collect();
        assert_eq!(titles.len(), UiLocale::ALL.len());
        let filters: std::collections::BTreeSet<&str> = UiLocale::ALL
            .iter()
            .map(|l| l.export_dialog_filter())
            .collect();
        assert_eq!(filters.len(), UiLocale::ALL.len());
        for l in UiLocale::ALL {
            assert!(l.export_dialog_title().contains("ChordPro"), "{l:?}");
            assert!(l.export_dialog_filter().contains("*.cho"), "{l:?}");
        }
        assert_eq!(CHORDPRO_EXTENSIONS, ["cho"]);
        let json = serde_json::to_value(ChordProExportResult::Cancelled).expect("json");
        assert_eq!(json, serde_json::json!({ "status": "cancelled" }));
        let json = serde_json::to_value(ChordProExportResult::Exported(ChordProExported {
            file_name: "Song - Standard.cho".into(),
            warnings: Vec::new(),
        }))
        .expect("json");
        assert_eq!(
            json,
            serde_json::json!({
                "status": "exported",
                "fileName": "Song - Standard.cho",
                "warnings": []
            })
        );
    }

    #[test]
    fn export_errors_name_no_path() {
        let path = Path::new("/home/someone/private folder/Song - Standard.cho");
        let e = export_error(
            LibraryError::Failed(format!(
                "cannot write {}: Permission denied (os error 13)",
                path.display()
            )),
            path,
        );
        assert_eq!(e.code, "failed");
        assert_eq!(
            e.message,
            "the chosen file cannot be written: Permission denied (os error 13)"
        );
        // Any other message that names the path is replaced as a whole.
        let e = export_error(
            LibraryError::Failed(format!("rename to {} failed", path.display())),
            path,
        );
        assert_eq!(e.message, "the chosen file cannot be written");
        // Messages without the path keep their code and text.
        let e = export_error(
            LibraryError::NotFound("arrangement x is not in this band".into()),
            path,
        );
        assert_eq!(e.code, "not_found");
        assert_eq!(e.message, "arrangement x is not in this band");
    }

    #[test]
    fn export_targets_inside_the_data_dir_are_recognized() {
        let dir = tempfile::tempdir().expect("tmp");
        let tmp = dir.path().to_path_buf();
        let data = tmp.join("data");
        let other = tmp.join("other");
        std::fs::create_dir_all(data.join("bands")).expect("dirs");
        std::fs::create_dir_all(&other).expect("dirs");
        assert!(inside_data_dir(&data, &data.join("library.sqlite3")));
        assert!(inside_data_dir(&data, &data.join("bands").join("x.cho")));
        assert!(inside_data_dir(
            &data,
            &other.join("..").join("data").join("x.cho")
        ));
        assert!(!inside_data_dir(&data, &other.join("x.cho")));
        assert!(!inside_data_dir(&data, &tmp.join("x.cho")));
        // A folder that does not exist is left to the write.
        assert!(!inside_data_dir(&data, &tmp.join("missing").join("x.cho")));
    }

    #[test]
    fn asset_reads_are_limited() {
        let slots = ReadSlots::new(2);
        let a = slots.try_take().expect("first");
        let b = slots.try_take().expect("second");
        assert!(slots.try_take().is_none(), "full");
        drop(a);
        let c = slots.try_take().expect("a slot came back");
        assert!(slots.try_take().is_none());
        drop((b, c));
        assert!(slots.try_take().is_some());
    }

    #[test]
    fn pdf_errors_name_no_path() {
        let cases = [
            LibraryError::NotFound("the file D:\\x\\secret.pdf does not exist".into()),
            LibraryError::Failed("cannot read /home/u/secret.pdf: denied".into()),
            LibraryError::InvalidArgument("/home/u/dir is not a file".into()),
        ];
        for e in cases {
            let c = path_free(e);
            assert!(
                !c.message.contains("secret") && !c.message.contains("/home"),
                "{c:?}"
            );
        }
        let other = path_free(LibraryError::InvalidArgument("not an asset hash".into()));
        assert_eq!(other.message, "invalid argument: not an asset hash");
    }

    #[test]
    fn asset_hashes_are_bounded_and_hex() {
        assert_eq!(parse_hash(&"ab".repeat(32)), Ok(()));
        for bad in [
            "",
            "../x",
            &"g".repeat(64),
            &"a".repeat(MAX_TOKEN_CHARS + 1),
        ] {
            assert_eq!(parse_hash(bad).expect_err(bad).code, "invalid_argument");
        }
    }

    #[test]
    fn text_files_are_read_up_to_the_import_bound() {
        let tmp = tempfile::tempdir().expect("tmp");
        let ok = tmp.path().join("ok.txt");
        std::fs::write(&ok, b"Synthetic line").expect("write");
        let (bytes, name) = read_text_file(&ok).expect("read");
        assert_eq!(
            (bytes.as_slice(), name.as_str()),
            (&b"Synthetic line"[..], "ok.txt")
        );
        let big = tmp.path().join("big.txt");
        std::fs::write(&big, vec![b'a'; MAX_IMPORT_BYTES + 1]).expect("write");
        assert_eq!(
            read_text_file(&big).expect_err("too large").code,
            "too_large"
        );
        let edge = tmp.path().join("edge.txt");
        std::fs::write(&edge, vec![b'a'; MAX_IMPORT_BYTES]).expect("write");
        assert_eq!(
            read_text_file(&edge).expect("at the bound").0.len(),
            MAX_IMPORT_BYTES
        );
        assert_eq!(
            read_text_file(&tmp.path().join("missing.txt"))
                .expect_err("missing")
                .code,
            "failed"
        );
    }

    #[test]
    fn text_import_refusals_keep_their_reason_code() {
        assert_eq!(text_error(&TextImportError::Binary).code, "binary");
        assert_eq!(text_error(&TextImportError::Empty).code, "empty");
        assert_eq!(
            text_error(&TextImportError::InvalidInput("x".into())).code,
            "invalid_argument"
        );
    }
}

// -------------------------------------------------------------------------------------------
// Band sharing (M4.5b, ADR-0019)

/// Runs `f` with the sharing state and the library (if open) on a blocking worker thread.
async fn with_sharing<T, F>(state: &AppState, f: F) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce(&crate::sharing::SharingState, Option<&Library>) -> Result<T, CommandError>
        + Send
        + 'static,
{
    let sharing = Arc::clone(state.sharing());
    let library = state.library();
    tauri::async_runtime::spawn_blocking(move || f(&sharing, library.as_deref()))
        .await
        .map_err(|e| failed(format!("worker failed: {e}")))?
}

/// [`with_sharing`] that needs the open library.
async fn with_sharing_library<T, F>(state: &AppState, f: F) -> Result<T, CommandError>
where
    T: Send + 'static,
    F: FnOnce(&crate::sharing::SharingState, &Library) -> Result<T, CommandError> + Send + 'static,
{
    let library = require_library(state)?;
    let sharing = Arc::clone(state.sharing());
    tauri::async_runtime::spawn_blocking(move || f(&sharing, &library))
        .await
        .map_err(|e| failed(format!("worker failed: {e}")))?
}

/// `sharing_overview()`: signed-in host accounts (no tokens), built-in hosts, where tokens are
/// kept, whether a sign-in is waiting (read).
#[tauri::command]
pub async fn sharing_overview(
    state: State<'_, AppState>,
) -> Result<crate::sharing::SharingOverview, CommandError> {
    with_sharing(&state, |s, lib| Ok(s.overview(lib))).await
}

/// `sign_in({ host, clientId?, locale })`: browser sign-in at a Gitea server. The address is
/// validated and normalised in Rust (https only), the loopback listener is bound before the
/// system browser opens the authorize URL built in Rust; waits up to 5 minutes or until
/// `cancel_sign_in`. Returns the account (never a token).
#[tauri::command]
pub async fn sign_in(
    state: State<'_, AppState>,
    host: String,
    client_id: Option<String>,
    locale: UiLocale,
) -> Result<crate::sharing::AccountView, CommandError> {
    let texts = locale.sign_in_texts();
    with_sharing(&state, move |s, lib| {
        s.sign_in(lib, &host, client_id.as_deref(), &texts)
    })
    .await
}

/// `start_device_sign_in({ host })`: GitHub's sign-in with a code (M4.9b, ADR-0019): asks the
/// host for a code; returns the code, the page and the seconds until it expires.
/// `not_configured` while this build has no GitHub app. Never the loopback flow.
#[tauri::command]
pub async fn start_device_sign_in(
    state: State<'_, AppState>,
    host: String,
) -> Result<crate::sharing::DeviceCodeView, CommandError> {
    with_sharing(&state, move |s, _| s.start_device_sign_in(&host)).await
}

/// `open_device_page()`: opens the verification page of the running device sign-in in the
/// system browser (the URL comes from the host's answer, https only; the webview supplies none).
#[tauri::command]
pub async fn open_device_page(state: State<'_, AppState>) -> Result<(), CommandError> {
    with_sharing(&state, |s, _| s.open_device_page()).await
}

/// `wait_device_sign_in()`: blocks until the user approved on the host's page (returns the
/// account, never a token), declined (`sign_in_denied`), the code expired (`sign_in_timed_out`)
/// or `cancel_sign_in` (`cancelled`).
#[tauri::command]
pub async fn wait_device_sign_in(
    state: State<'_, AppState>,
) -> Result<crate::sharing::AccountView, CommandError> {
    with_sharing(&state, |s, lib| s.wait_device_sign_in(lib)).await
}

/// `member_invitations({ bandId })`: members invited to the band library who have not accepted
/// yet (GitHub), or whose invitation expired (read; empty on other hosts).
#[tauri::command]
pub async fn member_invitations(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<Vec<crate::sharing::InvitationView>, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_sharing_library(&state, move |s, lib| s.member_invitations(lib, band)).await
}

/// `cancel_sign_in()`: stops a waiting browser sign-in or device sign-in (nothing if none waits).
#[tauri::command]
pub async fn cancel_sign_in(state: State<'_, AppState>) -> Result<(), CommandError> {
    state.sharing().cancel_sign_in();
    Ok(())
}

/// `sign_in_link()`: the authorize URL of the waiting browser sign-in (state and PKCE challenge,
/// no verifier), so the user can copy it into another browser; `null` when none waits.
#[tauri::command]
pub async fn sign_in_link(state: State<'_, AppState>) -> Result<Option<String>, CommandError> {
    Ok(state.sharing().sign_in_link())
}

/// `sign_in_with_token({ host, clientId?, token })`: the personal access token fallback; the
/// token (≤ 512 characters, no whitespace) is checked with the host at once and stored in the
/// OS credential store, never returned.
#[tauri::command]
pub async fn sign_in_with_token(
    state: State<'_, AppState>,
    host: String,
    client_id: Option<String>,
    token: String,
) -> Result<crate::sharing::AccountView, CommandError> {
    with_sharing(&state, move |s, lib| {
        s.sign_in_with_token(lib, &host, client_id.as_deref(), &token)
    })
    .await
}

/// `sign_out({ host, userId })`: deletes the account's credential entry; band data and pending
/// changes stay; returns the bands whose sync pauses.
#[tauri::command]
pub async fn sign_out(
    state: State<'_, AppState>,
    host: String,
    user_id: u64,
) -> Result<crate::sharing::SignedOut, CommandError> {
    with_sharing(&state, move |s, lib| s.sign_out(lib, &host, user_id)).await
}

/// `open_host_page({ target: { page: "applications", host } | { page: "library", bandId } })`:
/// opens a page of the host website in the system browser; the URL is built in Rust from a
/// validated address (https only).
#[tauri::command]
pub async fn open_host_page(
    state: State<'_, AppState>,
    target: crate::sharing::HostPage,
) -> Result<(), CommandError> {
    with_sharing_library(&state, move |s, lib| s.open_host_page(lib, &target)).await
}

/// `band_sharing({ bandId })`: where the band's library lives, a running or interrupted setup,
/// the running operation's progress and the sync status (read).
#[tauri::command]
pub async fn band_sharing(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<crate::sharing::BandSharing, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_sharing_library(&state, move |s, lib| s.band_sharing(lib, band)).await
}

/// `share_band({ bandId, host, userId })`: "Share this band" with a signed-in account; starts
/// or resumes the setup; `cancel_band_setup` stops it at the next step.
#[tauri::command]
pub async fn share_band(
    state: State<'_, AppState>,
    band_id: String,
    host: String,
    user_id: u64,
) -> Result<crate::sharing::ShareResult, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_sharing_library(&state, move |s, lib| s.share(lib, band, &host, user_id)).await
}

/// `cancel_band_setup({ bandId })`: stops a running share/join, or cancels an interrupted one
/// (the band stays local; nothing is deleted on the host). A stopped join is kept so joining
/// again continues (`resumable`).
#[tauri::command]
pub async fn cancel_band_setup(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<crate::sharing::CancelResult, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_sharing_library(&state, move |s, lib| s.cancel_setup(lib, band)).await
}

/// `discard_band_setup({ bandId })`: removes a stopped or interrupted share/join for good (its
/// record and the band library data downloaded for it that is not part of the band yet; this
/// computer only, nothing changes at the host). `busy` while it runs.
#[tauri::command]
pub async fn discard_band_setup(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<crate::sharing::CancelResult, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_sharing_library(&state, move |s, lib| s.discard_setup(lib, band)).await
}

/// `read_invite({ text })`: what a pasted invitation (link, message or short code; ≤ 4000
/// characters) says. Nothing is written, no network call.
#[tauri::command]
pub async fn read_invite(
    state: State<'_, AppState>,
    text: String,
) -> Result<crate::sharing::InviteView, CommandError> {
    with_sharing_library(&state, move |s, lib| s.read_invite(lib, &text)).await
}

/// `find_invite_by_code({ text, host, userId })`: "Join with a code" – looks the pasted short
/// code up among the band libraries the signed-in account `(host, userId)` can see (band
/// manifests only, nothing downloaded); returns the invitation for `join_band` and what it
/// says. `code_not_found` / `code_ambiguous` otherwise.
#[tauri::command]
pub async fn find_invite_by_code(
    state: State<'_, AppState>,
    text: String,
    host: String,
    user_id: u64,
) -> Result<crate::sharing::FoundInvite, CommandError> {
    with_sharing_library(&state, move |s, lib| {
        s.find_invite(lib, &text, &host, user_id)
    })
    .await
}

/// `preview_join({ text, userId, host? })`: what the host says about the invitation's band
/// library (owner, private, access) before joining. Read only (a GitHub invitation is not
/// accepted). A short code alone needs `host`.
#[tauri::command]
pub async fn preview_join(
    state: State<'_, AppState>,
    text: String,
    user_id: u64,
    host: Option<String>,
) -> Result<cs_app::sharing::JoinPreview, CommandError> {
    with_sharing_library(&state, move |s, lib| {
        s.preview_join(lib, &text, user_id, host.as_deref())
    })
    .await
}

/// `join_band({ text, userId, member?, host?, confirmedSizeKib? })`: joins (or resumes joining) the band of the
/// pasted invitation with the signed-in account; `member` answers `who_are_you` (`"new"` or a
/// member ID). A short code alone needs `host` (the account's server to search).
/// `confirmedSizeKib` answers `large_download` (positive, at most the size it reported).
#[tauri::command]
pub async fn join_band(
    state: State<'_, AppState>,
    text: String,
    user_id: u64,
    member: Option<String>,
    host: Option<String>,
    confirmed_size_kib: Option<u64>,
) -> Result<crate::sharing::JoinResult, CommandError> {
    with_sharing_library(&state, move |s, lib| {
        s.join(
            lib,
            &text,
            user_id,
            member.as_deref(),
            host.as_deref(),
            confirmed_size_kib,
        )
    })
    .await
}

/// `find_host_user({ bandId, login })`: looks the login up at the band's host ("Yes, that is
/// them").
#[tauri::command]
pub async fn find_host_user(
    state: State<'_, AppState>,
    band_id: String,
    login: String,
) -> Result<crate::sharing::FoundUser, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_sharing_library(&state, move |s, lib| s.find_user(lib, band, &login)).await
}

/// `invite_member({ bandId, displayName, login, memberId? })`: write access at the host, the
/// member record with the host account, then one sync; returns the invite (link, code).
#[tauri::command]
pub async fn invite_member(
    state: State<'_, AppState>,
    band_id: String,
    display_name: String,
    login: String,
    member_id: Option<String>,
) -> Result<crate::sharing::InviteMade, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_sharing_library(&state, move |s, lib| {
        s.invite(lib, band, &display_name, &login, member_id.as_deref())
    })
    .await
}

/// `invite_again({ bandId, memberId })`: the invite of a member who already has a host account
/// in the band ("Send the invite again"); no host call.
#[tauri::command]
pub async fn invite_again(
    state: State<'_, AppState>,
    band_id: String,
    member_id: String,
) -> Result<crate::sharing::InviteMade, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_sharing_library(&state, move |s, lib| s.invite_again(lib, band, &member_id)).await
}

/// `sync_now({ bandId })`: one synchronization of a shared band; returns the sync status (a
/// failed sync is a status: offline, needs attention, …).
#[tauri::command]
pub async fn sync_now(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<crate::sharing::SyncStatusView, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_sharing_library(&state, move |s, lib| s.sync(lib, band)).await
}

/// `auto_sync()`: the automatic synchronization (the UI calls it every 60 s and on start and
/// focus): every shared band whose sync is due, one after the other; `skipped: "busy"` while a
/// share, join or sync runs.
#[tauri::command]
pub async fn auto_sync(
    state: State<'_, AppState>,
) -> Result<crate::sharing::AutoSyncResult, CommandError> {
    with_sharing_library(&state, |s, lib| s.auto_sync(lib)).await
}

/// Longest accepted name for the copy of "keep both" (characters; the song title limit).
pub const MAX_COPY_NAME_CHARS: usize = 200;

/// A review item ID from the UI: 64 hexadecimal characters (a SHA-256).
fn check_review_item(id: &str) -> Result<(), CommandError> {
    if id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(invalid("not a review item ID"))
    }
}

/// A removal stop ID from the UI: 1 to 128 characters of ASCII letters, digits, `-` and `_`.
fn check_review_stop(id: &str) -> Result<(), CommandError> {
    if !id.is_empty()
        && id.len() <= MAX_TOKEN_CHARS
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        Ok(())
    } else {
        Err(invalid("not a review ID"))
    }
}

/// `review_items({ bandId })` (M4.6): what needs the musician's decision after a sync –
/// "different versions" (names, field, both versions with author and time) and a sync stopped
/// by many removals (read).
#[tauri::command]
pub async fn review_items(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<cs_app::review::ReviewList, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.review_items(band)).await
}

/// `review_counts({ bandId })` (M4.6): counts for the sync status line (read).
#[tauri::command]
pub async fn review_counts(
    state: State<'_, AppState>,
    band_id: String,
) -> Result<cs_app::review::ReviewCounts, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_library(&state, move |lib| lib.review_counts(band)).await
}

/// `resolve_versions({ bandId, itemId, choice, copyName? })` (M4.6): keeps *mine*, *theirs* or
/// *both* (`choice`: `keep_mine`, `keep_theirs`, `keep_both`; `copyName` names the copy). One
/// transaction in `cs-app`; resolving again reports `alreadyResolved`; `in_use` when removing
/// would break sets or shows; `not_found` when the item's record was removed meanwhile.
#[tauri::command]
pub async fn resolve_versions(
    state: State<'_, AppState>,
    band_id: String,
    item_id: String,
    choice: cs_app::review::VersionChoice,
    copy_name: Option<String>,
) -> Result<cs_app::review::VersionResolution, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_review_item(&item_id)?;
    let copy_name = match copy_name {
        None => None,
        Some(n) => {
            let n = n.trim();
            if n.chars().count() > MAX_COPY_NAME_CHARS || n.chars().any(char::is_control) {
                return Err(invalid("the name of the copy is too long"));
            }
            (!n.is_empty()).then(|| n.to_owned())
        }
    };
    with_library(&state, move |lib| {
        lib.resolve_versions(band, &item_id, choice, copy_name.as_deref())
    })
    .await
}

/// `resolve_removals({ bandId, reviewId, choice })` (M4.6): decides about a sync stopped by
/// many removals (`choice`: `accept` – to the trash, restorable – or `restore`); the next sync
/// carries it out. `false`: there is no such stop any more (list again).
#[tauri::command]
pub async fn resolve_removals(
    state: State<'_, AppState>,
    band_id: String,
    review_id: String,
    choice: cs_app::review::RemovalChoice,
) -> Result<bool, CommandError> {
    let band = parse_band_id(&band_id)?;
    check_review_stop(&review_id)?;
    with_library(&state, move |lib| {
        lib.resolve_removals(band, &review_id, choice)
    })
    .await
}

/// `remove_band_member({ bandId, memberId, revision })`: removes the member's access to the
/// band library at the host and marks them as no longer in the band (record and content stay);
/// then one sync. Refused for this computer's own member.
#[tauri::command]
pub async fn remove_band_member(
    state: State<'_, AppState>,
    band_id: String,
    member_id: String,
    revision: String,
) -> Result<crate::sharing::MemberRemoved, CommandError> {
    let band = parse_band_id(&band_id)?;
    with_sharing_library(&state, move |s, lib| {
        s.remove_member(lib, band, &member_id, &revision)
    })
    .await
}

/// `diagnostics()`: versions, hosts and accounts, per band the last sync, last attempt and last
/// error code. No tokens, no paths.
#[tauri::command]
pub async fn diagnostics(
    state: State<'_, AppState>,
) -> Result<crate::sharing::Diagnostics, CommandError> {
    with_sharing(&state, |s, lib| s.diagnostics(lib)).await
}
