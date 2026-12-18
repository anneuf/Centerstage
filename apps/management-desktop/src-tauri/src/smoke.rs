//! Release smoke mode (M3.8a): `cs-desktop --smoke-test <dir>`.
//!
//! Proves on a build host that a **release** build starts for real: the same [`crate::run`]
//! startup (single-instance lock, library open, the main window from `tauri.conf.json` built
//! through [`crate::hardened`], the embedded UI, the real ACL and commands), then writes a small
//! JSON result and quits through the normal exit path (library closed with its WAL checkpoint).
//!
//! - **Command line only.** The mode exists only when the process is started with exactly
//!   `--smoke-test <dir>` (an existing, absolute folder). Nothing in the webview can start it,
//!   change it or read its result: no command, permission, capability, plugin, event or
//!   environment variable is added. Whoever can start the binary with arguments can already run
//!   it as that OS user with any data.
//! - **Own data only.** Data dir `<dir>/data`, never the app-data folder; an optional band
//!   repository `<dir>/repo` is imported at start (the import the UI's *Import selected* ends
//!   in, everything selected); the result goes to `<dir>/smoke-result.json` (written to a temp
//!   file, then renamed).
//! - **Observation without new surface.** The main window reports its page load; the invoke
//!   handler wrapper records the *names* of commands the UI called (they passed the ACL, which
//!   Tauri checks before the handler). The run is done when the page has loaded and the UI has
//!   listed the bands and asked for the first band's summary and songs; then the app exits with
//!   code 0. Any failure, or no result within [`TIMEOUT`], exits with code 1.
//! - **Always ends.** The mode never waits for the user; a second instance on the same smoke
//!   data dir fails the run without a message box.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Runtime};

use crate::library::{ImportReport, Library, LibrarySummary};

/// The command-line flag.
pub const SMOKE_FLAG: &str = "--smoke-test";

/// Format tag of the result file.
pub const RESULT_FORMAT: &str = "cs-desktop-smoke v1";

/// Name of the result file in the smoke folder.
pub const RESULT_FILE: &str = "smoke-result.json";

/// The smoke run fails if the UI is not ready within this time.
pub const TIMEOUT: Duration = Duration::from_secs(90);

/// After the UI asked for its data: time for the answers to reach it before the app exits.
const SETTLE: Duration = Duration::from_millis(1500);

/// The commands the UI calls at start when the library has a band (`App.tsx`).
const UI_READY_WITH_BAND: &[&str] = &["list_bands", "library_summary", "list_songs"];
/// … and when it has none.
const UI_READY_EMPTY: &[&str] = &["list_bands"];

/// Parsed `--smoke-test <dir>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmokeArgs {
    /// The smoke folder (absolute, existing).
    pub dir: PathBuf,
}

impl SmokeArgs {
    /// The data dir used instead of the app-data folder.
    #[must_use]
    pub fn data_dir(&self) -> PathBuf {
        self.dir.join("data")
    }

    /// The band repository imported at start, if present.
    #[must_use]
    pub fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }

    /// The result file.
    #[must_use]
    pub fn result_file(&self) -> PathBuf {
        self.dir.join(RESULT_FILE)
    }
}

/// Reads the smoke mode from the process arguments (program name first).
///
/// - no `--smoke-test` as the first argument → `Ok(None)` (normal start; other arguments are
///   ignored as before, e.g. the `-psn_…` macOS adds);
/// - `--smoke-test <dir>` with nothing after it and `<dir>` an existing absolute folder →
///   `Ok(Some(..))`;
/// - anything else after `--smoke-test` → `Err` (the caller exits without a window).
pub fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Option<SmokeArgs>, String> {
    let mut args = args.into_iter().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(SMOKE_FLAG)) {
        return Ok(None);
    }
    let (Some(dir), None) = (args.next(), args.next()) else {
        return Err(format!("usage: cs-desktop {SMOKE_FLAG} <absolute folder>"));
    };
    let dir = PathBuf::from(dir);
    if !dir.is_absolute() {
        return Err(format!("{SMOKE_FLAG}: the folder must be absolute"));
    }
    if !dir.is_dir() {
        return Err(format!("{SMOKE_FLAG}: the folder does not exist"));
    }
    Ok(Some(SmokeArgs { dir }))
}

