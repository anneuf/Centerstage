//! GitHub: probe, device flow sign-in (RFC 8628; ADR-0019 §1.1), token refresh, API.
//!
//! github.com only for now; [`GitHubEndpoints::custom`] takes another web/API pair (tests,
//! GitHub Enterprise Server later). Two HTTPS clients, never mixed up:
//!
//! - **web** (`https://github.com`): device code and token endpoints. Carries the client ID,
//!   the device code and the refresh token, never an access token.
//! - **API** (`https://api.github.com`): every call with the access token (bearer).
//!
//! Git over HTTPS goes to the web origin (`https://github.com`, the credential key's host),
//! so the token reaches only these two hosts. No redirects are followed.
//!
//! Facts about GitHub here are from its public documentation, **not yet checked against
//! github.com** (ADR-0019 V1–V4): device flow without a secret, GitHub App user tokens (8 h,
//! refresh 6 months; refresh possibly needing the secret), invitations, rulesets on private
//! repositories of free accounts.

use crate::account::{Account, now_unix};
use crate::api::{
    CollaboratorAdded, GitHost, HostInvitation, HostKind, HostRepo, HostUser, Permission,
    REPO_PAGE_LIMIT, ReceivedInvitation, RepoPage, RepoRef, TokenRefresher, TokenSet,
    check_file_path, check_login, check_repo_name,
};
use crate::credential::{Credential, CredentialKey, CredentialKind, CredentialStore};
use crate::http::{Body, Http, RawResponse};
use crate::redact::{Secret, redact_with};
use crate::signin::oauth_error;
use crate::{HostAddress, HostError, TlsOptions};
use base64::Engine as _;
use reqwest::{Method, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Client ID of the Centerstage GitHub App (public, not a secret; ADR-0019 §1.2), registered
/// by the owner on 2026-12-18 (App ID 6285065). If it is ever emptied,
/// [`GitHubHost::github_com`] fails with [`HostError::NotConfigured`].
pub const GITHUB_APP_CLIENT_ID: &str = "Iv23livD7m2MGjDIUM1C";

/// URL name ("slug") of the Centerstage GitHub App, for its installation page
/// (`https://github.com/apps/centerstage-attrar`).
pub const GITHUB_APP_SLUG: &str = "centerstage-attrar";

/// Scopes of the OAuth App fallback (ADR-0019 §1.2, if V3 fails). A GitHub App asks for no
/// scope (its permissions are part of the registration).
pub const OAUTH_APP_SCOPES: &str = "repo read:user";

/// The REST API version this client is written against.
pub const GITHUB_API_VERSION: &str = "2022-11-28";

const DEVICE_CODE_PATH: &str = "/login/device/code";
const TOKEN_PATH: &str = "/login/oauth/access_token";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// RFC 8628 §3.5: `slow_down` adds 5 seconds to the polling interval.
const SLOW_DOWN_SECS: u64 = 5;
const DEFAULT_INTERVAL_SECS: u64 = 5;
const MAX_INTERVAL_SECS: u64 = 60;
const DEFAULT_EXPIRES_SECS: u64 = 900;
const MAX_EXPIRES_SECS: u64 = 1800;
/// Page size of collaborator and invitation lists.
const LIST_PAGE: usize = 100;
/// Pages read at most (4000 entries; a band has a handful).
const MAX_LIST_PAGES: u32 = 40;
/// Name of the ruleset [`GitHubHost::protect_branch`] creates (one per branch).
const RULESET_PREFIX: &str = "Centerstage: protect ";

/// Where GitHub lives: the website (sign-in, Git) and the REST API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubEndpoints {
    web: HostAddress,
    api: HostAddress,
}

impl GitHubEndpoints {
    /// `https://github.com` and `https://api.github.com`.
    pub fn github_com() -> Result<Self, HostError> {
        Ok(Self {
            web: HostAddress::parse("https://github.com")?,
            api: HostAddress::parse("https://api.github.com")?,
        })
    }

    /// Whether `address` is github.com (what the user picked or an invite names).
    pub fn is_github_com(address: &HostAddress) -> bool {
        address.base_url() == "https://github.com"
    }

    /// The endpoints for a host address: github.com only for now.
    pub fn for_address(address: &HostAddress) -> Result<Self, HostError> {
        if Self::is_github_com(address) {
            Self::github_com()
        } else {
            Err(HostError::Unsupported(
                "GitHub Enterprise Server (only github.com for now)".into(),
            ))
        }
    }

