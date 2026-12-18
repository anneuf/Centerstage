//! The network side of sync: the [`Transport`] trait and its `git2` implementation.
//!
//! A transport moves objects and reads/updates the remote branch, nothing else. It never
//! touches the local branch, the tracking ref or the state file; [`crate::fetch`] and
//! [`crate::push`] do that after their checks. Every operation is safe to repeat after an
//! interruption: a fetch only writes objects and the quarantine ref, a push is fast-forward
//! only and a no-op when the remote already has the commit.
//!
//! # Timeouts and cancel (M4.8 H1)
//!
//! libgit2 cannot be interrupted while it waits for the server: on Windows it talks HTTP(S)
//! through WinHTTP with an infinite receive timeout (libgit2's own timeout options apply only
//! to its socket streams on Linux/macOS), and its callbacks only run when data arrives. So
//! [`Git2Transport`] runs every network call on a worker thread and watches it from the
//! calling thread: the call returns [`SyncError::Cancelled`] as soon as the cancel flag is set
//! and [`SyncError::Network`] when the server stays silent for longer than the timeouts
//! ([`set_network_timeouts`]; connect 15 s plus 60 s before the first sign of life, then
//! 60 s between signs of life). A worker left behind this way is told to stop at its next
//! callback and otherwise blocks until the connection ends; it cannot harm the working copy:
//! it fetches into its own temporary ref (never the quarantine ref) and a late push is
//! fast-forward only and checked against the last seen head (a repeat of the same push is a
//! no-op). At most [`MAX_HANGING_WORKERS`] such workers may exist; then network calls are
//! refused with [`SyncError::Network`] until they end (restarting the app ends them).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use git2::{
    AutotagOption, CertificateCheckStatus, Cred, CredentialType, Direction, FetchOptions,
    FetchPrune, PushOptions, RemoteCallbacks, RemoteRedirect, Repository,
};

use crate::error::{from_git, redact};
use crate::remote::{CredentialSource, decide_credentials};
use crate::repo::{FETCHED_REF, LOCAL_REF, UPLOAD_REF};
use crate::{CommitId, LibraryRepo, RemoteUrl, SyncError};

/// Fetch source; the destination is a per-call temporary ref under [`FETCHING_PREFIX`].
const FETCH_SRC: &str = "refs/heads/main";
/// Temporary fetch destinations (one per call; a worker abandoned after a stall can never
/// write the quarantine ref).
const FETCHING_PREFIX: &str = "refs/cs-sync/fetching/";
/// Push destination; refspecs have no `+`, so a push is fast-forward only.
const PUSH_DST: &str = "refs/heads/main";

/// Default limit for establishing a connection.
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Default limit for a server that stops answering (no data, no progress).
pub const DEFAULT_SERVER_TIMEOUT: Duration = Duration::from_secs(60);
/// Default hard cap of the bytes one fetch may receive (threat model T18).
pub const DEFAULT_MAX_FETCH_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// Workers abandoned after a stall or a cancel that may still be blocked in libgit2.
pub const MAX_HANGING_WORKERS: usize = 16;
/// How often the calling thread looks at the cancel flag and the worker's signs of life.
const POLL: Duration = Duration::from_millis(50);

static CONNECT_TIMEOUT_MS: AtomicU64 = AtomicU64::new(15_000);
static SERVER_TIMEOUT_MS: AtomicU64 = AtomicU64::new(60_000);
static HANGING: AtomicUsize = AtomicUsize::new(0);
static FETCH_SEQ: AtomicU64 = AtomicU64::new(0);

/// Sets the process-wide network timeouts of [`Git2Transport`] (defaults
/// [`DEFAULT_CONNECT_TIMEOUT`] and [`DEFAULT_SERVER_TIMEOUT`]). Safe to call at any time
/// (tests use short values); it affects calls started afterwards. Values below 1 ms count as
/// 1 ms.
pub fn set_network_timeouts(connect: Duration, server: Duration) {
    let ms = |d: Duration| u64::try_from(d.as_millis()).unwrap_or(u64::MAX).max(1);
    CONNECT_TIMEOUT_MS.store(ms(connect), Ordering::SeqCst);
    SERVER_TIMEOUT_MS.store(ms(server), Ordering::SeqCst);
}