/// One band of the library as the smoke saw it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmokeBand {
    pub id: String,
    pub name: String,
    pub counts: LibrarySummary,
}

/// What the import at start did.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmokeImport {
    pub band: String,
    pub counts: LibrarySummary,
    pub asset_files_copied: usize,
    pub asset_files_present: usize,
    pub warnings: usize,
}

impl From<&ImportReport> for SmokeImport {
    fn from(r: &ImportReport) -> Self {
        Self {
            band: r.band.name.clone(),
            counts: r.counts,
            asset_files_copied: r.asset_files_copied,
            asset_files_present: r.asset_files_present,
            warnings: r.warnings.len(),
        }
    }
}

/// The result file (`cs-desktop-smoke v1`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmokeResult {
    pub format: &'static str,
    /// Every step passed and the app quit through its normal exit path.
    pub ok: bool,
    /// The first failure (`None` when `ok`).
    pub failure: Option<String>,
    pub version: &'static str,
    pub debug_build: bool,
    pub os: &'static str,
    pub arch: &'static str,
    pub tauri_version: &'static str,
    pub webview_version: Option<String>,
    pub data_dir: String,
    /// The library opened (single-instance lock taken, store opened).
    pub library_opened: bool,
    /// The import of `<dir>/repo` (`None`: no repo folder, or it failed – see `failure`).
    pub import: Option<SmokeImport>,
    /// Bands of the library after the import, with their counts.
    pub bands: Vec<SmokeBand>,
    /// The main window was built from the config.
    pub window_created: bool,
    /// The main window's page finished loading.
    pub page_loaded: bool,
    /// Path of the loaded page (no host: it differs per platform).
    pub page_path: Option<String>,
    /// Commands the UI called (each once, in order of the first call).
    pub ui_commands: Vec<String>,
    /// The library was closed on exit (WAL checkpoint).
    pub library_closed: bool,
    /// Milliseconds since start for each step reached.
    pub timings_ms: BTreeMap<&'static str, u64>,
}

/// The state of a smoke run, shared by the setup, the window, the invoke handler wrapper and
/// the exit path.
pub struct SmokeProbe<R: Runtime> {
    args: SmokeArgs,
    started: Instant,
    result: Mutex<SmokeResult>,
    handle: OnceLock<AppHandle<R>>,
    /// The exit was requested (once).
    exiting: AtomicBool,
}

impl<R: Runtime> SmokeProbe<R> {
    #[must_use]
    pub fn new(args: SmokeArgs) -> Arc<Self> {
        let data_dir = args.data_dir().display().to_string();
        Arc::new(Self {
            args,
            started: Instant::now(),
            result: Mutex::new(SmokeResult {
                format: RESULT_FORMAT,
                ok: false,
                failure: None,
                version: env!("CARGO_PKG_VERSION"),
                debug_build: cfg!(debug_assertions),
                os: std::env::consts::OS,
                arch: std::env::consts::ARCH,
                tauri_version: tauri::VERSION,
                webview_version: tauri::webview_version().ok(),
                data_dir,
                library_opened: false,
                import: None,
                bands: Vec::new(),
                window_created: false,
                page_loaded: false,
                page_path: None,
                ui_commands: Vec::new(),
                library_closed: false,
                timings_ms: BTreeMap::new(),
            }),
            handle: OnceLock::new(),
            exiting: AtomicBool::new(false),
        })
    }

    /// The parsed arguments.
    #[must_use]
    pub fn args(&self) -> &SmokeArgs {
        &self.args
    }