    /// Another pair (tests; GitHub Enterprise Server later: `https://host` and
    /// `https://host/api/v3`). The API must be on the web host itself or on `api.<web host>`,
    /// with the same scheme, so the token never goes to a third host.
    pub fn custom(web: HostAddress, api: HostAddress) -> Result<Self, HostError> {
        let same_scheme = web.is_https() == api.is_https();
        let api_host_ok = api.host() == web.host() || api.host() == format!("api.{}", web.host());
        if !same_scheme || !api_host_ok {
            return Err(HostError::InvalidAddress(
                "the GitHub API must be on the same host or on api.<host>".into(),
            ));
        }
        Ok(Self { web, api })
    }

    /// The website: sign-in pages, Git remotes, credential key.
    pub fn web(&self) -> &HostAddress {
        &self.web
    }

    /// The REST API base.
    pub fn api(&self) -> &HostAddress {
        &self.api
    }
}

/// What [`probe`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubProbe {
    pub address: HostAddress,
    pub api: HostAddress,
    pub device_code_endpoint: String,
    pub token_endpoint: String,
}

/// Probes the GitHub API (`GET /meta`, public): is this GitHub?
pub fn probe(endpoints: &GitHubEndpoints, tls: &TlsOptions) -> Result<GitHubProbe, HostError> {
    let api = api_http(endpoints.api(), tls)?;
    let meta: Value = match api.send(Method::GET, "/meta", None, Body::None) {
        Ok(r) => r
            .json()
            .map_err(|_| HostError::NotAGitHost("the GitHub API answer cannot be read".into()))?,
        Err(HostError::NotFound | HostError::Rejected { .. } | HostError::Forbidden(_)) => {
            return Err(HostError::NotAGitHost(
                "no GitHub API at this address".into(),
            ));
        }
        Err(e) => return Err(e),
    };
    if meta.get("verifiable_password_authentication").is_none() {
        return Err(HostError::NotAGitHost(
            "the API at this address is not GitHub's".into(),
        ));
    }
    Ok(GitHubProbe {
        address: endpoints.web().clone(),
        api: endpoints.api().clone(),
        device_code_endpoint: endpoints.web().url(DEVICE_CODE_PATH),
        token_endpoint: endpoints.web().url(TOKEN_PATH),
    })
}

fn api_http(api: &HostAddress, tls: &TlsOptions) -> Result<Http, HostError> {
    Ok(Http::new(api, tls)?
        .with_accept("application/vnd.github+json")
        .with_header("X-GitHub-Api-Version", GITHUB_API_VERSION))
}

/// Options of one device flow sign-in.
#[derive(Debug, Clone)]
pub struct DeviceFlowOptions {
    /// Longest wait for the user, at most the code's lifetime (GitHub: 15 minutes).
    pub timeout: Duration,
    /// Length of one "second" of the host's `interval` / `expires_in`. Tests shorten it;
    /// release builds always use one second.
    #[doc(hidden)]
    pub time_unit: Duration,
}

impl Default for DeviceFlowOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(MAX_EXPIRES_SECS),
            time_unit: Duration::from_secs(1),
        }
    }
}

/// A started device flow: show [`DeviceSignIn::user_code`] and open
/// [`DeviceSignIn::verification_uri`] in the system browser, then
/// [`GitHubHost::finish_device_sign_in`].
pub struct DeviceSignIn {
    device_code: Secret,
    user_code: String,
    verification_uri: String,
    interval_secs: u64,
    unit: Duration,
    deadline: Instant,
}

impl std::fmt::Debug for DeviceSignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DeviceSignIn")
            .field("verification_uri", &self.verification_uri)
            .field("interval_secs", &self.interval_secs)
            .finish_non_exhaustive()
    }
}

impl DeviceSignIn {
    /// The code the user types on the host's page (e.g. `WDJB-MJHT`). Show it in large
    /// type; it is short-lived and useless without the user's own sign-in at the host.
    pub fn user_code(&self) -> &str {
        &self.user_code
    }

    /// The page to open (checked: on the host's website).
    pub fn verification_uri(&self) -> &str {
        &self.verification_uri
    }