/// The current network timeouts `(connect, server)`.
#[must_use]
pub fn network_timeouts() -> (Duration, Duration) {
    (
        Duration::from_millis(CONNECT_TIMEOUT_MS.load(Ordering::SeqCst)),
        Duration::from_millis(SERVER_TIMEOUT_MS.load(Ordering::SeqCst)),
    )
}

/// Network calls abandoned after a stall or a cancel whose worker has not ended yet.
#[must_use]
pub fn hanging_workers() -> usize {
    HANGING.load(Ordering::SeqCst)
}

/// Network operations on a band library's remote. Object-safe, so the sync logic can run
/// against another implementation (the git CLI as test oracle, ADR-0011, or a fault-injecting
/// test double).
pub trait Transport {
    /// The current head of the remote branch (`None`: the remote has no `main`), without
    /// downloading objects.
    fn remote_head(&self, repo: &LibraryRepo) -> Result<Option<CommitId>, SyncError>;

    /// Downloads the remote branch's objects and points the quarantine ref
    /// `refs/cs-sync/fetched/main` at its head (removed first; `None`: the remote has no
    /// `main`). No other ref changes.
    fn fetch(&self, repo: &LibraryRepo) -> Result<Option<CommitId>, SyncError>;

    /// [`Transport::fetch`] that stops with [`SyncError::DownloadTooLarge`] once more than
    /// `max_bytes` were received. The default ignores the limit (test doubles); the production
    /// transport enforces it.
    fn fetch_limited(
        &self,
        repo: &LibraryRepo,
        max_bytes: u64,
    ) -> Result<Option<CommitId>, SyncError> {
        let _ = max_bytes;
        self.fetch(repo)
    }

    /// Pushes `commit` to the remote branch, fast-forward only. `commit` is the local branch's
    /// head, or the asset batch commit of `refs/cs-sync/upload/main` ([`crate::push_batched`]);
    /// anything else is [`SyncError::LocalHeadMoved`]. Refuses with [`SyncError::RemoteRewritten`] when the remote branch does not
    /// descend from `last_seen` (deleted, reset, force-pushed) and with
    /// [`SyncError::NonFastForward`] when it has commits `commit` does not contain.
    fn push(
        &self,
        repo: &LibraryRepo,
        commit: &CommitId,
        last_seen: Option<&CommitId>,
    ) -> Result<(), SyncError>;
}

/// Transfer progress reported during fetch and push (for "Uploading 12 of 80 MB").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferProgress {
    /// Fetch: objects received / total, bytes received.
    Receiving {
        objects: usize,
        total_objects: usize,
        bytes: usize,
    },
    /// Push: objects sent / total, bytes sent.
    Sending {
        objects: usize,
        total_objects: usize,
        bytes: usize,
    },
}

type ProgressFn = dyn Fn(TransferProgress) + Send + Sync;
type Credentials = dyn CredentialSource + Send + Sync;

/// The production transport: libgit2 via `git2`.
///
/// - HTTPS with username + token from the [`CredentialSource`] (`Cred::userpass_plaintext`),
///   only for the remote's own scheme and host, once per operation.
/// - TLS verified by libgit2 against the system trust store; an invalid or self-signed
///   certificate fails the operation ([`SyncError::Tls`]). Development builds only: an
///   explicit per-host pin of the server's leaf certificate
///   ([`Git2Transport::pin_certificate`]) for the development Gitea (self-signed, M4.1 V12).
/// - A failure right after credentials were sent that says nothing specific becomes
///   [`SyncError::AuthenticationMaybeFailed`] (WinHTTP reports no 401, M4.1 spike).
/// - No redirects (`RemoteRedirect::None`), no tags, no `FETCH_HEAD`, no pruning, no proxy
///   (libgit2's default; the system proxy is not used – revisit if a tester needs one).
/// - Timeouts and a cancel flag that also stop a call blocked in libgit2 (module
///   documentation). A push cancelled during its upload returns at once; the abandoned upload
///   may still complete (fast-forward only, harmless: the next sync sees the commit).
/// - A fetch receives at most [`DEFAULT_MAX_FETCH_BYTES`]
///   ([`Git2Transport::with_max_fetch_bytes`], [`Transport::fetch_limited`]).
pub struct Git2Transport {
    credentials: Option<Arc<Credentials>>,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<Arc<ProgressFn>>,
    pins: Arc<Vec<CertificatePin>>,
    max_fetch_bytes: u64,
}

