//! Band sharing on the desktop (M4.5b, ADR-0019): Git host sign-in, "Share this band", "Join a
//! band", invites, "Sync now", the sync status and the diagnostics. The application logic is
//! `cs-app`'s (`cs_app::sharing`, `cs_app::invite`) and `cs-host`'s; this module wires them to
//! the desktop:
//!
//! - **Accounts:** which host accounts are signed in on this computer is kept in
//!   `<data dir>/host-accounts.json` (host, user ID, login, name, public client ID, how the
//!   token was obtained, server version) – **never a token**. Tokens live in the OS credential
//!   store (`cs_host::KeyringStore`); without one, in memory for this session only (ADR-0019
//!   §1.5, no plain-file fallback).
//! - **Sign-in:** `cs-host` binds the loopback listener on `127.0.0.1:0` first, then the
//!   authorize URL (built by `cs-host` from the validated address) is opened in the system
//!   browser ([`crate::browser`]); the wait has a 5-minute limit and a cancel flag
//!   ([`SharingState::cancel_sign_in`]).
//! - **Operations** (share, join, sync) run one at a time on a worker thread; their step and
//!   upload progress are kept here so the UI can poll `band_sharing` while one runs, and they
//!   stop at the next step when cancelled.
//! - **Sync status** per band: persisted by `cs-app` around every sync
//!   (`Library::sync_status`: last success, last attempt, last error code, failures in a row);
//!   the pending change count comes from the library's outbox (M4.5c).
//! - **Automatic sync** (M4.5c, ADR-0019 §4.1): [`SharingState::auto_sync`] syncs every linked
//!   band whose sync is due (`cs_app::sync_status::sync_due`); the UI calls it every 60 s and
//!   on start and focus. One run at a time, one sync at a time; it pauses while a share, join
//!   or sync runs.
//! - **Development TLS pins** (M4.5c): debug builds read `CS_DEV_TLS_PIN`
//!   (`cs_app::dev_tls::DevTls`) once and apply it to the host API and the Git transport;
//!   release builds never read it.
//!
//! Debug builds can replace the host with [`crate::fake_host`] (screenshots, tests).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cs_app::dev_tls::DevTls;
use cs_app::invite::{Invite, InviteCode};
use cs_app::library::{Library, LibraryError, parse_member_id};
use cs_app::members::MemberSummary;
use cs_app::sharing::{
    HostSession, InviteRequest, InviteResult, JoinOptions, MemberChoice, SetupError, SetupStep,
    ShareOptions,
};
use cs_domain::id::BandId;
use cs_host::{
    Account, CredentialKey, CredentialKind, CredentialStore, DeviceFlowOptions, DeviceSignIn,
    GitHost, GitHubEndpoints, GitHubHost, GiteaHost, HostAddress, HostError, HostUser,
    KeyringStore, MemoryStore, Secret, SignInOptions, TlsOptions,
};
use cs_sync::{RemotePolicy, Step, SyncError, SyncOptions, Transport, UploadProgress};
use serde::{Deserialize, Serialize};

use crate::browser;
use crate::commands::{CommandError, ErrorDetails, plain};

/// Device-local list of signed-in host accounts (no tokens).
pub const ACCOUNTS_FILE: &str = "host-accounts.json";
/// Longest accepted server address as typed (characters).
pub const MAX_HOST_CHARS: usize = 300;
/// Longest accepted public OAuth client ID (characters; `cs-host`'s limit).
pub const MAX_CLIENT_ID_CHARS: usize = 200;
/// Longest accepted personal access token (characters).
pub const MAX_TOKEN_CHARS: usize = 512;
/// Longest accepted pasted invitation message (characters; the link itself is ≤ 2000).
pub const MAX_INVITE_TEXT_CHARS: usize = 4000;
/// Longest accepted login or display name sent by the UI (characters).
pub const MAX_NAME_CHARS: usize = 200;
/// How long the browser sign-in waits (ADR-0019 §1.1).
pub const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// A built-in host (ADR-0019 §1.2: the public client ID ships with the app; not a secret).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostPreset {
    pub label: &'static str,
    pub host: &'static str,
    pub client_id: &'static str,
}

/// Built-in hosts. GitHub (M4.9b) signs in with the device flow and the app's built-in client
/// ID (`cs_host::github::GITHUB_APP_CLIENT_ID`; empty until the owner registers the GitHub App:
/// then sign-in says `not_configured`). Other servers: the user enters the address and the
/// client ID from the administrator (M4.10: git.neuf.wtf).
pub const HOST_PRESETS: &[HostPreset] = &[
    // Beta band data host (owner, ADR-0019 M4.10; first entry =
    // the sign-in screen's default for the beta): public OAuth client "Centerstage" on the
    // owner's Gitea; PKCE S256 enforced, no client secret. The client ID is not a secret.
    HostPreset {
        label: "git.neuf.wtf",
        host: "git.neuf.wtf",
        client_id: "f3d7c776-92cf-46d7-9d00-3571cb09f168",
    },
    HostPreset {
        label: "GitHub",
        host: "github.com",
        client_id: cs_host::github::GITHUB_APP_CLIENT_ID,
    },
];

// ------------------------------------------------------------------------------- views

/// How the token was obtained (from the accounts file).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TokenKind {
    Oauth,
    Pat,
}

/// One signed-in host account as stored in [`ACCOUNTS_FILE`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredAccount {
    /// Normalised host address (`https://…`).
    pub host: String,
    pub user_id: u64,
    pub login: String,
    #[serde(default)]
    pub full_name: String,
    /// Public OAuth client ID used for this host (none for a token sign-in without one).
    #[serde(default)]
    pub client_id: Option<String>,
    pub kind: TokenKind,
    #[serde(default)]
    pub server_version: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct AccountsFile {
    v: u32,
    accounts: Vec<StoredAccount>,
}

/// A signed-in account as the UI sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub host: String,
    /// Host name only, for texts ("Signed in to music.example.org as …").
    pub host_name: String,
    pub user_id: u64,
    pub login: String,
    pub full_name: String,
    pub kind: TokenKind,
    /// Bands on this computer that synchronize through this account.
    pub bands: Vec<String>,
}

/// A built-in host for the sign-in choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetView {
    pub label: String,
    pub host: String,
    /// Signs in with a code typed on the host's website (GitHub), not the loopback flow.
    pub device_flow: bool,
}

/// Where tokens are kept on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CredentialStoreKind {
    /// The OS credential store.
    Os,
    /// No OS store: tokens in memory until the app closes.
    SessionOnly,
    /// Debug builds: the fake host's store.
    Test,
}

/// `sharing_overview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharingOverview {
    pub accounts: Vec<AccountView>,
    pub presets: Vec<PresetView>,
    pub credential_store: CredentialStoreKind,
    pub sign_in_running: bool,
    /// Debug builds with the fake host: its address (pre-filled in the sign-in form).
    pub test_host: Option<String>,
    /// Debug builds: the fake host signs in with the device flow (`device_flow=1` in its
    /// `mode.txt`).
    pub test_device_flow: bool,
    /// The GitHub App's installation page is known (the leader can open it).
    pub github_install: bool,
}

/// `start_device_sign_in`: what the user needs to finish the sign-in on the host's website.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCodeView {
    pub host: String,
    pub host_name: String,
    /// The code to type on the host's page (e.g. `WDJB-MJHT`).
    pub user_code: String,
    /// The page to open (shown as text; `open_device_page` opens it).
    pub verification_uri: String,
    /// Seconds until the code expires.
    pub expires_in_secs: u64,
}

/// `member_invitations`: an open invitation to the band library (GitHub).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitationView {
    pub login: String,
    pub user_id: u64,
    /// Expired: cannot be accepted any more; invite again.
    pub expired: bool,
}

/// `sign_out`: the bands that used the account (their sync pauses; data stays).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedOut {
    pub bands: Vec<String>,
}

/// A page on the host website (`open_host_page`); the URL is built here.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "page", rename_all = "camelCase", deny_unknown_fields)]
pub enum HostPage {
    /// The account's "Applications" page: personal access tokens, withdrawing the app's access.
    Applications { host: String },
    /// The GitHub App's installation page (the leader installs the app once).
    Installation { host: String },
    /// The band library's page.
    #[serde(rename_all = "camelCase")]
    Library { band_id: String },
}

/// Progress of the running operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadView {
    pub assets_done: usize,
    pub assets_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
}

/// The running share, join or sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationView {
    /// `share`, `join` or `sync`.
    pub kind: &'static str,
    pub band_id: String,
    pub step: Option<SetupStep>,
    pub upload: Option<UploadView>,
    pub cancelling: bool,
}

/// Sync state shown in the band view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncState {
    NotShared,
    /// Linked, never synchronized on this computer.
    NotYet,
    Synced,
    Syncing,
    Offline,
    LocalStorage,
    NeedsAttention,
    /// Different versions or many removals wait for the musician ("Review changes", M4.6).
    NeedsReview,
}

/// `band_sharing().sync` and `sync_now`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusView {
    pub state: SyncState,
    /// For `needs_attention` (and the others): the error code (`sign_in_required`,
    /// `access_removed`, `needs_review`, `read_only`, `server_limit`, …).
    pub reason: Option<String>,
    pub last_sync_ms: Option<i64>,
    pub pending_changes: usize,
    pub host_name: Option<String>,
    /// What waits for the musician's decision (M4.6), with counts.
    pub review: cs_app::review::ReviewCounts,
}

/// Where a linked band's library lives (no token, no path).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteView {
    pub host: String,
    pub host_name: String,
    /// `owner/name` (Diagnostics; the UI says "band library").
    pub library: String,
    pub login: String,
    pub signed_in: bool,
}

/// A running or interrupted setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupView {
    pub kind: &'static str,
    pub step: SetupStep,
    pub host: String,
    pub host_name: String,
    pub login: String,
    pub user_id: Option<u64>,
    pub library: Option<String>,
    /// A join stopped by the user (kept; joining again continues, or discard it).
    pub stopped: bool,
}

/// `band_sharing`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BandSharing {
    pub band_id: String,
    pub remote: Option<RemoteView>,
    pub setup: Option<SetupView>,
    pub operation: Option<OperationView>,
    pub sync: SyncStatusView,
    /// Page drafts that stay on this computer until saved (ADR-0019 §2.2).
    pub drafts: usize,
}