    /// Time left before the code expires.
    pub fn expires_in(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    /// The current polling interval in host seconds.
    pub fn interval_secs(&self) -> u64 {
        self.interval_secs
    }
}

#[derive(Deserialize)]
struct DeviceCodeJson {
    #[serde(default)]
    device_code: String,
    #[serde(default)]
    user_code: String,
    #[serde(default)]
    verification_uri: String,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    interval: Option<u64>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: String,
}

/// GitHub answers the token endpoint with HTTP 200 and either tokens or an `error`.
#[derive(Deserialize)]
struct TokenJson {
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_description: String,
    #[serde(default)]
    interval: Option<u64>,
}

enum TokenAnswer {
    Tokens(TokenSet),
    Error {
        error: String,
        description: String,
        interval: Option<u64>,
    },
}

fn read_token_answer(raw: RawResponse, known: &[&str]) -> Result<TokenAnswer, HostError> {
    if let Ok(j) = serde_json::from_slice::<TokenJson>(&raw.body) {
        if let Some(error) = j.error.filter(|e| !e.is_empty()) {
            return Ok(TokenAnswer::Error {
                error: redact_with(&error, known),
                description: redact_with(&j.error_description, known),
                interval: j.interval,
            });
        }
        if raw.status == 200 {
            let access = j.access_token.unwrap_or_default();
            if access.is_empty() {
                return Err(HostError::UnexpectedResponse("empty access token".into()));
            }
            return Ok(TokenAnswer::Tokens(TokenSet {
                access_token: Secret::new(access),
                refresh_token: j.refresh_token.filter(|s| !s.is_empty()).map(Secret::new),
                expires_at: j.expires_in.map(|s| now_unix().saturating_add(s)),
            }));
        }
    }
    if raw.status == 200 {
        return Err(HostError::UnexpectedResponse(
            "the token answer cannot be read".into(),
        ));
    }
    Err(raw.into_error(known))
}

/// Errors that mean "the app is not (correctly) registered at GitHub".
fn registration_error(error: &str) -> Option<HostError> {
    match error {
        "incorrect_client_credentials" | "unauthorized_client" | "Not Found" => Some(
            HostError::NotConfigured("GitHub does not know this app's client ID".into()),
        ),
        "device_flow_disabled" => Some(HostError::NotConfigured(
            "the device flow is not enabled for this GitHub app".into(),
        )),
        _ => None,
    }
}

#[derive(Deserialize)]
struct UserJson {
    id: u64,
    login: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    avatar_url: Option<String>,
}

impl From<UserJson> for HostUser {
    fn from(u: UserJson) -> Self {
        Self {
            id: u.id,
            login: u.login,
            full_name: u.name.unwrap_or_default(),
            avatar_url: u.avatar_url.unwrap_or_default(),
        }
    }
}

#[derive(Deserialize)]
struct OwnerJson {
    login: String,
}

#[derive(Deserialize)]
struct RepoJson {
    id: u64,
    name: String,
    owner: OwnerJson,
    private: bool,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    clone_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct InvitationRepoJson {
    name: String,
    owner: OwnerJson,
    #[serde(default)]
    private: Option<bool>,
}

#[derive(Deserialize)]
struct InvitationJson {
    id: u64,
    repository: InvitationRepoJson,
    #[serde(default)]
    invitee: Option<UserJson>,
    #[serde(default)]
    inviter: Option<UserJson>,
    #[serde(default)]
    permissions: String,
    #[serde(default)]
    expired: bool,
}

#[derive(Deserialize)]
struct RulesetRef {
    id: u64,
    name: String,
    #[serde(default)]
    source_type: Option<String>,
}

#[derive(Deserialize)]
struct RuleJson {
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct RulesetJson {
    #[serde(default)]
    enforcement: String,
    #[serde(default)]
    rules: Vec<RuleJson>,
    #[serde(default)]
    conditions: Option<Value>,
}

#[derive(Deserialize)]
struct ContentJson {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    encoding: Option<String>,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    size: u64,
}

fn gh_permission(p: Permission) -> &'static str {
    match p {
        Permission::Read => "pull",
        Permission::Write => "push",
        Permission::Admin => "admin",
    }
}

/// GitHub with the app's client ID (public client, no secret).
#[derive(Clone)]
pub struct GitHubHost {
    web: Arc<Http>,
    api: Arc<Http>,
    client_id: String,
    /// `None` for the GitHub App; [`OAUTH_APP_SCOPES`] for the OAuth App fallback.
    scope: Option<String>,
}

impl std::fmt::Debug for GitHubHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubHost")
            .field("web", &self.web.address().base_url())
            .field("api", &self.api.address().base_url())
            .finish_non_exhaustive()
    }
}