impl Default for Git2Transport {
    fn default() -> Self {
        Self {
            credentials: None,
            cancel: None,
            progress: None,
            pins: Arc::new(Vec::new()),
            max_fetch_bytes: DEFAULT_MAX_FETCH_BYTES,
        }
    }
}

/// A pinned leaf certificate: SHA-256 of its DER bytes, for one `host[:port]`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CertificatePin {
    authority: String,
    sha256_hex: String,
}

impl std::fmt::Debug for Git2Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Git2Transport")
            .field("credentials", &self.credentials.is_some())
            .field("cancel", &self.cancel.is_some())
            .field("max_fetch_bytes", &self.max_fetch_bytes)
            .finish_non_exhaustive()
    }
}

impl Git2Transport {
    /// A transport without credentials (enough for local remotes).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Credentials for HTTPS remotes (asked for on the transport's worker thread).
    #[must_use]
    pub fn with_credentials(mut self, source: Box<Credentials>) -> Self {
        self.credentials = Some(Arc::from(source));
        self
    }

    /// A cancel flag; setting it to `true` stops the running operation promptly, also while
    /// libgit2 waits for the server ([`SyncError::Cancelled`]).
    #[must_use]
    pub fn with_cancel_flag(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancel = Some(flag);
        self
    }

    /// A progress observer (called on the transport's worker thread, keep it short).
    #[must_use]
    pub fn with_progress(mut self, f: Box<ProgressFn>) -> Self {
        self.progress = Some(Arc::from(f));
        self
    }

    /// The most bytes a plain [`Transport::fetch`] may receive (default
    /// [`DEFAULT_MAX_FETCH_BYTES`]).
    #[must_use]
    pub fn with_max_fetch_bytes(mut self, max_bytes: u64) -> Self {
        self.max_fetch_bytes = max_bytes;
        self
    }

    /// **Development builds only** (refused in release builds): accept the server at
    /// `authority` (`host[:port]`, as in the remote address) when its leaf certificate's DER
    /// bytes have SHA-256 `sha256_hex` (64 hex characters), even if the system trust store
    /// refuses it. Only for that host; every other certificate is still verified normally.
    /// For the self-signed development Gitea (M4.1 V12); a dev CA in the dev machines' trust
    /// stores makes this unnecessary.
    pub fn pin_certificate(mut self, authority: &str, sha256_hex: &str) -> Result<Self, SyncError> {
        if !cfg!(debug_assertions) {
            return Err(SyncError::InvalidRemote(
                "certificate pinning is a development-build feature".into(),
            ));
        }
        let hex = sha256_hex.to_ascii_lowercase().replace(':', "");
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(SyncError::InvalidRemote(
                "a certificate pin is a SHA-256 in hex (64 characters)".into(),
            ));
        }
        let probe = crate::RemoteUrl::parse(
            &format!("https://{authority}/x"),
            crate::RemotePolicy::HTTPS_ONLY,
        )?;
        let authority = probe.authority().unwrap_or_default().to_owned();
        Arc::make_mut(&mut self.pins).push(CertificatePin {
            authority,
            sha256_hex: hex,
        });
        Ok(self)
    }

    fn cancelled(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|f| f.load(Ordering::SeqCst))
    }

    /// The state a worker needs (everything owned, `Send`).
    fn worker(&self, repo: &LibraryRepo, max_fetch_bytes: u64) -> Worker {
        Worker {
            remote: repo.remote().clone(),
            git_dir: repo.git_dir().to_path_buf(),
            credentials: self.credentials.clone(),
            cancel: self.cancel.clone(),
            progress: self.progress.clone(),
            pins: Arc::clone(&self.pins),
            max_fetch_bytes,
            alive: Arc::new(AtomicU64::new(0)),
            abandoned: Arc::new(AtomicBool::new(false)),
        }
    }

    fn fetch_into_quarantine(
        &self,
        repo: &LibraryRepo,
        max_bytes: u64,
    ) -> Result<Option<CommitId>, SyncError> {
        if self.cancelled() {
            return Err(SyncError::Cancelled);
        }
        repo.network_remote()?; // the `insteadOf` check before anything else
        repo.delete_ref(FETCHED_REF)?;
        delete_stale_fetch_refs(repo.git());
        let tmp_ref = format!(
            "{FETCHING_PREFIX}{}-{}",
            std::process::id(),
            FETCH_SEQ.fetch_add(1, Ordering::SeqCst)
        );
        let fetched = watch(self.worker(repo, max_bytes), move |w| w.fetch(&tmp_ref))?;
        if let Some(head) = &fetched {
            repo.git()
                .reference(FETCHED_REF, head.oid(), true, "cs-sync fetch")
                .map_err(|e| from_git(&e))?;
        }
        Ok(fetched)
    }
}

