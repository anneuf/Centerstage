//! Typed sync errors. Every variant is something the caller can act on (retry later, sign in
//! again, merge, show "unexpected change", ...). Messages never contain credentials: remote URLs
//! never carry user info (see [`crate::RemoteUrl`]) and libgit2 messages pass [`redact`].

use std::fmt;
use std::io;
use std::path::PathBuf;

use cs_repo_format::ImportError;

use crate::CommitId;

/// Why a sync operation failed. Nothing local is lost in any of these cases: local commits, the
/// working files and the sync state stay as they were before the failed step.
#[derive(Debug)]
#[non_exhaustive]
pub enum SyncError {
    /// The remote address is not allowed (wrong scheme, user info, query, ...).
    InvalidRemote(String),
    /// The Git configuration (`url.<base>.insteadOf`) would send the operation to another
    /// address than the band library's. Refused, so a token never goes to another host.
    RemoteUrlRewritten,
    /// The directory is not a band library working copy created by this crate.
    NotALibrary { path: PathBuf, reason: String },
    /// `init`/`clone` target exists and is not an empty directory.
    DirectoryNotEmpty(PathBuf),
    /// The host asked for credentials and the caller has none for it.
    AuthenticationRequired,
    /// The host refused the credentials (expired or revoked token).
    AuthenticationFailed,
    /// Credentials were sent and the operation failed before any transfer with an error that
    /// does not say why. git2 on WinHTTP reports a refused, revoked or under-scoped token as
    /// `failed to parse supported auth schemes` instead of HTTP 401 (M4.1 spike). The caller
    /// confirms with the host API (`GET /api/v1/user`: 401 → refresh once → sign in again;
    /// 200 → treat as [`SyncError::Network`]). The detail is redacted.
    AuthenticationMaybeFailed(String),
    /// The host answered 403/404: no access (any more) or no such library.
    AccessDenied,
    /// The TLS certificate was refused (system trust store; self-signed servers are refused).
    Tls(String),
    /// Network failure (offline, timeout, connection reset, unexpected HTTP status).
    Network(String),
    /// The band library's local files could not be read or written: disk full, no
    /// permission, or a file held by another program (libgit2 `Locked`, file system and OS
    /// errors about files). Not a connection problem; retrying later may help. Message
    /// redacted.
    LocalStorage(String),
    /// The server refused the request as too large (HTTP 413, reverse proxy limit).
    ServerRefusedSize,
    /// The server refused an upload holding only this one asset as too large (HTTP 413 for a
    /// batch of one, ADR-0019 §2.2): the asset cannot reach this host until its size limit is
    /// raised. Nothing local changed; asset batches pushed before stay on the host (harmless).
    AssetTooLargeForServer { path: String, size_bytes: u64 },
    /// Cancelled by the caller (cancel flag or progress callback).
    Cancelled,
    /// A fetch received more than `limit_bytes` (threat model T18: a hostile or broken host
    /// cannot fill the disk). Objects received so far stay unreferenced; nothing else changed.
    DownloadTooLarge { limit_bytes: u64 },
    /// Push race: the remote branch has commits the local branch does not contain. Fetch,
    /// merge, then push again ([`crate::push_with_retry`]).
    NonFastForward,
    /// The host refused the push for another reason (protected branch, server hook, ...).
    PushRejected(String),
    /// The remote branch no longer descends from the last seen remote head (force push,
    /// branch deleted or reset, host compromise). Nothing was adopted or overwritten.
    RemoteRewritten {
        last_seen: CommitId,
        remote: Option<CommitId>,
    },
    /// The local branch does not contain the last seen remote head: merge before pushing.
    NeedsMerge {
        local: CommitId,
        last_seen: CommitId,
    },
    /// The push race persisted for every attempt; the local commit is kept.
    RetryExhausted { attempts: u32 },
    /// The fetched remote content cannot be read at all (no manifest, other band, ...).
    /// Nothing was adopted.
    RemoteContentRejected {
        commit: CommitId,
        reason: ImportError,
    },
    /// The fetched remote content exceeds the barrier limits (entries, record bytes).
    /// Nothing was adopted.
    RemoteTooLarge { commit: CommitId, reason: String },
    /// The local branch moved while a commit was being prepared (compare-and-swap failed).
    LocalHeadMoved {
        expected: Option<CommitId>,
        found: Option<CommitId>,
    },
    /// Invalid input to a commit (empty message, asset bytes not matching their hash, ...).
    InvalidCommit(String),
    /// A commit ID that is not in the local object store.
    UnknownCommit(CommitId),
    /// The sync state file is unreadable or belongs to something else.
    StateFile { path: PathBuf, reason: String },
    /// File system error.
    Io { context: String, source: io::Error },
    /// Any other libgit2 error (message redacted).
    Git(String),
    /// Another sync of this band library is running (this process or another one).
    Busy,
    /// The merged library is invalid in a way the merge cannot repair (M4.2b staging
    /// validation). Nothing was committed or published; the library stays as it was.
    MergeInvalid { issues: Vec<String> },
    /// The local library (database or asset store) failed (message from the caller).
    Local(String),
    /// Local edits kept arriving while the merge result was being published; it is completed
    /// by the next sync (nothing is lost: the merge commit stays, the edits stay in the
    /// database).
    LocalBusy,
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use SyncError as E;
        match self {
            E::InvalidRemote(why) => write!(f, "remote address refused: {why}"),
            E::RemoteUrlRewritten => write!(
                f,
                "the Git configuration rewrites the remote address (url.*.insteadOf); refused"
            ),
            E::NotALibrary { path, reason } => {
                write!(f, "{} is not a band library copy: {reason}", path.display())
            }
            E::DirectoryNotEmpty(p) => write!(f, "{} exists and is not empty", p.display()),
            E::AuthenticationRequired => write!(f, "the host requires sign-in"),
            E::AuthenticationFailed => write!(f, "the host refused the sign-in"),
            E::AuthenticationMaybeFailed(m) => {
                write!(f, "the host may have refused the sign-in: {m}")
            }
            E::AccessDenied => write!(f, "no access to the band library on the host"),
            E::Tls(m) => write!(f, "TLS certificate refused: {m}"),
            E::Network(m) => write!(f, "network error: {m}"),
            E::LocalStorage(m) => write!(f, "the band library's local files: {m}"),
            E::ServerRefusedSize => write!(f, "the server refused the upload (too large)"),
            E::AssetTooLargeForServer { path, size_bytes } => write!(
                f,
                "the server refused the file {path} ({size_bytes} bytes) as too large"
            ),
            E::Cancelled => write!(f, "cancelled"),
            E::DownloadTooLarge { limit_bytes } => write!(
                f,
                "the download was stopped: more than {} MiB",
                limit_bytes / (1024 * 1024)
            ),
            E::NonFastForward => write!(f, "the remote has newer changes (fetch and merge first)"),
            E::PushRejected(m) => write!(f, "the host refused the upload: {m}"),
            E::RemoteRewritten { last_seen, remote } => match remote {
                Some(r) => write!(
                    f,
                    "the remote history was rewritten: {r} does not descend from {last_seen}"
                ),
                None => write!(
                    f,
                    "the remote branch was deleted (last seen at {last_seen})"
                ),
            },
            E::NeedsMerge { local, last_seen } => write!(
                f,
                "local commit {local} does not contain the remote head {last_seen}: merge first"
            ),
            E::RetryExhausted { attempts } => {
                write!(
                    f,
                    "the remote kept changing; gave up after {attempts} attempts"
                )
            }
            E::RemoteContentRejected { commit, reason } => {
                write!(f, "remote commit {commit} cannot be read: {reason}")
            }
            E::RemoteTooLarge { commit, reason } => {
                write!(f, "remote commit {commit} exceeds the limits: {reason}")
            }
            E::LocalHeadMoved { expected, found } => write!(
                f,
                "the local branch moved (expected {}, found {})",
                opt(expected.as_ref()),
                opt(found.as_ref())
            ),
            E::InvalidCommit(m) => write!(f, "invalid commit: {m}"),
            E::UnknownCommit(c) => write!(f, "unknown commit {c}"),
            E::StateFile { path, reason } => {
                write!(f, "sync state file {}: {reason}", path.display())
            }
            E::Io { context, source } => write!(f, "{context}: {source}"),
            E::Git(m) => write!(f, "git: {m}"),
            E::Busy => write!(f, "another synchronization of this band library is running"),
            E::MergeInvalid { issues } => {
                write!(f, "the merged band library is invalid: ")?;
                for (i, issue) in issues.iter().take(5).enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(f, "{issue}")?;
                }
                if issues.len() > 5 {
                    write!(f, "; and {} more", issues.len() - 5)?;
                }
                Ok(())
            }
            E::Local(m) => write!(f, "local library: {m}"),
            E::LocalBusy => write!(
                f,
                "local edits kept changing the library during the sync; completed next time"
            ),
        }
    }
}