    fn with<T>(&self, f: impl FnOnce(&mut SmokeResult) -> T) -> T {
        f(&mut self.result.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn mark(&self, r: &mut SmokeResult, step: &'static str) {
        let ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        r.timings_ms.entry(step).or_insert(ms);
    }

    /// A copy of the result so far.
    #[must_use]
    pub fn snapshot(&self) -> SmokeResult {
        self.with(|r| r.clone())
    }

    /// Records the first failure (later ones are ignored).
    pub fn fail(&self, why: impl Into<String>) {
        let why = why.into();
        eprintln!("smoke test: {why}");
        self.with(|r| {
            if r.failure.is_none() {
                r.failure = Some(why);
            }
        });
    }

    /// Starts the run: keeps the app handle and arms the timeout.
    pub fn start(self: &Arc<Self>, handle: AppHandle<R>) {
        let _ = self.handle.set(handle);
        let probe = Arc::clone(self);
        std::thread::spawn(move || {
            std::thread::sleep(TIMEOUT);
            probe.fail(format!(
                "timeout: the UI was not ready within {} s",
                TIMEOUT.as_secs()
            ));
            probe.exit();
        });
    }

    /// The library opened (or not); with a library: the import of `<dir>/repo` (if present)
    /// and the bands with their counts.
    pub fn library_opened(&self, library: Option<&Library>, open_error: Option<&str>) {
        let Some(lib) = library else {
            self.fail(format!(
                "the library did not open: {}",
                open_error.unwrap_or("unknown error")
            ));
            return;
        };
        self.with(|r| {
            r.library_opened = true;
            self.mark(r, "libraryOpened");
        });
        let repo = self.args.repo();
        if repo.is_dir() {
            match lib.import_repository(&repo) {
                Ok(report) => self.with(|r| {
                    r.import = Some(SmokeImport::from(&report));
                    self.mark(r, "imported");
                }),
                Err(e) => self.fail(format!("import failed: {e}")),
            }
        }
        let bands = match lib.list_bands() {
            Ok(bands) => bands,
            Err(e) => return self.fail(format!("listing the bands failed: {e}")),
        };
        let mut seen = Vec::new();
        for band in bands {
            let counts = band
                .id
                .parse()
                .map_err(|e| format!("{e}"))
                .and_then(|id| lib.summary(id).map_err(|e| e.to_string()));
            match counts {
                Ok(counts) => seen.push(SmokeBand {
                    id: band.id,
                    name: band.name,
                    counts,
                }),
                Err(e) => return self.fail(format!("counting band {}: {e}", band.id)),
            }
        }
        self.with(|r| r.bands = seen);
    }

    /// The main window was built.
    pub fn window_created(&self) {
        self.with(|r| {
            r.window_created = true;
            self.mark(r, "windowCreated");
        });
    }

    /// The main window's page finished loading.
    pub fn page_loaded(self: &Arc<Self>, path: &str) {
        self.with(|r| {
            r.page_loaded = true;
            r.page_path = Some(path.to_owned());
            self.mark(r, "pageLoaded");
        });
        self.check_ready();
    }

    /// The UI called `command` (it passed the ACL).
    pub fn saw_command(self: &Arc<Self>, command: &str) {
        let new = self.with(|r| {
            let new = !r.ui_commands.iter().any(|c| c == command);
            if new {
                r.ui_commands.push(command.to_owned());
            }
            new
        });
        if new {
            self.check_ready();
        }
    }

    /// Ends the run when the page has loaded and the UI asked for its start data.
    fn check_ready(self: &Arc<Self>) {
        let ready = self.with(|r| {
            let wanted = if r.bands.is_empty() {
                UI_READY_EMPTY
            } else {
                UI_READY_WITH_BAND
            };
            let ready =
                r.page_loaded && wanted.iter().all(|w| r.ui_commands.iter().any(|c| c == w));
            if ready {
                self.mark(r, "uiReady");
            }
            ready
        });
        if ready {
            let probe = Arc::clone(self);
            std::thread::spawn(move || {
                std::thread::sleep(SETTLE);
                probe.exit();
            });
        }
    }

    /// Requests the normal exit of the app (once); without a handle yet: nothing (the setup
    /// fails instead).
    pub fn exit(&self) {
        if self.exiting.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(handle) = self.handle.get() {
            handle.exit(0);
        }
    }

    /// The exit path closed the library (`closed`: with its WAL checkpoint).
    pub fn library_closed(&self, closed: bool, error: Option<String>) {
        if let Some(e) = error {
            self.fail(format!("closing the library failed: {e}"));
        }
        self.with(|r| {
            r.library_closed = closed;
            self.mark(r, "exit");
        });
    }

    /// Final verdict, written to the result file; returns the process exit code.
    #[must_use]
    pub fn finish(&self) -> i32 {
        let result = self.with(|r| {
            if r.failure.is_none() {
                let missing = [
                    (r.library_opened, "the library did not open"),
                    (r.window_created, "the main window was not created"),
                    (r.page_loaded, "the main window's page did not load"),
                    (
                        r.timings_ms.contains_key("uiReady"),
                        "the UI did not ask for its data",
                    ),
                    (r.library_closed, "the library was not closed on exit"),
                ]
                .into_iter()
                .find(|(ok, _)| !ok);
                if let Some((_, why)) = missing {
                    r.failure = Some(why.to_owned());
                }
            }
            r.ok = r.failure.is_none();
            r.clone()
        });
        match write_result(&self.args.result_file(), &result) {
            Ok(()) if result.ok => 0,
            Ok(()) => 1,
            Err(e) => {
                eprintln!("smoke test: writing the result failed: {e}");
                1
            }
        }
    }
}

/// Writes `result` as pretty JSON to `path` (temp file + rename).
pub fn write_result(path: &Path, result: &SmokeResult) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(result).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn only_the_exact_flag_with_an_existing_absolute_folder_starts_the_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().to_str().expect("utf-8");
        assert_eq!(parse_args(args(&["cs-desktop"])), Ok(None));
        assert_eq!(parse_args(args(&["cs-desktop", "-psn_0_1234"])), Ok(None));
        assert_eq!(
            parse_args(args(&["cs-desktop", "x", SMOKE_FLAG, path])),
            Ok(None),
            "the flag counts only as the first argument"
        );
        assert_eq!(
            parse_args(args(&["cs-desktop", SMOKE_FLAG, path])),
            Ok(Some(SmokeArgs {
                dir: dir.path().to_path_buf()
            }))
        );
        for bad in [
            args(&["cs-desktop", SMOKE_FLAG]),
            args(&["cs-desktop", SMOKE_FLAG, path, "extra"]),
            args(&["cs-desktop", SMOKE_FLAG, "relative"]),
        ] {
            assert!(parse_args(bad).is_err());
        }
        let missing = dir.path().join("missing");
        assert!(
            parse_args(vec![
                "x".into(),
                SMOKE_FLAG.into(),
                missing.into_os_string()
            ])
            .is_err()
        );
    }