/// Removes temporary fetch refs left by abandoned or killed fetches (best effort: an
/// abandoned worker may still be writing one; it is removed next time).
fn delete_stale_fetch_refs(git: &Repository) {
    let Ok(refs) = git.references_glob(&format!("{FETCHING_PREFIX}*")) else {
        return;
    };
    let names: Vec<String> = refs
        .flatten()
        .filter_map(|r| r.name().ok().map(str::to_owned))
        .collect();
    for n in names {
        if let Ok(mut r) = git.find_reference(&n) {
            let _ = r.delete();
        }
    }
}

/// Runs `op` on a worker thread and waits for it, returning early on cancel or a stall
/// (module documentation).
fn watch<T, F>(worker: Worker, op: F) -> Result<T, SyncError>
where
    T: Send + 'static,
    F: FnOnce(&Worker) -> Result<T, SyncError> + Send + 'static,
{
    if HANGING.load(Ordering::SeqCst) >= MAX_HANGING_WORKERS {
        return Err(SyncError::Network(
            "earlier connections to the server have not ended yet; try again later or \
             restart the app"
                .into(),
        ));
    }
    let alive = Arc::clone(&worker.alive);
    let abandoned = Arc::clone(&worker.abandoned);
    let cancel = worker.cancel.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("cs-sync-transport".into())
        .spawn(move || {
            let result = op(&worker);
            // Whoever sets the flag first decides: the watcher (abandoned, counted) or the
            // worker (finished in time).
            if worker.abandoned.swap(true, Ordering::SeqCst) {
                HANGING.fetch_sub(1, Ordering::SeqCst);
            }
            let _ = tx.send(result);
        })
        .map_err(|e| SyncError::Local(format!("cannot start the transport thread: {e}")))?;
    let (connect, server) = network_timeouts();
    let mut seen = 0;
    let mut since = Instant::now();
    loop {
        match rx.recv_timeout(POLL) {
            Ok(result) => return result,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(SyncError::Git("the transport thread stopped".into()));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        let now = alive.load(Ordering::SeqCst);
        if now != seen {
            seen = now;
            since = Instant::now();
        }
        let limit = if seen == 0 { connect + server } else { server };
        let error = if cancel.as_ref().is_some_and(|f| f.load(Ordering::SeqCst)) {
            SyncError::Cancelled
        } else if since.elapsed() > limit {
            SyncError::Network(format!(
                "the server did not answer within {} s",
                limit.as_secs()
            ))
        } else {
            continue;
        };
        if !abandoned.swap(true, Ordering::SeqCst) {
            HANGING.fetch_add(1, Ordering::SeqCst);
        } else if let Ok(result) = rx.try_recv() {
            // Finished just now.
            return result;
        }
        return Err(error);
    }
}

/// What one network call's worker thread owns.
struct Worker {
    remote: RemoteUrl,
    git_dir: PathBuf,
    credentials: Option<Arc<Credentials>>,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<Arc<ProgressFn>>,
    pins: Arc<Vec<CertificatePin>>,
    max_fetch_bytes: u64,
    /// Signs of life (incremented by every callback).
    alive: Arc<AtomicU64>,
    /// Set by the watcher when it gave up on this worker (callbacks stop the call).
    abandoned: Arc<AtomicBool>,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.abandoned.load(Ordering::SeqCst)
            || self
                .cancel
                .as_ref()
                .is_some_and(|f| f.load(Ordering::SeqCst))
    }

    fn tick(&self) {
        self.alive.fetch_add(1, Ordering::SeqCst);
    }

    fn report(&self, p: TransferProgress) {
        if let Some(f) = &self.progress {
            f(p);
        }
    }

    /// The working copy (own handle) and its remote, with the same `insteadOf` check as
    /// [`LibraryRepo::network_remote`].
    fn open(&self) -> Result<Repository, SyncError> {
        Repository::open(&self.git_dir).map_err(|e| from_git(&e))
    }

    fn remote<'r>(&self, git: &'r Repository) -> Result<git2::Remote<'r>, SyncError> {
        let r = git
            .remote_anonymous(self.remote.as_str())
            .map_err(|e| from_git(&e))?;
        if r.url().ok() != Some(self.remote.as_str()) || !matches!(r.pushurl(), Ok(None)) {
            return Err(SyncError::RemoteUrlRewritten);
        }
        Ok(r)
    }

    fn callbacks<'a>(&'a self, call: &'a Call) -> RemoteCallbacks<'a> {
        let mut cb = RemoteCallbacks::new();
        cb.credentials(move |url, _username_from_url, allowed| {
            self.tick();
            call.attempts.set(call.attempts.get() + 1);
            match decide_credentials(
                &self.remote,
                url,
                allowed.contains(CredentialType::USER_PASS_PLAINTEXT),
                call.attempts.get(),
                self.credentials
                    .as_deref()
                    .map(|c| c as &dyn CredentialSource),
            ) {
                Ok(c) => Cred::userpass_plaintext(&c.username, c.token.expose()),
                Err(e) => {
                    call.fail(e);
                    Err(git2::Error::from_str("credentials refused by cs-sync"))
                }
            }
        });
        cb.certificate_check(move |cert, host| {
            self.tick();
            let der = cert.as_x509().map(|x| x.data());
            if pin_accepts(&self.pins, &self.remote, host, der) {
                Ok(CertificateCheckStatus::CertificateOk)
            } else {
                Ok(CertificateCheckStatus::CertificatePassthrough)
            }
        });
        cb.transfer_progress(move |p| {
            self.tick();
            call.transferred.set(true);
            self.report(TransferProgress::Receiving {
                objects: p.received_objects(),
                total_objects: p.total_objects(),
                bytes: p.received_bytes(),
            });
            if u64::try_from(p.received_bytes()).unwrap_or(u64::MAX) > self.max_fetch_bytes {
                call.fail(SyncError::DownloadTooLarge {
                    limit_bytes: self.max_fetch_bytes,
                });
                return false;
            }
            if self.stopped() {
                call.fail(SyncError::Cancelled);
                return false;
            }
            true
        });
        cb.sideband_progress(move |_| {
            self.tick();
            if self.stopped() {
                call.fail(SyncError::Cancelled);
                return false;
            }
            true
        });
        cb.push_transfer_progress(move |current, total, bytes| {
            self.tick();
            call.transferred.set(true);
            self.report(TransferProgress::Sending {
                objects: current,
                total_objects: total,
                bytes,
            });
        });
        cb.push_update_reference(move |_refname, status| {
            self.tick();
            if let Some(msg) = status {
                *call.rejected.borrow_mut() = Some(redact(msg));
            }
            Ok(())
        });
        cb
    }

    /// The error to report for a failed libgit2 call: what a callback recorded first, else
    /// the mapped libgit2 error.
    fn error(&self, call: &Call, e: &git2::Error) -> SyncError {
        if let Some(f) = call.failure.borrow_mut().take() {
            return f;
        }
        if self.stopped() {
            return SyncError::Cancelled;
        }
        let mapped = from_git(e);
        match mapped {
            // Credentials went out and nothing was transferred: the host may have refused
            // them without a 401 (WinHTTP: "failed to parse supported auth schemes").
            SyncError::Network(m) | SyncError::Git(m)
                if call.attempts.get() > 0 && !call.transferred.get() =>
            {
                SyncError::AuthenticationMaybeFailed(m)
            }
            other => other,
        }
    }

    fn remote_head(&self) -> Result<Option<CommitId>, SyncError> {
        let git = self.open()?;
        let mut remote = self.remote(&git)?;
        let call = Call::default();
        let conn = remote
            .connect_auth(Direction::Fetch, Some(self.callbacks(&call)), None)
            .map_err(|e| self.error(&call, &e))?;
        let heads = conn.list().map_err(|e| self.error(&call, &e))?;
        Ok(heads
            .iter()
            .find(|h| h.name() == LOCAL_REF)
            .map(|h| CommitId::from_oid(h.oid())))
    }

    /// Fetches into `tmp_ref`, reads it and removes it again.
    fn fetch(&self, tmp_ref: &str) -> Result<Option<CommitId>, SyncError> {
        let git = self.open()?;
        let mut remote = self.remote(&git)?;
        let call = Call::default();
        let mut opts = FetchOptions::new();
        opts.remote_callbacks(self.callbacks(&call))
            .download_tags(AutotagOption::None)
            .update_fetchhead(false)
            .prune(FetchPrune::Off)
            .follow_redirects(RemoteRedirect::None);
        let refspec = format!("+{FETCH_SRC}:{tmp_ref}");
        let fetched = remote
            .fetch(&[refspec.as_str()], Some(&mut opts), None)
            .map_err(|e| self.error(&call, &e));
        drop(opts);
        let head = match git.refname_to_id(tmp_ref) {
            Ok(oid) => Some(CommitId::from_oid(oid)),
            Err(e) if e.code() == git2::ErrorCode::NotFound => None,
            Err(e) => return Err(from_git(&e)),
        };
        if let Ok(mut r) = git.find_reference(tmp_ref) {
            r.delete().map_err(|e| from_git(&e))?;
        }
        fetched?;
        if let Some(f) = call.failure.borrow_mut().take() {
            return Err(f);
        }
        Ok(head)
    }

    fn push(&self, src: &str, last_seen: Option<&CommitId>) -> Result<(), SyncError> {
        let git = self.open()?;
        let mut remote = self.remote(&git)?;
        let call = Call::default();
        let mut cb = self.callbacks(&call);
        cb.push_negotiation(|updates| {
            self.tick();
            if self.stopped() {
                call.fail(SyncError::Cancelled);
                return Err(git2::Error::from_str("cancelled"));
            }
            for u in updates {
                if u.dst_refname().ok() != Some(LOCAL_REF) {
                    continue;
                }
                if let Err(e) = check_update(&git, u.src(), u.dst(), last_seen) {
                    call.fail(e);
                    return Err(git2::Error::from_str("push refused by cs-sync"));
                }
            }
            Ok(())
        });
        let mut opts = PushOptions::new();
        opts.remote_callbacks(cb)
            .follow_redirects(RemoteRedirect::None);
        remote
            .push(&[format!("{src}:{PUSH_DST}")], Some(&mut opts))
            .map_err(|e| self.error(&call, &e))?;
        drop(opts);
        if let Some(f) = call.failure.borrow_mut().take() {
            return Err(f);
        }
        if let Some(msg) = call.rejected.borrow_mut().take() {
            let lower = msg.to_ascii_lowercase();
            return Err(
                if lower.contains("non-fast-forward")
                    || lower.contains("fetch first")
                    || lower.contains("stale info")
                {
                    SyncError::NonFastForward
                } else {
                    SyncError::PushRejected(msg)
                },
            );
        }
        Ok(())
    }
}

