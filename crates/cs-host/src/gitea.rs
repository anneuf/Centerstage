//! Gitea (and compatible): probe, OAuth (public client, PKCE S256, loopback), API.
//! Facts from the M4.1 spike (`prototypes/m4/RESULTS.md`).

use crate::account::{Account, now_unix};
use crate::api::{
    CollaboratorAdded, GitHost, HostKind, HostRepo, HostUser, Permission, REPO_PAGE_LIMIT,
    RepoPage, RepoRef, TokenRefresher, TokenSet, check_file_path, check_login, check_repo_name,
};
use crate::credential::{Credential, CredentialKey, CredentialKind, CredentialStore};
use crate::http::{Body, Http, host_message};
use crate::redact::Secret;
use crate::signin::{AuthorizationCode, PendingSignIn, SignInOptions, oauth_error};
use crate::{HostAddress, HostError, TlsOptions};
use reqwest::{Method, Url};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

/// OAuth scopes requested on Gitea. Repository creation needs `write:user` besides
/// `write:repository` (M4.1 V8); a grant's scope cannot change later, so this set is fixed
/// for leaders and members alike.
pub const GITEA_SCOPES: &str = "write:repository write:user";

const AUTHORIZE_PATH: &str = "/login/oauth/authorize";
const TOKEN_PATH: &str = "/login/oauth/access_token";

/// What the probe found at an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostProbe {
    pub kind: HostKind,
    pub address: HostAddress,
    /// `None` when the server requires sign-in for its API (`/api/v1/version` → 401/403, as
    /// on the dev server); read it after sign-in with [`GiteaHost::server_version`].
    pub version: Option<String>,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    /// `code_challenge_methods_supported` contains `S256` (always true on success).
    pub pkce_s256: bool,
}

#[derive(Deserialize)]
struct OpenIdConfiguration {
    authorization_endpoint: String,
    token_endpoint: String,
    #[serde(default)]
    grant_types_supported: Option<Vec<String>>,
    #[serde(default)]
    code_challenge_methods_supported: Vec<String>,
}

#[derive(Deserialize)]
struct Version {
    version: String,
}

#[derive(Deserialize)]
struct UserJson {
    id: u64,
    login: String,
    #[serde(default)]
    full_name: String,
    #[serde(default)]
    avatar_url: String,
}