/// `share_band`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum ShareResult {
    #[serde(rename_all = "camelCase")]
    Linked {
        host_name: String,
        library: String,
        protected: Option<bool>,
    },
    /// Cancelled: the band stays local; a library already created stays on the host.
    #[serde(rename_all = "camelCase")]
    Cancelled {
        left_on_host: Option<String>,
        host_name: String,
    },
}

/// `cancel_band_setup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum CancelResult {
    /// A running share/join stops at its next step (its own command reports the result).
    Stopping,
    #[serde(rename_all = "camelCase")]
    Cancelled {
        kind: &'static str,
        left_on_host: Option<String>,
        host_name: String,
        /// A join: what was downloaded is kept, joining again with the invitation continues.
        resumable: bool,
    },
    /// Nothing was running.
    None,
}

/// `read_invite`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum InviteView {
    Link(Box<InviteLink>),
    /// Only the short code: `find_invite_by_code` looks the band library up with a signed-in
    /// account (no network call here).
    Code {
        code: String,
    },
}

/// `find_invite_by_code`: the band library found for a short code, as an invitation link the
/// UI passes to `join_band` (a data format, not shown as text) and what it says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundInvite {
    pub text: String,
    /// Always [`InviteView::Link`] (tagged `kind: "link"` like `read_invite`).
    pub invite: InviteView,
}

/// What an invitation link says (`read_invite`, kind `link`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteLink {
    pub band_id: String,
    pub band_name: String,
    pub from: String,
    pub host: String,
    pub host_name: String,
    pub login: String,
    pub issued: Option<String>,
    pub age_days: Option<i64>,
    pub old: bool,
    /// A built-in host, or one this computer already uses.
    pub known_host: bool,
    /// Public client ID carried by the invite (for the sign-in form).
    pub client_id: Option<String>,
    /// Signed-in accounts at the invite's host.
    pub accounts: Vec<AccountView>,
    /// `linked`: already on this computer and shared; `local`: in the library, not
    /// linked; `None`: new here.
    pub already_here: Option<&'static str>,
    /// A join of this band stopped earlier: joining again continues.
    pub resumable: bool,
    /// The band is already in the library on this computer (a stopped join whose download
    /// finished): discarding the join keeps it, unlinked (M4.5c).
    pub band_local: bool,
    pub code: String,
}

/// `join_band`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum JoinResult {
    #[serde(rename_all = "camelCase")]
    Joined {
        band_id: String,
        band_name: String,
        member_id: String,
    },
    #[serde(rename_all = "camelCase")]
    Cancelled { band_id: String, resumable: bool },
}

/// `remove_band_member`: the member as now recorded (inactive), and whether the change already
/// reached the band library.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberRemoved {
    pub member: MemberSummary,
    pub synced: bool,
}

/// `auto_sync`: the bands synchronized by this run; `skipped: "busy"` when another run, a
/// share, a join or a sync was in progress (nothing was started then).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoSyncResult {
    pub synced: Vec<String>,
    pub skipped: Option<&'static str>,
}

/// `find_host_user`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundUser {
    /// `false`: the host does not show this account (it may still exist: hidden profiles).
    pub found: bool,
    pub login: String,
    pub full_name: String,
}

/// `invite_member` / `invite_again`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteMade {
    pub member_id: String,
    pub login: String,
    pub link: String,
    pub code: String,
    pub issued: String,
    pub access_effective: bool,
    pub host_name: String,
    pub band_name: String,
    /// The new member record reached the band library (else it follows with the next sync).
    pub synced: bool,
}

/// One band in the diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BandDiagnostics {
    pub band_name: String,
    pub host: Option<String>,
    pub library: Option<String>,
    pub login: Option<String>,
    pub setup_step: Option<SetupStep>,
    pub last_sync_ms: Option<i64>,
    pub last_attempt_ms: Option<i64>,
    pub last_error_code: Option<String>,
    /// Failed attempts in a row (0 after a success).
    pub consecutive_failures: u32,
    pub pending_changes: usize,
}

/// One account in the diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountDiagnostics {
    pub host: String,
    pub login: String,
    pub kind: TokenKind,
    pub server_version: Option<String>,
}

/// `diagnostics` (no tokens, no paths).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostics {
    pub app_version: String,
    pub library_format: &'static str,
    pub invite_format: &'static str,
    pub credential_store: CredentialStoreKind,
    pub accounts: Vec<AccountDiagnostics>,
    pub bands: Vec<BandDiagnostics>,
}

// ------------------------------------------------------------------------------ errors

/// A host error for the UI (codes listed in SECURITY.md / `ipc.ts`). Messages are redacted by
/// `cs-host`.
#[must_use]
pub fn host_error(e: &HostError) -> CommandError {
    let code = match e {
        HostError::InvalidAddress(_) => "invalid_address",
        HostError::InvalidInput(_) => "invalid_argument",
        HostError::NotAGitHost(_) => "not_a_host",
        HostError::Unsupported(_) => "unsupported_host",
        HostError::Unauthorized | HostError::SignInRequired => "sign_in_required",
        HostError::Forbidden(_) => "host_refused",
        HostError::NotFound => "not_found_on_host",
        HostError::AlreadyExists(_) => "name_taken",
        HostError::Network(_) => "offline",
        HostError::Tls(_) => "tls",
        HostError::SignInTimedOut => "sign_in_timed_out",
        HostError::Cancelled => "cancelled",
        HostError::SignInDenied => "sign_in_denied",
        HostError::NotConfigured(_) => "not_configured",
        HostError::InvitationExpired => "invitation_expired",
        HostError::ScopeConflict => "scope_conflict",
        HostError::NotPrivate { .. } => "not_private",
        HostError::CredentialStoreUnavailable(_)
        | HostError::CredentialStore(_)
        | HostError::CredentialTooLarge { .. } => "credential_store",
        HostError::DevelopmentOnly(_) => "refused",
        _ => "host_error",
    };
    plain(code, e.to_string())
}

/// A setup error for the UI: `SetupError::code`, the "who are you" candidates as details.
#[must_use]
pub fn setup_error(e: SetupError) -> CommandError {
    match e {
        SetupError::Library(l) => CommandError::from(l),
        SetupError::Host(h) => host_error(&h),
        SetupError::WhoAreYou(c) => CommandError {
            code: "who_are_you",
            message: "choose which member you are".into(),
            details: Some(ErrorDetails::Members(c)),
        },
        SetupError::LargeDownload { size_kib, .. } => CommandError {
            code: "large_download",
            message: format!("the band library is {} MiB", size_kib.div_ceil(1024)),
            details: Some(ErrorDetails::SizeKib(size_kib)),
        },
        other => plain(other.code(), other.to_string()),
    }
}

/// The built-in client ID of `host` among `presets`.
fn preset_client_id_in(presets: &[HostPreset], host: &HostAddress) -> Option<&'static str> {
    presets
        .iter()
        .find(|p| HostAddress::parse(p.host).is_ok_and(|a| a.base_url() == host.base_url()))
        .map(|p| p.client_id)
}

/// The client ID for a sign-in (security L1): a built-in host always uses its own ID, so an
/// invitation (or a caller) cannot point the sign-in at another OAuth app; only other servers
/// take the entered one.
fn pick_client_id(
    presets: &[HostPreset],
    host: &HostAddress,
    given: Option<&str>,
) -> Result<Option<String>, CommandError> {
    if let Some(id) = preset_client_id_in(presets, host) {
        return Ok(Some(id.to_owned()));
    }
    match given.map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => Ok(Some(check_client_id(id)?)),
        None => Ok(None),
    }
}

/// Largest size (KiB) a confirmed download may name: the size the host reported for this
/// band (`reported`), never more; zero is refused.
fn check_confirmed_size(
    confirmed: Option<u64>,
    reported: Option<u64>,
) -> Result<Option<u64>, CommandError> {
    match confirmed {
        None => Ok(None),
        Some(0) => Err(invalid("the confirmed size must be positive")),
        Some(c) => match reported {
            Some(r) if c <= r => Ok(Some(c)),
            _ => Err(invalid("the confirmed size does not match the download")),
        },
    }
}

/// GitHub signs in with a code (`start_device_sign_in`), never with the loopback flow or a
/// pasted token.
fn refuse_device_host(addr: &HostAddress) -> Result<(), CommandError> {
    if GitHubEndpoints::is_github_com(addr) {
        return Err(plain(
            "invalid_argument",
            "GitHub signs in with a code from the sign-in screen",
        ));
    }
    Ok(())
}

fn sign_in_required(host: &str) -> CommandError {
    CommandError {
        code: "sign_in_required",
        message: format!("sign in to {} first", host_name(host)),
        details: Some(ErrorDetails::Host(host.to_owned())),
    }
}

fn invalid(m: impl Into<String>) -> CommandError {
    plain("invalid_argument", m)
}

fn lib_err(e: LibraryError) -> CommandError {
    CommandError::from(e)
}

// ------------------------------------------------------------------------------ inputs

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// A server address as typed (bounded, then `cs-host`'s normalisation: https only).
pub fn parse_host(input: &str) -> Result<HostAddress, CommandError> {
    let input = input.trim();
    if input.is_empty() || chars(input) > MAX_HOST_CHARS {
        return Err(plain("invalid_address", "enter the server address"));
    }
    HostAddress::parse(input).map_err(|e| host_error(&e))
}

/// A public client ID from the UI: trimmed, 1–200 characters, no control characters.
pub fn check_client_id(id: &str) -> Result<String, CommandError> {
    let id = id.trim();
    if id.is_empty() || chars(id) > MAX_CLIENT_ID_CHARS || id.chars().any(char::is_control) {
        return Err(plain("client_id_required", "enter the client ID"));
    }
    Ok(id.to_owned())
}

/// A pasted personal access token: 1–512 characters, no whitespace or control characters.
pub fn check_token(token: &str) -> Result<Secret, CommandError> {
    let token = token.trim();
    if token.is_empty()
        || chars(token) > MAX_TOKEN_CHARS
        || token.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(plain(
            "invalid_token",
            "this does not look like an access token",
        ));
    }
    Ok(Secret::new(token))
}

