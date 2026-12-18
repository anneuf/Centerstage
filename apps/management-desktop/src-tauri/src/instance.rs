//! Single-instance guard (M3.1b, M3.1 security review finding 3).
//!
//! One app process per data dir: the process holds an exclusive OS file lock on
//! `<data_dir>/instance.lock` ([`InstanceLock`]) for its whole lifetime. A second start finds
//! the lock taken, tells the user that Centerstage is already running and exits; it never
//! opens the library.
//!
//! - **No IPC surface:** the guard is a plain file lock (`std::fs::File::try_lock`: `flock` on
//!   Linux/macOS, `LockFileEx` on Windows). No socket, pipe, D-Bus name or window message, no
//!   Tauri plugin, no webview command or permission. The existing window is therefore not
//!   focused (that would need a channel between the two processes).
//! - **Crash-safe:** the OS releases the lock when the process ends, also after a crash or
//!   power cut; a lock file left behind is reused, never a reason to refuse the start.
//! - **Why the import temp cleanup is safe now:** asset temp files live only below the data
//!   dir, only the lock holder writes there, and it runs one import at a time (`busy`). So
//!   every `*.cs-tmp` file that `assets::remove_stale_temps` finds at the start of an import
//!   belongs to an interrupted earlier process, never to a live one.

use std::fmt;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Name of the lock file in the data dir.
pub const LOCK_FILE: &str = "instance.lock";

/// The held lock; dropping it (or ending the process) releases it.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
    path: PathBuf,
}

