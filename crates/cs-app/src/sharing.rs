//! Sharing a band through a Git host (M4.4, ADR-0019 §2–§3): "Share this band" (leader),
//! "Join a band" (member), inviting and removing members.
//!
//! # Operations ([`Library`] methods)
//!
//! | Method | What it does |
//! | --- | --- |
//! | [`Library::share_band`] | starts or resumes the setup state machine (below) until the band is linked |
//! | [`Library::join_band`] | starts or resumes joining from an [`Invite`]: sign-in check, download, member, link |
//! | [`Library::setup_status`] / [`Library::cancel_setup`] / [`Library::discard_setup`] | the running setup of a band; cancel stops it (a join stays resumable), discard removes it; both keep the band local and never touch the host |
//! | [`Library::join_resumable`] | whether joining a band again continues an earlier join |
//! | [`Library::preview_join`] | what the host says about an invite's band library (owner, private, invitation) before joining; read only |
//! | [`Library::find_invite_by_code`] | join with only the short code: finds the band library among the account's repositories |
//! | [`Library::band_remote`] | where a linked band's library lives ([`BandRemote`]) |
//! | [`Library::find_host_user`] | look up an invitee by login (the leader confirms "Yes, that is them") |
//! | [`Library::invite_member`] | write access at the host, the member record with the host account, the invite |
//! | [`Library::invite_for`] | the invite of an already mapped member again ("Send the invite again") |
//! | [`Library::member_invitations`] | open invitations at the host (GitHub: invited, not yet joined; expired) |
//! | [`Library::remove_member`] | removes the collaborator at the host (and an open invitation), sets the member inactive |
//! | [`Library::sync_linked_band`] / [`Library::sync_linked_band_cancellable`] | one sync of a linked band (opens its working copy), recording the sync status; the second stops on a cancel flag |
//!
//! # Share: a resumable state machine per band (ADR-0019 §2.3)
//!
//! Stored device-locally (`cs-store` `band_setup`, kind `share`) **before** the next step
//! starts. Every step checks the real state at the host first, so repeating it is safe, and
//! the host is never asked to delete anything.
//!
//! | Step reached | Recorded | On resume |
//! | --- | --- | --- |
//! | [`SetupStep::SignedIn`] | host, account (user ID, login), credential entry name | `GET /user` (sign in again if refused); another account → [`SetupError::AccountMismatch`] |
//! | [`SetupStep::NameChosen`] | owner + repository name `centerstage-<slug>` | GET the repository: missing → create; exists and empty or holding **this** band → adopt; otherwise → next free name (`-2`, `-3`, …) |
//! | [`SetupStep::Created`] | repository ID, clone address; private confirmed | GET again: same ID, still private |
//! | [`SetupStep::Protected`] | branch protection result (best effort) | – |
//! | [`SetupStep::MemberReady`] | the leader's member record (role `admin`, host account mapping; created through the journal if missing) | the mapping is found again in the library |
//! | [`SetupStep::Uploaded`] | head on the host | one `cs_sync` sync: local commit, fetch, batched fast-forward push of what is missing |
//! | [`SetupStep::Linked`] | `BandAccount` (`git_remote`, credential entry), [`BandRemote`], setup row removed – one transaction | – |
//!
//! "Empty or holding this band" is decided by a fetch into a throw-away working copy
//! (`cs_sync` barriers: an empty remote or a manifest with this band ID is accepted; another
//! band, a missing manifest or foreign files are refused) – the host's `empty` flag lags
//! behind pushes (M4.1). A repository the host reports as public stops the setup before
//! anything is uploaded ([`cs_host::HostError::NotPrivate`]).
//!
//! # Join (ADR-0019 §3.3)
//!
//! Refused when the band is already linked on this device ([`SetupError::AlreadyLinked`]) or
//! already in the library without a running join ([`SetupError::BandAlreadyLocal`]; linking
//! an existing local band is a later step – nothing local is touched). A join stopped by
//! [`Library::cancel_setup`] keeps its setup row (marked stopped) and its working copy and is
//! **resumed** by joining again with an invite for the same band library (M4.5c); one
//! discarded after the download ([`Library::discard_setup`] keeps the band and its working
//! copy) is resumed when the working copy belongs to this band and to the invite's
//! repository. Either way the resumed join synchronizes first, merging what changed locally
//! since then with the band library (nothing is discarded), then the band is linked.
//! On GitHub the member's open invitation to the band library is accepted first (the
//! leader's invite created it; an expired one is `invitation_expired`).
//! [`Library::join_resumable`] tells the UI whether joining again continues. With only the
//! short code, [`Library::find_invite_by_code`] finds the band library and makes the invite. The signed-in account must be the
//! invited one ([`SetupError::WrongAccount`]): compared by the host account ID when it is
//! known (the invite's `uid`, else the invited member's recorded account at this host),
//! otherwise by login, case-insensitively. The library is downloaded into
//! the band's working copy and published by one sync (the `cs_sync` barriers and staging
//! validation apply). The device's member: the invite's member record, else the record
//! mapped to this host account, else [`SetupError::WhoAreYou`] (call again with
//! [`JoinOptions::member`]). A missing mapping is added through the journal. Interrupted at
//! any point, calling [`Library::join_band`] again with the same invite continues.
//!
//! # Members at the host (ADR-0019 §3.1, §3.5)
//!
//! - **Invite:** the host looks the login up; Gitea answers 404 for users with private
//!   visibility, so "not found" is not proof – the collaborator is added by exact name and the
//!   account is confirmed from the collaborator list. A member already mapped to that account
//!   is reused (no duplicate record). The member record (role `member`, the host account) is
//!   written through the journal, so the next sync shares it. The caller synchronizes before
//!   showing the invite.
//! - **Remove:** the collaborator is removed at the host (found by user ID, the login may have
//!   changed), then the member becomes inactive (their content stays). Their device keeps its
//!   copy – the app cannot wipe another device. Removing this device's own member is refused.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use cs_domain::band::{BandMember, HostAccount, MemberRole};
use cs_domain::id::{BandId, MemberId};
use cs_host::{
    Account, CollaboratorAdded, GitHost, HostError, HostInvitation, HostKind, HostRepo, HostUser,
    Permission, RepoRef, Secret,
};
use cs_store::{BandAccount, BandSetupRow, DataSource, SetupKind};
use cs_sync::{
    CommitIdentity, CredentialSource, Git2Transport, HttpsCredentials, LibraryRepo, RemotePolicy,
    RemoteUrl, SecretToken, Step, SyncError, SyncOptions, SyncOutcome, SyncReport, Transport,
    UploadProgress,
};
use serde::{Deserialize, Serialize};

use crate::edit::{edit_error, read_error};
use crate::invite::{Invite, InviteCode};
use crate::library::{Library, LibraryError};
use crate::members::{
    create_mapped_member, find_mapped, load_member, update_member_record, with_host_account,
};

/// Folder of a band's library working copy below the band folder.
pub const LIBRARY_FOLDER: &str = "library";
/// Folder of the throw-away working copy used to check an existing repository.
const PROBE_FOLDER: &str = "library-probe";
/// Longest repository name slug (ADR-0019 §2.1).
pub const MAX_SLUG_CHARS: usize = 40;
/// How many names (`-2`, `-3`, …) are tried before giving up.
const MAX_NAME_ATTEMPTS: u32 = 100;
/// Repository list pages read by [`Library::find_invite_by_code`].
pub const MAX_CODE_REPO_PAGES: u32 = 20;
/// Band manifests read by [`Library::find_invite_by_code`].
pub const MAX_CODE_MANIFEST_READS: usize = 200;
/// Largest `manifest.json` read from a host.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
/// Format version of the JSON in `band_setup` / `band_remotes`.
const STATE_VERSION: u32 = 1;

// ------------------------------------------------------------------------------------ types

/// What the app needs to talk to the host for one operation: the host API, the signed-in
/// account (tokens from the OS credential store, single-flight refresh), the Git transport
/// (with credentials, see [`git_transport`]) and the remote policy (`HTTPS_ONLY` in release
/// builds; tests use local repositories).
pub struct HostSession<'a> {
    pub host: &'a dyn GitHost,
    pub account: Account,
    pub transport: &'a dyn Transport,
    pub remote_policy: RemotePolicy,
}

impl std::fmt::Debug for HostSession<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostSession")
            .field("host", &self.host.address().base_url())
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

impl HostSession<'_> {
    fn call<T>(
        &self,
        f: impl Fn(&dyn GitHost, &Secret) -> Result<T, HostError>,
    ) -> Result<T, SetupError> {
        self.account
            .call(|t| f(self.host, t))
            .map_err(SetupError::Host)
    }

    fn host_key(&self) -> String {
        self.host.address().base_url()
    }
}

/// Git over HTTPS credentials from a signed-in account: the login and a fresh access token
/// (ADR-0019 §1.5). The token never leaves the credential callback, and only goes to the
/// account's own host and port (M4.8 L2): any other remote gets none.
pub struct AccountCredentials {
    account: Account,
    login: String,
}

impl AccountCredentials {
    #[must_use]
    pub fn new(account: Account, login: &str) -> Self {
        Self {
            account,
            login: login.to_owned(),
        }
    }

    /// Whether `remote` is on the account's host and port.
    fn is_own_host(&self, remote: &RemoteUrl) -> bool {
        let own = self.account.key().host_key();
        let own = own.split('/').next().unwrap_or(own);
        remote
            .origin()
            .as_deref()
            .and_then(|o| o.split_once("://"))
            .is_some_and(|(_, authority)| authority.eq_ignore_ascii_case(own))
    }
}

impl CredentialSource for AccountCredentials {
    fn credentials_for(&self, remote: &RemoteUrl) -> Option<HttpsCredentials> {
        if !self.is_own_host(remote) {
            return None;
        }
        let token = self.account.access_token().ok()?;
        Some(HttpsCredentials {
            username: self.login.clone(),
            token: SecretToken::new(token.expose()),
        })
    }
}

/// A Git transport that authenticates as `account` (`login` = the host login).
#[must_use]
pub fn git_transport(account: &Account, login: &str) -> Git2Transport {
    Git2Transport::new().with_credentials(Box::new(AccountCredentials::new(account.clone(), login)))
}

/// Where a linked band's library lives (device-local, `cs-store` `band_remotes`). Never a
/// token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BandRemote {
    /// Normalised host address (`https://…`).
    pub host: String,
    /// `gitea` or `github`.
    pub host_kind: String,
    pub owner: String,
    pub name: String,
    /// The repository's ID at the host.
    pub repo_id: u64,
    /// HTTPS clone address (no credentials).
    pub clone_url: String,
    /// This device's host account.
    pub user_id: u64,
    pub login: String,
    /// Credential store entry of that account (`git:<host>:<user id>`).
    pub credential_ref: String,
}