/// A name or login from the UI: trimmed, 1–200 characters, no control characters.
pub fn check_name(s: &str) -> Result<String, CommandError> {
    let s = s.trim();
    if s.is_empty() || chars(s) > MAX_NAME_CHARS || s.chars().any(char::is_control) {
        return Err(invalid("a name is empty or too long"));
    }
    Ok(s.to_owned())
}

/// What a pasted text holds: an invite link (in a message or bare) or a short code.
pub enum Pasted {
    Link(Box<Invite>),
    Code(InviteCode),
}

/// Reads a pasted invitation (bounded; `cs-app`'s all-or-nothing parser).
pub fn read_pasted(text: &str) -> Result<Pasted, CommandError> {
    if chars(text) > MAX_INVITE_TEXT_CHARS {
        return Err(plain("invalid_invite", "the pasted text is too long"));
    }
    let bad = |field: &str, problem: String| CommandError {
        code: if problem.contains("newer version") {
            "invite_too_new"
        } else {
            "invalid_invite"
        },
        message: format!("{field}: {problem}"),
        details: None,
    };
    if text.contains(cs_app::invite::INVITE_PREFIX) {
        return Invite::find_in(text)
            .map(|i| Pasted::Link(Box::new(i)))
            .map_err(|e| bad(e.field, e.problem));
    }
    InviteCode::parse(text.trim())
        .map(Pasted::Code)
        .map_err(|e| bad(e.field, e.problem))
}

/// Host name of a normalised address (for texts).
#[must_use]
pub fn host_name(host: &str) -> String {
    HostAddress::parse(host).map_or_else(|_| host.to_owned(), |a| a.host().to_owned())
}

fn now_s() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

// ------------------------------------------------------------------------------- state

enum Backend {
    Real,
    #[cfg(debug_assertions)]
    Fake(Arc<crate::fake_host::FakeHost>),
}

struct OpState {
    view: Mutex<OperationView>,
    /// Shared with the session's Git transport, so Cancel also stops a running transfer.
    cancel: Arc<AtomicBool>,
}

impl OpState {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn set_step(&self, step: SetupStep) {
        self.view
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .step = Some(step);
    }

    fn set_upload(&self, p: UploadProgress) {
        self.view
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .upload = Some(UploadView {
            assets_done: p.assets_done,
            assets_total: p.assets_total,
            bytes_done: p.bytes_done,
            bytes_total: p.bytes_total,
        });
    }

    fn snapshot(&self) -> OperationView {
        let mut v = self
            .view
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        v.cancelling = self.cancelled();
        v
    }
}

/// Clears the running operation when the command ends.
struct OpGuard<'a> {
    state: &'a SharingState,
    op: Arc<OpState>,
}

impl Drop for OpGuard<'_> {
    fn drop(&mut self) {
        let mut slot = self.state.op.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.as_ref().is_some_and(|o| Arc::ptr_eq(o, &self.op)) {
            *slot = None;
        }
    }
}

/// A device flow between `start_device_sign_in` and `wait_device_sign_in`.
struct PendingDevice {
    addr: HostAddress,
    client: String,
    cancel: Arc<AtomicBool>,
    kind: DevicePending,
}

enum DevicePending {
    Real(Box<GitHubHost>, Box<DeviceSignIn>),
    #[cfg(debug_assertions)]
    Fake,
}

/// Clears the running sign-in when it ends.
struct SignInGuard<'a>(&'a SharingState);

impl Drop for SignInGuard<'_> {
    fn drop(&mut self) {
        *self
            .0
            .device_page
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        *self
            .0
            .sign_in_url
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        *self
            .0
            .sign_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// A host session for one account (what `cs_app::sharing::HostSession` borrows).
struct Session {
    host: Arc<dyn GitHost>,
    account: Account,
    transport: Box<dyn Transport>,
    policy: RemotePolicy,
    /// The transport's cancel flag (the operation started with this session sets it).
    cancel: Arc<AtomicBool>,
}

impl Session {
    fn host_session(&self) -> HostSession<'_> {
        HostSession {
            host: &*self.host,
            account: self.account.clone(),
            transport: &*self.transport,
            remote_policy: self.policy,
        }
    }
}

/// Localized texts of the browser page after sign-in (the Rust side shows them).
#[derive(Debug, Clone)]
pub struct SignInTexts {
    pub success: String,
    pub failure: String,
}

/// The desktop's sharing state (part of `AppState`).
pub struct SharingState {
    data_dir: PathBuf,
    backend: Backend,
    store: OnceLock<(Arc<dyn CredentialStore>, CredentialStoreKind)>,
    accounts_lock: Mutex<()>,
    sign_in: Mutex<Option<Arc<AtomicBool>>>,
    /// A started device flow waiting for [`SharingState::wait_device_sign_in`].
    device: Mutex<Option<PendingDevice>>,
    /// The verification page of the running device flow (`open_device_page`).
    device_page: Mutex<Option<String>>,
    /// The authorize URL of the running browser sign-in (`sign_in_link`; state + PKCE
    /// challenge, never the verifier).
    sign_in_url: Mutex<Option<String>>,
    op: Mutex<Option<Arc<OpState>>>,
    /// The size (KiB) a `large_download` error reported, per band (validates the confirmation).
    large: Mutex<Option<(BandId, u64)>>,
    /// Development TLS pins (debug builds; always empty in release builds), or why the
    /// variable could not be read.
    dev_tls: Result<DevTls, String>,
    /// When this app run started (UTC ms): every linked band syncs once after the start.
    started_ms: i64,
    /// An `auto_sync` run is in progress.
    auto_running: AtomicBool,
}

impl std::fmt::Debug for SharingState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharingState").finish_non_exhaustive()
    }
}