/// Per-operation callback state.
#[derive(Default)]
struct Call {
    attempts: Cell<u32>,
    transferred: Cell<bool>,
    failure: RefCell<Option<SyncError>>,
    rejected: RefCell<Option<String>>,
}

impl Call {
    fn fail(&self, e: SyncError) {
        let mut f = self.failure.borrow_mut();
        if f.is_none() {
            *f = Some(e);
        }
    }
}

impl Transport for Git2Transport {
    fn remote_head(&self, repo: &LibraryRepo) -> Result<Option<CommitId>, SyncError> {
        if self.cancelled() {
            return Err(SyncError::Cancelled);
        }
        repo.network_remote()?;
        watch(self.worker(repo, self.max_fetch_bytes), |w| w.remote_head())
    }

    fn fetch(&self, repo: &LibraryRepo) -> Result<Option<CommitId>, SyncError> {
        self.fetch_into_quarantine(repo, self.max_fetch_bytes)
    }

    fn fetch_limited(
        &self,
        repo: &LibraryRepo,
        max_bytes: u64,
    ) -> Result<Option<CommitId>, SyncError> {
        self.fetch_into_quarantine(repo, max_bytes)
    }

    fn push(
        &self,
        repo: &LibraryRepo,
        commit: &CommitId,
        last_seen: Option<&CommitId>,
    ) -> Result<(), SyncError> {
        let local = repo.local_head()?;
        let src = if local.as_ref() == Some(commit) {
            LOCAL_REF
        } else if repo.read_ref(UPLOAD_REF)?.as_ref() == Some(commit) {
            UPLOAD_REF
        } else {
            return Err(SyncError::LocalHeadMoved {
                expected: Some(commit.clone()),
                found: local,
            });
        };
        if self.cancelled() {
            return Err(SyncError::Cancelled);
        }
        repo.network_remote()?;
        let last_seen = last_seen.cloned();
        watch(self.worker(repo, self.max_fetch_bytes), move |w| {
            w.push(src, last_seen.as_ref())
        })
    }
}