impl BandRemote {
    /// `owner/name`.
    #[must_use]
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

#[derive(Serialize, Deserialize)]
struct StoredRemote {
    v: u32,
    #[serde(flatten)]
    remote: BandRemote,
}

/// A step of a setup (share or join) that has been reached and recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupStep {
    /// The account was checked at the host.
    SignedIn,
    /// Share: the repository name is chosen.
    NameChosen,
    /// Share: the private repository exists.
    Created,
    /// Share: branch protection was attempted (best effort).
    Protected,
    /// Share: the leader's member record exists.
    MemberReady,
    /// Share: the band library is on the host.
    Uploaded,
    /// Join: the band library was downloaded and published to the library.
    Downloaded,
    /// The band is linked (setup row removed).
    Linked,
}

/// Device-local state of a running setup (`band_setup.state`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SetupState {
    v: u32,
    step: SetupStep,
    host: String,
    host_kind: String,
    user_id: u64,
    login: String,
    credential_ref: String,
    #[serde(default)]
    owner: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    repo_id: Option<u64>,
    #[serde(default)]
    clone_url: Option<String>,
    #[serde(default)]
    protected: Option<bool>,
    #[serde(default)]
    member_id: Option<MemberId>,
    #[serde(default)]
    head: Option<String>,
    /// Join: stopped by [`Library::cancel_setup`]; kept so that joining again continues.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    stopped: bool,
}

/// A running setup as the UI sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupStatus {
    pub band_id: String,
    /// `share` or `join`.
    pub kind: &'static str,
    pub step: SetupStep,
    pub host: String,
    pub login: String,
    /// `owner/name` once chosen.
    pub library: Option<String>,
    pub started_at_ms: i64,
    /// A join stopped by [`Library::cancel_setup`] (not running, kept to be continued).
    pub stopped: bool,
    /// Calling [`Library::share_band`] / [`Library::join_band`] again continues from
    /// [`SetupStatus::step`] (always `true` for a recorded setup).
    pub resumable: bool,
}

/// What [`Library::cancel_setup`] left behind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelledSetup {
    pub kind: &'static str,
    /// A repository created by the cancelled share stays on the host (never deleted by the
    /// app): its `owner/name` and host, for "you can delete it on the website".
    pub left_on_host: Option<String>,
    pub host: String,
    /// A stopped join: kept, joining again continues ([`Library::discard_setup`] removes it).
    pub resumable: bool,
}

/// Options of [`Library::share_band`].
#[derive(Default)]
pub struct ShareOptions<'a> {
    /// Commit time of the upload (Unix seconds).
    pub now_unix_s: i64,
    /// Upload budget per push (default: `cs_sync`'s).
    pub upload_budget_bytes: Option<u64>,
    /// Upload progress ("Uploading 12 of 80 MB").
    pub on_upload: Option<&'a dyn Fn(UploadProgress)>,
    /// Called after every recorded step; an error stops there (tests: interruption).
    pub on_step: Option<&'a dyn Fn(SetupStep) -> Result<(), SetupError>>,
    /// Passed to the sync ([`SyncOptions::on_step`]).
    pub sync_on_step: Option<&'a dyn Fn(Step) -> Result<(), SyncError>>,
}

/// Options of [`Library::join_band`].
#[derive(Default)]
pub struct JoinOptions<'a> {
    pub now_unix_s: i64,
    /// Who this device is, when the invite's member is unknown ([`SetupError::WhoAreYou`]).
    pub member: Option<MemberChoice>,
    pub on_step: Option<&'a dyn Fn(SetupStep) -> Result<(), SetupError>>,
    pub sync_on_step: Option<&'a dyn Fn(Step) -> Result<(), SyncError>>,
    /// The size (KiB) of [`SetupError::LargeDownload`] the user agreed to download.
    pub confirmed_size_kib: Option<u64>,
    /// Download limits (threat model T18; tests use small ones).
    pub limits: DownloadLimits,
}

/// Download limits of a join (threat model T18).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadLimits {
    /// A band library larger than this (the host's size) needs the user's confirmation
    /// ([`SetupError::LargeDownload`]). Default 500 MiB.
    pub confirm_above_kib: u64,
    /// The download stops above this many bytes ([`SyncError::DownloadTooLarge`]), or above
    /// twice a confirmed size if that is more. Default 4 GiB.
    pub hard_cap_bytes: u64,
}

/// Default of [`DownloadLimits::confirm_above_kib`].
pub const DOWNLOAD_CONFIRM_ABOVE_KIB: u64 = 500 * 1024;

impl Default for DownloadLimits {
    fn default() -> Self {
        Self {
            confirm_above_kib: DOWNLOAD_CONFIRM_ABOVE_KIB,
            hard_cap_bytes: cs_sync::DEFAULT_MAX_FETCH_BYTES,
        }
    }
}

impl DownloadLimits {
    /// The most bytes the download of a library of `size_kib` (the host's figure) may
    /// receive; `ask`: a large library without a matching confirmation is refused first.
    fn cap(self, size_kib: u64, confirmed_kib: Option<u64>, ask: bool) -> Result<u64, SetupError> {
        if ask && size_kib > self.confirm_above_kib && confirmed_kib.is_none_or(|c| c < size_kib) {
            return Err(SetupError::LargeDownload {
                size_kib,
                threshold_kib: self.confirm_above_kib,
            });
        }
        let confirmed = confirmed_kib.map_or(0, |c| c.saturating_mul(2048));
        Ok(self.hard_cap_bytes.max(confirmed))
    }
}

/// The answer to "Who are you in <band>?".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberChoice {
    Existing(MemberId),
    /// "I am new": a new member record (role `member`).
    New,
}

/// Result of a finished share or join.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Linked {
    pub band_id: String,
    pub member_id: String,
    pub remote: BandRemote,
    /// Share: whether branch protection is in place (best effort, Gitea).
    pub protected: Option<bool>,
}

/// A member a joining user may be (for "Who are you?").
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberCandidate {
    pub id: String,
    pub display_name: String,
}

/// Input of [`Library::invite_member`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InviteRequest {
    /// Display name for a new member record.
    pub display_name: String,
    /// The member's login at the host (exact).
    pub login: String,
    /// Map an existing member record instead of creating one.
    #[serde(default)]
    pub member_id: Option<String>,
    /// Public client ID put into the invite (own servers).
    #[serde(default)]
    pub client_id: Option<String>,
}

/// Result of [`Library::invite_member`] / [`Library::invite_for`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteResult {
    pub member_id: String,
    pub login: String,
    pub user_id: u64,
    /// `true`: access is effective (Gitea); `false`: the member must accept (GitHub) – their
    /// app does that when joining. [`Library::invite_for`] does not ask the host and says
    /// `true`; [`Library::member_invitations`] has the current state.
    pub access_effective: bool,
    /// `centerstage:join?v=1&…`
    pub link: String,
    /// `XXXXX-XXXXX`
    pub code: String,
    /// UTC date the invite was made (`YYYY-MM-DD`, also in the link).
    pub issued: String,
}

/// What the host says about the band library of an invite, before joining
/// ([`Library::preview_join`], M4.8 L3: invite links are not authenticated, so the join
/// screen shows who really owns the library). Everything except `band_name` / `from` comes
/// from the host; those two are the link's unverified text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinPreview {
    /// Normalised host address of the invite.
    pub host: String,
    /// The repository's owner login as the host reports it (the repository, or the
    /// signed-in user's invitation to it); `None` when the host shows neither.
    pub owner_login: Option<String>,
    /// Repository name (the host's when it shows the repository, else the link's).
    pub repo_name: String,
    /// Whether the repository is private, when the host says so (`false`: warn).
    pub private: Option<bool>,
    /// Who sent the host invitation (GitHub, not accepted yet).
    pub inviter_login: Option<String>,
    /// Whether the host lets the signed-in account see the library now.
    pub access: JoinAccess,
    /// Whether the owner is a leader (admin member with an account at this host) of the band
    /// as this device already knows it; `None` when the band is not known here or has no
    /// leader account at this host, or the owner is unknown.
    pub owner_is_known_leader: Option<bool>,
    /// Band name from the link (unverified).
    pub band_name: String,
    /// Inviter's display name from the link (unverified).
    pub from: String,
}

/// Access of the signed-in account to an invite's band library ([`JoinPreview::access`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinAccess {
    /// The repository is visible (collaborator or owner; or public).
    Visible,
    /// Not visible yet; an open invitation to it waits (accepted by the join).
    InvitationPending,
    /// Not visible; the invitation to it expired (ask for a new one).
    InvitationExpired,
    /// Not visible and no invitation (not invited, removed, wrong account or link).
    NotVisible,
}

/// Errors of sharing, joining and host member management.
#[derive(Debug)]
pub enum SetupError {
    /// A library error (unknown band, database, validation).
    Library(LibraryError),
    /// The host API (redacted). `SignInRequired` → "Sign in again to <host>".
    Host(HostError),
    /// The band library transfer.
    Sync(SyncError),
    /// The setup was started with another host account than the one signed in now.
    AccountMismatch { expected: String, actual: String },
    /// Join: the signed-in account is not the invited one.
    WrongAccount { expected: String, actual: String },
    /// The session's host is not the host of the invite / the band library.
    HostMismatch { expected: String, actual: String },
    /// Another kind of setup runs for this band.
    SetupConflict(String),
    /// The band is already linked to a band library on this device.
    AlreadyLinked,
    /// Join: the band is already in this library (not linked); nothing was changed.
    BandAlreadyLocal,
    /// The band is not linked to a band library (share it first).
    NotShared,
    /// Join: the host does not let this account see the band library (not invited, removed,
    /// or the invitation not accepted yet).
    NoAccess,
    /// Share: no free repository name.
    NoFreeName,
    /// Share: the repository recorded by the setup was replaced at the host (other ID).
    RepositoryReplaced,
    /// Invite: the host has no account with that login.
    UnknownHostUser(String),
    /// Join: which member is this device? (no matching member record)
    WhoAreYou(Vec<MemberCandidate>),
    /// The band library cannot be changed by this app (blocking issues, newer format).
    ReadOnly(Vec<String>),
    /// The sync stopped for review (mass deletion guard).
    NeedsReview,
    /// A refused action (e.g. removing this device's own member).
    Refused(String),
    /// A step hook stopped the setup (tests).
    Interrupted(SetupStep),
    /// Join with a code: no band library with this code is visible to the signed-in account.
    CodeNotFound,
    /// Join with a code: several band libraries of this band (`owner/name`); use the link.
    CodeAmbiguous(Vec<String>),
    /// Join: the chosen (or invited) member is linked to another account at this host; a
    /// join never takes over someone else's member record.
    MemberTaken,
    /// Join: the chosen (or invited) member was removed from the band.
    MemberInactive,
    /// Join: the band library is larger than the confirmation threshold (T18); join again
    /// with [`JoinOptions::confirmed_size_kib`] set to `size_kib` after the user agreed.
    LargeDownload { size_kib: u64, threshold_kib: u64 },
}

