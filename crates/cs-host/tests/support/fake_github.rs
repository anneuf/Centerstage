//! A fake GitHub (website + REST API under `/api/v3`, the GitHub Enterprise Server layout)
//! on 127.0.0.1, plain HTTP (development builds only). Shared by the cs-host tests and the
//! cs-app GitHub sharing test (`#[path]` include). Synthetic users and data only.
//!
//! Modelled behaviour (from GitHub's documentation, not checked against github.com):
//! device flow answers with HTTP 200 and an `error` field; adding a collaborator creates an
//! invitation (201) the invitee accepts; a repository is visible only to its owner and
//! accepted collaborators; rulesets may be refused (GitHub Free, private repository).
#![allow(dead_code, clippy::unwrap_used, clippy::result_large_err)] // test support: a panic is the failure report; handlers return responses as errors

use axum::Router;
use axum::extract::{Form, Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use base64::Engine as _;
use cs_host::{GitHubEndpoints, HostAddress};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const CLIENT_ID: &str = "Iv1.fakeclientid0001";
pub const USER_CODE: &str = "WDJB-MJHT";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceMode {
    #[default]
    Normal,
    /// The app has the device flow switched off.
    Disabled,
    /// The answer names a verification page on another site.
    ForeignUri,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RefreshMode {
    #[default]
    Rotate,
    /// GitHub wants the client secret for refreshing (ADR-0019 V4).
    NeedsSecret,
}

pub struct Invitation {
    pub id: u64,
    pub invitee: u64,
    pub expired: bool,
}

pub struct FakeRepo {
    pub id: u64,
    pub owner: u64,
    pub name: String,
    pub private: bool,
    pub collaborators: BTreeSet<u64>,
    pub invitations: Vec<Invitation>,
    pub ruleset: Option<Value>,
    pub clone_url: String,
}

pub type CloneUrlFn = Arc<dyn Fn(&str, &str) -> String + Send + Sync>;

#[derive(Default)]
pub struct Fake {
    pub web: String,
    /// (id, login, name)
    pub users: Vec<(u64, String, String)>,
    pub tokens: HashMap<String, u64>,
    pub refresh: HashMap<String, u64>,
    pub serial: u32,
    /// `expires_in` of issued access tokens; `None`: non-expiring tokens without refresh.
    pub expires_in: Option<i64>,
    pub refresh_mode: RefreshMode,
    pub refreshes: u32,
    pub device_mode: DeviceMode,
    /// device code → the user who approves it.
    pub devices: HashMap<String, u64>,
    pub device_user: u64,
    /// Answers to the next polls before tokens are issued (`authorization_pending`,
    /// `slow_down`, `expired_token`, `access_denied`, `http_500`).
    pub device_script: VecDeque<&'static str>,
    pub device_interval: u64,
    pub device_expires_in: u64,
    pub polls: Vec<Instant>,
    /// Web requests that carried an `Authorization` header (must stay 0).
    pub web_auth_headers: u32,
    pub repos: BTreeMap<String, FakeRepo>,
    pub next_id: u64,
    pub make_public: bool,
    pub rulesets_forbidden: bool,
    pub rate_limited_once: bool,
    /// (owner/name, path) → bytes on `main`.
    pub files: HashMap<(String, String), Vec<u8>>,
    pub clone_url: Option<CloneUrlFn>,
}

pub type S = Arc<Mutex<Fake>>;

pub struct Server {
    pub state: S,
    pub web: HostAddress,
    pub api: HostAddress,
    pub endpoints: GitHubEndpoints,
}

impl Server {
    /// An access token for `user`, as if signed in (for tests that skip the device flow).
    pub fn token_for(&self, user: u64) -> String {
        let mut f = self.state.lock().unwrap();
        issue(&mut f, user)["access_token"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub fn st(&self) -> std::sync::MutexGuard<'_, Fake> {
        self.state.lock().unwrap()
    }
}

pub const LEADER: u64 = 1001;
pub const MEMBER: u64 = 1002;
pub const OTHER: u64 = 1003;

fn issue(f: &mut Fake, user: u64) -> Value {
    f.serial += 1;
    let a = format!("ghu_fakeAccessToken{:017}", f.serial);
    let r = format!("ghr_fakeRefreshToken{:020}", f.serial);
    f.tokens.insert(a.clone(), user);
    match f.expires_in {
        Some(exp) => {
            f.refresh.insert(r.clone(), user);
            json!({"access_token": a, "token_type": "bearer", "scope": "", "expires_in": exp,
                   "refresh_token": r, "refresh_token_expires_in": 15_897_600})
        }
        None => json!({"access_token": a, "token_type": "bearer", "scope": ""}),
    }
}

fn user_json(f: &Fake, id: u64) -> Value {
    let (_, login, name) = f.users.iter().find(|u| u.0 == id).unwrap();
    json!({"id": id, "login": login, "name": if name.is_empty() { Value::Null } else { json!(name) },
           "avatar_url": format!("https://avatars.example.invalid/u/{id}"), "type": "User"})
}

fn login_of(f: &Fake, id: u64) -> String {
    f.users.iter().find(|u| u.0 == id).unwrap().1.clone()
}

fn id_of(f: &Fake, login: &str) -> Option<u64> {
    f.users
        .iter()
        .find(|u| u.1.eq_ignore_ascii_case(login))
        .map(|u| u.0)
}

fn caller(s: &S, h: &HeaderMap) -> Result<u64, Response> {
    let t = h
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("")
        .to_owned();
    match s.lock().unwrap().tokens.get(&t) {
        Some(u) => Ok(*u),
        // Echoes the token: must never reach an error text.
        None => Err((
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({"message": format!("Bad credentials {t}")})),
        )
            .into_response()),
    }
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        axum::Json(json!({"message": "Not Found"})),
    )
        .into_response()
}

fn key(o: &str, r: &str) -> String {
    format!("{}/{}", o.to_ascii_lowercase(), r.to_ascii_lowercase())
}

fn repo_json(f: &Fake, r: &FakeRepo) -> Value {
    json!({"id": r.id, "name": r.name, "full_name": format!("{}/{}", login_of(f, r.owner), r.name),
           "owner": {"login": login_of(f, r.owner), "id": r.owner}, "private": r.private,
           "default_branch": "main", "clone_url": r.clone_url, "size": 0})
}

fn can_see(r: &FakeRepo, user: u64) -> bool {
    r.owner == user || r.collaborators.contains(&user)
}

fn page_params(q: Option<&str>) -> (usize, usize) {
    let mut page = 1;
    let mut per = 30;
    for pair in q.unwrap_or_default().split('&') {
        match pair.split_once('=') {
            Some(("page", v)) => page = v.parse().unwrap(),
            Some(("per_page", v)) => per = v.parse().unwrap(),
            _ => {}
        }
    }
    (page, per)
}

// ------------------------------------------------------------------------------- website

async fn device_code(
    State(s): State<S>,
    h: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let mut f = s.lock().unwrap();
    if h.contains_key("authorization") {
        f.web_auth_headers += 1;
    }
    if form.get("client_id").map(String::as_str) != Some(CLIENT_ID) {
        return (
            StatusCode::NOT_FOUND,
            axum::Json(json!({"error": "Not Found"})),
        )
            .into_response();
    }
    match f.device_mode {
        DeviceMode::Disabled => {
            return axum::Json(json!({"error": "device_flow_disabled",
                "error_description": "Device Flow must be explicitly enabled for this App"}))
            .into_response();
        }
        DeviceMode::ForeignUri | DeviceMode::Normal => {}
    }
    f.serial += 1;
    let dc = format!("devicecode{:030}", f.serial);
    let user = f.device_user;
    f.devices.insert(dc.clone(), user);
    let uri = if f.device_mode == DeviceMode::ForeignUri {
        "https://github.example.invalid/login/device".to_owned()
    } else {
        format!("{}/login/device", f.web)
    };
    axum::Json(
        json!({"device_code": dc, "user_code": USER_CODE, "verification_uri": uri,
        "expires_in": f.device_expires_in, "interval": f.device_interval}),
    )
    .into_response()
}

async fn token(
    State(s): State<S>,
    h: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let mut f = s.lock().unwrap();
    if h.contains_key("authorization") {
        f.web_auth_headers += 1;
    }
    let err = |e: &str, d: String| {
        axum::Json(json!({"error": e, "error_description": d})).into_response()
    };
    if form.get("client_id").map(String::as_str) != Some(CLIENT_ID) {
        return err("incorrect_client_credentials", "unknown client".into());
    }
    assert!(
        !form.contains_key("client_secret"),
        "a public client sends no secret"
    );
    match form.get("grant_type").map(String::as_str) {
        Some("urn:ietf:params:oauth:grant-type:device_code") => {
            f.polls.push(Instant::now());
            let dc = form.get("device_code").cloned().unwrap_or_default();
            let Some(&user) = f.devices.get(&dc) else {
                return err(
                    "incorrect_device_code",
                    format!("device code {dc} is unknown"),
                );
            };
            match f.device_script.pop_front() {
                Some("http_500") => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                Some("slow_down") => {
                    let interval = f.device_interval + 5;
                    f.device_interval = interval;
                    axum::Json(json!({"error": "slow_down", "interval": interval})).into_response()
                }
                Some(e) => err(e, format!("answer for {dc}")),
                None => {
                    f.devices.remove(&dc);
                    axum::Json(issue(&mut f, user)).into_response()
                }
            }
        }
        Some("refresh_token") => {
            if f.refresh_mode == RefreshMode::NeedsSecret {
                return err(
                    "incorrect_client_credentials",
                    "The client_id and/or client_secret passed are incorrect.".into(),
                );
            }
            let rt = form.get("refresh_token").cloned().unwrap_or_default();
            let Some(user) = f.refresh.remove(&rt) else {
                return err(
                    "bad_refresh_token",
                    format!("The refresh token {rt} is incorrect or expired."),
                );
            };
            f.refreshes += 1;
            axum::Json(issue(&mut f, user)).into_response()
        }
        _ => err("unsupported_grant_type", String::new()),
    }
}

// ----------------------------------------------------------------------------------- API

async fn meta() -> Response {
    axum::Json(json!({"verifiable_password_authentication": false, "hooks": [], "git": []}))
        .into_response()
}

async fn me(State(s): State<S>, h: HeaderMap) -> Response {
    let u = match caller(&s, &h) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = s.lock().unwrap();
    if f.rate_limited_once {
        f.rate_limited_once = false;
        return (
            StatusCode::FORBIDDEN,
            [("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "0")],
            axum::Json(json!({"message": "API rate limit exceeded"})),
        )
            .into_response();
    }
    axum::Json(user_json(&f, u)).into_response()
}

async fn user_by_login(State(s): State<S>, h: HeaderMap, Path(login): Path<String>) -> Response {
    if let Err(r) = caller(&s, &h) {
        return r;
    }
    let f = s.lock().unwrap();
    match id_of(&f, &login) {
        Some(id) => axum::Json(user_json(&f, id)).into_response(),
        None => not_found(),
    }
}

async fn create_repo(
    State(s): State<S>,
    h: HeaderMap,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    let u = match caller(&s, &h) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = s.lock().unwrap();
    assert_eq!(body["private"], json!(true));
    assert_eq!(body["auto_init"], json!(false));
    let name = body["name"].as_str().unwrap().to_owned();
    let owner = login_of(&f, u);
    let k = key(&owner, &name);
    if f.repos.contains_key(&k) {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            axum::Json(json!({"message": "Repository creation failed.",
                "errors": [{"resource": "Repository", "code": "custom", "field": "name",
                            "message": "name already exists on this account"}]})),
        )
            .into_response();
    }
    f.next_id += 1;
    let clone_url = match &f.clone_url {
        Some(cb) => cb(&owner, &name),
        None => format!("{}/{owner}/{name}.git", f.web),
    };
    let repo = FakeRepo {
        id: f.next_id,
        owner: u,
        name,
        private: !f.make_public,
        collaborators: BTreeSet::new(),
        invitations: Vec::new(),
        ruleset: None,
        clone_url,
    };
    let j = repo_json(&f, &repo);
    f.repos.insert(k, repo);
    (StatusCode::CREATED, axum::Json(j)).into_response()
}

async fn list_my_repos(State(s): State<S>, h: HeaderMap, RawQuery(q): RawQuery) -> Response {
    let u = match caller(&s, &h) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let (page, per) = page_params(q.as_deref());
    let f = s.lock().unwrap();
    let list: Vec<Value> = f
        .repos
        .values()
        .filter(|r| can_see(r, u))
        .skip((page - 1) * per)
        .take(per)
        .map(|r| repo_json(&f, r))
        .collect();
    axum::Json(list).into_response()
}

/// The repository if `u` can see it.
fn with_repo<T>(
    s: &S,
    h: &HeaderMap,
    o: &str,
    r: &str,
    owner_only: bool,
    f: impl FnOnce(&mut Fake, u64, String) -> T,
) -> Result<T, Response> {
    let u = caller(s, h)?;
    let mut st = s.lock().unwrap();
    let k = key(o, r);
    let Some(repo) = st.repos.get(&k) else {
        return Err(not_found());
    };
    if !can_see(repo, u) {
        return Err(not_found());
    }
    if owner_only && repo.owner != u {
        return Err((
            StatusCode::FORBIDDEN,
            axum::Json(json!({"message": "Must have admin rights to Repository."})),
        )
            .into_response());
    }
    Ok(f(&mut st, u, k))
}

async fn get_repo(
    State(s): State<S>,
    h: HeaderMap,
    Path((o, r)): Path<(String, String)>,
) -> Response {
    match with_repo(&s, &h, &o, &r, false, |f, _, k| repo_json(f, &f.repos[&k])) {
        Ok(j) => axum::Json(j).into_response(),
        Err(e) => e,
    }
}

async fn contents(
    State(s): State<S>,
    h: HeaderMap,
    Path((o, r, path)): Path<(String, String, String)>,
    RawQuery(q): RawQuery,
) -> Response {
    let res = with_repo(&s, &h, &o, &r, false, |f, _, k| {
        let has_any = f.files.keys().any(|(rk, _)| rk == &k);
        (has_any, f.files.get(&(k, path.clone())).cloned())
    });
    match res {
        Err(e) => e,
        Ok((false, _)) => (
            StatusCode::NOT_FOUND,
            axum::Json(json!({"message": "This repository is empty."})),
        )
            .into_response(),
        Ok((true, _)) if q.as_deref() != Some("ref=main") => not_found(),
        Ok((true, None)) => not_found(),
        Ok((true, Some(bytes))) => {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
            // GitHub wraps the base64 text at 60 characters.
            let wrapped: Vec<String> = b64
                .as_bytes()
                .chunks(60)
                .map(|c| String::from_utf8(c.to_vec()).unwrap())
                .collect();
            axum::Json(
                json!({"type": "file", "encoding": "base64", "size": bytes.len(),
                "name": path, "path": path, "content": wrapped.join("\n") + "\n"}),
            )
            .into_response()
        }
    }
}

async fn rulesets_list(
    State(s): State<S>,
    h: HeaderMap,
    Path((o, r)): Path<(String, String)>,
) -> Response {
    match with_repo(&s, &h, &o, &r, true, |f, _, k| f.repos[&k].ruleset.clone()) {
        Ok(Some(rs)) => axum::Json(json!([{"id": rs["id"], "name": rs["name"], "source_type": "Repository", "source": format!("{o}/{r}")}])).into_response(),
        Ok(None) => axum::Json(json!([])).into_response(),
        Err(e) => e,
    }
}

async fn rulesets_create(
    State(s): State<S>,
    h: HeaderMap,
    Path((o, r)): Path<(String, String)>,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    store_ruleset(&s, &h, &o, &r, body, None)
}

async fn rulesets_update(
    State(s): State<S>,
    h: HeaderMap,
    Path((o, r, id)): Path<(String, String, u64)>,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    store_ruleset(&s, &h, &o, &r, body, Some(id))
}

fn store_ruleset(
    s: &S,
    h: &HeaderMap,
    o: &str,
    r: &str,
    mut body: Value,
    id: Option<u64>,
) -> Response {
    let res = with_repo(s, h, o, r, true, |f, _, k| {
        if f.rulesets_forbidden {
            return Err(());
        }
        assert!(body["bypass_actors"].as_array().unwrap().is_empty());
        let id = id.unwrap_or(500);
        body["id"] = json!(id);
        body["source_type"] = json!("Repository");
        f.repos.get_mut(&k).unwrap().ruleset = Some(body.clone());
        Ok(body)
    });
    match res {
        Ok(Ok(b)) => (if id.is_some() { StatusCode::OK } else { StatusCode::CREATED }, axum::Json(b)).into_response(),
        Ok(Err(())) => (
            StatusCode::FORBIDDEN,
            axum::Json(json!({"message": "Upgrade to GitHub Pro or make this repository public to enable this feature."})),
        )
            .into_response(),
        Err(e) => e,
    }
}

async fn collab_put(
    State(s): State<S>,
    h: HeaderMap,
    Path((o, r, login)): Path<(String, String, String)>,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    assert_eq!(body["permission"], json!("push"));
    let res = with_repo(&s, &h, &o, &r, true, |f, _, k| {
        let Some(id) = id_of(f, &login) else {
            return not_found();
        };
        f.next_id += 1;
        let inv_id = f.next_id;
        let repo = f.repos.get_mut(&k).unwrap();
        if repo.collaborators.contains(&id) {
            return StatusCode::NO_CONTENT.into_response();
        }
        repo.invitations.retain(|i| i.invitee != id);
        repo.invitations.push(Invitation {
            id: inv_id,
            invitee: id,
            expired: false,
        });
        let j = json!({"id": inv_id, "repository": {"name": repo.name, "owner": {"login": o}},
                       "invitee": user_json(f, id), "permissions": "write", "expired": false});
        (StatusCode::CREATED, axum::Json(j)).into_response()
    });
    res.unwrap_or_else(|e| e)
}

async fn collab_delete(
    State(s): State<S>,
    h: HeaderMap,
    Path((o, r, login)): Path<(String, String, String)>,
) -> Response {
    let res = with_repo(&s, &h, &o, &r, true, |f, _, k| {
        if let Some(id) = id_of(f, &login) {
            f.repos.get_mut(&k).unwrap().collaborators.remove(&id);
        }
        StatusCode::NO_CONTENT.into_response()
    });
    res.unwrap_or_else(|e| e)
}

async fn collab_list(
    State(s): State<S>,
    h: HeaderMap,
    Path((o, r)): Path<(String, String)>,
    RawQuery(q): RawQuery,
) -> Response {
    assert!(q.unwrap_or_default().contains("affiliation=direct"));
    let res = with_repo(&s, &h, &o, &r, false, |f, _, k| {
        let repo = &f.repos[&k];
        // Like GitHub: the owner is listed too.
        let mut ids = vec![repo.owner];
        ids.extend(repo.collaborators.iter().copied());
        ids.iter().map(|id| user_json(f, *id)).collect::<Vec<_>>()
    });
    match res {
        Ok(l) => axum::Json(l).into_response(),
        Err(e) => e,
    }
}

fn invitation_json(f: &Fake, repo: &FakeRepo, i: &Invitation) -> Value {
    json!({"id": i.id, "repository": {"name": repo.name, "owner": {"login": login_of(f, repo.owner)},
                                      "private": repo.private},
           "invitee": user_json(f, i.invitee), "inviter": user_json(f, repo.owner),
           "permissions": "write", "expired": i.expired})
}

async fn repo_invitations(
    State(s): State<S>,
    h: HeaderMap,
    Path((o, r)): Path<(String, String)>,
) -> Response {
    let res = with_repo(&s, &h, &o, &r, true, |f, _, k| {
        let repo = &f.repos[&k];
        repo.invitations
            .iter()
            .map(|i| invitation_json(f, repo, i))
            .collect::<Vec<_>>()
    });
    match res {
        Ok(l) => axum::Json(l).into_response(),
        Err(e) => e,
    }
}

async fn repo_invitation_delete(
    State(s): State<S>,
    h: HeaderMap,
    Path((o, r, id)): Path<(String, String, u64)>,
) -> Response {
    let res = with_repo(&s, &h, &o, &r, true, |f, _, k| {
        let repo = f.repos.get_mut(&k).unwrap();
        let before = repo.invitations.len();
        repo.invitations.retain(|i| i.id != id);
        if repo.invitations.len() < before {
            StatusCode::NO_CONTENT.into_response()
        } else {
            not_found()
        }
    });
    res.unwrap_or_else(|e| e)
}

async fn my_invitations(State(s): State<S>, h: HeaderMap) -> Response {
    let u = match caller(&s, &h) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let f = s.lock().unwrap();
    let list: Vec<Value> = f
        .repos
        .values()
        .flat_map(|r| {
            r.invitations
                .iter()
                .filter(|i| i.invitee == u)
                .map(|i| invitation_json(&f, r, i))
        })
        .collect();
    axum::Json(list).into_response()
}

async fn accept_invitation(State(s): State<S>, h: HeaderMap, Path(id): Path<u64>) -> Response {
    let u = match caller(&s, &h) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let mut f = s.lock().unwrap();
    for repo in f.repos.values_mut() {
        if let Some(pos) = repo
            .invitations
            .iter()
            .position(|i| i.id == id && i.invitee == u && !i.expired)
        {
            repo.invitations.remove(pos);
            repo.collaborators.insert(u);
            return StatusCode::NO_CONTENT.into_response();
        }
    }
    not_found()
}

/// Starts the fake. Users: 1001 `cs-leader` ("Lea Leader"), 1002 `cs-member` (no name),
/// 1003 `cs-other`. Tokens expire after `expires_in` (`None`: never, no refresh token).
pub fn start(expires_in: Option<i64>) -> Server {
    let state: S = Arc::new(Mutex::new(Fake {
        users: vec![
            (LEADER, "cs-leader".into(), "Lea Leader".into()),
            (MEMBER, "cs-member".into(), String::new()),
            (OTHER, "cs-other".into(), "Otto Other".into()),
        ],
        expires_in,
        device_user: LEADER,
        device_interval: 5,
        device_expires_in: 900,
        next_id: 100,
        ..Fake::default()
    }));
    let api = Router::new()
        .route("/meta", get(meta))
        .route("/user", get(me))
        .route("/users/{login}", get(user_by_login))
        .route("/user/repos", get(list_my_repos).post(create_repo))
        .route("/user/repository_invitations", get(my_invitations))
        .route(
            "/user/repository_invitations/{id}",
            patch(accept_invitation),
        )
        .route("/repos/{o}/{r}", get(get_repo))
        .route("/repos/{o}/{r}/contents/{*path}", get(contents))
        .route(
            "/repos/{o}/{r}/rulesets",
            get(rulesets_list).post(rulesets_create),
        )
        .route("/repos/{o}/{r}/rulesets/{id}", put(rulesets_update))
        .route("/repos/{o}/{r}/collaborators", get(collab_list))
        .route(
            "/repos/{o}/{r}/collaborators/{u}",
            put(collab_put).delete(collab_delete),
        )
        .route("/repos/{o}/{r}/invitations", get(repo_invitations))
        .route(
            "/repos/{o}/{r}/invitations/{id}",
            axum::routing::delete(repo_invitation_delete),
        );
    let app = Router::new()
        .route("/login/device/code", post(device_code))
        .route("/login/oauth/access_token", post(token))
        .nest("/api/v3", api)
        .with_state(state.clone());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let l = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(l, app).await.unwrap();
        });
    });
    let web = HostAddress::parse_dev_loopback_http(&format!("http://127.0.0.1:{port}")).unwrap();
    let api =
        HostAddress::parse_dev_loopback_http(&format!("http://127.0.0.1:{port}/api/v3")).unwrap();
    state.lock().unwrap().web = web.base_url();
    Server {
        state,
        endpoints: GitHubEndpoints::custom(web.clone(), api.clone()).unwrap(),
        web,
        api,
    }
}