impl SharingState {
    /// Sharing with the real hosts (OS credential store, system browser).
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self::with_backend(data_dir, Backend::Real)
    }

    /// Debug builds: sharing through the fake host in `root` ([`crate::fake_host`]).
    #[cfg(debug_assertions)]
    pub fn with_fake_host(data_dir: &Path, root: &Path) -> Self {
        match crate::fake_host::FakeHost::new(root) {
            Ok(f) => Self::with_backend(data_dir, Backend::Fake(Arc::new(f))),
            Err(e) => {
                eprintln!("fake host unavailable ({e}); using the real hosts");
                Self::new(data_dir)
            }
        }
    }

    fn with_backend(data_dir: &Path, backend: Backend) -> Self {
        Self {
            data_dir: data_dir.to_path_buf(),
            backend,
            store: OnceLock::new(),
            accounts_lock: Mutex::new(()),
            sign_in: Mutex::new(None),
            device: Mutex::new(None),
            device_page: Mutex::new(None),
            sign_in_url: Mutex::new(None),
            op: Mutex::new(None),
            large: Mutex::new(None),
            dev_tls: load_dev_tls(),
            // Whole seconds, like the attempt times `cs-app` records (`now_unix_s * 1000`):
            // a sync in the first second of the run counts as "since the start".
            started_ms: now_s().saturating_mul(1000),
            auto_running: AtomicBool::new(false),
        }
    }

    /// The development TLS pins; a malformed `CS_DEV_TLS_PIN` stops every host connection
    /// (`tls`) instead of being ignored.
    fn dev_tls(&self) -> Result<&DevTls, CommandError> {
        self.dev_tls.as_ref().map_err(|m| plain("tls", m.clone()))
    }

    /// TLS options for `addr` (the OS trust store; plus a development pin in debug builds).
    fn tls_for(&self, addr: &HostAddress) -> Result<TlsOptions, CommandError> {
        self.dev_tls()?
            .tls_options(addr)
            .map_err(|e| host_error(&e))
    }

    /// The credential store, chosen on first use (the OS store if it can be initialised,
    /// else memory for this session; never a file).
    fn store(&self) -> (Arc<dyn CredentialStore>, CredentialStoreKind) {
        self.store
            .get_or_init(|| match &self.backend {
                Backend::Real => match KeyringStore::available() {
                    Ok(()) => (
                        Arc::new(KeyringStore::default()) as Arc<dyn CredentialStore>,
                        CredentialStoreKind::Os,
                    ),
                    Err(_) => (
                        Arc::new(MemoryStore::new()) as Arc<dyn CredentialStore>,
                        CredentialStoreKind::SessionOnly,
                    ),
                },
                #[cfg(debug_assertions)]
                Backend::Fake(_) => (
                    Arc::new(crate::fake_host::FakeStore::default()) as Arc<dyn CredentialStore>,
                    CredentialStoreKind::Test,
                ),
            })
            .clone()
    }

    /// Debug builds: the fake host signs in with the device flow.
    fn test_device_flow(&self) -> bool {
        match &self.backend {
            Backend::Real => false,
            #[cfg(debug_assertions)]
            Backend::Fake(f) => f.mode().device_flow,
        }
    }

    fn test_host(&self) -> Option<String> {
        match &self.backend {
            Backend::Real => None,
            #[cfg(debug_assertions)]
            Backend::Fake(f) => Some(f.host_address().base_url()),
        }
    }

    // --------------------------------------------------------------------- accounts file

    fn accounts_path(&self) -> PathBuf {
        self.data_dir.join(ACCOUNTS_FILE)
    }

    fn load_accounts(&self) -> Vec<StoredAccount> {
        std::fs::read(self.accounts_path())
            .ok()
            .and_then(|b| serde_json::from_slice::<AccountsFile>(&b).ok())
            .map(|f| f.accounts)
            .unwrap_or_default()
    }

    fn save_accounts(&self, accounts: Vec<StoredAccount>) -> Result<(), CommandError> {
        let bytes = serde_json::to_vec_pretty(&AccountsFile { v: 1, accounts })
            .map_err(|e| plain("failed", e.to_string()))?;
        let path = self.accounts_path();
        let tmp = path.with_extension("json.tmp");
        std::fs::create_dir_all(&self.data_dir)
            .and_then(|()| std::fs::write(&tmp, bytes))
            .and_then(|()| std::fs::rename(&tmp, &path))
            .map_err(|e| plain("failed", format!("cannot save the account list: {e}")))
    }

    fn remember(&self, account: StoredAccount) -> Result<(), CommandError> {
        let _g = self
            .accounts_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut list = self.load_accounts();
        list.retain(|a| !(a.host == account.host && a.user_id == account.user_id));
        list.push(account);
        list.sort_by(|a, b| (&a.host, &a.login).cmp(&(&b.host, &b.login)));
        self.save_accounts(list)
    }

    fn forget(&self, host: &str, user_id: u64) -> Result<(), CommandError> {
        let _g = self
            .accounts_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut list = self.load_accounts();
        list.retain(|a| !(a.host == host && a.user_id == user_id));
        self.save_accounts(list)
    }

    fn account_for(&self, host: &str, user_id: u64) -> Option<StoredAccount> {
        self.load_accounts()
            .into_iter()
            .find(|a| a.host == host && a.user_id == user_id)
    }

    fn view(&self, lib: Option<&Library>, a: &StoredAccount) -> AccountView {
        AccountView {
            host: a.host.clone(),
            host_name: host_name(&a.host),
            user_id: a.user_id,
            login: a.login.clone(),
            full_name: a.full_name.clone(),
            kind: a.kind,
            bands: lib
                .map(|l| bands_of(l, &a.host, a.user_id))
                .unwrap_or_default(),
        }
    }

    /// The known hosts: presets, signed-in accounts, the fake host.
    fn is_known_host(&self, host: &str) -> bool {
        HOST_PRESETS
            .iter()
            .any(|p| HostAddress::parse(p.host).is_ok_and(|a| a.base_url() == host))
            || self.load_accounts().iter().any(|a| a.host == host)
            || self.test_host().as_deref() == Some(host)
    }

    fn preset_client_id(host: &HostAddress) -> Option<&'static str> {
        preset_client_id_in(HOST_PRESETS, host)
    }

    // ----------------------------------------------------------------------- sessions

    fn session(&self, a: &StoredAccount) -> Result<Session, CommandError> {
        let addr = HostAddress::parse(&a.host).map_err(|e| host_error(&e))?;
        let (store, _) = self.store();
        let key = CredentialKey::new(&addr, a.user_id);
        let cancel = Arc::new(AtomicBool::new(false));
        match &self.backend {
            Backend::Real => {
                let client = a
                    .client_id
                    .clone()
                    .or_else(|| Self::preset_client_id(&addr).map(str::to_owned))
                    // A token sign-in without a client ID never refreshes; the host client
                    // still needs a value.
                    .unwrap_or_else(|| "personal-access-token".to_owned());
                let tls = self.tls_for(&addr)?;
                let (host, account): (Arc<dyn GitHost>, Account) =
                    if GitHubEndpoints::is_github_com(&addr) {
                        let github = GitHubHost::new(
                            &GitHubEndpoints::for_address(&addr).map_err(|e| host_error(&e))?,
                            &tls,
                            &client,
                        )
                        .map_err(|e| host_error(&e))?;
                        let account = match a.kind {
                            TokenKind::Oauth => github.account(key, store),
                            TokenKind::Pat => Account::new(key, store, None),
                        };
                        (Arc::new(github), account)
                    } else {
                        let gitea =
                            GiteaHost::new(&addr, &tls, &client).map_err(|e| host_error(&e))?;
                        let account = match a.kind {
                            TokenKind::Oauth => gitea.account(key, store),
                            TokenKind::Pat => Account::new(key, store, None),
                        };
                        (Arc::new(gitea), account)
                    };
                let transport = self
                    .dev_tls()?
                    .git_transport(&account, &a.login)
                    .map_err(|e| plain("tls", e.to_string()))?
                    .with_cancel_flag(Arc::clone(&cancel));
                Ok(Session {
                    host,
                    account,
                    transport: Box::new(transport),
                    policy: RemotePolicy::HTTPS_ONLY,
                    cancel,
                })
            }
            #[cfg(debug_assertions)]
            Backend::Fake(f) => {
                if f.host_address().base_url() != a.host {
                    return Err(host_error(&HostError::NotAGitHost("test host only".into())));
                }
                let account = Account::new(key, store, None);
                Ok(Session {
                    host: Arc::clone(f) as Arc<dyn GitHost>,
                    account,
                    transport: Box::new(crate::fake_host::FakeTransport {
                        host: Arc::clone(f),
                        inner: cs_sync::Git2Transport::new().with_cancel_flag(Arc::clone(&cancel)),
                    }),
                    policy: RemotePolicy::WITH_LOCAL,
                    cancel,
                })
            }
        }
    }

    fn start_op(
        &self,
        kind: &'static str,
        band: BandId,
        session: &Session,
    ) -> Result<OpGuard<'_>, CommandError> {
        let mut slot = self.op.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_some() {
            return Err(plain(
                "busy",
                "another band is being shared, joined or synchronized; please wait",
            ));
        }
        let op = Arc::new(OpState {
            view: Mutex::new(OperationView {
                kind,
                band_id: band.to_string(),
                step: None,
                upload: None,
                cancelling: false,
            }),
            cancel: Arc::clone(&session.cancel),
        });
        *slot = Some(Arc::clone(&op));
        Ok(OpGuard { state: self, op })
    }

    fn running_for(&self, band: BandId) -> Option<Arc<OpState>> {
        let slot = self.op.lock().unwrap_or_else(PoisonError::into_inner);
        slot.as_ref()
            .filter(|o| {
                o.view
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .band_id
                    == band.to_string()
            })
            .cloned()
    }

    // ----------------------------------------------------------------------- commands

    /// `sharing_overview`.
    #[must_use]
    pub fn overview(&self, lib: Option<&Library>) -> SharingOverview {
        SharingOverview {
            accounts: self
                .load_accounts()
                .iter()
                .map(|a| self.view(lib, a))
                .collect(),
            presets: HOST_PRESETS
                .iter()
                .filter_map(|p| {
                    HostAddress::parse(p.host).ok().map(|a| PresetView {
                        label: p.label.to_owned(),
                        device_flow: GitHubEndpoints::is_github_com(&a),
                        host: a.base_url(),
                    })
                })
                .collect(),
            credential_store: self.store().1,
            sign_in_running: self
                .sign_in
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_some(),
            test_host: self.test_host(),
            test_device_flow: self.test_device_flow(),
            github_install: !cs_host::github::GITHUB_APP_SLUG.is_empty(),
        }
    }

    /// `sign_in`: browser sign-in at `host` (blocking until the browser comes back, the time
    /// limit or [`SharingState::cancel_sign_in`]).
    pub fn sign_in(
        &self,
        lib: Option<&Library>,
        host: &str,
        client_id: Option<&str>,
        texts: &SignInTexts,
    ) -> Result<AccountView, CommandError> {
        let addr = parse_host(host)?;
        refuse_device_host(&addr)?;
        let client = pick_client_id(HOST_PRESETS, &addr, client_id)?;
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut slot = self.sign_in.lock().unwrap_or_else(PoisonError::into_inner);
            if slot.is_some() {
                return Err(plain(
                    "busy",
                    "a sign-in is already waiting for the browser",
                ));
            }
            *slot = Some(Arc::clone(&cancel));
        }
        let _guard = SignInGuard(self);
        let (store, _) = self.store();
        let stored = match &self.backend {
            Backend::Real => {
                let client = client
                    .ok_or_else(|| plain("client_id_required", "this server needs a client ID"))?;
                let tls = self.tls_for(&addr)?;
                let probe = cs_host::gitea::probe(&addr, &tls).map_err(|e| host_error(&e))?;
                let gitea = GiteaHost::new(&addr, &tls, &client).map_err(|e| host_error(&e))?;
                let pending = gitea
                    .start_sign_in(SignInOptions {
                        timeout: SIGN_IN_TIMEOUT,
                        success_message: texts.success.clone(),
                        failure_message: texts.failure.clone(),
                    })
                    .map_err(|e| host_error(&e))?;
                *self
                    .sign_in_url
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) =
                    Some(pending.authorize_url().to_owned());
                browser::open_https(pending.authorize_url())
                    .map_err(|e| plain("browser_failed", e.to_string()))?;
                let code = pending.wait(&cancel).map_err(|e| host_error(&e))?;
                let (account, user) = gitea
                    .finish_sign_in(&code, store)
                    .map_err(|e| host_error(&e))?;
                let version = probe
                    .version
                    .or_else(|| account.call(|t| gitea.server_version(t)).ok());
                stored_account(&addr, &user, Some(client), TokenKind::Oauth, version)
            }
            #[cfg(debug_assertions)]
            Backend::Fake(f) => {
                if addr.base_url() != f.host_address().base_url() {
                    return Err(host_error(&HostError::NotAGitHost(
                        "this test build only knows its test server".into(),
                    )));
                }
                *self
                    .sign_in_url
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(format!(
                    "{}/login/oauth/authorize?client_id=test&state=test",
                    addr.base_url()
                ));
                let user = f.sign_in(&cancel).map_err(|e| host_error(&e))?;
                let key = CredentialKey::new(&addr, user.id);
                store
                    .save(&key, &fake_credential(&user))
                    .map_err(|e| host_error(&e))?;
                stored_account(
                    &addr,
                    &user,
                    client.or_else(|| Some(crate::fake_host::FAKE_CLIENT_ID.to_owned())),
                    TokenKind::Oauth,
                    Some("test".into()),
                )
            }
        };
        self.remember(stored.clone())?;
        Ok(self.view(lib, &stored))
    }

    /// The GitHub host with the built-in client ID (`not_configured` while it is empty).
    fn github(&self, addr: &HostAddress) -> Result<GitHubHost, CommandError> {
        GitHubHost::new(
            &GitHubEndpoints::for_address(addr).map_err(|e| host_error(&e))?,
            &self.tls_for(addr)?,
            cs_host::github::GITHUB_APP_CLIENT_ID,
        )
        .map_err(|e| host_error(&e))
    }

    /// `start_device_sign_in`: asks the host for a code (GitHub; in debug builds with the fake
    /// host also the test host when its `mode.txt` says `device_flow=1`). The user then types
    /// the code on the host's page (`open_device_page`); `wait_device_sign_in` waits for it,
    /// `cancel_sign_in` stops either.
    pub fn start_device_sign_in(&self, host: &str) -> Result<DeviceCodeView, CommandError> {
        let addr = parse_host(host)?;
        let github = GitHubEndpoints::is_github_com(&addr);
        if github && cs_host::github::GITHUB_APP_CLIENT_ID.is_empty() {
            // Before anything else: this build cannot sign in to GitHub at all.
            return Err(host_error(&HostError::NotConfigured(
                "GitHub sign-in is not set up in this version".into(),
            )));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut slot = self.sign_in.lock().unwrap_or_else(PoisonError::into_inner);
            if slot.is_some() {
                return Err(plain("busy", "a sign-in is already waiting"));
            }
            *slot = Some(Arc::clone(&cancel));
        }
        let started = self.begin_device(&addr, github, &cancel);
        match started {
            Ok((view, pending)) => {
                *self
                    .device_page
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Some(view.verification_uri.clone());
                *self.device.lock().unwrap_or_else(PoisonError::into_inner) = Some(pending);
                Ok(view)
            }
            Err(e) => {
                *self.sign_in.lock().unwrap_or_else(PoisonError::into_inner) = None;
                Err(e)
            }
        }
    }

    fn begin_device(
        &self,
        addr: &HostAddress,
        github: bool,
        cancel: &Arc<AtomicBool>,
    ) -> Result<(DeviceCodeView, PendingDevice), CommandError> {
        match &self.backend {
            Backend::Real => {
                if !github {
                    return Err(plain(
                        "unsupported_host",
                        "only GitHub signs in with a code",
                    ));
                }
                let host = self.github(addr)?;
                let pending = host
                    .start_device_sign_in(&DeviceFlowOptions::default())
                    .map_err(|e| host_error(&e))?;
                let view = DeviceCodeView {
                    host: addr.base_url(),
                    host_name: addr.host().to_owned(),
                    user_code: pending.user_code().to_owned(),
                    verification_uri: pending.verification_uri().to_owned(),
                    expires_in_secs: pending.expires_in().as_secs(),
                };
                Ok((
                    view,
                    PendingDevice {
                        addr: addr.clone(),
                        client: cs_host::github::GITHUB_APP_CLIENT_ID.to_owned(),
                        cancel: Arc::clone(cancel),
                        kind: DevicePending::Real(Box::new(host), Box::new(pending)),
                    },
                ))
            }
            #[cfg(debug_assertions)]
            Backend::Fake(f) => {
                if github || addr.base_url() != f.host_address().base_url() {
                    return Err(host_error(&HostError::NotAGitHost(
                        "this test build only knows its test server".into(),
                    )));
                }
                f.enter_public().map_err(|e| host_error(&e))?;
                let view = DeviceCodeView {
                    host: addr.base_url(),
                    host_name: addr.host().to_owned(),
                    user_code: crate::fake_host::FAKE_USER_CODE.to_owned(),
                    verification_uri: format!("{}/login/device", addr.base_url()),
                    expires_in_secs: f.mode().device_expires_s.unwrap_or(900),
                };
                Ok((
                    view,
                    PendingDevice {
                        addr: addr.clone(),
                        client: crate::fake_host::FAKE_CLIENT_ID.to_owned(),
                        cancel: Arc::clone(cancel),
                        kind: DevicePending::Fake,
                    },
                ))
            }
        }
    }

    /// `open_device_page`: opens the verification page of the running device flow (the URL
    /// comes from the host's answer, checked by `cs-host` to be on the host's website).
    pub fn open_device_page(&self) -> Result<(), CommandError> {
        let uri = self
            .device_page
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .ok_or_else(|| invalid("no sign-in is waiting for a code"))?;
        if self.test_host().is_some() {
            // The fake host has no website; nothing is opened.
            return Ok(());
        }
        browser::open_https(&uri).map_err(|e| plain("browser_failed", e.to_string()))
    }

    /// `wait_device_sign_in`: blocks until the user approved on the host's page (the account),
    /// declined (`sign_in_denied`), the code expired (`sign_in_timed_out`) or
    /// [`SharingState::cancel_sign_in`] (`cancelled`).
    pub fn wait_device_sign_in(&self, lib: Option<&Library>) -> Result<AccountView, CommandError> {
        let pending = self
            .device
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .ok_or_else(|| invalid("no sign-in is waiting for a code"))?;
        let _guard = SignInGuard(self);
        let (store, _) = self.store();
        let stored = match pending.kind {
            DevicePending::Real(host, device) => {
                let (_, user) = host
                    .finish_device_sign_in(*device, &pending.cancel, store)
                    .map_err(|e| host_error(&e))?;
                stored_account(
                    &pending.addr,
                    &user,
                    Some(pending.client),
                    TokenKind::Oauth,
                    None,
                )
            }
            #[cfg(debug_assertions)]
            DevicePending::Fake => {
                let Backend::Fake(f) = &self.backend else {
                    return Err(invalid("no sign-in is waiting for a code"));
                };
                let user = f.sign_in(&pending.cancel).map_err(|e| host_error(&e))?;
                store
                    .save(
                        &CredentialKey::new(&pending.addr, user.id),
                        &fake_credential(&user),
                    )
                    .map_err(|e| host_error(&e))?;
                stored_account(
                    &pending.addr,
                    &user,
                    Some(pending.client),
                    TokenKind::Oauth,
                    Some("test".into()),
                )
            }
        };
        self.remember(stored.clone())?;
        Ok(self.view(lib, &stored))
    }

    /// `member_invitations`: open invitations to the band library (GitHub: members invited
    /// who have not accepted yet; empty on hosts that add members at once).
    pub fn member_invitations(
        &self,
        lib: &Library,
        band: BandId,
    ) -> Result<Vec<InvitationView>, CommandError> {
        let (session, _) = self.band_session(lib, band)?;
        let list = lib
            .member_invitations(band, &session.host_session())
            .map_err(setup_error)?;
        Ok(list
            .into_iter()
            .map(|i| InvitationView {
                login: i.invitee.login,
                user_id: i.invitee.id,
                expired: i.expired,
            })
            .collect())
    }

    /// `sign_in_link`: the authorize URL of the waiting browser sign-in (to copy into another
    /// browser), `None` when none waits.
    pub fn sign_in_link(&self) -> Option<String> {
        self.sign_in_url
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// `cancel_sign_in`: stops a waiting browser sign-in (no-op if none).
    pub fn cancel_sign_in(&self) {
        if let Some(c) = self
            .sign_in
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            c.store(true, Ordering::SeqCst);
        }
        // A device flow that was started but not waited for yet: nothing will clear it.
        if self
            .device
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .is_some()
        {
            *self.sign_in.lock().unwrap_or_else(PoisonError::into_inner) = None;
            *self
                .device_page
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    /// `sign_in_with_token`: the personal access token fallback (ADR-0019 §1.3), checked with
    /// the host at once.
    pub fn sign_in_with_token(
        &self,
        lib: Option<&Library>,
        host: &str,
        client_id: Option<&str>,
        token: &str,
    ) -> Result<AccountView, CommandError> {
        let addr = parse_host(host)?;
        refuse_device_host(&addr)?;
        let token = check_token(token)?;
        let client = pick_client_id(HOST_PRESETS, &addr, client_id)?;
        let (store, _) = self.store();
        let stored = match &self.backend {
            Backend::Real => {
                let tls = self.tls_for(&addr)?;
                let probe = cs_host::gitea::probe(&addr, &tls).map_err(|e| host_error(&e))?;
                let gitea = GiteaHost::new(
                    &addr,
                    &tls,
                    client.as_deref().unwrap_or("personal-access-token"),
                )
                .map_err(|e| host_error(&e))?;
                let (_, user) = gitea
                    .sign_in_with_token(token, store)
                    .map_err(|e| host_error(&e))?;
                stored_account(&addr, &user, client, TokenKind::Pat, probe.version)
            }
            #[cfg(debug_assertions)]
            Backend::Fake(f) => {
                if addr.base_url() != f.host_address().base_url() {
                    return Err(host_error(&HostError::NotAGitHost(
                        "this test build only knows its test server".into(),
                    )));
                }
                let user = f.sign_in_with_token(&token).map_err(|e| host_error(&e))?;
                store
                    .save(&CredentialKey::new(&addr, user.id), &fake_credential(&user))
                    .map_err(|e| host_error(&e))?;
                stored_account(&addr, &user, client, TokenKind::Pat, Some("test".into()))
            }
        };
        self.remember(stored.clone())?;
        Ok(self.view(lib, &stored))
    }

    /// `sign_out`: deletes the credential entry and forgets the account; band data and pending
    /// changes stay, sync of its bands pauses.
    pub fn sign_out(
        &self,
        lib: Option<&Library>,
        host: &str,
        user_id: u64,
    ) -> Result<SignedOut, CommandError> {
        let addr = parse_host(host)?;
        let host = addr.base_url();
        let (store, _) = self.store();
        Account::new(CredentialKey::new(&addr, user_id), store, None)
            .sign_out()
            .map_err(|e| host_error(&e))?;
        self.forget(&host, user_id)?;
        Ok(SignedOut {
            bands: lib.map(|l| bands_of(l, &host, user_id)).unwrap_or_default(),
        })
    }

    /// `open_host_page`: the URL is built here from a validated address.
    pub fn open_host_page(&self, lib: &Library, page: &HostPage) -> Result<(), CommandError> {
        let url = match page {
            HostPage::Applications { host } => {
                let addr = parse_host(host)?;
                if GitHubEndpoints::is_github_com(&addr) {
                    self.github(&addr)?.applications_page()
                } else {
                    addr.url("/user/settings/applications")
                }
            }
            HostPage::Installation { host } => {
                let addr = parse_host(host)?;
                if !GitHubEndpoints::is_github_com(&addr) {
                    return Err(invalid("only GitHub has an app to install"));
                }
                self.github(&addr)?.installation_page().ok_or_else(|| {
                    host_error(&HostError::NotConfigured(
                        "the GitHub app has no installation page in this version".into(),
                    ))
                })?
            }
            HostPage::Library { band_id } => {
                let band = cs_app::library::parse_band_id(band_id).map_err(lib_err)?;
                let remote = lib
                    .band_remote(band)
                    .map_err(lib_err)?
                    .ok_or_else(|| plain("not_shared", "this band is not shared yet"))?;
                let addr = HostAddress::parse(&remote.host).map_err(|e| host_error(&e))?;
                let repo = cs_host::RepoRef::new(&remote.owner, &remote.name)
                    .map_err(|e| host_error(&e))?;
                addr.url(&format!("/{}", repo.full_name()))
            }
        };
        if self.test_host().is_some() {
            // The fake host has no website; nothing is opened.
            return Ok(());
        }
        browser::open_https(&url).map_err(|e| plain("browser_failed", e.to_string()))
    }

    /// `band_sharing`.
    pub fn band_sharing(&self, lib: &Library, band: BandId) -> Result<BandSharing, CommandError> {
        let remote = lib.band_remote(band).map_err(lib_err)?;
        let setup = lib.setup_status(band).map_err(lib_err)?;
        let drafts = lib.page_drafts(band).map_err(lib_err)?.len();
        let remote_view = remote.as_ref().map(|r| RemoteView {
            host: r.host.clone(),
            host_name: host_name(&r.host),
            library: r.full_name(),
            login: r.login.clone(),
            signed_in: self.account_for(&r.host, r.user_id).is_some(),
        });
        let setup_view = setup.map(|s| {
            let user_id = self
                .load_accounts()
                .into_iter()
                .find(|a| a.host == s.host && a.login.eq_ignore_ascii_case(&s.login))
                .map(|a| a.user_id);
            SetupView {
                kind: s.kind,
                step: s.step,
                host_name: host_name(&s.host),
                host: s.host,
                login: s.login,
                user_id,
                library: s.library,
                stopped: s.stopped,
            }
        });
        Ok(BandSharing {
            band_id: band.to_string(),
            operation: self.running_for(band).map(|o| o.snapshot()),
            sync: self.sync_status(lib, band, remote_view.as_ref())?,
            remote: remote_view,
            setup: setup_view,
            drafts,
        })
    }

    fn sync_status(
        &self,
        lib: &Library,
        band: BandId,
        remote: Option<&RemoteView>,
    ) -> Result<SyncStatusView, CommandError> {
        let pending = lib.pending_changes(band).map_err(lib_err)?.len();
        let Some(remote) = remote else {
            return Ok(SyncStatusView {
                state: SyncState::NotShared,
                reason: None,
                last_sync_ms: None,
                pending_changes: pending,
                host_name: None,
                review: cs_app::review::ReviewCounts::default(),
            });
        };
        let st = lib.sync_status(band).map_err(lib_err)?;
        let running = self
            .running_for(band)
            .is_some_and(|o| o.snapshot().kind == "sync");
        let (state, reason) = if running {
            (SyncState::Syncing, None)
        } else if !remote.signed_in {
            (
                SyncState::NeedsAttention,
                Some("sign_in_required".to_owned()),
            )
        } else if let Some(code) = &st.last_error {
            match code.as_str() {
                "offline" => (SyncState::Offline, Some(code.clone())),
                "local_storage" => (SyncState::LocalStorage, Some(code.clone())),
                // The stop is shown as "Review changes"; once decided, the next sync carries
                // it out (nothing to attend to).
                "needs_review" if st.needs_review => (SyncState::NeedsReview, None),
                "needs_review" => (SyncState::NotYet, None),
                _ => (SyncState::NeedsAttention, Some(code.clone())),
            }
        } else if st.needs_review {
            (SyncState::NeedsReview, None)
        } else if st.last_success_ms.is_some() {
            (SyncState::Synced, None)
        } else {
            (SyncState::NotYet, None)
        };
        Ok(SyncStatusView {
            state,
            reason,
            last_sync_ms: st.last_success_ms,
            pending_changes: pending,
            host_name: Some(remote.host_name.clone()),
            review: st.review,
        })
    }

    /// `share_band` with the signed-in account `(host, user_id)`.
    pub fn share(
        &self,
        lib: &Library,
        band: BandId,
        host: &str,
        user_id: u64,
    ) -> Result<ShareResult, CommandError> {
        let host = parse_host(host)?.base_url();
        let account = self
            .account_for(&host, user_id)
            .ok_or_else(|| sign_in_required(&host))?;
        let session = self.session(&account)?;
        let guard = self.start_op("share", band, &session)?;
        let op = Arc::clone(&guard.op);
        let on_step = |s: SetupStep| {
            op.set_step(s);
            if op.cancelled() {
                Err(SetupError::Interrupted(s))
            } else {
                Ok(())
            }
        };
        let on_upload = |p: UploadProgress| op.set_upload(p);
        let sync_on_step = |_: Step| {
            if op.cancelled() {
                Err(SyncError::Cancelled)
            } else {
                Ok(())
            }
        };
        let opts = ShareOptions {
            now_unix_s: now_s(),
            upload_budget_bytes: None,
            on_upload: Some(&on_upload),
            on_step: Some(&on_step),
            sync_on_step: Some(&sync_on_step),
        };
        match lib.share_band(band, &session.host_session(), &opts) {
            Ok(linked) => Ok(ShareResult::Linked {
                host_name: host_name(&linked.remote.host),
                library: linked.remote.full_name(),
                protected: linked.protected,
            }),
            Err(_) if op.cancelled() => {
                let c = lib.cancel_setup(band).map_err(lib_err)?;
                Ok(ShareResult::Cancelled {
                    left_on_host: c.and_then(|c| c.left_on_host),
                    host_name: host_name(&host),
                })
            }
            Err(e) => Err(setup_error(e)),
        }
    }

    /// `cancel_band_setup`.
    pub fn cancel_setup(&self, lib: &Library, band: BandId) -> Result<CancelResult, CommandError> {
        if let Some(op) = self.running_for(band) {
            op.cancel.store(true, Ordering::SeqCst);
            return Ok(CancelResult::Stopping);
        }
        Ok(cancelled(lib.cancel_setup(band).map_err(lib_err)?))
    }

    /// `discard_band_setup`: removes a stopped (or interrupted) share or join for good
    /// (`cs_app` `discard_setup`): its record and the band library data downloaded for it that
    /// is not yet part of the band on this computer; the band's records stay, nothing changes
    /// at the host. Refused (`busy`) while it runs.
    pub fn discard_setup(&self, lib: &Library, band: BandId) -> Result<CancelResult, CommandError> {
        if self.running_for(band).is_some() {
            return Err(plain("busy", "stop it first"));
        }
        Ok(cancelled(lib.discard_setup(band).map_err(lib_err)?))
    }

    /// `read_invite`: what a pasted invitation says (nothing is written, no network call).
    pub fn read_invite(&self, lib: &Library, text: &str) -> Result<InviteView, CommandError> {
        match read_pasted(text)? {
            Pasted::Code(code) => Ok(InviteView::Code {
                code: code.to_string(),
            }),
            Pasted::Link(i) => Ok(InviteView::Link(Box::new(self.invite_view(lib, &i)?))),
        }
    }

    fn invite_view(&self, lib: &Library, invite: &Invite) -> Result<InviteLink, CommandError> {
        let host = invite.host.base_url();
        let band = invite.band_id;
        let linked = lib.band_remote(band).map_err(lib_err)?.is_some();
        let local = lib
            .list_bands()
            .map_err(lib_err)?
            .iter()
            .any(|b| b.id == band.to_string());
        let resumable = !linked && lib.join_resumable(band).map_err(lib_err)?;
        let now = now_s();
        Ok(InviteLink {
            band_id: band.to_string(),
            band_name: invite.band_name.clone(),
            from: invite.from.clone(),
            host_name: invite.host.host().to_owned(),
            login: invite.login.clone(),
            issued: invite.issued.map(|d| d.to_string()),
            age_days: invite.age_days(now),
            old: invite.is_old(now),
            known_host: self.is_known_host(&host),
            // A built-in host signs in with its own client ID (security L1).
            client_id: if preset_client_id_in(HOST_PRESETS, &invite.host).is_some() {
                None
            } else {
                invite.client_id.clone()
            },
            accounts: self
                .load_accounts()
                .iter()
                .filter(|a| a.host == host)
                .map(|a| self.view(Some(lib), a))
                .collect(),
            already_here: if linked {
                Some("linked")
            } else if local && !resumable {
                Some("local")
            } else {
                None
            },
            resumable,
            band_local: local,
            code: invite.code().to_string(),
            host,
        })
    }

    /// The invite for a short code, looked up with the signed-in account `(host, user_id)`
    /// (`cs_app` `find_invite_by_code`: the account's band libraries, manifests only; nothing
    /// is downloaded). `code_not_found` / `code_ambiguous` when it does not lead to exactly one
    /// band library.
    fn invite_for_code(
        &self,
        lib: &Library,
        code: InviteCode,
        host: &str,
        user_id: u64,
    ) -> Result<Invite, CommandError> {
        let host = parse_host(host)?.base_url();
        let account = self
            .account_for(&host, user_id)
            .ok_or_else(|| sign_in_required(&host))?;
        let session = self.session(&account)?;
        lib.find_invite_by_code(&session.host_session(), code)
            .map_err(setup_error)
    }

    /// `find_invite_by_code`: "Join with a code" – the band library of a pasted short code
    /// among those the signed-in account `(host, user_id)` can see, as an invitation for
    /// `join_band`.
    pub fn find_invite(
        &self,
        lib: &Library,
        text: &str,
        host: &str,
        user_id: u64,
    ) -> Result<FoundInvite, CommandError> {
        let Pasted::Code(code) = read_pasted(text)? else {
            return Err(plain("invalid_invite", "not a short code"));
        };
        let invite = self.invite_for_code(lib, code, host, user_id)?;
        Ok(FoundInvite {
            text: invite.to_link(),
            invite: InviteView::Link(Box::new(self.invite_view(lib, &invite)?)),
        })
    }

    /// `join_band` with the signed-in account `user_id` at the invite's host.
    ///
    /// A short code instead of a link needs `code_host` (the server of the signed-in account
    /// to search with); the band library is then looked up first (`find_invite_by_code`).
    pub fn join(
        &self,
        lib: &Library,
        text: &str,
        user_id: u64,
        member: Option<&str>,
        code_host: Option<&str>,
        confirmed_size_kib: Option<u64>,
    ) -> Result<JoinResult, CommandError> {
        let invite = match read_pasted(text)? {
            Pasted::Link(invite) => invite,
            Pasted::Code(code) => {
                let host = code_host
                    .ok_or_else(|| invalid("joining with a code needs the server to search"))?;
                Box::new(self.invite_for_code(lib, code, host, user_id)?)
            }
        };
        let host = invite.host.base_url();
        let account = self
            .account_for(&host, user_id)
            .ok_or_else(|| sign_in_required(&host))?;
        let member = match member {
            None => None,
            Some("new") => Some(MemberChoice::New),
            Some(id) if chars(id) <= 128 => Some(MemberChoice::Existing(
                parse_member_id(id).map_err(lib_err)?,
            )),
            Some(_) => return Err(invalid("not a member ID")),
        };
        let band = invite.band_id;
        let reported = self
            .large
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .filter(|(b, _)| *b == band)
            .map(|(_, k)| k);
        let confirmed_size_kib = check_confirmed_size(confirmed_size_kib, reported)?;
        let session = self.session(&account)?;
        let guard = self.start_op("join", band, &session)?;
        let op = Arc::clone(&guard.op);
        let on_step = |s: SetupStep| {
            op.set_step(s);
            if op.cancelled() {
                Err(SetupError::Interrupted(s))
            } else {
                Ok(())
            }
        };
        let sync_on_step = |_: Step| {
            if op.cancelled() {
                Err(SyncError::Cancelled)
            } else {
                Ok(())
            }
        };
        let opts = JoinOptions {
            now_unix_s: now_s(),
            member,
            on_step: Some(&on_step),
            sync_on_step: Some(&sync_on_step),
            confirmed_size_kib,
            ..JoinOptions::default()
        };
        match lib.join_band(&invite, &session.host_session(), &opts) {
            Ok(linked) => Ok(JoinResult::Joined {
                band_id: linked.band_id,
                band_name: invite.band_name.clone(),
                member_id: linked.member_id,
            }),
            Err(_) if op.cancelled() => {
                let c = lib.cancel_setup(band).map_err(lib_err)?;
                Ok(JoinResult::Cancelled {
                    band_id: band.to_string(),
                    resumable: c.is_some_and(|c| c.resumable),
                })
            }
            Err(e) => {
                if let SetupError::LargeDownload { size_kib, .. } = &e {
                    *self.large.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some((band, *size_kib));
                }
                Err(setup_error(e))
            }
        }
    }

    /// The linked band's session (its remote's account).
    fn band_session(
        &self,
        lib: &Library,
        band: BandId,
    ) -> Result<(Session, StoredAccount), CommandError> {
        let remote = lib
            .band_remote(band)
            .map_err(lib_err)?
            .ok_or_else(|| plain("not_shared", "this band is not shared yet"))?;
        let account = self
            .account_for(&remote.host, remote.user_id)
            .ok_or_else(|| sign_in_required(&remote.host))?;
        Ok((self.session(&account)?, account))
    }

    /// `preview_join`: what the host says about the invite's band library (owner, private,
    /// access) before joining, with the signed-in account `user_id` at the invite's host.
    /// Read only; a short code alone needs `code_host` (looked up first).
    pub fn preview_join(
        &self,
        lib: &Library,
        text: &str,
        user_id: u64,
        code_host: Option<&str>,
    ) -> Result<cs_app::sharing::JoinPreview, CommandError> {
        let invite = match read_pasted(text)? {
            Pasted::Link(invite) => invite,
            Pasted::Code(code) => {
                let host = code_host
                    .ok_or_else(|| invalid("joining with a code needs the server to search"))?;
                Box::new(self.invite_for_code(lib, code, host, user_id)?)
            }
        };
        let host = invite.host.base_url();
        let account = self
            .account_for(&host, user_id)
            .ok_or_else(|| sign_in_required(&host))?;
        let session = self.session(&account)?;
        lib.preview_join(&session.host_session(), &invite)
            .map_err(setup_error)
    }

    /// `find_host_user`: "Yes, that is them".
    pub fn find_user(
        &self,
        lib: &Library,
        band: BandId,
        login: &str,
    ) -> Result<FoundUser, CommandError> {
        let login = check_name(login)?;
        cs_host::api::check_login(&login).map_err(|e| host_error(&e))?;
        let (session, _) = self.band_session(lib, band)?;
        let found: Option<HostUser> = lib
            .find_host_user(&session.host_session(), &login)
            .map_err(setup_error)?;
        Ok(match found {
            Some(u) => FoundUser {
                found: true,
                login: u.login,
                full_name: u.full_name,
            },
            None => FoundUser {
                found: false,
                login,
                full_name: String::new(),
            },
        })
    }

    /// `invite_member`, then one sync so the new member record reaches the band library.
    pub fn invite(
        &self,
        lib: &Library,
        band: BandId,
        display_name: &str,
        login: &str,
        member_id: Option<&str>,
    ) -> Result<InviteMade, CommandError> {
        let display_name = check_name(display_name)?;
        let login = check_name(login)?;
        if let Some(id) = member_id {
            if chars(id) > 128 {
                return Err(invalid("not a member ID"));
            }
            parse_member_id(id).map_err(lib_err)?;
        }
        let (session, account) = self.band_session(lib, band)?;
        let result = lib
            .invite_member(
                band,
                &session.host_session(),
                &InviteRequest {
                    display_name,
                    login,
                    member_id: member_id.map(str::to_owned),
                    client_id: invite_client_id(&account),
                },
                now_s(),
            )
            .map_err(setup_error)?;
        drop(session);
        let synced = self
            .sync(lib, band)
            .is_ok_and(|s| s.state == SyncState::Synced);
        Ok(made(lib, band, &account, result, synced))
    }

    /// `invite_again`: the invite of an already mapped member (no host call).
    pub fn invite_again(
        &self,
        lib: &Library,
        band: BandId,
        member: &str,
    ) -> Result<InviteMade, CommandError> {
        if chars(member) > 128 {
            return Err(invalid("not a member ID"));
        }
        let member = parse_member_id(member).map_err(lib_err)?;
        let remote = lib
            .band_remote(band)
            .map_err(lib_err)?
            .ok_or_else(|| plain("not_shared", "this band is not shared yet"))?;
        let account = self
            .account_for(&remote.host, remote.user_id)
            .ok_or_else(|| sign_in_required(&remote.host))?;
        let result = lib
            .invite_for(band, member, invite_client_id(&account), now_s())
            .map_err(setup_error)?;
        Ok(made(lib, band, &account, result, true))
    }

    /// `sync_now`: one sync of a linked band; the result is the status (a failed sync is a
    /// status, not an error; `cs-app` records it).
    pub fn sync(&self, lib: &Library, band: BandId) -> Result<SyncStatusView, CommandError> {
        let remote = lib
            .band_remote(band)
            .map_err(lib_err)?
            .ok_or_else(|| plain("not_shared", "this band is not shared yet"))?;
        if let Some(account) = self.account_for(&remote.host, remote.user_id) {
            let session = self.session(&account)?;
            let identity = lib
                .device_identity(band)
                .map_err(lib_err)?
                .ok_or_else(|| plain("not_shared", "this band is not shared yet"))?;
            let guard = self.start_op("sync", band, &session)?;
            let op = Arc::clone(&guard.op);
            let on_step = |_: Step| {
                if op.cancelled() {
                    Err(SyncError::Cancelled)
                } else {
                    Ok(())
                }
            };
            let on_upload = |p: UploadProgress| op.set_upload(p);
            let mut opts = SyncOptions::new(&identity, now_s());
            opts.on_step = Some(&on_step);
            opts.on_upload = Some(&on_upload);
            // "Stop" (`cancel_band_setup`) sets the session's flag: the sync stops at its next
            // step (and a blocked transfer ends); a stopped sync is not an error.
            let result = lib.sync_linked_band_cancellable(
                band,
                &session.host_session(),
                opts,
                &session.cancel,
            );
            drop(guard);
            if let Err(SetupError::Library(e)) = result {
                return Err(lib_err(e));
            }
        }
        self.band_sharing(lib, band).map(|s| s.sync)
    }

    /// `auto_sync`: one synchronization of every linked band whose automatic sync is due
    /// (`cs_app::sync_status`: on start, every 5 / 15 minutes, backing off after failures),
    /// one band after the other. Skipped (`busy`) while another run, a share, a join or a sync
    /// is in progress – never two at once. Bands whose account is signed out are left alone
    /// (their status says so). A failed sync is recorded by `cs-app` and does not stop the run.
    pub fn auto_sync(&self, lib: &Library) -> Result<AutoSyncResult, CommandError> {
        struct Running<'a>(&'a AtomicBool);
        impl Drop for Running<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let busy = |synced| AutoSyncResult {
            synced,
            skipped: Some("busy"),
        };
        if self.auto_running.swap(true, Ordering::SeqCst) {
            return Ok(busy(Vec::new()));
        }
        let _running = Running(&self.auto_running);
        let mut synced = Vec::new();
        for b in lib.list_bands().map_err(lib_err)? {
            if self
                .op
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_some()
            {
                return Ok(busy(synced));
            }
            let band = cs_app::library::parse_band_id(&b.id).map_err(lib_err)?;
            let Some(remote) = lib.band_remote(band).map_err(lib_err)? else {
                continue;
            };
            if self.account_for(&remote.host, remote.user_id).is_none()
                || !lib
                    .sync_due(band, now_ms(), self.started_ms)
                    .map_err(lib_err)?
            {
                continue;
            }
            match self.sync(lib, band) {
                Ok(_) => synced.push(b.id),
                Err(e) if e.code == "busy" => return Ok(busy(synced)),
                // Not recorded (no session, library error): tried again on the next run.
                Err(_) => {}
            }
        }
        Ok(AutoSyncResult {
            synced,
            skipped: None,
        })
    }

    /// `remove_band_member`: removes the member's access to the band library at the host
    /// (if they have an account there) and marks them as no longer in the band (`cs_app`
    /// `remove_member`: refused for this computer's own member; `stale_record` when the
    /// member changed meanwhile). Their record and content stay. Then one sync, so the
    /// change reaches the band.
    pub fn remove_member(
        &self,
        lib: &Library,
        band: BandId,
        member: &str,
        revision: &str,
    ) -> Result<MemberRemoved, CommandError> {
        if chars(member) > 128 {
            return Err(invalid("not a member ID"));
        }
        if chars(revision) > 128 {
            return Err(invalid("not a revision"));
        }
        let member = parse_member_id(member).map_err(lib_err)?;
        let (session, _) = self.band_session(lib, band)?;
        let summary = lib
            .remove_member(band, member, revision, &session.host_session())
            .map_err(setup_error)?;
        drop(session);
        let synced = self
            .sync(lib, band)
            .is_ok_and(|s| s.state == SyncState::Synced);
        Ok(MemberRemoved {
            member: summary,
            synced,
        })
    }

    /// `diagnostics`: versions, hosts, last sync, last error code. No tokens, no paths.
    pub fn diagnostics(&self, lib: Option<&Library>) -> Result<Diagnostics, CommandError> {
        let accounts = self.load_accounts();
        let mut bands = Vec::new();
        if let Some(lib) = lib {
            for b in lib.list_bands().map_err(lib_err)? {
                let id = cs_app::library::parse_band_id(&b.id).map_err(lib_err)?;
                let remote = lib.band_remote(id).map_err(lib_err)?;
                let setup = lib.setup_status(id).map_err(lib_err)?;
                let st = lib.sync_status(id).map_err(lib_err)?;
                bands.push(BandDiagnostics {
                    band_name: b.name.clone(),
                    host: remote
                        .as_ref()
                        .map(|r| host_name(&r.host))
                        .or_else(|| setup.as_ref().map(|s| host_name(&s.host))),
                    library: remote.as_ref().map(cs_app::sharing::BandRemote::full_name),
                    login: remote.as_ref().map(|r| r.login.clone()),
                    setup_step: setup.map(|s| s.step),
                    last_sync_ms: st.last_success_ms,
                    last_attempt_ms: st.last_attempt_ms,
                    last_error_code: st.last_error,
                    consecutive_failures: st.consecutive_failures,
                    pending_changes: lib.pending_changes(id).map_err(lib_err)?.len(),
                });
            }
        }
        Ok(Diagnostics {
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            library_format: "cs-repo v1",
            invite_format: "cs-invite v1",
            credential_store: self.store().1,
            accounts: accounts
                .iter()
                .map(|a| AccountDiagnostics {
                    host: host_name(&a.host),
                    login: a.login.clone(),
                    kind: a.kind,
                    server_version: a.server_version.clone(),
                })
                .collect(),
            bands,
        })
    }
}