impl SetupError {
    /// Stable machine-readable code for the UI.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Library(e) => e.code(),
            Self::Host(HostError::SignInRequired | HostError::RefreshNeedsClientSecret) => {
                "sign_in_required"
            }
            Self::Host(HostError::InvitationExpired) => "invitation_expired",
            Self::Host(HostError::NotConfigured(_)) => "not_configured",
            Self::Host(HostError::NotPrivate { .. }) => "not_private",
            Self::Host(HostError::Network(_)) | Self::Sync(SyncError::Network(_)) => "offline",
            Self::Host(_) => "host_error",
            Self::Sync(SyncError::AccessDenied) => "access_removed",
            Self::Sync(
                SyncError::AuthenticationRequired
                | SyncError::AuthenticationFailed
                | SyncError::AuthenticationMaybeFailed(_),
            ) => "sign_in_required",
            Self::Sync(SyncError::ServerRefusedSize | SyncError::AssetTooLargeForServer { .. }) => {
                "server_limit"
            }
            Self::Sync(SyncError::LocalStorage(_)) => "local_storage",
            Self::Sync(SyncError::Busy | SyncError::LocalBusy) => "busy",
            Self::Sync(SyncError::DownloadTooLarge { .. }) => "download_too_large",
            Self::Sync(SyncError::Cancelled) => "cancelled",
            Self::Sync(_) => "sync_error",
            Self::AccountMismatch { .. } => "account_mismatch",
            Self::WrongAccount { .. } => "wrong_account",
            Self::HostMismatch { .. } => "host_mismatch",
            Self::SetupConflict(_) => "setup_conflict",
            Self::AlreadyLinked => "already_linked",
            Self::BandAlreadyLocal => "band_already_local",
            Self::NotShared => "not_shared",
            Self::NoAccess => "no_access",
            Self::NoFreeName => "no_free_name",
            Self::RepositoryReplaced => "repository_replaced",
            Self::UnknownHostUser(_) => "unknown_host_user",
            Self::WhoAreYou(_) => "who_are_you",
            Self::ReadOnly(_) => "read_only",
            Self::NeedsReview => "needs_review",
            Self::Refused(_) => "refused",
            Self::Interrupted(_) => "interrupted",
            Self::CodeNotFound => "code_not_found",
            Self::CodeAmbiguous(_) => "code_ambiguous",
            Self::MemberTaken => "member_taken",
            Self::MemberInactive => "member_inactive",
            Self::LargeDownload { .. } => "large_download",
        }
    }
}

impl std::fmt::Display for SetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Library(e) => write!(f, "{e}"),
            Self::Host(e) => write!(f, "{e}"),
            Self::Sync(e) => write!(f, "{e}"),
            Self::AccountMismatch { expected, actual } => write!(
                f,
                "this setup was started as {expected}; you are signed in as {actual}"
            ),
            Self::WrongAccount { expected, actual } => write!(
                f,
                "this invitation is for {expected}, you are signed in as {actual}"
            ),
            Self::HostMismatch { expected, actual } => {
                write!(f, "this needs {expected}, not {actual}")
            }
            Self::SetupConflict(m) | Self::Refused(m) => f.write_str(m),
            Self::AlreadyLinked => f.write_str("this band is already on this computer"),
            Self::BandAlreadyLocal => {
                f.write_str("this band is already in the library on this computer (not shared yet)")
            }
            Self::NotShared => f.write_str("this band is not shared yet"),
            Self::NoAccess => f.write_str("you have no access to this band library"),
            Self::NoFreeName => f.write_str("no free name for the band library"),
            Self::RepositoryReplaced => {
                f.write_str("the band library on the host was replaced by another one")
            }
            Self::UnknownHostUser(l) => write!(f, "the host has no user {l:?}"),
            Self::WhoAreYou(_) => f.write_str("choose which member you are"),
            Self::ReadOnly(b) => write!(f, "the band library cannot be changed: {}", b.join("; ")),
            Self::NeedsReview => f.write_str("the band library has changes to review"),
            Self::Interrupted(s) => write!(f, "interrupted after {s:?}"),
            Self::CodeNotFound => {
                f.write_str("no band library with this code is shared with this account")
            }
            Self::CodeAmbiguous(l) => write!(
                f,
                "several band libraries have this code ({}); ask for the invitation link",
                l.join(", ")
            ),
            Self::MemberTaken => {
                f.write_str("this member is already linked to another account at this host")
            }
            Self::MemberInactive => f.write_str("this member was removed from the band"),
            Self::LargeDownload { size_kib, .. } => write!(
                f,
                "the band library is {} MiB; confirm the download",
                size_kib.div_ceil(1024)
            ),
        }
    }
}

impl std::error::Error for SetupError {}

impl From<LibraryError> for SetupError {
    fn from(e: LibraryError) -> Self {
        Self::Library(e)
    }
}

impl From<SyncError> for SetupError {
    fn from(e: SyncError) -> Self {
        Self::Sync(e)
    }
}

impl From<HostError> for SetupError {
    fn from(e: HostError) -> Self {
        Self::Host(e)
    }
}

fn kind_name(kind: HostKind) -> &'static str {
    match kind {
        HostKind::Gitea => "gitea",
        HostKind::GitHub => "github",
    }
}

fn setup_kind_name(kind: SetupKind) -> &'static str {
    match kind {
        SetupKind::Share => "share",
        SetupKind::Join => "join",
    }
}

fn codec(e: serde_json::Error) -> LibraryError {
    LibraryError::Failed(format!("cannot read the band setup state: {e}"))
}

fn to_json<T: Serialize>(v: &T) -> Result<String, LibraryError> {
    serde_json::to_string(v)
        .map_err(|e| LibraryError::Failed(format!("cannot write the band setup state: {e}")))
}

// ---------------------------------------------------------------------- repository naming

/// The repository name slug of a band name (ADR-0019 §2.1): ASCII (common Latin letters
/// transliterated), lowercase, `[a-z0-9-]`, runs of other characters → one `-`, trimmed, at
/// most [`MAX_SLUG_CHARS`] characters; empty → `band`.
#[must_use]
pub fn repo_slug(band_name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in band_name.chars().flat_map(char::to_lowercase) {
        let t = transliterate(c);
        for d in t.chars() {
            if d.is_ascii_alphanumeric() {
                out.push(d);
                dash = false;
            } else if !dash && !out.is_empty() {
                out.push('-');
                dash = true;
            }
        }
    }
    let mut s: String = out.trim_matches('-').chars().take(MAX_SLUG_CHARS).collect();
    while s.ends_with('-') {
        s.pop();
    }
    if s.is_empty() { "band".to_owned() } else { s }
}

fn transliterate(c: char) -> String {
    let s = match c {
        'à' | 'á' | 'â' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ä' | 'æ' => "ae",
        'ç' | 'ć' | 'č' => "c",
        'ď' | 'đ' | 'ð' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => "i",
        'ł' | 'ľ' | 'ĺ' => "l",
        'ñ' | 'ń' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ø' | 'ō' | 'ő' => "o",
        'ö' | 'œ' => "oe",
        'ŕ' | 'ř' => "r",
        'ś' | 'š' | 'ş' => "s",
        'ß' => "ss",
        'ť' | 'ţ' => "t",
        'ù' | 'ú' | 'û' | 'ū' | 'ů' | 'ű' | 'ų' => "u",
        'ü' => "ue",
        'ý' | 'ÿ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        'þ' => "th",
        c if c.is_ascii() => return c.to_string(),
        _ => " ",
    };
    s.to_owned()
}

fn repo_name(slug: &str, attempt: u32) -> String {
    if attempt <= 1 {
        format!("centerstage-{slug}")
    } else {
        format!("centerstage-{slug}-{attempt}")
    }
}

fn description(band_name: &str) -> String {
    format!(
        "Band library of {band_name}, managed by the Centerstage app. Please do not edit files \
         here."
    )
}

// --------------------------------------------------------------------------------- library

impl Library {
    /// The band's library working copy: `<data_dir>/bands/<band_id>/library`.
    #[must_use]
    pub fn band_library_dir(&self, band: BandId) -> PathBuf {
        self.data_dir()
            .join("bands")
            .join(band.to_string())
            .join(LIBRARY_FOLDER)
    }

    /// Where the linked band's library lives; `None` when not linked.
    pub fn band_remote(&self, band: BandId) -> Result<Option<BandRemote>, LibraryError> {
        let raw = self
            .store
            .read(|r| r.get_band_remote(band))
            .map_err(read_error)?;
        raw.map(|j| {
            serde_json::from_str::<StoredRemote>(&j)
                .map(|s| s.remote)
                .map_err(codec)
        })
        .transpose()
    }

    /// The running setup of `band`, if any.
    pub fn setup_status(&self, band: BandId) -> Result<Option<SetupStatus>, LibraryError> {
        let Some((row, state)) = self.load_setup(band)? else {
            return Ok(None);
        };
        Ok(Some(SetupStatus {
            band_id: band.to_string(),
            kind: setup_kind_name(row.kind),
            step: state.step,
            host: state.host.clone(),
            login: state.login.clone(),
            library: state
                .owner
                .as_ref()
                .zip(state.name.as_ref())
                .map(|(o, n)| format!("{o}/{n}")),
            started_at_ms: row.started_at_ms,
            stopped: state.stopped,
            resumable: true,
        }))
    }

    /// Whether joining `band` again continues an earlier join on this device: a recorded join
    /// setup (running, interrupted or stopped), or a join discarded after its download (the
    /// band is local, not linked, and its band library working copy is kept).
    pub fn join_resumable(&self, band: BandId) -> Result<bool, LibraryError> {
        if let Some((row, _)) = self.load_setup(band)? {
            return Ok(row.kind == SetupKind::Join);
        }
        let (local, linked) = self
            .store
            .read(|r| {
                Ok((
                    r.get_band(band)?.is_some(),
                    r.get_band_remote(band)?.is_some(),
                ))
            })
            .map_err(read_error)?;
        Ok(local && !linked && has_sync_state(&self.band_library_dir(band)))
    }