impl From<UserJson> for HostUser {
    fn from(u: UserJson) -> Self {
        Self {
            id: u.id,
            login: u.login,
            full_name: u.full_name,
            avatar_url: u.avatar_url,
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
    empty: bool,
    #[serde(default)]
    default_branch: String,
    #[serde(default)]
    clone_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct BranchProtectionJson {
    #[serde(default)]
    enable_force_push: Option<bool>,
    #[serde(default)]
    enable_push: Option<bool>,
}

#[derive(Deserialize)]
struct TokenJson {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
}

#[derive(Deserialize)]
struct OAuthErrorJson {
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

/// Same origin and path as `expected` (after URL normalisation).
fn same_endpoint(found: &str, expected: &str) -> bool {
    match (Url::parse(found), Url::parse(expected)) {
        (Ok(a), Ok(b)) => {
            a.scheme() == b.scheme()
                && a.host_str() == b.host_str()
                && a.port_or_known_default() == b.port_or_known_default()
                && a.path().trim_end_matches('/') == b.path().trim_end_matches('/')
        }
        _ => false,
    }
}

/// Probes `address`: public `/.well-known/openid-configuration` (endpoints must be this
/// address's Gitea endpoints, PKCE S256 and the code + refresh grants must be offered), then
/// `/api/v1/version` (may need sign-in).
pub fn probe(address: &HostAddress, tls: &TlsOptions) -> Result<HostProbe, HostError> {
    let http = Http::new(address, tls)?;
    let cfg: OpenIdConfiguration = match http.send(
        Method::GET,
        "/.well-known/openid-configuration",
        None,
        Body::None,
    ) {
        Ok(r) => r.json().map_err(|_| {
            HostError::NotAGitHost("the server's sign-in configuration cannot be read".into())
        })?,
        Err(HostError::NotFound | HostError::Rejected { .. } | HostError::Forbidden(_)) => {
            return Err(HostError::NotAGitHost(
                "no sign-in configuration at this address".into(),
            ));
        }
        Err(e) => return Err(e),
    };
    let authorization_endpoint = address.url(AUTHORIZE_PATH);
    let token_endpoint = address.url(TOKEN_PATH);
    if !same_endpoint(&cfg.authorization_endpoint, &authorization_endpoint)
        || !same_endpoint(&cfg.token_endpoint, &token_endpoint)
    {
        return Err(HostError::NotAGitHost(
            "the sign-in endpoints are not Gitea's at this address (check the address)".into(),
        ));
    }
    if let Some(grants) = &cfg.grant_types_supported
        && !(grants.iter().any(|g| g == "authorization_code")
            && grants.iter().any(|g| g == "refresh_token"))
    {
        return Err(HostError::Unsupported(
            "the authorization code and refresh token grants".into(),
        ));
    }
    let pkce_s256 = cfg
        .code_challenge_methods_supported
        .iter()
        .any(|m| m == "S256");
    if !pkce_s256 {
        return Err(HostError::Unsupported("PKCE S256".into()));
    }
    let version = match http.send(Method::GET, "/api/v1/version", None, Body::None) {
        Ok(r) => Some(r.json::<Version>()?.version),
        Err(HostError::Unauthorized | HostError::Forbidden(_)) => None,
        Err(HostError::NotFound) => {
            return Err(HostError::NotAGitHost(
                "no Gitea API at this address".into(),
            ));
        }
        Err(e) => return Err(e),
    };
    Ok(HostProbe {
        kind: HostKind::Gitea,
        address: address.clone(),
        version,
        authorization_endpoint,
        token_endpoint,
        pkce_s256,
    })
}

/// A Gitea server with the app's registered OAuth client ID (public client, no secret).
#[derive(Clone)]
pub struct GiteaHost {
    http: Arc<Http>,
    client_id: String,
}

impl std::fmt::Debug for GiteaHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GiteaHost")
            .field("address", &self.http.address().base_url())
            .finish_non_exhaustive()
    }
}

impl GiteaHost {
    pub fn new(
        address: &HostAddress,
        tls: &TlsOptions,
        client_id: &str,
    ) -> Result<Self, HostError> {
        if client_id.trim().is_empty() || client_id.len() > 200 {
            return Err(HostError::InvalidInput("client ID".into()));
        }
        Ok(Self {
            http: Arc::new(Http::new(address, tls)?),
            client_id: client_id.trim().to_owned(),
        })
    }

    /// Starts a browser sign-in (listener bound, URL built). The caller opens
    /// [`PendingSignIn::authorize_url`] in the system browser and calls
    /// [`PendingSignIn::wait`], then [`GiteaHost::finish_sign_in`].
    pub fn start_sign_in(&self, options: SignInOptions) -> Result<PendingSignIn, HostError> {
        PendingSignIn::start(
            &self.http.address().url(AUTHORIZE_PATH),
            &self.client_id,
            GITEA_SCOPES,
            options,
        )
    }

    /// Exchanges the code (with the PKCE verifier and the same redirect URI).
    pub fn exchange_code(&self, code: &AuthorizationCode) -> Result<TokenSet, HostError> {
        self.token_request(&[
            ("grant_type", "authorization_code"),
            ("code", code.code.expose()),
            ("redirect_uri", &code.redirect_uri),
            ("client_id", &self.client_id),
            ("code_verifier", code.verifier.expose()),
        ])
    }

    /// Exchanges the code, reads the user, stores the credential (`git:<host>:<user id>`)
    /// and returns the account.
    pub fn finish_sign_in(
        &self,
        code: &AuthorizationCode,
        store: Arc<dyn CredentialStore>,
    ) -> Result<(Account, HostUser), HostError> {
        let tokens = self.exchange_code(code)?;
        let user = self.current_user(&tokens.access_token)?;
        let credential = Credential {
            kind: CredentialKind::Oauth,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            expires_at: tokens.expires_at,
            login: user.login.clone(),
            user_id: user.id,
        };
        let key = CredentialKey::new(self.http.address(), user.id);
        store.save(&key, &credential)?;
        Ok((Account::new(key, store, Some(self.refresher())), user))
    }

    /// Fallback sign-in with a personal access token (ADR-0019 §1.3): validated with
    /// `GET /api/v1/user`, stored without refresh.
    pub fn sign_in_with_token(
        &self,
        token: Secret,
        store: Arc<dyn CredentialStore>,
    ) -> Result<(Account, HostUser), HostError> {
        let user = match self.current_user(&token) {
            Err(HostError::Unauthorized) => return Err(HostError::SignInRequired),
            other => other?,
        };
        let credential = Credential {
            kind: CredentialKind::Pat,
            access_token: token,
            refresh_token: None,
            expires_at: None,
            login: user.login.clone(),
            user_id: user.id,
        };
        let key = CredentialKey::new(self.http.address(), user.id);
        store.save(&key, &credential)?;
        Ok((Account::new(key, store, None), user))
    }

    /// The account for a stored credential (e.g. at app start).
    pub fn account(&self, key: CredentialKey, store: Arc<dyn CredentialStore>) -> Account {
        Account::new(key, store, Some(self.refresher()))
    }

    /// This host as a [`TokenRefresher`].
    pub fn refresher(&self) -> Arc<dyn TokenRefresher> {
        Arc::new(self.clone())
    }

    /// Server version (authenticated; some servers refuse it anonymously).
    pub fn server_version(&self, token: &Secret) -> Result<String, HostError> {
        Ok(self
            .http
            .send(Method::GET, "/api/v1/version", Some(token), Body::None)?
            .json::<Version>()?
            .version)
    }

    /// The host's page where the user withdraws the app's access (no revocation endpoint).
    pub fn applications_page(&self) -> String {
        self.http.address().url("/user/settings/applications")
    }

    fn token_request(&self, form: &[(&str, &str)]) -> Result<TokenSet, HostError> {
        let known: Vec<&str> = form
            .iter()
            .filter(|(k, _)| matches!(*k, "code" | "code_verifier" | "refresh_token"))
            .map(|(_, v)| *v)
            .collect();
        let raw = self
            .http
            .send_raw(Method::POST, TOKEN_PATH, None, Body::Form(form))?;
        if raw.status == 200 {
            let t: TokenJson = serde_json::from_slice(&raw.body).map_err(|_| {
                HostError::UnexpectedResponse("the token answer cannot be read".into())
            })?;
            if t.access_token.is_empty() {
                return Err(HostError::UnexpectedResponse("empty access token".into()));
            }
            return Ok(TokenSet {
                access_token: Secret::new(t.access_token),
                refresh_token: t.refresh_token.filter(|s| !s.is_empty()).map(Secret::new),
                expires_at: t.expires_in.map(|s| now_unix().saturating_add(s)),
            });
        }
        if matches!(raw.status, 400 | 401)
            && let Ok(e) = serde_json::from_slice::<OAuthErrorJson>(&raw.body)
            && !e.error.is_empty()
        {
            return Err(oauth_error(
                &e.error,
                &crate::redact::redact_with(&e.error_description, &known),
            ));
        }
        if matches!(raw.status, 400 | 401) {
            return Err(HostError::OAuth {
                error: format!("http_{}", raw.status),
                description: host_message(&raw.body, &known),
            });
        }
        Err(raw.into_error(&known))
    }

    fn repo_path(repo: &RepoRef) -> String {
        format!("/api/v1/repos/{}/{}", repo.owner(), repo.name())
    }

    fn repo_from(j: RepoJson) -> Result<HostRepo, HostError> {
        Ok(HostRepo {
            id: j.id,
            repo: RepoRef::new(&j.owner.login, &j.name)?,
            private: j.private,
            empty: j.empty,
            default_branch: j.default_branch,
            clone_url: j.clone_url,
            size_kib: j.size,
        })
    }
}

impl TokenRefresher for GiteaHost {
    fn refresh(&self, refresh_token: &Secret) -> Result<TokenSet, HostError> {
        match self.token_request(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.expose()),
            ("client_id", &self.client_id),
        ]) {
            // Expired or revoked grant (Gitea: invalid_grant / unauthorized_client).
            Err(HostError::OAuth { .. } | HostError::ScopeConflict | HostError::SignInDenied) => {
                Err(HostError::SignInRequired)
            }
            other => other,
        }
    }
}