/// Why the lock could not be taken.
#[derive(Debug)]
pub enum LockError {
    /// Another process holds the lock: Centerstage already runs on this data dir.
    AlreadyRunning,
    /// The lock file cannot be created or locked (I/O error, unsupported file system).
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyRunning => f.write_str("Centerstage is already running"),
            Self::Io { path, source } => {
                write!(f, "cannot lock {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for LockError {}

/// A second start on a data dir that a running process holds ([`LockError::AlreadyRunning`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlreadyRunning;

impl InstanceLock {
    /// Takes the lock in `data_dir` (created if missing) without waiting.
    pub fn acquire(data_dir: &Path) -> Result<Self, LockError> {
        let path = data_dir.join(LOCK_FILE);
        let io_err = |source| LockError::Io {
            path: path.clone(),
            source,
        };
        std::fs::create_dir_all(data_dir).map_err(io_err)?;
        // No truncation before the lock is held: the file may belong to the running instance.
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(io_err)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(LockError::AlreadyRunning),
            Err(TryLockError::Error(e)) => return Err(io_err(e)),
        }
        // The process ID is informational only (support; on Windows readable only after the
        // lock is released); the lock itself is the guard.
        file.set_len(0).map_err(io_err)?;
        (&file)
            .write_all(format!("{}\n", std::process::id()).as_bytes())
            .map_err(io_err)?;
        Ok(Self { _file: file, path })
    }

    /// The lock file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// The message of a refused second start, per UI language (ADR-0016; fr/it/es are drafts –
/// native-speaker review required before release). The second process has no UI and cannot
/// read the language chosen in the first one (webview `localStorage`), so it uses the OS UI
/// language ([`message_locale`]).
pub const ALREADY_RUNNING: [(&str, &str); 5] = [
    (
        "en",
        "Centerstage is already running. Please use the open window.",
    ),
    (
        "de",
        "Centerstage läuft bereits. Bitte das offene Fenster verwenden.",
    ),
    (
        "fr",
        "Centerstage est déjà ouvert. Utilisez la fenêtre ouverte.",
    ),
    (
        "it",
        "Centerstage è già in esecuzione. Usa la finestra aperta.",
    ),
    ("es", "Centerstage ya está abierto. Usa la ventana abierta."),
];

/// Maps an OS locale tag (`de-DE`, `fr_CH.UTF-8`, `C`, ...) to one of the five UI language
/// codes; anything else (or nothing) is English.
#[must_use]
pub fn message_locale(os_locale: Option<&str>) -> &'static str {
    let lang = os_locale
        .unwrap_or("")
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    ALREADY_RUNNING
        .iter()
        .map(|(code, _)| *code)
        .find(|code| *code == lang)
        .unwrap_or("en")
}

/// The text of the "already running" dialog in the given UI language (English if unknown).
#[must_use]
pub fn already_running_text(locale: &str) -> &'static str {
    ALREADY_RUNNING
        .iter()
        .find(|(code, _)| *code == locale)
        .map_or(ALREADY_RUNNING[0].1, |(_, text)| *text)
}

/// Tells the user that Centerstage already runs: stderr and a native message box (blocks until
/// closed). Called by the second process before it exits.
pub fn report_already_running() {
    let locale = message_locale(sys_locale::get_locale().as_deref());
    let text = already_running_text(locale);
    eprintln!("{text}");
    let _ = rfd::MessageDialog::new()
        .set_title("Centerstage")
        .set_description(text)
        .set_level(rfd::MessageLevel::Info)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_lock_on_the_same_data_dir_is_refused_until_the_first_is_released() {
        let tmp = tempfile::tempdir().expect("tmp");
        let dir = tmp.path().join("data");
        let first = InstanceLock::acquire(&dir).expect("first instance");
        assert_eq!(first.path(), dir.join(LOCK_FILE));
        // A second handle (separate open file description) in the same process is refused,
        // exactly like a second process.
        assert!(matches!(
            InstanceLock::acquire(&dir),
            Err(LockError::AlreadyRunning)
        ));
        assert!(matches!(
            InstanceLock::acquire(&dir),
            Err(LockError::AlreadyRunning)
        ));
        drop(first);
        let again = InstanceLock::acquire(&dir).expect("lock released on drop");
        drop(again);
    }

    #[test]
    fn a_leftover_lock_file_does_not_block_the_start() {
        let tmp = tempfile::tempdir().expect("tmp");
        // As after a crash or power cut: the file exists, nobody holds the lock.
        std::fs::write(tmp.path().join(LOCK_FILE), b"4242\n").expect("leftover");
        let lock = InstanceLock::acquire(tmp.path()).expect("leftover file reused");
        let path = lock.path().to_path_buf();
        // Windows locks are mandatory (nobody else may read a locked range): read after release.
        drop(lock);
        let content = std::fs::read_to_string(path).expect("read");
        assert_eq!(content, format!("{}\n", std::process::id()));
    }

    #[test]
    fn different_data_dirs_do_not_block_each_other() {
        let tmp = tempfile::tempdir().expect("tmp");
        let a = InstanceLock::acquire(&tmp.path().join("a")).expect("a");
        let b = InstanceLock::acquire(&tmp.path().join("b")).expect("b");
        drop((a, b));
    }

    #[test]
    fn a_data_dir_that_cannot_be_created_is_an_io_error() {
        let tmp = tempfile::tempdir().expect("tmp");
        let file = tmp.path().join("file");
        std::fs::write(&file, b"x").expect("file");
        let err = InstanceLock::acquire(&file.join("data")).expect_err("not a dir");
        assert!(matches!(err, LockError::Io { .. }), "{err}");
    }

    #[test]
    fn the_already_running_message_has_every_ui_language() {
        let langs: Vec<&str> = ALREADY_RUNNING.iter().map(|(l, _)| *l).collect();
        assert_eq!(langs, ["en", "de", "fr", "it", "es"]);
        for (code, text) in ALREADY_RUNNING {
            assert!(text.starts_with("Centerstage "));
            assert_eq!(already_running_text(code), text);
            assert_eq!(text.lines().count(), 1);
        }
        assert_eq!(already_running_text("xx"), ALREADY_RUNNING[0].1);
    }

    #[test]
    fn os_locales_map_to_one_of_the_five_languages_else_english() {
        let cases = [
            (Some("de-DE"), "de"),
            (Some("de"), "de"),
            (Some("DE-at"), "de"),
            (Some("fr_CH.UTF-8"), "fr"),
            (Some("fr-CA"), "fr"),
            (Some("it_IT@euro"), "it"),
            (Some("es-419"), "es"),
            (Some("en-GB"), "en"),
            (Some(""), "en"),
            (None, "en"),
            (Some("C"), "en"),
            (Some("POSIX"), "en"),
            (Some("C.UTF-8"), "en"),
            (Some("pt-BR"), "en"),
            (Some("zh-Hans"), "en"),
            (Some("zh-Hans-CN"), "en"),
            (Some("des"), "en"),
            (Some("-de"), "en"),
        ];
        for (input, want) in cases {
            assert_eq!(message_locale(input), want, "{input:?}");
        }
    }
}