/// The development TLS pins of this build (`CS_DEV_TLS_PIN`, debug builds only).
fn load_dev_tls() -> Result<DevTls, String> {
    DevTls::from_env().map_err(|e| {
        let m = e.to_string();
        eprintln!("{m}");
        m
    })
}

/// A `cs-app` cancel/discard result for the UI.
fn cancelled(c: Option<cs_app::sharing::CancelledSetup>) -> CancelResult {
    match c {
        Some(c) => CancelResult::Cancelled {
            kind: c.kind,
            left_on_host: c.left_on_host,
            host_name: host_name(&c.host),
            resumable: c.resumable,
        },
        None => CancelResult::None,
    }
}

fn stored_account(
    addr: &HostAddress,
    user: &HostUser,
    client_id: Option<String>,
    kind: TokenKind,
    server_version: Option<String>,
) -> StoredAccount {
    StoredAccount {
        host: addr.base_url(),
        user_id: user.id,
        login: user.login.clone(),
        full_name: user.full_name.clone(),
        client_id,
        kind,
        server_version,
    }
}

#[cfg(debug_assertions)]
fn fake_credential(user: &HostUser) -> cs_host::Credential {
    cs_host::Credential {
        kind: CredentialKind::Pat,
        access_token: Secret::new(format!("tok-{}", user.id)),
        refresh_token: None,
        expires_at: None,
        login: user.login.clone(),
        user_id: user.id,
    }
}