impl GitHost for GiteaHost {
    fn kind(&self) -> HostKind {
        HostKind::Gitea
    }

    fn address(&self) -> &HostAddress {
        self.http.address()
    }

    fn current_user(&self, token: &Secret) -> Result<HostUser, HostError> {
        Ok(self
            .http
            .send(Method::GET, "/api/v1/user", Some(token), Body::None)?
            .json::<UserJson>()?
            .into())
    }

    fn find_user(&self, token: &Secret, login: &str) -> Result<Option<HostUser>, HostError> {
        check_login(login)?;
        match self.http.send(
            Method::GET,
            &format!("/api/v1/users/{login}"),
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
        let created: RepoJson = self
            .http
            .send(
                Method::POST,
                "/api/v1/user/repos",
                Some(token),
                Body::Json(json!({
                    "name": name,
                    "description": description,
                    "private": true,
                    "auto_init": false,
                    "default_branch": "main",
                })),
            )?
            .json()?;
        let repo = RepoRef::new(&created.owner.login, &created.name)?;
        // Read back: what the host stored, not what it answered to the create call.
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
            .http
            .send(Method::GET, &Self::repo_path(repo), Some(token), Body::None)?
            .json()?;
        Self::repo_from(j)
    }

    fn list_repos(&self, token: &Secret, page: u32) -> Result<RepoPage, HostError> {
        let page = page.max(1);
        let list: Vec<RepoJson> = self
            .http
            .send(
                Method::GET,
                &format!("/api/v1/user/repos?page={page}&limit={REPO_PAGE_LIMIT}"),
                Some(token),
                Body::None,
            )?
            .json()?;
        let full = u32::try_from(list.len()).unwrap_or(u32::MAX) >= REPO_PAGE_LIMIT;
        // A name this app cannot address (outside the `RepoRef` rules) is not a band library.
        let repos = list
            .into_iter()
            .filter_map(|j| Self::repo_from(j).ok())
            .collect();
        Ok(RepoPage {
            repos,
            next_page: full.then(|| page.saturating_add(1)),
        })
    }

    fn protect_branch(
        &self,
        token: &Secret,
        repo: &RepoRef,
        branch: &str,
    ) -> Result<(), HostError> {
        check_login(branch)?; // same character rules; "main"
        let base = format!("{}/branch_protections", Self::repo_path(repo));
        let rule = json!({ "enable_push": true, "enable_force_push": false });
        let answer = match self.http.send(
            Method::GET,
            &format!("{base}/{branch}"),
            Some(token),
            Body::None,
        ) {
            Ok(_) => self.http.send(
                Method::PATCH,
                &format!("{base}/{branch}"),
                Some(token),
                Body::Json(rule),
            )?,
            Err(HostError::NotFound) => {
                let mut create = rule;
                create["rule_name"] = json!(branch);
                self.http
                    .send(Method::POST, &base, Some(token), Body::Json(create))?
            }
            Err(e) => return Err(e),
        };
        let p: BranchProtectionJson = answer.json()?;
        match (p.enable_force_push, p.enable_push) {
            (Some(false), Some(true)) => Ok(()),
            (None, _) => Err(HostError::Unsupported(
                "protection against force pushes (Gitea too old)".into(),
            )),
            _ => Err(HostError::UnexpectedResponse(
                "the branch rule was not stored as requested".into(),
            )),
        }
    }

    fn add_collaborator(
        &self,
        token: &Secret,
        repo: &RepoRef,
        login: &str,
        permission: Permission,
    ) -> Result<CollaboratorAdded, HostError> {
        check_login(login)?;
        self.http.send(
            Method::PUT,
            &format!("{}/collaborators/{login}", Self::repo_path(repo)),
            Some(token),
            Body::Json(json!({ "permission": permission.as_str() })),
        )?;
        Ok(CollaboratorAdded::Added)
    }

    fn list_collaborators(
        &self,
        token: &Secret,
        repo: &RepoRef,
    ) -> Result<Vec<HostUser>, HostError> {
        const LIMIT: usize = 50;
        let mut all = Vec::new();
        for page in 1..=40 {
            let users: Vec<UserJson> = self
                .http
                .send(
                    Method::GET,
                    &format!(
                        "{}/collaborators?page={page}&limit={LIMIT}",
                        Self::repo_path(repo)
                    ),
                    Some(token),
                    Body::None,
                )?
                .json()?;
            let n = users.len();
            all.extend(users.into_iter().map(HostUser::from));
            if n < LIMIT {
                break;
            }
        }
        Ok(all)
    }

    fn remove_collaborator(
        &self,
        token: &Secret,
        repo: &RepoRef,
        login: &str,
    ) -> Result<(), HostError> {
        check_login(login)?;
        match self.http.send(
            Method::DELETE,
            &format!("{}/collaborators/{login}", Self::repo_path(repo)),
            Some(token),
            Body::None,
        ) {
            Ok(_) => Ok(()),
            // Unknown user or no collaborator – fine, if the repository itself is reachable.
            Err(HostError::NotFound) => self.get_repo(token, repo).map(|_| ()),
            Err(e) => Err(e),
        }
    }

    fn read_file(
        &self,
        token: &Secret,
        repo: &RepoRef,
        branch: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, HostError> {
        check_login(branch)?; // same character rules; "main"
        check_file_path(path)?;
        // `/raw/` answers the file bytes; 404 for a missing file, branch or empty repository.
        match self.http.send(
            Method::GET,
            &format!("{}/raw/{path}?ref={branch}", Self::repo_path(repo)),
            Some(token),
            Body::None,
        ) {
            Ok(r) if r.body.len() > max_bytes => Err(HostError::UnexpectedResponse(format!(
                "{path} is larger than {max_bytes} bytes"
            ))),
            Ok(r) => Ok(Some(r.body)),
            Err(HostError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }
}