/// The push negotiation rule: the remote's current head (`old`) must descend from the last
/// seen remote head (else the remote was rewritten), and the pushed commit (`new`) must
/// descend from `old` (else a race: fetch and merge first).
pub(crate) fn check_update(
    git: &git2::Repository,
    old: git2::Oid,
    new: git2::Oid,
    last_seen: Option<&CommitId>,
) -> Result<(), SyncError> {
    if old.is_zero() {
        return match last_seen {
            Some(ls) => Err(SyncError::RemoteRewritten {
                last_seen: ls.clone(),
                remote: None,
            }),
            None => Ok(()),
        };
    }
    if git.find_commit(old).is_err() {
        // The remote has a commit this clone has never seen.
        return Err(SyncError::NonFastForward);
    }
    if let Some(ls) = last_seen {
        let ls_oid = ls.oid();
        let descends = old == ls_oid || git.graph_descendant_of(old, ls_oid).unwrap_or(false);
        if !descends {
            return Err(SyncError::RemoteRewritten {
                last_seen: ls.clone(),
                remote: Some(CommitId::from_oid(old)),
            });
        }
    }
    if old != new && !git.graph_descendant_of(new, old).unwrap_or(false) {
        return Err(SyncError::NonFastForward);
    }
    Ok(())
}