/// The client ID put into invites: only a public OAuth client ID of an own server.
fn invite_client_id(a: &StoredAccount) -> Option<String> {
    match a.kind {
        TokenKind::Oauth => a.client_id.clone(),
        TokenKind::Pat => None,
    }
}

fn made(
    lib: &Library,
    band: BandId,
    account: &StoredAccount,
    r: InviteResult,
    synced: bool,
) -> InviteMade {
    let band_name = lib
        .list_bands()
        .ok()
        .and_then(|l| l.into_iter().find(|b| b.id == band.to_string()))
        .map(|b| b.name)
        .unwrap_or_default();
    InviteMade {
        member_id: r.member_id,
        login: r.login,
        link: r.link,
        code: r.code,
        issued: r.issued,
        access_effective: r.access_effective,
        host_name: host_name(&account.host),
        band_name,
        synced,
    }
}

/// Names of the bands linked to `(host, user_id)`.
fn bands_of(lib: &Library, host: &str, user_id: u64) -> Vec<String> {
    let Ok(list) = lib.list_bands() else {
        return Vec::new();
    };
    list.into_iter()
        .filter(|b| {
            cs_app::library::parse_band_id(&b.id)
                .ok()
                .and_then(|id| lib.band_remote(id).ok().flatten())
                .is_some_and(|r| r.host == host && r.user_id == user_id)
        })
        .map(|b| b.name)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_host_ignores_the_invites_client_id() {
        const PRESETS: &[HostPreset] = &[HostPreset {
            label: "Built-in",
            host: "https://git.example.org",
            client_id: "builtin-id",
        }];
        let built_in = HostAddress::parse("https://git.example.org").expect("host");
        let other = HostAddress::parse("https://other.example.org").expect("host");
        assert_eq!(
            pick_client_id(PRESETS, &built_in, Some("evil-id")).expect("id"),
            Some("builtin-id".to_owned())
        );
        assert_eq!(
            pick_client_id(PRESETS, &built_in, None).expect("id"),
            Some("builtin-id".to_owned())
        );
        assert_eq!(
            pick_client_id(PRESETS, &other, Some(" mine ")).expect("id"),
            Some("mine".to_owned())
        );
        assert_eq!(pick_client_id(PRESETS, &other, None).expect("id"), None);
        assert!(pick_client_id(PRESETS, &other, Some("a\u{7}b")).is_err());
    }

    #[test]
    fn github_is_built_in_and_never_uses_the_loopback_flow() {
        let github = HostAddress::parse("github.com").expect("address");
        assert_eq!(
            pick_client_id(HOST_PRESETS, &github, Some("evil-id")).expect("id"),
            Some(cs_host::github::GITHUB_APP_CLIENT_ID.to_owned())
        );
        assert_eq!(
            refuse_device_host(&github).expect_err("refused").code,
            "invalid_argument"
        );
        let other = HostAddress::parse("band-host.example").expect("address");
        assert!(refuse_device_host(&other).is_ok());
    }

    #[test]
    fn device_sign_in_without_an_app_is_not_configured() {
        if !cs_host::github::GITHUB_APP_CLIENT_ID.is_empty() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("cs-github-{}", std::process::id()));
        let state = SharingState::new(&dir);
        let e = state
            .start_device_sign_in("github.com")
            .expect_err("not set up");
        assert_eq!(e.code, "not_configured");
        let e = state
            .start_device_sign_in("music.example.org")
            .expect_err("refused");
        assert_eq!(e.code, "unsupported_host");
    }

    #[test]
    fn confirmed_size_is_positive_and_not_above_the_reported_size() {
        assert_eq!(check_confirmed_size(None, None).expect("none"), None);
        assert_eq!(
            check_confirmed_size(Some(900), Some(1000)).expect("ok"),
            Some(900)
        );
        assert!(check_confirmed_size(Some(0), Some(1000)).is_err());
        assert!(check_confirmed_size(Some(1001), Some(1000)).is_err());
        assert!(check_confirmed_size(Some(5), None).is_err());
    }

    #[test]
    fn large_download_carries_its_size() {
        let e = setup_error(SetupError::LargeDownload {
            size_kib: 2048,
            threshold_kib: 1024,
        });
        assert_eq!(e.code, "large_download");
        assert_eq!(e.details, Some(ErrorDetails::SizeKib(2048)));
    }

    #[test]
    fn inputs_are_bounded_before_use() {
        assert!(parse_host("").is_err());
        assert!(parse_host(&"a".repeat(MAX_HOST_CHARS + 1)).is_err());
        assert_eq!(
            parse_host("http://music.example.org")
                .expect_err("http")
                .code,
            "invalid_address"
        );
        assert_eq!(
            parse_host("Music.Example.org/")
                .expect("address")
                .base_url(),
            "https://music.example.org"
        );
        assert!(check_client_id(" ").is_err());
        assert!(check_client_id("a\u{7}b").is_err());
        assert!(check_client_id(&"c".repeat(MAX_CLIENT_ID_CHARS + 1)).is_err());
        assert_eq!(check_client_id(" abc ").expect("id"), "abc");
        assert!(check_token("two words").is_err());
        assert!(check_token(&"t".repeat(MAX_TOKEN_CHARS + 1)).is_err());
        assert_eq!(check_token(" tok ").expect("token").expose(), "tok");
        assert!(check_name("").is_err());
        assert!(check_name("a\nb").is_err());
        assert!(read_pasted(&"x".repeat(MAX_INVITE_TEXT_CHARS + 1)).is_err());
        assert!(matches!(read_pasted("abcde-fghjk"), Ok(Pasted::Code(_))));
        let e = read_pasted("hello centerstage:join?v=2&host=x")
            .err()
            .expect("refused");
        assert_eq!(e.code, "invite_too_new");
        assert_eq!(
            read_pasted("not an invite").err().expect("refused").code,
            "invalid_invite"
        );
    }

    #[test]
    fn host_errors_have_stable_codes_and_no_secrets() {
        assert_eq!(host_error(&HostError::Network("x".into())).code, "offline");
        assert_eq!(
            host_error(&HostError::SignInTimedOut).code,
            "sign_in_timed_out"
        );
        assert_eq!(
            host_error(&HostError::NotPrivate {
                full_name: "a/b".into()
            })
            .code,
            "not_private"
        );
        assert_eq!(
            setup_error(SetupError::WhoAreYou(vec![])).details,
            Some(ErrorDetails::Members(vec![]))
        );
    }
}
