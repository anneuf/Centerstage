//! Centerstage Git host client (`cs-host`; M4.3, ADR-0019 §1 and §3).
//!
//! Signs a musician in at a Git host through the system browser, keeps the token in the OS
//! credential store and calls the few host APIs the band setup needs: Gitea (authorization
//! code + PKCE + loopback) and GitHub (device flow, [`github`]) behind the same [`GitHost`] /
//! [`TokenRefresher`] traits.
//!
//! # Pieces
//!
//! - [`HostAddress`]: what the user typed, normalised (https only).
//! - [`gitea::probe`]: is this a Gitea we can use (public OpenID configuration: endpoints,
//!   PKCE S256; version if public).
//! - [`GiteaHost::start_sign_in`] → [`PendingSignIn`] (loopback listener on `127.0.0.1:0`
//!   bound before the browser opens, random `state`, PKCE S256, time limit, cancel) →
//!   [`GiteaHost::finish_sign_in`] (code exchange, user, credential stored). Opening the
//!   browser is the caller's job.
//! - [`Account`]: a signed-in host account – fresh tokens, single-flight refresh, one retry
//!   after HTTP 401, sign-out.
//! - [`CredentialStore`]: [`KeyringStore`] (OS store, raw bytes, entry
//!   `git:<host>:<user id>`) or [`MemoryStore`] (tests; session-only fallback). No plain file.
//! - [`GitHost`]: current user, user lookup, private repository creation with read-back,
//!   repository list (paged) and default branch, branch protection, collaborators.
//!
//! # Guarantees
//!
//! - Tokens, codes, verifiers and `state` are [`Secret`]s: never in `Debug`, `Display` or an
//!   error. Host-provided text is redacted ([`redact::redact_text`]) before it enters a
//!   [`HostError`].
//! - TLS against the OS trust store (rustls + rustls-platform-verifier, aws-lc-rs); a leaf
//!   pin exists only in development builds ([`TlsOptions::pin_certificate`]). No redirects
//!   are followed, so a token never leaves the host it was issued for.
//! - Blocking API: call it off the UI thread (e.g. `spawn_blocking` in the desktop app).

pub mod account;
pub mod address;
pub mod api;
pub mod credential;
pub mod error;
pub mod gitea;
pub mod github;
mod http;
pub mod redact;
pub mod signin;

pub use account::{Account, REFRESH_MARGIN_SECS};
pub use address::HostAddress;
pub use api::{
    CollaboratorAdded, GitHost, HostInvitation, HostKind, HostRepo, HostUser, Permission,
    REPO_PAGE_LIMIT, ReceivedInvitation, RepoPage, RepoRef, TokenRefresher, TokenSet,
};
pub use credential::{
    Credential, CredentialKey, CredentialKind, CredentialStore, KeyringStore, MemoryStore,
};
pub use error::HostError;
pub use gitea::{GITEA_SCOPES, GiteaHost, HostProbe};
pub use github::{
    DeviceFlowOptions, DeviceSignIn, GITHUB_APP_CLIENT_ID, GitHubEndpoints, GitHubHost, GitHubProbe,
};
pub use http::TlsOptions;
pub use redact::Secret;
pub use signin::{AuthorizationCode, PendingSignIn, SignInOptions};