/// Whether a pin accepts the certificate `der` presented by `host` for `remote`: the remote's
/// authority must be pinned, `host` must be the remote's host, and the DER bytes must hash to
/// the pin. Never for local remotes.
fn pin_accepts(
    pins: &[CertificatePin],
    remote: &crate::RemoteUrl,
    host: &str,
    der: Option<&[u8]>,
) -> bool {
    let (Some(authority), Some(der)) = (remote.authority(), der) else {
        return false;
    };
    if remote.kind() != crate::RemoteKind::Https {
        return false;
    }
    let remote_host = authority.split(':').next().unwrap_or("");
    if !host.eq_ignore_ascii_case(remote_host) {
        return false;
    }
    let digest = cs_repo_format::sha256_hex(der);
    pins.iter()
        .any(|p| p.authority == authority && p.sha256_hex == digest)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::{RemotePolicy, RemoteUrl};

    #[test]
    fn pins_only_for_their_host_and_bytes() {
        let der = b"synthetic certificate bytes";
        let digest = cs_repo_format::sha256_hex(der);
        let t = Git2Transport::new().pin_certificate("git.example.test:8443", &digest);
        if !cfg!(debug_assertions) {
            assert!(t.is_err());
            return;
        }
        let t = t.unwrap();
        let remote = RemoteUrl::parse(
            "https://git.example.test:8443/a/b.git",
            RemotePolicy::HTTPS_ONLY,
        )
        .unwrap();
        assert!(pin_accepts(&t.pins, &remote, "git.example.test", Some(der)));
        assert!(!pin_accepts(
            &t.pins,
            &remote,
            "git.example.test",
            Some(b"other")
        ));
        assert!(!pin_accepts(
            &t.pins,
            &remote,
            "evil.example.org",
            Some(der)
        ));
        assert!(!pin_accepts(&t.pins, &remote, "git.example.test", None));
        let other_port =
            RemoteUrl::parse("https://git.example.test/a/b.git", RemotePolicy::HTTPS_ONLY).unwrap();
        assert!(!pin_accepts(
            &t.pins,
            &other_port,
            "git.example.test",
            Some(der)
        ));
        assert!(Git2Transport::new().pin_certificate("h", "abc").is_err());
        assert!(
            Git2Transport::new()
                .pin_certificate("bad host!", &digest)
                .is_err()
        );
    }
}