    #[test]
    fn the_smoke_uses_its_own_folders() {
        let a = SmokeArgs {
            dir: PathBuf::from("/x"),
        };
        assert_eq!(a.data_dir(), Path::new("/x/data"));
        assert_eq!(a.repo(), Path::new("/x/repo"));
        assert_eq!(a.result_file(), Path::new("/x").join(RESULT_FILE));
    }

    #[test]
    fn the_verdict_needs_every_step() {
        let dir = tempfile::tempdir().expect("tempdir");
        let probe = SmokeProbe::<tauri::test::MockRuntime>::new(SmokeArgs {
            dir: dir.path().to_path_buf(),
        });
        // Nothing happened: failed, result written.
        assert_eq!(probe.finish(), 1);
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join(RESULT_FILE)).expect("result"))
                .expect("json");
        assert_eq!(written["format"], RESULT_FORMAT);
        assert_eq!(written["ok"], false);
        assert_eq!(written["failure"], "the library did not open");

        // Every step: ok.
        let probe = SmokeProbe::<tauri::test::MockRuntime>::new(SmokeArgs {
            dir: dir.path().to_path_buf(),
        });
        probe.with(|r| r.library_opened = true);
        probe.window_created();
        probe.page_loaded("/");
        probe.saw_command("list_bands");
        probe.library_closed(true, None);
        assert_eq!(probe.finish(), 0);
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join(RESULT_FILE)).expect("result"))
                .expect("json");
        assert_eq!(written["ok"], true);
        assert_eq!(written["uiCommands"], serde_json::json!(["list_bands"]));

        // A failure on close fails the run.
        let probe = SmokeProbe::<tauri::test::MockRuntime>::new(SmokeArgs {
            dir: dir.path().to_path_buf(),
        });
        probe.with(|r| r.library_opened = true);
        probe.window_created();
        probe.page_loaded("/");
        probe.saw_command("list_bands");
        probe.library_closed(false, Some("disk".into()));
        assert_eq!(probe.finish(), 1);
    }
}