    /// Cancels the running setup of `band`. The band and every record stay as they are, and
    /// **nothing is deleted at the host**: a repository a share created is reported in
    /// [`CancelledSetup::left_on_host`]. `None` if no setup is recorded.
    ///
    /// - **Share:** the setup row and the unlinked working copy are removed (sharing again
    ///   starts over and adopts the repository it finds).
    /// - **Join:** the join is only **stopped**: its setup row (marked stopped) and the band
    ///   library working copy with what was downloaded so far are kept, so
    ///   [`Library::join_band`] with an invite for the same band library continues
    ///   ([`CancelledSetup::resumable`], [`SetupStatus::stopped`]). Idempotent.
    ///   [`Library::discard_setup`] removes a stopped join.
    pub fn cancel_setup(&self, band: BandId) -> Result<Option<CancelledSetup>, LibraryError> {
        let Some((row, mut state)) = self.load_setup(band)? else {
            return Ok(None);
        };
        if row.kind == SetupKind::Join {
            if !state.stopped {
                state.stopped = true;
                self.save_setup(band, SetupKind::Join, &state)?;
            }
            remove_dir_if_exists(&self.probe_dir(band))?;
            return Ok(Some(CancelledSetup {
                kind: setup_kind_name(row.kind),
                left_on_host: None,
                host: state.host,
                resumable: true,
            }));
        }
        self.discard_setup(band)
    }

    /// Removes the setup of `band` for good: the setup row and the band's unlinked working
    /// copy are removed; the band and every record stay as they are, nothing is deleted at
    /// the host. A join whose download already reached the library keeps its working copy
    /// (it records where the band came from), so joining again with an invite for the same
    /// band library still resumes ([`Library::join_resumable`]). `None` if no setup is
    /// recorded.
    pub fn discard_setup(&self, band: BandId) -> Result<Option<CancelledSetup>, LibraryError> {
        let Some((row, state)) = self.load_setup(band)? else {
            return Ok(None);
        };
        let linked = self.band_remote(band)?.is_some();
        let downloaded_join = row.kind == SetupKind::Join
            && self
                .store
                .read(|r| r.get_band(band))
                .map_err(read_error)?
                .is_some();
        self.store
            .write(move |w| w.delete_band_setup(band))
            .map_err(edit_error)?;
        if !linked {
            if !downloaded_join {
                remove_dir_if_exists(&self.band_library_dir(band))?;
            }
            remove_dir_if_exists(&self.probe_dir(band))?;
        }
        Ok(Some(CancelledSetup {
            kind: setup_kind_name(row.kind),
            left_on_host: (row.kind == SetupKind::Share && state.repo_id.is_some()).then(|| {
                format!(
                    "{}/{}",
                    state.owner.unwrap_or_default(),
                    state.name.unwrap_or_default()
                )
            }),
            host: state.host,
            resumable: downloaded_join && !linked,
        }))
    }

    fn probe_dir(&self, band: BandId) -> PathBuf {
        self.data_dir()
            .join("bands")
            .join(band.to_string())
            .join(PROBE_FOLDER)
    }

    fn load_setup(&self, band: BandId) -> Result<Option<(BandSetupRow, SetupState)>, LibraryError> {
        let row = self
            .store
            .read(|r| r.get_band_setup(band))
            .map_err(read_error)?;
        row.map(|row| {
            let state: SetupState = serde_json::from_str(&row.state).map_err(codec)?;
            Ok((row, state))
        })
        .transpose()
    }

    fn save_setup(
        &self,
        band: BandId,
        kind: SetupKind,
        state: &SetupState,
    ) -> Result<(), LibraryError> {
        let json = to_json(state)?;
        self.store
            .write(move |w| w.put_band_setup(band, kind, &json))
            .map_err(edit_error)
    }

    /// Records `state` and calls the step hook.
    fn reach(
        &self,
        band: BandId,
        kind: SetupKind,
        state: &mut SetupState,
        step: SetupStep,
        hook: Option<&dyn Fn(SetupStep) -> Result<(), SetupError>>,
    ) -> Result<(), SetupError> {
        state.step = step;
        self.save_setup(band, kind, state)?;
        if let Some(h) = hook {
            h(step)?;
        }
        Ok(())
    }

    fn band_members(&self, band: BandId) -> Result<Vec<BandMember>, LibraryError> {
        self.store
            .read(|r| {
                if r.get_band(band)?.is_none() {
                    return Ok(Err(LibraryError::UnknownBand(band)));
                }
                Ok(Ok(r.list_members(band)?))
            })
            .map_err(read_error)?
    }

