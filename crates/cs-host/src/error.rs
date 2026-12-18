//! Typed errors of the host client. Every text inside has been redacted
//! ([`crate::redact::redact_text`]); `Display` and `Debug` never show a token, code or verifier.

use std::fmt;

/// An error talking to a Git host, signing in or using the credential store.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HostError {
    /// The server address is not usable (scheme, user info, query, ...).
    InvalidAddress(String),
    /// A name passed to the API is not acceptable (repository name, login).
    InvalidInput(String),
    /// The probe found no Git host this client can use at the address.
    NotAGitHost(String),
    /// The host lacks something sign-in needs (PKCE S256, authorization code grant, ...).
    Unsupported(String),
    /// The API refused the token (HTTP 401). [`crate::Account::call`] refreshes once.
    Unauthorized,
    /// No usable credential: the refresh token expired or was revoked, the access was
    /// withdrawn on the host's website, or there is no credential at all. The UI says
    /// "Sign in again to <host>"; nothing local is deleted.
    SignInRequired,
    /// HTTP 403 with the host's (redacted) message, e.g. a missing scope.
    Forbidden(String),
    /// HTTP 404. Gitea also answers 404 for a repository a removed member cannot see any more.
    NotFound,
    /// HTTP 409 (e.g. the repository name is taken).
    AlreadyExists(String),
    /// Another 4xx answer (400, 413, 422, ...) with the host's (redacted) message.
    Rejected { status: u16, message: String },
    /// HTTP 429 (or a host-specific rate limit answer).
    RateLimited { retry_after_secs: Option<u64> },
    /// HTTP 5xx.
    Server { status: u16 },
    /// Network failure: offline, DNS, connection refused/reset, timeout.
    Network(String),
    /// The TLS certificate was refused (OS trust store; self-signed servers are refused).
    Tls(String),
    /// The host answered with something this client cannot read.
    UnexpectedResponse(String),
    /// Sign-in: the browser did not come back within the time limit.
    SignInTimedOut,
    /// Sign-in or a long operation was cancelled by the caller.
    Cancelled,
    /// Sign-in: the user declined on the host's consent page (`error=access_denied`).
    SignInDenied,
    /// Sign-in: the host refuses because a grant with another scope exists (Gitea
    /// "a grant exists with different scope"). The user removes the app on the host's
    /// Applications page and signs in again.
    ScopeConflict,
    /// Another OAuth error from the authorize redirect or the token endpoint (redacted).
    OAuth { error: String, description: String },
    /// A repository that was created or read back is not private. Nothing is uploaded.
    NotPrivate { full_name: String },
    /// No OS credential store is available (locked, no Secret Service, prompt dismissed).
    /// ADR-0019 §1.5: keep the token in memory for this session only; never a plain file.
    CredentialStoreUnavailable(String),
    /// The credential store failed for another reason.
    CredentialStore(String),
    /// The credential is larger than the store accepts (Windows: 2560 bytes).
    CredentialTooLarge { bytes: usize, limit: usize },
    /// A development-build feature was used in a release build (certificate pin, `http://`).
    DevelopmentOnly(String),
    /// The app is not registered at this host in this build (e.g. the GitHub App's client ID
    /// is still the empty placeholder, or the host does not know the client ID).
    NotConfigured(String),
    /// Refreshing the token needs the app's client secret, which a desktop app does not have
    /// (GitHub, ADR-0019 V4). The UI says "Sign in again"; the owner decides after V4 whether
    /// the GitHub App issues non-expiring user tokens instead.
    RefreshNeedsClientSecret,
    /// The repository invitation for this account has expired (GitHub: after 7 days). The
    /// leader sends the invite again.
    InvitationExpired,
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAddress(m) => write!(f, "invalid server address: {m}"),
            Self::InvalidInput(m) => write!(f, "invalid input: {m}"),
            Self::NotAGitHost(m) => write!(f, "not a supported Git host: {m}"),
            Self::Unsupported(m) => write!(f, "the host does not support {m}"),
            Self::Unauthorized => write!(f, "the host refused the token (401)"),
            Self::SignInRequired => write!(f, "sign-in required"),
            Self::Forbidden(m) => write!(f, "forbidden (403): {m}"),
            Self::NotFound => write!(f, "not found (404)"),
            Self::AlreadyExists(m) => write!(f, "already exists (409): {m}"),
            Self::Rejected { status, message } => write!(f, "rejected ({status}): {message}"),
            Self::RateLimited { retry_after_secs } => match retry_after_secs {
                Some(s) => write!(f, "rate limited, retry after {s} s"),
                None => write!(f, "rate limited"),
            },
            Self::Server { status } => write!(f, "server error ({status})"),
            Self::Network(m) => write!(f, "network error: {m}"),
            Self::Tls(m) => write!(f, "TLS certificate refused: {m}"),
            Self::UnexpectedResponse(m) => write!(f, "unexpected answer from the host: {m}"),
            Self::SignInTimedOut => write!(f, "sign-in timed out"),
            Self::Cancelled => write!(f, "cancelled"),
            Self::SignInDenied => write!(f, "access was not granted on the host"),
            Self::ScopeConflict => write!(
                f,
                "the host has an earlier authorization with other permissions; remove the app on the host's Applications page and sign in again"
            ),
            Self::OAuth { error, description } => write!(f, "sign-in error {error}: {description}"),
            Self::NotPrivate { full_name } => {
                write!(f, "repository {full_name} is not private")
            }
            Self::CredentialStoreUnavailable(m) => {
                write!(f, "no credential store available: {m}")
            }
            Self::CredentialStore(m) => write!(f, "credential store error: {m}"),
            Self::CredentialTooLarge { bytes, limit } => {
                write!(
                    f,
                    "credential of {bytes} bytes exceeds the store limit of {limit} bytes"
                )
            }
            Self::DevelopmentOnly(m) => write!(f, "{m} is a development-build feature"),
            Self::NotConfigured(m) => write!(f, "not configured: {m}"),
            Self::RefreshNeedsClientSecret => write!(
                f,
                "the host requires a client secret to refresh the sign-in; sign in again"
            ),
            Self::InvitationExpired => write!(f, "the invitation has expired"),
        }
    }
}

impl std::error::Error for HostError {}