impl GitHubHost {
    /// A GitHub host for `client_id` (a GitHub App's; see [`GitHubHost::oauth_app`] for the
    /// fallback). An empty ID is [`HostError::NotConfigured`].
    pub fn new(
        endpoints: &GitHubEndpoints,
        tls: &TlsOptions,
        client_id: &str,
    ) -> Result<Self, HostError> {
        let id = client_id.trim();
        if id.is_empty() {
            return Err(HostError::NotConfigured(
                "GitHub sign-in: this build has no client ID for the Centerstage GitHub app".into(),
            ));
        }
        if id.len() > 200
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            return Err(HostError::InvalidInput("client ID".into()));
        }
        Ok(Self {
            web: Arc::new(Http::new(endpoints.web(), tls)?),
            api: Arc::new(api_http(endpoints.api(), tls)?),
            client_id: id.to_owned(),
            scope: None,
        })
    }

    /// github.com with the built-in [`GITHUB_APP_CLIENT_ID`] (fails until it is filled in).
    pub fn github_com(tls: &TlsOptions) -> Result<Self, HostError> {
        Self::new(&GitHubEndpoints::github_com()?, tls, GITHUB_APP_CLIENT_ID)
    }

    /// The OAuth App fallback (ADR-0019 §1.2): asks for [`OAUTH_APP_SCOPES`].
    #[must_use]
    pub fn oauth_app(mut self) -> Self {
        self.scope = Some(OAUTH_APP_SCOPES.to_owned());
        self
    }

    /// The API base address.
    pub fn api_address(&self) -> &HostAddress {
        self.api.address()
    }

    /// Requests a device code. The caller shows [`DeviceSignIn::user_code`], opens
    /// [`DeviceSignIn::verification_uri`] and calls [`GitHubHost::finish_device_sign_in`].
    pub fn start_device_sign_in(
        &self,
        options: &DeviceFlowOptions,
    ) -> Result<DeviceSignIn, HostError> {
        let mut form: Vec<(&str, &str)> = vec![("client_id", &self.client_id)];
        if let Some(s) = &self.scope {
            form.push(("scope", s));
        }
        let raw = self
            .web
            .send_raw(Method::POST, DEVICE_CODE_PATH, None, Body::Form(&form))?;
        let parsed = serde_json::from_slice::<DeviceCodeJson>(&raw.body).ok();
        if let Some(e) = parsed.as_ref().and_then(|j| j.error.as_deref()) {
            if let Some(err) = registration_error(e) {
                return Err(err);
            }
            let desc = parsed
                .as_ref()
                .map(|j| j.error_description.as_str())
                .unwrap_or_default();
            return Err(oauth_error(e, desc));
        }
        if matches!(raw.status, 401 | 404) {
            return Err(HostError::NotConfigured(
                "GitHub does not know this app's client ID".into(),
            ));
        }
        if raw.status != 200 {
            return Err(raw.into_error(&[]));
        }
        let j = parsed.ok_or_else(|| {
            HostError::UnexpectedResponse("the device code answer cannot be read".into())
        })?;
        if j.device_code.is_empty() || j.device_code.len() > 512 {
            return Err(HostError::UnexpectedResponse(
                "no usable device code".into(),
            ));
        }
        let code_ok = !j.user_code.is_empty()
            && j.user_code.len() <= 32
            && j.user_code
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-');
        if !code_ok {
            return Err(HostError::UnexpectedResponse("no usable user code".into()));
        }
        // The page the user is sent to must be on the host's website: a forged answer
        // must not send the user (with a code to type) anywhere else.
        let uri_ok = Url::parse(&j.verification_uri).is_ok_and(|u| {
            u.username().is_empty()
                && u.password().is_none()
                && crate::address::url_origin(&u) == self.web.address().origin()
        });
        if !uri_ok {
            return Err(HostError::UnexpectedResponse(
                "the verification page is not on the host's website".into(),
            ));
        }
        let unit = if cfg!(debug_assertions) {
            options.time_unit
        } else {
            Duration::from_secs(1)
        };
        let interval_secs = j
            .interval
            .unwrap_or(DEFAULT_INTERVAL_SECS)
            .clamp(1, MAX_INTERVAL_SECS);
        let expires = j
            .expires_in
            .unwrap_or(DEFAULT_EXPIRES_SECS)
            .clamp(1, MAX_EXPIRES_SECS);
        let lifetime = unit
            .saturating_mul(u32::try_from(expires).unwrap_or(u32::MAX))
            .min(options.timeout);
        Ok(DeviceSignIn {
            device_code: Secret::new(j.device_code),
            user_code: j.user_code,
            verification_uri: j.verification_uri,
            interval_secs,
            unit,
            deadline: Instant::now() + lifetime,
        })
    }

    /// Polls until the user approved (tokens), declined ([`HostError::SignInDenied`]), the
    /// code expired ([`HostError::SignInTimedOut`]) or `cancel` is set
    /// ([`HostError::Cancelled`]). Honours `interval` and `slow_down`; transient network or
    /// server errors back off and keep polling until the code expires.
    pub fn wait_for_token(
        &self,
        pending: &mut DeviceSignIn,
        cancel: &AtomicBool,
    ) -> Result<TokenSet, HostError> {
        loop {
            let wait = pending
                .unit
                .saturating_mul(u32::try_from(pending.interval_secs).unwrap_or(u32::MAX));
            sleep_until_next_poll(wait, pending.deadline, cancel)?;
            let form = [
                ("client_id", self.client_id.as_str()),
                ("device_code", pending.device_code.expose()),
                ("grant_type", DEVICE_GRANT),
            ];
            let known = [pending.device_code.expose()];
            let answer = self
                .web
                .send_raw(Method::POST, TOKEN_PATH, None, Body::Form(&form))
                .and_then(|raw| read_token_answer(raw, &known));
            match answer {
                Ok(TokenAnswer::Tokens(t)) => return Ok(t),
                Ok(TokenAnswer::Error {
                    error,
                    description,
                    interval,
                }) => match error.as_str() {
                    "authorization_pending" => {}
                    "slow_down" => {
                        pending.interval_secs = (pending.interval_secs + SLOW_DOWN_SECS)
                            .max(interval.unwrap_or(0))
                            .min(MAX_INTERVAL_SECS);
                    }
                    "expired_token" => return Err(HostError::SignInTimedOut),
                    "access_denied" => return Err(HostError::SignInDenied),
                    other => {
                        return Err(registration_error(other)
                            .unwrap_or_else(|| oauth_error(other, &description)));
                    }
                },
                Err(
                    HostError::Network(_)
                    | HostError::Server { .. }
                    | HostError::RateLimited { .. },
                ) => {
                    pending.interval_secs = (pending.interval_secs * 2).min(MAX_INTERVAL_SECS);
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Waits for the user ([`GitHubHost::wait_for_token`]), reads the user, stores the
    /// credential (`git:github.com:<user id>`) and returns the account.
    pub fn finish_device_sign_in(
        &self,
        mut pending: DeviceSignIn,
        cancel: &AtomicBool,
        store: Arc<dyn CredentialStore>,
    ) -> Result<(Account, HostUser), HostError> {
        let tokens = self.wait_for_token(&mut pending, cancel)?;
        let user = self.current_user(&tokens.access_token)?;
        let credential = Credential {
            kind: CredentialKind::Oauth,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            expires_at: tokens.expires_at,
            login: user.login.clone(),
            user_id: user.id,
        };
        let key = CredentialKey::new(self.web.address(), user.id);
        store.save(&key, &credential)?;
        Ok((Account::new(key, store, Some(self.refresher())), user))
    }

    /// The account for a stored credential (e.g. at app start).
    pub fn account(&self, key: CredentialKey, store: Arc<dyn CredentialStore>) -> Account {
        Account::new(key, store, Some(self.refresher()))
    }

    /// This host as a [`TokenRefresher`].
    pub fn refresher(&self) -> Arc<dyn TokenRefresher> {
        Arc::new(self.clone())
    }

    /// The page where the user withdraws the app's access (a public client cannot revoke a
    /// GitHub token through the API: that needs the client secret).
    pub fn applications_page(&self) -> String {
        match self.scope {
            Some(_) => self.web.address().url("/settings/applications"),
            None => self.web.address().url("/settings/apps/authorizations"),
        }
    }

    /// The GitHub App's installation page (the leader installs the app once on their
    /// account, ADR-0019 §1.2). `None` for the OAuth App fallback or while
    /// [`GITHUB_APP_SLUG`] is the empty placeholder.
    pub fn installation_page(&self) -> Option<String> {
        (self.scope.is_none() && !GITHUB_APP_SLUG.is_empty()).then(|| {
            self.web
                .address()
                .url(&format!("/apps/{GITHUB_APP_SLUG}/installations/new"))
        })
    }

    fn repo_path(repo: &RepoRef) -> String {
        format!("/repos/{}/{}", repo.owner(), repo.name())
    }

    fn repo_from(j: RepoJson) -> Result<HostRepo, HostError> {
        Ok(HostRepo {
            id: j.id,
            repo: RepoRef::new(&j.owner.login, &j.name)?,
            private: j.private,
            // GitHub has no `empty` flag; the size lags behind pushes like Gitea's flag.
            empty: j.size == 0,
            default_branch: j.default_branch.unwrap_or_default(),
            clone_url: j.clone_url,
            size_kib: j.size,
        })
    }

    /// GETs a paged list (`per_page=100&page=n`) until a short page.
    fn paged<T: serde::de::DeserializeOwned>(
        &self,
        token: &Secret,
        path_and_query: &str,
    ) -> Result<Vec<T>, HostError> {
        let sep = if path_and_query.contains('?') {
            '&'
        } else {
            '?'
        };
        let mut all = Vec::new();
        for page in 1..=MAX_LIST_PAGES {
            let items: Vec<T> = self
                .api
                .send(
                    Method::GET,
                    &format!("{path_and_query}{sep}per_page={LIST_PAGE}&page={page}"),
                    Some(token),
                    Body::None,
                )?
                .json()?;
            let n = items.len();
            all.extend(items);
            if n < LIST_PAGE {
                break;
            }
        }
        Ok(all)
    }

    /// The ruleset this app created for `branch`, if any.
    fn find_ruleset(
        &self,
        token: &Secret,
        repo: &RepoRef,
        name: &str,
    ) -> Result<Option<u64>, HostError> {
        let list: Vec<RulesetRef> = self.paged(
            token,
            &format!("{}/rulesets?includes_parents=false", Self::repo_path(repo)),
        )?;
        Ok(list
            .into_iter()
            .find(|r| r.name == name && r.source_type.as_deref().is_none_or(|s| s == "Repository"))
            .map(|r| r.id))
    }
}

/// Sleeps `wait` in small steps, watching `cancel` and the code's `deadline`.
fn sleep_until_next_poll(
    wait: Duration,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<(), HostError> {
    let until = Instant::now() + wait;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(HostError::Cancelled);
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(HostError::SignInTimedOut);
        }
        if now >= until {
            return Ok(());
        }
        let step = until
            .min(deadline)
            .saturating_duration_since(now)
            .min(Duration::from_millis(50));
        std::thread::sleep(step);
    }
}

impl TokenRefresher for GitHubHost {
    fn refresh(&self, refresh_token: &Secret) -> Result<TokenSet, HostError> {
        let form = [
            ("client_id", self.client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.expose()),
        ];
        let known = [refresh_token.expose()];
        let raw = self
            .web
            .send_raw(Method::POST, TOKEN_PATH, None, Body::Form(&form))?;
        match read_token_answer(raw, &known)? {
            TokenAnswer::Tokens(t) => Ok(t),
            TokenAnswer::Error {
                error, description, ..
            } => {
                let needs_secret = error == "incorrect_client_credentials"
                    || description.to_ascii_lowercase().contains("client_secret")
                    || description.to_ascii_lowercase().contains("client secret");
                if needs_secret {
                    Err(HostError::RefreshNeedsClientSecret)
                } else {
                    // bad_refresh_token (expired, revoked, already used) and the rest.
                    Err(HostError::SignInRequired)
                }
            }
        }
    }
}

impl GitHost for GitHubHost {
    fn kind(&self) -> HostKind {
        HostKind::GitHub
    }

    /// The website (`https://github.com`): credential key, band remote, Git origin.
    fn address(&self) -> &HostAddress {
        self.web.address()
    }

    fn current_user(&self, token: &Secret) -> Result<HostUser, HostError> {
        Ok(self
            .api
            .send(Method::GET, "/user", Some(token), Body::None)?
            .json::<UserJson>()?
            .into())
    }

    fn find_user(&self, token: &Secret, login: &str) -> Result<Option<HostUser>, HostError> {
        check_login(login)?;
        match self.api.send(
            Method::GET,
            &format!("/users/{login}"),
            Some(token),
            Body::None,
        ) {
            Ok(r) => Ok(Some(r.json::<UserJson>()?.into())),
            Err(HostError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn create_private_repo(
        &self,
        token: &Secret,
        name: &str,
        description: &str,
    ) -> Result<HostRepo, HostError> {
        check_repo_name(name)?;
        // No `default_branch` on create: GitHub takes the first pushed branch (`main`).
        let raw = self.api.send_raw(
            Method::POST,
            "/user/repos",
            Some(token),
            Body::Json(json!({
                "name": name,
                "description": description,
                "private": true,
                "auto_init": false,
                "has_issues": false,
                "has_projects": false,
                "has_wiki": false,
            })),
        )?;
        let known = [token.expose()];
        if raw.status == 422 && String::from_utf8_lossy(&raw.body).contains("already exists") {
            return Err(HostError::AlreadyExists(format!("{name} already exists")));
        }
        if !(200..300).contains(&raw.status) {
            return Err(raw.into_error(&known));
        }
        let created: RepoJson = serde_json::from_slice(&raw.body)
            .map_err(|e| HostError::UnexpectedResponse(format!("cannot read the answer: {e}")))?;
        let repo = RepoRef::new(&created.owner.login, &created.name)?;
        let back = self.get_repo(token, &repo)?;
        if !back.private || !created.private {
            return Err(HostError::NotPrivate {
                full_name: repo.full_name(),
            });
        }
        Ok(back)
    }

    fn get_repo(&self, token: &Secret, repo: &RepoRef) -> Result<HostRepo, HostError> {
        let j: RepoJson = self
            .api
            .send(Method::GET, &Self::repo_path(repo), Some(token), Body::None)?
            .json()?;
        Self::repo_from(j)
    }

    fn list_repos(&self, token: &Secret, page: u32) -> Result<RepoPage, HostError> {
        let page = page.max(1);
        let list: Vec<RepoJson> = self
            .api
            .send(
                Method::GET,
                &format!(
                    "/user/repos?affiliation=owner,collaborator,organization_member&sort=full_name&per_page={REPO_PAGE_LIMIT}&page={page}"
                ),
                Some(token),
                Body::None,
            )?
            .json()?;
        let full = u32::try_from(list.len()).unwrap_or(u32::MAX) >= REPO_PAGE_LIMIT;
        let repos = list
            .into_iter()
            .filter_map(|j| Self::repo_from(j).ok())
            .collect();
        Ok(RepoPage {
            repos,
            next_page: full.then(|| page.saturating_add(1)),
        })
    }

    /// A repository ruleset on `refs/heads/<branch>` with the rules `non_fast_forward` and
    /// `deletion`, no bypass (works before the branch exists, unlike classic branch
    /// protection). GitHub Free refuses rulesets on private repositories with 403
    /// (ADR-0019 V3): the setup records "not protected" and relies on its own
    /// remote-rewrite detection.
    fn protect_branch(
        &self,
        token: &Secret,
        repo: &RepoRef,
        branch: &str,
    ) -> Result<(), HostError> {
        check_login(branch)?;
        let name = format!("{RULESET_PREFIX}{branch}");
        let target = format!("refs/heads/{branch}");
        let body = json!({
            "name": name,
            "target": "branch",
            "enforcement": "active",
            "bypass_actors": [],
            "conditions": {"ref_name": {"include": [target], "exclude": []}},
            "rules": [{"type": "non_fast_forward"}, {"type": "deletion"}],
        });
        let base = format!("{}/rulesets", Self::repo_path(repo));
        let answer = match self.find_ruleset(token, repo, &name)? {
            Some(id) => self.api.send(
                Method::PUT,
                &format!("{base}/{id}"),
                Some(token),
                Body::Json(body),
            )?,
            None => self
                .api
                .send(Method::POST, &base, Some(token), Body::Json(body))?,
        };
        let r: RulesetJson = answer.json()?;
        let has = |k: &str| r.rules.iter().any(|x| x.kind == k);
        let targets = r
            .conditions
            .as_ref()
            .and_then(|c| c.pointer("/ref_name/include"))
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(target.as_str())));
        if r.enforcement == "active" && has("non_fast_forward") && has("deletion") && targets {
            Ok(())
        } else {
            Err(HostError::UnexpectedResponse(
                "the branch rule was not stored as requested".into(),
            ))
        }
    }

    /// GitHub invites (HTTP 201, [`CollaboratorAdded::Invited`]); the member's app accepts
    /// the invitation when joining. HTTP 204: already a collaborator
    /// ([`CollaboratorAdded::Added`]).
    fn add_collaborator(
        &self,
        token: &Secret,
        repo: &RepoRef,
        login: &str,
        permission: Permission,
    ) -> Result<CollaboratorAdded, HostError> {
        check_login(login)?;
        let raw = self.api.send_raw(
            Method::PUT,
            &format!("{}/collaborators/{login}", Self::repo_path(repo)),
            Some(token),
            Body::Json(json!({ "permission": gh_permission(permission) })),
        )?;
        match raw.status {
            201 => Ok(CollaboratorAdded::Invited),
            204 | 200 => Ok(CollaboratorAdded::Added),
            _ => Err(raw.into_error(&[token.expose()])),
        }
    }

    fn list_collaborators(
        &self,
        token: &Secret,
        repo: &RepoRef,
    ) -> Result<Vec<HostUser>, HostError> {
        let users: Vec<UserJson> = self.paged(
            token,
            &format!("{}/collaborators?affiliation=direct", Self::repo_path(repo)),
        )?;
        Ok(users
            .into_iter()
            .map(HostUser::from)
            .filter(|u| !u.login.eq_ignore_ascii_case(repo.owner()))
            .collect())
    }

    /// Withdraws open invitations for `login` too (a member removed before accepting).
    fn remove_collaborator(
        &self,
        token: &Secret,
        repo: &RepoRef,
        login: &str,
    ) -> Result<(), HostError> {
        check_login(login)?;
        for inv in self.list_invitations(token, repo)? {
            if inv.invitee.login.eq_ignore_ascii_case(login) {
                match self.api.send(
                    Method::DELETE,
                    &format!("{}/invitations/{}", Self::repo_path(repo), inv.id),
                    Some(token),
                    Body::None,
                ) {
                    Ok(_) | Err(HostError::NotFound) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        match self.api.send(
            Method::DELETE,
            &format!("{}/collaborators/{login}", Self::repo_path(repo)),
            Some(token),
            Body::None,
        ) {
            Ok(_) => Ok(()),
            Err(HostError::NotFound) => self.get_repo(token, repo).map(|_| ()),
            Err(e) => Err(e),
        }
    }

    fn list_invitations(
        &self,
        token: &Secret,
        repo: &RepoRef,
    ) -> Result<Vec<HostInvitation>, HostError> {
        let list: Vec<InvitationJson> =
            self.paged(token, &format!("{}/invitations", Self::repo_path(repo)))?;
        Ok(list
            .into_iter()
            .filter_map(|j| {
                Some(HostInvitation {
                    id: j.id,
                    repo: RepoRef::new(&j.repository.owner.login, &j.repository.name).ok()?,
                    // Invitations by e-mail have no invitee; this app invites by login only.
                    invitee: j.invitee?.into(),
                    permission: j.permissions,
                    expired: j.expired,
                })
            })
            .collect())
    }

    fn received_invitations(&self, token: &Secret) -> Result<Vec<ReceivedInvitation>, HostError> {
        let list: Vec<InvitationJson> = self.paged(token, "/user/repository_invitations")?;
        Ok(list
            .into_iter()
            .filter_map(|j| {
                Some(ReceivedInvitation {
                    id: j.id,
                    repo: RepoRef::new(&j.repository.owner.login, &j.repository.name).ok()?,
                    inviter: j.inviter.map(Into::into),
                    private: j.repository.private,
                    expired: j.expired,
                })
            })
            .collect())
    }

    fn accept_invitation(&self, token: &Secret, repo: &RepoRef) -> Result<bool, HostError> {
        let list: Vec<InvitationJson> = self.paged(token, "/user/repository_invitations")?;
        let mine: Vec<&InvitationJson> = list
            .iter()
            .filter(|j| {
                j.repository.owner.login.eq_ignore_ascii_case(repo.owner())
                    && j.repository.name.eq_ignore_ascii_case(repo.name())
            })
            .collect();
        let Some(open) = mine.iter().find(|j| !j.expired) else {
            return if mine.is_empty() {
                Ok(false)
            } else {
                Err(HostError::InvitationExpired)
            };
        };
        self.api.send(
            Method::PATCH,
            &format!("/user/repository_invitations/{}", open.id),
            Some(token),
            Body::None,
        )?;
        Ok(true)
    }

    fn read_file(
        &self,
        token: &Secret,
        repo: &RepoRef,
        branch: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, HostError> {
        check_login(branch)?;
        check_file_path(path)?;
        let answer = match self.api.send(
            Method::GET,
            &format!("{}/contents/{path}?ref={branch}", Self::repo_path(repo)),
            Some(token),
            Body::None,
        ) {
            Ok(r) => r,
            // 404: no such file, branch or repository; 409: "Git Repository is empty."
            Err(HostError::NotFound | HostError::AlreadyExists(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        let too_large =
            || HostError::UnexpectedResponse(format!("{path} is larger than {max_bytes} bytes"));
        let c: ContentJson = answer
            .json()
            .map_err(|_| HostError::UnexpectedResponse(format!("{path} is not a file")))?;
        if c.kind != "file" {
            return Err(HostError::UnexpectedResponse(format!(
                "{path} is not a file"
            )));
        }
        if usize::try_from(c.size).unwrap_or(usize::MAX) > max_bytes {
            return Err(too_large());
        }
        if c.encoding.as_deref() != Some("base64") {
            return Err(HostError::UnexpectedResponse(format!(
                "{path}: unexpected content encoding"
            )));
        }
        let packed: String = c
            .content
            .unwrap_or_default()
            .chars()
            .filter(|ch| !ch.is_ascii_whitespace())
            .collect();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(packed)
            .map_err(|_| HostError::UnexpectedResponse(format!("{path}: invalid content")))?;
        if bytes.len() > max_bytes {
            return Err(too_large());
        }
        Ok(Some(bytes))
    }
}