    /// Opens the band's working copy for `clone_url`, or creates it. An interrupted init
    /// (no sync state) is removed and created again (it holds no data).
    fn open_or_init_library(
        &self,
        band: BandId,
        clone_url: &str,
        session: &HostSession<'_>,
    ) -> Result<LibraryRepo, SetupError> {
        let dir = self.band_library_dir(band);
        let policy = session.remote_policy;
        let url = clone_remote(session, clone_url)?;
        if dir.exists() {
            match LibraryRepo::open(&dir, policy) {
                Ok(repo) => {
                    if repo.band_id() != band || repo.remote() != &url {
                        return Err(SetupError::Library(LibraryError::Failed(format!(
                            "the band library folder {} belongs to another band library",
                            dir.display()
                        ))));
                    }
                    return Ok(repo);
                }
                Err(SyncError::NotALibrary { .. }) if !has_sync_state(&dir) => {
                    remove_dir_if_exists(&dir)?;
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(LibraryRepo::init(&dir, &url, band)?)
    }

    /// Whether the repository at `clone_url` is empty or holds this band (a fetch into a
    /// throw-away working copy; the `cs_sync` barriers decide).
    fn adoptable(
        &self,
        band: BandId,
        clone_url: &str,
        session: &HostSession<'_>,
    ) -> Result<bool, SetupError> {
        let url = clone_remote(session, clone_url)?;
        let dir = self.probe_dir(band);
        remove_dir_if_exists(&dir)?;
        let repo = LibraryRepo::init(&dir, &url, band)?;
        let fetched = cs_sync::fetch(session.transport, &repo);
        drop(repo);
        remove_dir_if_exists(&dir)?;
        match fetched {
            Ok(_) => Ok(true),
            Err(SyncError::RemoteContentRejected { .. } | SyncError::RemoteTooLarge { .. }) => {
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Writes the link (band account, remote, setup row removed) in one transaction, with
    /// the successful sync of the share / join as the band's sync status (attempt and success
    /// at `synced_ms`), so a freshly linked band does not show "not synchronized yet".
    fn link(
        &self,
        band: BandId,
        member: &BandMember,
        remote: &BandRemote,
        synced_ms: i64,
    ) -> Result<(), SetupError> {
        let json = to_json(&StoredRemote {
            v: STATE_VERSION,
            remote: remote.clone(),
        })?;
        let account = BandAccount {
            band_id: band,
            member_id: member.id,
            display_name: member.display_name.clone(),
            data_source: DataSource::GitRemote,
            credential_ref: Some(remote.credential_ref.clone()),
            last_opened_ms: None,
        };
        self.store
            .write(move |w| {
                let last = w.get_band_account(band)?.and_then(|a| a.last_opened_ms);
                w.upsert_band_account(&BandAccount {
                    last_opened_ms: last,
                    ..account
                })?;
                w.put_band_remote(band, &json)?;
                w.delete_band_setup(band)?;
                let pending = !w.list_pending_changes(band)?.is_empty();
                w.record_sync_attempt(band, synced_ms, pending)?;
                w.record_sync_result(band, synced_ms, None, pending)?;
                Ok(())
            })
            .map_err(edit_error)?;
        Ok(())
    }

    // ------------------------------------------------------------------------------ share

    /// "Share this band": starts or resumes the setup state machine (module documentation)
    /// until the band is linked. Already linked → the existing link.
    pub fn share_band(
        &self,
        band: BandId,
        session: &HostSession<'_>,
        opts: &ShareOptions<'_>,
    ) -> Result<Linked, SetupError> {
        let band_record = self
            .store
            .read(|r| r.get_band(band))
            .map_err(read_error)?
            .ok_or(LibraryError::UnknownBand(band))?;
        if let Some(remote) = self.band_remote(band)? {
            let account = self
                .store
                .read(|r| r.get_band_account(band))
                .map_err(read_error)?
                .ok_or(SetupError::AlreadyLinked)?;
            return Ok(Linked {
                band_id: band.to_string(),
                member_id: account.member_id.to_string(),
                remote,
                protected: None,
            });
        }
        let host = session.host_key();
        let user = session.call(|h, t| h.current_user(t))?;
        let mut state = match self.load_setup(band)? {
            Some((row, _)) if row.kind != SetupKind::Share => {
                return Err(SetupError::SetupConflict(
                    "this band is being joined on this computer".into(),
                ));
            }
            Some((_, state)) => {
                if state.host != host {
                    return Err(SetupError::HostMismatch {
                        expected: state.host,
                        actual: host,
                    });
                }
                if state.user_id != user.id {
                    return Err(SetupError::AccountMismatch {
                        expected: state.login,
                        actual: user.login,
                    });
                }
                state
            }
            None => {
                let mut state = SetupState {
                    v: STATE_VERSION,
                    step: SetupStep::SignedIn,
                    host: host.clone(),
                    host_kind: kind_name(session.host.kind()).to_owned(),
                    user_id: user.id,
                    login: user.login.clone(),
                    credential_ref: session.account.key().entry_name(),
                    owner: None,
                    name: None,
                    repo_id: None,
                    clone_url: None,
                    protected: None,
                    member_id: None,
                    head: None,
                    stopped: false,
                };
                self.reach(
                    band,
                    SetupKind::Share,
                    &mut state,
                    SetupStep::SignedIn,
                    opts.on_step,
                )?;
                state
            }
        };
        let hook = opts.on_step;
        loop {
            match state.step {
                SetupStep::SignedIn => {
                    let (owner, name) =
                        self.choose_name(band, &band_record.name, &user, session)?;
                    state.owner = Some(owner);
                    state.name = Some(name);
                    self.reach(
                        band,
                        SetupKind::Share,
                        &mut state,
                        SetupStep::NameChosen,
                        hook,
                    )?;
                }
                SetupStep::NameChosen => {
                    let repo = self.create_or_adopt(band, &band_record.name, &state, session)?;
                    let Some(repo) = repo else {
                        // Taken by something else meanwhile: choose again.
                        state.owner = None;
                        state.name = None;
                        self.reach(
                            band,
                            SetupKind::Share,
                            &mut state,
                            SetupStep::SignedIn,
                            None,
                        )?;
                        continue;
                    };
                    state.repo_id = Some(repo.id);
                    state.clone_url = Some(repo.clone_url.clone());
                    self.reach(band, SetupKind::Share, &mut state, SetupStep::Created, hook)?;
                }
                SetupStep::Created => {
                    let repo = self.recheck_repo(&state, session)?;
                    state.protected = Some(protect(session, &repo.repo)?);
                    self.reach(
                        band,
                        SetupKind::Share,
                        &mut state,
                        SetupStep::Protected,
                        hook,
                    )?;
                }
                SetupStep::Protected => {
                    let member = self.ensure_leader(band, &user, &host)?;
                    state.member_id = Some(member.id);
                    self.reach(
                        band,
                        SetupKind::Share,
                        &mut state,
                        SetupStep::MemberReady,
                        hook,
                    )?;
                }
                SetupStep::MemberReady => {
                    let repo = self.recheck_repo(&state, session)?;
                    let member = self.ensure_leader(band, &user, &host)?;
                    let report = self.upload(band, &repo.clone_url, &member, session, opts)?;
                    state.member_id = Some(member.id);
                    state.head = report.head.map(|h| h.to_string());
                    self.reach(
                        band,
                        SetupKind::Share,
                        &mut state,
                        SetupStep::Uploaded,
                        hook,
                    )?;
                }
                SetupStep::Uploaded | SetupStep::Downloaded | SetupStep::Linked => {
                    let member = self.ensure_leader(band, &user, &host)?;
                    let remote = BandRemote {
                        host: host.clone(),
                        host_kind: state.host_kind.clone(),
                        owner: state.owner.clone().unwrap_or_default(),
                        name: state.name.clone().unwrap_or_default(),
                        repo_id: state.repo_id.unwrap_or_default(),
                        clone_url: state.clone_url.clone().unwrap_or_default(),
                        user_id: state.user_id,
                        login: user.login.clone(),
                        credential_ref: state.credential_ref.clone(),
                    };
                    self.link(band, &member, &remote, opts.now_unix_s.saturating_mul(1000))?;
                    if let Some(h) = hook {
                        h(SetupStep::Linked)?;
                    }
                    return Ok(Linked {
                        band_id: band.to_string(),
                        member_id: member.id.to_string(),
                        remote,
                        protected: state.protected,
                    });
                }
            }
        }
    }

    /// Step 2: the first name that is free or holds this band (or is empty).
    fn choose_name(
        &self,
        band: BandId,
        band_name: &str,
        user: &HostUser,
        session: &HostSession<'_>,
    ) -> Result<(String, String), SetupError> {
        let slug = repo_slug(band_name);
        for attempt in 1..=MAX_NAME_ATTEMPTS {
            let name = repo_name(&slug, attempt);
            let r = RepoRef::new(&user.login, &name)?;
            match session.call(|h, t| h.get_repo(t, &r)) {
                Err(SetupError::Host(HostError::NotFound)) => {
                    return Ok((user.login.clone(), name));
                }
                Ok(repo) => {
                    if self.adoptable(band, &repo.clone_url, session)? {
                        return Ok((user.login.clone(), name));
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Err(SetupError::NoFreeName)
    }

    /// Step 3: the chosen repository – created, or adopted if it exists and is empty or holds
    /// this band (a create that reached the host before an interruption). `None` if the name
    /// is taken by something else.
    fn create_or_adopt(
        &self,
        band: BandId,
        band_name: &str,
        state: &SetupState,
        session: &HostSession<'_>,
    ) -> Result<Option<HostRepo>, SetupError> {
        let r = RepoRef::new(
            state.owner.as_deref().unwrap_or_default(),
            state.name.as_deref().unwrap_or_default(),
        )?;
        let existing = match session.call(|h, t| h.get_repo(t, &r)) {
            Ok(repo) => Some(repo),
            Err(SetupError::Host(HostError::NotFound)) => None,
            Err(e) => return Err(e),
        };
        let repo = match existing {
            Some(repo) => {
                if !self.adoptable(band, &repo.clone_url, session)? {
                    return Ok(None);
                }
                repo
            }
            None => {
                let desc = description(band_name);
                match session.call(|h, t| h.create_private_repo(t, r.name(), &desc)) {
                    Ok(repo) => repo,
                    Err(SetupError::Host(HostError::AlreadyExists(_))) => return Ok(None),
                    Err(e) => return Err(e),
                }
            }
        };
        if !repo.private {
            return Err(SetupError::Host(HostError::NotPrivate {
                full_name: repo.repo.full_name(),
            }));
        }
        Ok(Some(repo))
    }

    /// The recorded repository, read again: same ID, still private.
    fn recheck_repo(
        &self,
        state: &SetupState,
        session: &HostSession<'_>,
    ) -> Result<HostRepo, SetupError> {
        let r = RepoRef::new(
            state.owner.as_deref().unwrap_or_default(),
            state.name.as_deref().unwrap_or_default(),
        )?;
        let repo = session.call(|h, t| h.get_repo(t, &r))?;
        if Some(repo.id) != state.repo_id {
            return Err(SetupError::RepositoryReplaced);
        }
        if !repo.private {
            return Err(SetupError::Host(HostError::NotPrivate {
                full_name: repo.repo.full_name(),
            }));
        }
        Ok(repo)
    }

    /// The leader's member record: the one mapped to this account, else a new `admin`
    /// member (display name from the host profile) through the journal.
    fn ensure_leader(
        &self,
        band: BandId,
        user: &HostUser,
        host: &str,
    ) -> Result<BandMember, SetupError> {
        let account = HostAccount {
            host: host.to_owned(),
            user_id: user.id,
            login: user.login.clone(),
        };
        let name = profile_name(user);
        let created = self
            .store
            .write(move |w| {
                let members = w.list_members(band)?;
                if let Some(m) = find_mapped(&members, &account.host, account.user_id) {
                    return Ok(m.clone());
                }
                create_mapped_member(w, band, &name, MemberRole::Admin, account)
            })
            .map_err(edit_error)?;
        Ok(created)
    }

    /// Step 4: one sync pushes the band (batched); the host holds the local head afterwards.
    fn upload(
        &self,
        band: BandId,
        clone_url: &str,
        member: &BandMember,
        session: &HostSession<'_>,
        opts: &ShareOptions<'_>,
    ) -> Result<SyncReport, SetupError> {
        let repo = self.open_or_init_library(band, clone_url, session)?;
        let identity = CommitIdentity::member(member.id, &member.display_name);
        let mut so = SyncOptions::new(&identity, opts.now_unix_s);
        if let Some(b) = opts.upload_budget_bytes {
            so.upload_budget_bytes = b;
        }
        so.on_upload = opts.on_upload;
        so.on_step = opts.sync_on_step;
        let report = self.sync_band(band, &repo, Some(session.transport), so)?;
        check_outcome(&report)?;
        Ok(report)
    }

    // ------------------------------------------------------------------------------- join

    /// "Join a band" from `invite` (module documentation). Call again with the same invite
    /// after an interruption or with [`JoinOptions::member`] after
    /// [`SetupError::WhoAreYou`].
    pub fn join_band(
        &self,
        invite: &Invite,
        session: &HostSession<'_>,
        opts: &JoinOptions<'_>,
    ) -> Result<Linked, SetupError> {
        let band = invite.band_id;
        let linked = self.band_remote(band)?.is_some()
            || self
                .store
                .read(|r| r.get_band_account(band))
                .map_err(read_error)?
                .is_some();
        if linked {
            return Err(SetupError::AlreadyLinked);
        }
        let host = session.host_key();
        if invite.host.base_url() != host {
            return Err(SetupError::HostMismatch {
                expected: invite.host.base_url(),
                actual: host,
            });
        }
        let setup = self.load_setup(band)?;
        if let Some((row, _)) = &setup
            && row.kind != SetupKind::Join
        {
            return Err(SetupError::SetupConflict(
                "this band is being shared from this computer".into(),
            ));
        }
        let in_library = self
            .store
            .read(|r| r.get_band(band))
            .map_err(read_error)?
            .is_some();
        // A join cancelled after the download: the band is local, its working copy says
        // where it came from (checked against the invite's repository below).
        let cancelled_copy = if setup.is_none() && in_library {
            Some(
                self.cancelled_join_copy(band, session.remote_policy)
                    .ok_or(SetupError::BandAlreadyLocal)?,
            )
        } else {
            None
        };
        let user = session.call(|h, t| h.current_user(t))?;
        let known_user_id = match invite.user_id {
            Some(id) => Some(id),
            None if in_library => self
                .band_members(band)?
                .iter()
                .find(|m| m.id == invite.member_id)
                .and_then(|m| m.host_account(&host))
                .map(|a| a.user_id),
            None => None,
        };
        let invited = match known_user_id {
            Some(id) => id == user.id,
            None => user.login.eq_ignore_ascii_case(&invite.login),
        };
        if !invited {
            return Err(SetupError::WrongAccount {
                expected: invite.login.clone(),
                actual: user.login,
            });
        }
        // GitHub adds members by invitation: accept it first (no-op where access is
        // immediate, e.g. Gitea, or when it was accepted already).
        session.call(|h, t| h.accept_invitation(t, &invite.repo))?;
        let repo = match session.call(|h, t| h.get_repo(t, &invite.repo)) {
            Err(SetupError::Host(HostError::NotFound)) => return Err(SetupError::NoAccess),
            other => other?,
        };
        if let Some(copy) = cancelled_copy
            && copy != RemoteUrl::parse(&repo.clone_url, session.remote_policy)?
        {
            return Err(SetupError::BandAlreadyLocal);
        }
        let hook = opts.on_step;
        // A stopped join may have local edits since its download: synchronize again.
        let mut resync = false;
        let mut state = match setup {
            Some((_, state)) => {
                if state.user_id != user.id {
                    return Err(SetupError::AccountMismatch {
                        expected: state.login,
                        actual: user.login,
                    });
                }
                // The recorded join is for another band library of the same band.
                if state.repo_id.is_some_and(|id| id != repo.id) {
                    return Err(if in_library {
                        SetupError::BandAlreadyLocal
                    } else {
                        SetupError::SetupConflict(
                            "a join of this band from another band library was stopped on this \
                             computer; discard it first"
                                .into(),
                        )
                    });
                }
                // Cleared when the download step is recorded again, so an interruption before
                // that still synchronizes on the next resume.
                resync = state.stopped;
                state
            }
            None => {
                let mut state = SetupState {
                    v: STATE_VERSION,
                    step: SetupStep::SignedIn,
                    host: host.clone(),
                    host_kind: kind_name(session.host.kind()).to_owned(),
                    user_id: user.id,
                    login: user.login.clone(),
                    credential_ref: session.account.key().entry_name(),
                    owner: Some(invite.repo.owner().to_owned()),
                    name: Some(invite.repo.name().to_owned()),
                    repo_id: Some(repo.id),
                    clone_url: Some(repo.clone_url.clone()),
                    protected: None,
                    member_id: Some(invite.member_id),
                    head: None,
                    stopped: false,
                };
                self.reach(band, SetupKind::Join, &mut state, SetupStep::SignedIn, hook)?;
                state
            }
        };
        if state.step < SetupStep::Downloaded || resync {
            // Asked before the first download only (a resumed join was confirmed then).
            let max_fetch_bytes = opts.limits.cap(
                repo.size_kib,
                opts.confirmed_size_kib,
                state.step < SetupStep::Downloaded,
            )?;
            let lib = self.open_or_init_library(band, &repo.clone_url, session)?;
            // Local commits (a resumed join with local edits) are made as the member mapped
            // to this account if there is one (a code-only join has no member ID).
            let author = if in_library {
                let members = self.band_members(band)?;
                members
                    .iter()
                    .find(|m| m.id == invite.member_id)
                    .or_else(|| find_mapped(&members, &host, user.id))
                    .map_or(invite.member_id, |m| m.id)
            } else {
                invite.member_id
            };
            let identity = CommitIdentity::member(author, &user.login);
            let mut so = SyncOptions::new(&identity, opts.now_unix_s);
            so.on_step = opts.sync_on_step;
            so.max_fetch_bytes = Some(max_fetch_bytes);
            let report = self.sync_band(band, &lib, Some(session.transport), so)?;
            check_outcome(&report)?;
            if self
                .store
                .read(|r| r.get_band(band))
                .map_err(read_error)?
                .is_none()
            {
                return Err(SetupError::Sync(SyncError::Local(
                    "the band library holds no band".into(),
                )));
            }
            state.head = report.head.map(|h| h.to_string());
            state.stopped = false;
            self.reach(
                band,
                SetupKind::Join,
                &mut state,
                SetupStep::Downloaded,
                hook,
            )?;
        }
        let member = self.join_member(band, invite, &user, &host, opts.member)?;
        let remote = BandRemote {
            host,
            host_kind: state.host_kind.clone(),
            owner: invite.repo.owner().to_owned(),
            name: invite.repo.name().to_owned(),
            repo_id: repo.id,
            clone_url: repo.clone_url,
            user_id: user.id,
            login: user.login,
            credential_ref: state.credential_ref.clone(),
        };
        self.link(band, &member, &remote, opts.now_unix_s.saturating_mul(1000))?;
        if let Some(h) = hook {
            h(SetupStep::Linked)?;
        }
        Ok(Linked {
            band_id: band.to_string(),
            member_id: member.id.to_string(),
            remote,
            protected: None,
        })
    }

    /// The remote of the band's working copy if it is left by a join cancelled after the
    /// download (a band library copy of this band with sync state); else `None`.
    fn cancelled_join_copy(&self, band: BandId, policy: RemotePolicy) -> Option<RemoteUrl> {
        let dir = self.band_library_dir(band);
        if !has_sync_state(&dir) {
            return None;
        }
        let repo = LibraryRepo::open(&dir, policy).ok()?;
        (repo.band_id() == band).then(|| repo.remote().clone())
    }

    /// The joining device's member (module documentation); adds the host account mapping
    /// through the journal when it is missing.
    fn join_member(
        &self,
        band: BandId,
        invite: &Invite,
        user: &HostUser,
        host: &str,
        choice: Option<MemberChoice>,
    ) -> Result<BandMember, SetupError> {
        let members = self.band_members(band)?;
        let account = HostAccount {
            host: host.to_owned(),
            user_id: user.id,
            login: user.login.clone(),
        };
        let chosen = match choice {
            Some(MemberChoice::New) => None,
            Some(MemberChoice::Existing(id)) => Some(
                members
                    .iter()
                    .find(|m| m.id == id)
                    .cloned()
                    .ok_or_else(|| {
                        LibraryError::NotFound(format!("member {id} is not in this band"))
                    })?,
            ),
            None => {
                let found = members
                    .iter()
                    .find(|m| m.id == invite.member_id)
                    .or_else(|| find_mapped(&members, host, user.id))
                    .cloned();
                if found.is_none() {
                    return Err(SetupError::WhoAreYou(
                        members
                            .iter()
                            .filter(|m| m.active && m.host_account(host).is_none())
                            .map(|m| MemberCandidate {
                                id: m.id.to_string(),
                                display_name: m.display_name.clone(),
                            })
                            .collect(),
                    ));
                }
                found
            }
        };
        if let Some(m) = &chosen {
            member_available(m, host, user.id)?;
        }
        let name = profile_name(user);
        let member = self
            .store
            .write(move |w| match chosen {
                None => create_mapped_member(w, band, &name, MemberRole::Member, account).map(Ok),
                Some(m) => {
                    let current = w.get_member(band, m.id)?.unwrap_or(m);
                    // Checked again on the record being written (a sync may have changed it).
                    if let Err(e) = member_available(&current, &account.host, account.user_id) {
                        return Ok(Err(e));
                    }
                    if current
                        .host_account(&account.host)
                        .is_some_and(|a| *a == account)
                    {
                        return Ok(Ok(current));
                    }
                    let updated = with_host_account(&current, account);
                    update_member_record(w, band, &current, updated).map(Ok)
                }
            })
            .map_err(edit_error)??;
        Ok(member)
    }

    // ---------------------------------------------------------------------------- members

    /// Looks a login up at the host (for "Yes, that is them"). `None` does not prove that the
    /// account does not exist (Gitea hides users with private visibility).
    pub fn find_host_user(
        &self,
        session: &HostSession<'_>,
        login: &str,
    ) -> Result<Option<HostUser>, SetupError> {
        session.call(|h, t| h.find_user(t, login))
    }

    /// The linked remote of `band`, checked against the session (same host, same account).
    fn session_remote(
        &self,
        band: BandId,
        session: &HostSession<'_>,
    ) -> Result<BandRemote, SetupError> {
        let remote = self.band_remote(band)?.ok_or(SetupError::NotShared)?;
        let host = session.host_key();
        if remote.host != host {
            return Err(SetupError::HostMismatch {
                expected: remote.host,
                actual: host,
            });
        }
        if remote.user_id != session.account.key().user_id() {
            return Err(SetupError::AccountMismatch {
                expected: remote.login,
                actual: format!("user {}", session.account.key().user_id()),
            });
        }
        Ok(remote)
    }

    /// "Invite a member" (module documentation): write access at the host, the member record
    /// with the host account (journal), and the invite (issued at `now_unix_s`, UTC date).
    pub fn invite_member(
        &self,
        band: BandId,
        session: &HostSession<'_>,
        request: &InviteRequest,
        now_unix_s: i64,
    ) -> Result<InviteResult, SetupError> {
        let remote = self.session_remote(band, session)?;
        let repo = RepoRef::new(&remote.owner, &remote.name)?;
        let login = request.login.trim();
        cs_host::api::check_login(login)?;
        let existing_member = request
            .member_id
            .as_deref()
            .map(crate::library::parse_member_id)
            .transpose()?;
        let found = session.call(|h, t| h.find_user(t, login))?;
        let added =
            match session.call(|h, t| h.add_collaborator(t, &repo, login, Permission::Write)) {
                Ok(a) => a,
                Err(SetupError::Host(HostError::NotFound | HostError::Rejected { .. })) => {
                    return Err(SetupError::UnknownHostUser(login.to_owned()));
                }
                Err(e) => return Err(e),
            };
        let user = match found {
            Some(u) => u,
            None => {
                let collaborator = session
                    .call(|h, t| h.list_collaborators(t, &repo))?
                    .into_iter()
                    .find(|u| u.login.eq_ignore_ascii_case(login));
                match collaborator {
                    Some(u) => u,
                    // Invited, not yet accepted (GitHub): the invitation names the account.
                    None => session
                        .call(|h, t| h.list_invitations(t, &repo))?
                        .into_iter()
                        .map(|i| i.invitee)
                        .find(|u| u.login.eq_ignore_ascii_case(login))
                        .ok_or_else(|| SetupError::UnknownHostUser(login.to_owned()))?,
                }
            }
        };
        let account = HostAccount {
            host: remote.host.clone(),
            user_id: user.id,
            login: user.login.clone(),
        };
        let display_name = request.display_name.trim().to_owned();
        if display_name.is_empty() && existing_member.is_none() {
            return Err(SetupError::Library(LibraryError::Invalid(vec![
                crate::edit::FieldError {
                    field: "displayName".into(),
                    code: "empty",
                    problem: "the display name must not be blank".into(),
                },
            ])));
        }
        let member = self
            .store
            .write(move |w| {
                let members = w.list_members(band)?;
                if let Some(m) = find_mapped(&members, &account.host, account.user_id) {
                    return Ok(Ok(m.clone()));
                }
                match existing_member {
                    Some(id) => {
                        let Some(current) = members.iter().find(|m| m.id == id) else {
                            return Ok(Err(LibraryError::NotFound(format!(
                                "member {id} is not in this band"
                            ))));
                        };
                        let updated = with_host_account(current, account);
                        update_member_record(w, band, current, updated).map(Ok)
                    }
                    None => {
                        create_mapped_member(w, band, &display_name, MemberRole::Member, account)
                            .map(Ok)
                    }
                }
            })
            .map_err(edit_error)??;
        let invite = self.build_invite(
            band,
            &remote,
            &member,
            (&user.login, user.id),
            request.client_id.clone(),
            now_unix_s,
        )?;
        Ok(InviteResult {
            member_id: member.id.to_string(),
            login: user.login,
            user_id: user.id,
            access_effective: added == CollaboratorAdded::Added,
            link: invite.to_link(),
            code: invite.code().to_string(),
            issued: crate::invite::utc_date(now_unix_s).to_string(),
        })
    }

    /// The invite of a member already mapped to an account at the band's host (e.g. "Send
    /// the invite again"), issued at `now_unix_s`. Writes nothing and does not call the host.
    pub fn invite_for(
        &self,
        band: BandId,
        member: MemberId,
        client_id: Option<String>,
        now_unix_s: i64,
    ) -> Result<InviteResult, SetupError> {
        let remote = self.band_remote(band)?.ok_or(SetupError::NotShared)?;
        let m = self
            .store
            .read(|r| load_member(r, band, member))
            .map_err(read_error)??;
        let account = m.host_account(&remote.host).cloned().ok_or_else(|| {
            SetupError::Refused("this member has no account at the band's host".into())
        })?;
        let invite = self.build_invite(
            band,
            &remote,
            &m,
            (&account.login, account.user_id),
            client_id,
            now_unix_s,
        )?;
        Ok(InviteResult {
            member_id: m.id.to_string(),
            login: account.login,
            user_id: account.user_id,
            access_effective: true,
            link: invite.to_link(),
            code: invite.code().to_string(),
            issued: crate::invite::utc_date(now_unix_s).to_string(),
        })
    }

    fn build_invite(
        &self,
        band: BandId,
        remote: &BandRemote,
        member: &BandMember,
        (login, user_id): (&str, u64),
        client_id: Option<String>,
        now_unix_s: i64,
    ) -> Result<Invite, SetupError> {
        let band_name = self
            .store
            .read(|r| r.get_band(band))
            .map_err(read_error)?
            .ok_or(LibraryError::UnknownBand(band))?
            .name;
        let from = self
            .store
            .read(|r| r.get_band_account(band))
            .map_err(read_error)?
            .map_or_else(|| remote.login.clone(), |a| a.display_name);
        Ok(Invite {
            host: cs_host::HostAddress::parse(&remote.host)?,
            repo: RepoRef::new(&remote.owner, &remote.name)?,
            band_id: band,
            member_id: member.id,
            login: login.to_owned(),
            band_name,
            from,
            client_id,
            issued: Some(crate::invite::utc_date(now_unix_s)),
            user_id: Some(user_id),
        })
    }

    /// Open invitations to the band library (GitHub: members invited but not yet joined;
    /// `expired` ones need "Send the invite again"). Empty on hosts that add members at once.
    pub fn member_invitations(
        &self,
        band: BandId,
        session: &HostSession<'_>,
    ) -> Result<Vec<HostInvitation>, SetupError> {
        let remote = self.session_remote(band, session)?;
        let repo = RepoRef::new(&remote.owner, &remote.name)?;
        session.call(|h, t| h.list_invitations(t, &repo))
    }

    /// "Remove from band": removes the member's access at the host (collaborator found by
    /// user ID; absent is fine), then sets the member inactive through the journal (their
    /// content stays). Refused for this device's own member. Their device keeps its copy.
    pub fn remove_member(
        &self,
        band: BandId,
        member: MemberId,
        expected_revision: &str,
        session: &HostSession<'_>,
    ) -> Result<crate::members::MemberSummary, SetupError> {
        let remote = self.session_remote(band, session)?;
        let repo = RepoRef::new(&remote.owner, &remote.name)?;
        let current = self
            .store
            .read(|r| load_member(r, band, member))
            .map_err(read_error)??;
        let own = self
            .store
            .read(|r| r.get_band_account(band))
            .map_err(read_error)?
            .is_some_and(|a| a.member_id == member);
        if own
            || current
                .host_account(&remote.host)
                .is_some_and(|a| a.user_id == remote.user_id)
        {
            return Err(SetupError::Refused(
                "you cannot remove yourself from the band".into(),
            ));
        }
        if crate::edit::revision(&current).map_err(edit_error)? != expected_revision {
            return Err(SetupError::Library(LibraryError::StaleRecord(
                "the member was changed meanwhile; reload".into(),
            )));
        }
        if let Some(acc) = current.host_account(&remote.host) {
            let collaborators = session.call(|h, t| h.list_collaborators(t, &repo))?;
            let login = collaborators
                .iter()
                .find(|u| u.id == acc.user_id)
                .map_or_else(|| acc.login.clone(), |u| u.login.clone());
            session.call(|h, t| h.remove_collaborator(t, &repo, &login))?;
        }
        if !current.active {
            return Ok(self.member_summary_of(band, &current)?);
        }
        let mut updated = current.clone();
        updated.active = false;
        let summary = self
            .store
            .write(move |w| {
                let now = w
                    .get_member(band, member)?
                    .unwrap_or_else(|| current.clone());
                let m = update_member_record(w, band, &now, updated)?;
                crate::members::member_summary(w, band, &m)
            })
            .map_err(edit_error)?;
        Ok(summary)
    }

    fn member_summary_of(
        &self,
        band: BandId,
        m: &BandMember,
    ) -> Result<crate::members::MemberSummary, LibraryError> {
        self.store
            .read(|r| crate::members::member_summary(r, band, m))
            .map_err(read_error)
    }

    /// One sync of a linked band through its working copy (scheduling is the caller's job,
    /// ADR-0019 §4.1; policy: [`crate::sync_status::sync_due`]).
    ///
    /// The band's sync status ([`Library::sync_status`]) is recorded around it: the attempt
    /// (at [`SyncOptions::now_unix_s`]) before anything is transferred, then the result –
    /// success (`Pushed` / `UpToDate`), or the error code ([`SetupError::code`]; the outcomes
    /// `NeedsReview` and `ReadOnly` as `needs_review` / `read_only`). A cancelled sync
    /// ([`SyncError::Cancelled`], code `cancelled`) records the attempt only. If the sync
    /// succeeded but its status cannot be written, that error is returned (the sync itself
    /// is complete). Cancel from another thread: [`Library::sync_linked_band_cancellable`].
    pub fn sync_linked_band(
        &self,
        band: BandId,
        session: &HostSession<'_>,
        opts: SyncOptions<'_>,
    ) -> Result<SyncReport, SetupError> {
        self.sync_linked(band, session, opts, None)
    }

    /// [`Library::sync_linked_band`] that stops when `cancel` is set ("Cancel" while
    /// synchronizing). The flag is checked before the transfer starts and after every durable
    /// step of the sync (before the caller's [`SyncOptions::on_step`]); to also stop a
    /// fetch or push blocked in the network, give the session's transport the same flag
    /// ([`cs_sync::Git2Transport::with_cancel_flag`]). A cancelled sync returns
    /// [`SyncError::Cancelled`] (code `cancelled`) – also when the transport reported
    /// another error after the flag was set – and records the attempt only (no failure, no
    /// back-off). Everything a cancelled sync wrote is consistent; the next sync continues.
    pub fn sync_linked_band_cancellable(
        &self,
        band: BandId,
        session: &HostSession<'_>,
        opts: SyncOptions<'_>,
        cancel: &AtomicBool,
    ) -> Result<SyncReport, SetupError> {
        let caller = opts.on_step;
        let on_step = |step: Step| {
            if cancel.load(Ordering::SeqCst) {
                return Err(SyncError::Cancelled);
            }
            caller.map_or(Ok(()), |f| f(step))
        };
        let opts = SyncOptions {
            on_step: Some(&on_step),
            ..opts
        };
        self.sync_linked(band, session, opts, Some(cancel))
    }

    fn sync_linked(
        &self,
        band: BandId,
        session: &HostSession<'_>,
        opts: SyncOptions<'_>,
        cancel: Option<&AtomicBool>,
    ) -> Result<SyncReport, SetupError> {
        let cancelled = || cancel.is_some_and(|c| c.load(Ordering::SeqCst));
        let remote = self.band_remote(band)?.ok_or(SetupError::NotShared)?;
        let attempt_ms = opts.now_unix_s.saturating_mul(1000);
        self.record_sync_attempt(band, attempt_ms)?;
        let result = self
            .open_or_init_library(band, &remote.clone_url, session)
            .and_then(|repo| {
                if cancelled() {
                    return Err(SetupError::Sync(SyncError::Cancelled));
                }
                Ok(self.sync_band(band, &repo, Some(session.transport), opts)?)
            });
        let result = match result {
            Err(SetupError::Sync(_) | SetupError::Host(_)) if cancelled() => {
                Err(SetupError::Sync(SyncError::Cancelled))
            }
            other => other,
        };
        let error: Option<&'static str> = match &result {
            Err(SetupError::Sync(SyncError::Cancelled)) => return result,
            Err(e) => Some(e.code()),
            Ok(report) => match &report.outcome {
                SyncOutcome::Pushed(_) | SyncOutcome::UpToDate(_) => None,
                SyncOutcome::NeedsReview(_) => Some("needs_review"),
                SyncOutcome::ReadOnly { .. } => Some("read_only"),
                SyncOutcome::LocalOnly => Some("sync_error"),
            },
        };
        let recorded = self.record_sync_result(band, attempt_ms, error);
        let report = result?;
        recorded?;
        Ok(report)
    }

    /// "Join with a code" (ADR-0019 §3.3, M4.5a short code): finds the band library whose
    /// band ID matches `code` among the repositories the signed-in account can see, and
    /// returns an [`Invite`] for [`Library::join_band`].
    ///
    /// - Lists the account's repositories (all pages, at most [`MAX_CODE_REPO_PAGES`]), reads
    ///   the `manifest.json` of each candidate through the host API (no download):
    ///   `centerstage-*` repositories first, the others only if none of them matches; at most
    ///   [`MAX_CODE_MANIFEST_READS`] reads of at most [`MAX_MANIFEST_BYTES`] each. A
    ///   repository without a readable band manifest is skipped.
    /// - No match → [`SetupError::CodeNotFound`]; several libraries of the same band →
    ///   [`SetupError::CodeAmbiguous`] (their `owner/name`; the member asks for the link).
    /// - The invite: the session's host, the library, the band ID and name (manifest), the
    ///   signed-in login and account ID (so the account check passes: whoever can see the
    ///   library may join it), the owner as `from`, a fresh member ID that matches no member
    ///   – the join then picks the member mapped to this account or asks "Who are you?"
    ///   ([`SetupError::WhoAreYou`]).
    pub fn find_invite_by_code(
        &self,
        session: &HostSession<'_>,
        code: InviteCode,
    ) -> Result<Invite, SetupError> {
        let user = session.call(|h, t| h.current_user(t))?;
        let mut repos: Vec<HostRepo> = Vec::new();
        let mut page = 1;
        for _ in 0..MAX_CODE_REPO_PAGES {
            let p = session.call(|h, t| h.list_repos(t, page))?;
            repos.extend(p.repos);
            match p.next_page {
                Some(next) if next > page => page = next,
                _ => break,
            }
        }
        let (named, others): (Vec<&HostRepo>, Vec<&HostRepo>) = repos
            .iter()
            .partition(|r| r.repo.name().starts_with("centerstage-"));
        let mut reads = 0usize;
        let mut found: Vec<(&HostRepo, cs_repo_format::Manifest)> = Vec::new();
        for group in [named, others] {
            for r in group {
                if reads >= MAX_CODE_MANIFEST_READS {
                    break;
                }
                reads += 1;
                let bytes = match session.call(|h, t| {
                    h.read_file(
                        t,
                        &r.repo,
                        cs_sync::BRANCH,
                        cs_repo_format::layout::MANIFEST_FILE,
                        MAX_MANIFEST_BYTES,
                    )
                }) {
                    Ok(Some(b)) => b,
                    Ok(None)
                    | Err(SetupError::Host(
                        HostError::NotFound
                        | HostError::Forbidden(_)
                        | HostError::UnexpectedResponse(_),
                    )) => continue,
                    Err(e) => return Err(e),
                };
                let Ok(manifest) = cs_repo_format::parse_manifest(&bytes) else {
                    continue;
                };
                if code.matches(manifest.band_id) {
                    found.push((r, manifest));
                }
            }
            if !found.is_empty() {
                break;
            }
        }
        let (repo, manifest) = match found.len() {
            0 => return Err(SetupError::CodeNotFound),
            1 => found.remove(0),
            _ => {
                return Err(SetupError::CodeAmbiguous(
                    found.iter().map(|(r, _)| r.repo.full_name()).collect(),
                ));
            }
        };
        let band_name = clean_text(&manifest.band_name).unwrap_or_else(|| repo.repo.name().into());
        Ok(Invite {
            host: session.host.address().clone(),
            repo: repo.repo.clone(),
            band_id: manifest.band_id,
            member_id: MemberId::new_v7(),
            login: user.login.clone(),
            band_name,
            from: repo.repo.owner().to_owned(),
            client_id: None,
            issued: None,
            user_id: Some(user.id),
        })
    }

    /// What the host says about `invite`'s band library before joining (M4.8 L3,
    /// [`JoinPreview`]). Read only: nothing is written locally or at the host (a GitHub
    /// invitation is not accepted). The session's host must be the invite's
    /// ([`SetupError::HostMismatch`]).
    ///
    /// Reads the repository; when the host hides it (`NotFound` / `Forbidden`: GitHub before
    /// the invitation is accepted, or not invited), the signed-in user's received invitation
    /// to it, if any. Other host errors (offline, sign in again) are returned.
    pub fn preview_join(
        &self,
        session: &HostSession<'_>,
        invite: &Invite,
    ) -> Result<JoinPreview, SetupError> {
        let host = session.host_key();
        if invite.host.base_url() != host {
            return Err(SetupError::HostMismatch {
                expected: invite.host.base_url(),
                actual: host,
            });
        }
        let mut preview = JoinPreview {
            host: host.clone(),
            owner_login: None,
            repo_name: invite.repo.name().to_owned(),
            private: None,
            inviter_login: None,
            access: JoinAccess::NotVisible,
            owner_is_known_leader: None,
            band_name: invite.band_name.clone(),
            from: invite.from.clone(),
        };
        match session.call(|h, t| h.get_repo(t, &invite.repo)) {
            Ok(repo) => {
                preview.owner_login = Some(repo.repo.owner().to_owned());
                preview.repo_name = repo.repo.name().to_owned();
                preview.private = Some(repo.private);
                preview.access = JoinAccess::Visible;
            }
            Err(SetupError::Host(HostError::NotFound | HostError::Forbidden(_))) => {
                let received = session.call(|h, t| h.received_invitations(t))?;
                let mine: Vec<_> = received
                    .iter()
                    .filter(|i| {
                        i.repo.owner().eq_ignore_ascii_case(invite.repo.owner())
                            && i.repo.name().eq_ignore_ascii_case(invite.repo.name())
                    })
                    .collect();
                if let Some(i) = mine.iter().find(|i| !i.expired).or_else(|| mine.first()) {
                    preview.owner_login = Some(i.repo.owner().to_owned());
                    preview.repo_name = i.repo.name().to_owned();
                    preview.private = i.private;
                    preview.inviter_login = i.inviter.as_ref().map(|u| u.login.clone());
                    preview.access = if i.expired {
                        JoinAccess::InvitationExpired
                    } else {
                        JoinAccess::InvitationPending
                    };
                }
            }
            Err(e) => return Err(e),
        }
        preview.owner_is_known_leader = match &preview.owner_login {
            Some(owner) => self.owner_is_known_leader(invite.band_id, &host, owner)?,
            None => None,
        };
        Ok(preview)
    }

    /// Whether `owner` is the host login of an admin member of `band` (if the band is known
    /// here and has such a member at `host`).
    fn owner_is_known_leader(
        &self,
        band: BandId,
        host: &str,
        owner: &str,
    ) -> Result<Option<bool>, LibraryError> {
        let known = self.store.read(|r| r.get_band(band)).map_err(read_error)?;
        if known.is_none() {
            return Ok(None);
        }
        let leaders: Vec<String> = self
            .band_members(band)?
            .iter()
            .filter(|m| m.role == MemberRole::Admin)
            .filter_map(|m| m.host_account(host).map(|a| a.login.clone()))
            .collect();
        if leaders.is_empty() {
            return Ok(None);
        }
        Ok(Some(leaders.iter().any(|l| l.eq_ignore_ascii_case(owner))))
    }

    /// The member this device is in `band` and the commit identity for syncs.
    pub fn device_identity(&self, band: BandId) -> Result<Option<CommitIdentity>, LibraryError> {
        Ok(self
            .store
            .read(|r| r.get_band_account(band))
            .map_err(read_error)?
            .map(|a| CommitIdentity::member(a.member_id, &a.display_name)))
    }

    /// Whether the code matches a band (code-only join: the app compares the code with the
    /// band ID of each candidate library).
    #[must_use]
    pub fn code_matches(code: InviteCode, band: BandId) -> bool {
        code.matches(band)
    }
}

/// Branch protection, best effort (ADR-0019 §2.1): `true` when in place; refusals by the host
/// (unsupported, forbidden) are `false`; network and sign-in problems stop the step.
fn protect(session: &HostSession<'_>, repo: &RepoRef) -> Result<bool, SetupError> {
    match session.call(|h, t| h.protect_branch(t, repo, cs_sync::BRANCH)) {
        Ok(()) => Ok(true),
        Err(SetupError::Host(
            HostError::Forbidden(_)
            | HostError::NotFound
            | HostError::Rejected { .. }
            | HostError::Unsupported(_)
            | HostError::UnexpectedResponse(_),
        )) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Whether a joining account (`user_id` at `host`) may become member `m` (M4.8 M1): never an
/// inactive (removed) member, never a member mapped to another account at this host – a join
/// must not take over someone else's record.
fn member_available(m: &BandMember, host: &str, user_id: u64) -> Result<(), SetupError> {
    if !m.active {
        return Err(SetupError::MemberInactive);
    }
    if m.host_account(host).is_some_and(|a| a.user_id != user_id) {
        return Err(SetupError::MemberTaken);
    }
    Ok(())
}

/// The band library address `clone_url` (from the host's answer), refused unless it is on
/// the session's host: same scheme, host and port (M4.8 L2, so the account's token can only
/// go there). Local paths carry no credentials; they pass when the policy allows them
/// (tests, folder remotes).
fn clone_remote(session: &HostSession<'_>, clone_url: &str) -> Result<RemoteUrl, SetupError> {
    let url = RemoteUrl::parse(clone_url, session.remote_policy)?;
    let expected = session.host.address().origin();
    match url.origin() {
        Some(actual) if actual != expected => Err(SetupError::HostMismatch { expected, actual }),
        _ => Ok(url),
    }
}

fn check_outcome(report: &SyncReport) -> Result<(), SetupError> {
    match &report.outcome {
        SyncOutcome::Pushed(_) | SyncOutcome::UpToDate(_) => Ok(()),
        SyncOutcome::NeedsReview(_) => Err(SetupError::NeedsReview),
        SyncOutcome::ReadOnly { blockers, .. } => Err(SetupError::ReadOnly(blockers.clone())),
        SyncOutcome::LocalOnly => Err(SetupError::Sync(SyncError::Local(
            "no transport for the band library".into(),
        ))),
    }
}

/// A display text from a manifest: trimmed, without control characters, at most 200
/// characters; `None` if nothing is left.
fn clean_text(s: &str) -> Option<String> {
    let t: String = s
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(crate::invite::MAX_TEXT_CHARS)
        .collect();
    let t = t.trim().to_owned();
    (!t.is_empty()).then_some(t)
}

fn profile_name(user: &HostUser) -> String {
    let n = user.full_name.trim();
    if n.is_empty() {
        user.login.clone()
    } else {
        n.to_owned()
    }
}

fn has_sync_state(dir: &Path) -> bool {
    dir.join(".git").join("centerstage-sync.json").exists()
}

fn remove_dir_if_exists(dir: &Path) -> Result<(), LibraryError> {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(LibraryError::Failed(format!(
            "cannot remove {}: {e}",
            dir.display()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(repo_slug("The Band"), "the-band");
        assert_eq!(repo_slug("  Die Ärzte & Söhne!! "), "die-aerzte-soehne");
        assert_eq!(repo_slug("Café Noir"), "cafe-noir");
        assert_eq!(repo_slug("???"), "band");
        assert_eq!(repo_slug("東京"), "band");
        assert_eq!(repo_slug("Straße 9"), "strasse-9");
        let long = repo_slug(&"ab ".repeat(40));
        assert!(
            long.len() <= MAX_SLUG_CHARS && !long.ends_with('-'),
            "{long}"
        );
        assert_eq!(repo_name("x", 1), "centerstage-x");
        assert_eq!(repo_name("x", 3), "centerstage-x-3");
    }

    /// L2: the token goes only to the account's own host and port.
    #[test]
    fn account_credentials_only_for_the_own_host() {
        use cs_host::{
            Credential, CredentialKey, CredentialKind, CredentialStore, HostAddress, MemoryStore,
        };
        let addr = HostAddress::parse("https://git.example.test:8443/gitea").expect("address");
        let key = CredentialKey::new(&addr, 7);
        let store: std::sync::Arc<dyn CredentialStore> = std::sync::Arc::new(MemoryStore::new());
        store
            .save(
                &key,
                &Credential {
                    kind: CredentialKind::Pat,
                    access_token: Secret::new("tok"),
                    refresh_token: None,
                    expires_at: None,
                    login: "alice".into(),
                    user_id: 7,
                },
            )
            .expect("save");
        let c = AccountCredentials::new(Account::new(key, store, None), "alice");
        let url = |s: &str| RemoteUrl::parse(s, RemotePolicy::HTTPS_ONLY).expect("url");
        let own = c
            .credentials_for(&url("https://Git.Example.test:8443/gitea/a/b.git"))
            .expect("own host");
        assert_eq!(own.username, "alice");
        for other in [
            "https://git.example.test/a/b.git",
            "https://git.example.test:3444/a/b.git",
            "https://evil.example.test:8443/a/b.git",
        ] {
            assert!(c.credentials_for(&url(other)).is_none(), "{other}");
        }
    }
}