fn opt(c: Option<&CommitId>) -> String {
    c.map_or_else(|| "none".to_owned(), ToString::to_string)
}

impl std::error::Error for SyncError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SyncError::Io { source, .. } => Some(source),
            SyncError::RemoteContentRejected { reason, .. } => Some(reason),
            _ => None,
        }
    }
}

pub(crate) fn io_err(context: impl Into<String>) -> impl FnOnce(io::Error) -> SyncError {
    let context = context.into();
    move |source| SyncError::Io { context, source }
}

/// Removes user info from anything that looks like a URL (`scheme://user:secret@host` →
/// `scheme://***@host`) and truncates. Applied to every libgit2 / server message.
#[must_use]
pub fn redact(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(i) = rest.find("://") {
        let (head, tail) = rest.split_at(i + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .unwrap_or(tail.len());
        let authority = &tail[..end];
        match authority.rfind('@') {
            Some(at) => {
                out.push_str("***");
                out.push_str(&authority[at..]);
            }
            None => out.push_str(authority),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    const MAX: usize = 500;
    if out.len() > MAX {
        let mut cut = MAX;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push('…');
    }
    out
}

/// Maps a libgit2 error to a typed error (best effort on HTTP status texts).
pub(crate) fn from_git(e: &git2::Error) -> SyncError {
    use git2::{ErrorClass, ErrorCode};
    let msg = redact(e.message());
    let lower = msg.to_ascii_lowercase();
    match e.code() {
        // A lock file (`<ref>.lock`, `index.lock`, …) held by someone else: local contention.
        ErrorCode::Locked => return SyncError::LocalStorage(msg),
        ErrorCode::Auth => return SyncError::AuthenticationFailed,
        ErrorCode::Certificate => return SyncError::Tls(msg),
        ErrorCode::NotFastForward => return SyncError::NonFastForward,
        _ => {}
    }
    if lower.contains("status code: 401") || lower.contains("authentication replays") {
        return SyncError::AuthenticationFailed;
    }
    if lower.contains("status code: 403") || lower.contains("status code: 404") {
        return SyncError::AccessDenied;
    }
    if lower.contains("status code: 413") {
        return SyncError::ServerRefusedSize;
    }
    match e.class() {
        ErrorClass::Ssl => SyncError::Tls(msg),
        ErrorClass::Filesystem => SyncError::LocalStorage(msg),
        // libgit2 reports both file system failures and some transport failures (WinHTTP,
        // socket connect) with class `Os`; only the latter are network errors.
        ErrorClass::Os if is_local_os_error(&lower) => SyncError::LocalStorage(msg),
        ErrorClass::Net | ErrorClass::Http | ErrorClass::Os => SyncError::Network(msg),
        _ => SyncError::Git(msg),
    }
}

/// Whether a (lowercased) libgit2 `Os` message is about local files. File errors name a
/// file or a quoted path (`failed to lock file '…' for writing`, `could not open '…'`,
/// `failed to make directory '…'`) or an OS file condition; transport errors do neither
/// (`failed to connect to host`, `failed to send request`, `failed to receive response`).
fn is_local_os_error(lower: &str) -> bool {
    const MARKERS: &[&str] = &[
        "'",
        "file",
        "directory",
        "lock file",
        ".lock",
        " locked",
        "disk",
        "no space",
        "permission",
        "access is denied",
        "read-only",
        "being used by another process",
    ];
    MARKERS.iter().any(|m| lower.contains(m))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn redact_strips_user_info() {
        assert_eq!(
            redact("failed https://bob:tok3n@git.example.org/a/b.git x"),
            "failed https://***@git.example.org/a/b.git x"
        );
        assert_eq!(
            redact("https://git.example.org/a"),
            "https://git.example.org/a"
        );
        assert_eq!(redact("no url here"), "no url here");
        assert_eq!(
            redact("'https://x:y@h' and http://u@h2/p"),
            "'https://***@h' and http://***@h2/p"
        );
        let long = "x".repeat(2000);
        assert!(redact(&long).chars().count() <= 501);
    }

    #[test]
    fn maps_http_status_texts() {
        let e = git2::Error::new(
            git2::ErrorCode::GenericError,
            git2::ErrorClass::Http,
            "unexpected http status code: 404",
        );
        assert!(matches!(from_git(&e), SyncError::AccessDenied));
        let e = git2::Error::new(
            git2::ErrorCode::GenericError,
            git2::ErrorClass::Http,
            "unexpected http status code: 413",
        );
        assert!(matches!(from_git(&e), SyncError::ServerRefusedSize));
        let e = git2::Error::new(
            git2::ErrorCode::Auth,
            git2::ErrorClass::Http,
            "authentication required",
        );
        assert!(matches!(from_git(&e), SyncError::AuthenticationFailed));
        let e = git2::Error::new(
            git2::ErrorCode::GenericError,
            git2::ErrorClass::Net,
            "failed to resolve address",
        );
        assert!(matches!(from_git(&e), SyncError::Network(_)));
    }

    #[test]
    fn local_file_errors_are_not_network_errors() {
        let local = |code, class, msg: &str| from_git(&git2::Error::new(code, class, msg));
        let e = local(
            git2::ErrorCode::Locked,
            git2::ErrorClass::Os,
            "failed to lock file 'C:/x/.git/refs/heads/main.lock' for writing",
        );
        assert!(matches!(e, SyncError::LocalStorage(_)), "{e:?}");
        let e = local(
            git2::ErrorCode::GenericError,
            git2::ErrorClass::Os,
            "could not open 'C:/x/.git/objects/pack/tmp_pack_x': There is not enough space on the disk.",
        );
        assert!(matches!(e, SyncError::LocalStorage(_)), "{e:?}");
        let e = local(
            git2::ErrorCode::GenericError,
            git2::ErrorClass::Filesystem,
            "failed to make directory",
        );
        assert!(matches!(e, SyncError::LocalStorage(_)), "{e:?}");
        assert!(e.to_string().contains("local files"));
        // Transport failures that libgit2 reports with class `Os` stay network errors.
        for msg in [
            "failed to connect to host",
            "failed to send request: The operation timed out",
            "failed to receive response: The connection with the server was terminated abnormally",
            "failed to connect to git.example.org: Connection refused",
            "failed to send request: the connection was blocked",
        ] {
            let e = local(git2::ErrorCode::GenericError, git2::ErrorClass::Os, msg);
            assert!(matches!(e, SyncError::Network(_)), "{msg}: {e:?}");
        }
    }
}
