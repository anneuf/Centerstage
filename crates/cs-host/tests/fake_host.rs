//! cs-host against a fake Gitea (local axum server on 127.0.0.1, plain HTTP – development
//! builds only): sign-in, refresh, the 401 path, single-flight, API calls, redaction.
#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

use axum::Router;
use axum::extract::{Form, Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use base64::Engine as _;
use cs_host::{
    Account, CollaboratorAdded, CredentialKey, CredentialStore, GitHost, GiteaHost, HostAddress,
    HostError, MemoryStore, Permission, RepoRef, SignInOptions, TlsOptions, gitea,
};
use reqwest::Url;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CLIENT_ID: &str = "fake-client-id";

#[derive(Default)]
struct Fake {
    /// code → (challenge, redirect_uri)
    codes: HashMap<String, (String, String)>,
    access: HashSet<String>,
    refresh: HashSet<String>,
    serial: u32,
    refreshes: u32,
    expires_in: i64,
    refresh_delay_ms: u64,
    make_repos_public: bool,
    repos: HashMap<String, Value>,
    protections: HashMap<String, Value>,
    collaborators: HashMap<String, Vec<String>>,
    /// (repository name, path) → bytes on `main`.
    files: HashMap<(String, String), Vec<u8>>,
}

type S = Arc<Mutex<Fake>>;

fn access_token(n: u32) -> String {
    // JWT-shaped like Gitea's tokens.
    format!("eyJhbGciOiJSUzI1NiJ9.eyJuIjo{n:06}fQ.c2lnbmF0dXJlLWZha2UtdG9rZW4{n:06}")
}

fn issue(f: &mut Fake) -> Value {
    f.serial += 1;
    let a = access_token(f.serial);
    let r = format!("opaque-refresh-secret-{:06}", f.serial);
    f.access.insert(a.clone());
    f.refresh.insert(r.clone());
    json!({"access_token": a, "token_type": "bearer", "expires_in": f.expires_in, "refresh_token": r})
}

fn bearer(h: &HeaderMap) -> String {
    h.get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("")
        .to_owned()
}

/// 401 whose body echoes the token (a hostile/buggy host): must never reach an error text.
fn check_auth(s: &S, h: &HeaderMap) -> Option<Response> {
    let t = bearer(h);
    if s.lock().unwrap().access.contains(&t) {
        None
    } else {
        Some(
            (
                StatusCode::UNAUTHORIZED,
                axum::Json(json!({"message": format!("token {t} is invalid")})),
            )
                .into_response(),
        )
    }
}

fn user_json(id: u64, login: &str) -> Value {
    json!({"id": id, "login": login, "full_name": format!("Full {login}"), "avatar_url": ""})
}

async fn openid(State(_): State<S>, h: HeaderMap) -> Response {
    let host = h.get("host").unwrap().to_str().unwrap().to_owned();
    axum::Json(json!({
        "issuer": format!("http://{host}"),
        "authorization_endpoint": format!("http://{host}/login/oauth/authorize"),
        "token_endpoint": format!("http://{host}/login/oauth/access_token"),
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["plain", "S256"],
    }))
    .into_response()
}

async fn version() -> Response {
    // Like the dev server: API needs sign-in.
    (
        StatusCode::FORBIDDEN,
        axum::Json(json!({"message": "Only signed in user is allowed to call APIs."})),
    )
        .into_response()
}

async fn token(State(s): State<S>, Form(form): Form<HashMap<String, String>>) -> Response {
    let bad = |desc: String| {
        (
            StatusCode::BAD_REQUEST,
            axum::Json(json!({"error": "invalid_grant", "error_description": desc})),
        )
            .into_response()
    };
    if form.get("client_id").map(String::as_str) != Some(CLIENT_ID) {
        return bad("unknown client".into());
    }
    match form.get("grant_type").map(String::as_str) {
        Some("authorization_code") => {
            let mut f = s.lock().unwrap();
            let code = form.get("code").cloned().unwrap_or_default();
            let Some((challenge, redirect)) = f.codes.remove(&code) else {
                return bad(format!("code {code} is unknown"));
            };
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            let computed = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(Sha256::digest(verifier.as_bytes()));
            if computed != challenge {
                return bad(format!(
                    "failed PKCE code challenge for verifier {verifier}"
                ));
            }
            if form.get("redirect_uri") != Some(&redirect) {
                return bad("redirect_uri differs".into());
            }
            axum::Json(issue(&mut f)).into_response()
        }
        Some("refresh_token") => {
            let delay = s.lock().unwrap().refresh_delay_ms;
            tokio::time::sleep(Duration::from_millis(delay)).await;
            let mut f = s.lock().unwrap();
            let rt = form.get("refresh_token").cloned().unwrap_or_default();
            if !f.refresh.contains(&rt) {
                return bad(format!("refresh token {rt} is revoked"));
            }
            f.refreshes += 1;
            axum::Json(issue(&mut f)).into_response()
        }
        _ => bad("unsupported grant".into()),
    }
}

async fn me(State(s): State<S>, h: HeaderMap) -> Response {
    if let Some(r) = check_auth(&s, &h) {
        return r;
    }
    axum::Json(user_json(1001, "test-leader")).into_response()
}

async fn user_by_name(State(s): State<S>, h: HeaderMap, Path(login): Path<String>) -> Response {
    if let Some(r) = check_auth(&s, &h) {
        return r;
    }
    match login.as_str() {
        "test-member1" => axum::Json(user_json(1002, &login)).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn create_repo(
    State(s): State<S>,
    h: HeaderMap,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    if let Some(r) = check_auth(&s, &h) {
        return r;
    }
    let mut f = s.lock().unwrap();
    let name = body["name"].as_str().unwrap().to_owned();
    if f.repos.contains_key(&name) {
        return (
            StatusCode::CONFLICT,
            axum::Json(json!({"message": "repository already exists"})),
        )
            .into_response();
    }
    assert_eq!(body["private"], json!(true));
    assert_eq!(body["auto_init"], json!(false));
    assert_eq!(body["default_branch"], json!("main"));
    let private = !f.make_repos_public;
    let repo = json!({
        "id": 77, "name": name, "owner": {"login": "test-leader"}, "private": private,
        "empty": true, "default_branch": "main", "size": 0,
        "clone_url": format!("https://fake.invalid/test-leader/{name}.git"),
    });
    f.repos.insert(name, repo.clone());
    (StatusCode::CREATED, axum::Json(repo)).into_response()
}

/// `GET /api/v1/user/repos?page=&limit=`: the stored repositories sorted by name.
async fn list_repos(State(s): State<S>, h: HeaderMap, RawQuery(q): RawQuery) -> Response {
    if let Some(e) = check_auth(&s, &h) {
        return e;
    }
    let mut page = 1usize;
    let mut limit = 30usize;
    for pair in q.unwrap_or_default().split('&') {
        match pair.split_once('=') {
            Some(("page", v)) => page = v.parse().unwrap(),
            Some(("limit", v)) => limit = v.parse().unwrap(),
            _ => {}
        }
    }
    let f = s.lock().unwrap();
    let mut names: Vec<&String> = f.repos.keys().collect();
    names.sort();
    let list: Vec<Value> = names
        .into_iter()
        .skip((page - 1) * limit)
        .take(limit)
        .map(|n| f.repos[n].clone())
        .collect();
    axum::Json(list).into_response()
}

async fn get_repo(
    State(s): State<S>,
    h: HeaderMap,
    Path((_o, r)): Path<(String, String)>,
) -> Response {
    if let Some(e) = check_auth(&s, &h) {
        return e;
    }
    match s.lock().unwrap().repos.get(&r) {
        Some(v) => axum::Json(v.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `GET /api/v1/repos/{o}/{r}/raw/{path}?ref=main`: the stored file bytes.
async fn raw_file(
    State(s): State<S>,
    h: HeaderMap,
    Path((_o, r, path)): Path<(String, String, String)>,
    RawQuery(q): RawQuery,
) -> Response {
    if let Some(e) = check_auth(&s, &h) {
        return e;
    }
    if q.as_deref() != Some("ref=main") {
        return StatusCode::NOT_FOUND.into_response();
    }
    match s.lock().unwrap().files.get(&(r, path)) {
        Some(b) => b.clone().into_response(),
        None => (
            StatusCode::NOT_FOUND,
            axum::Json(json!({"message": "not found"})),
        )
            .into_response(),
    }
}

async fn protection_get(
    State(s): State<S>,
    h: HeaderMap,
    Path((_o, r, b)): Path<(String, String, String)>,
) -> Response {
    if let Some(e) = check_auth(&s, &h) {
        return e;
    }
    match s.lock().unwrap().protections.get(&format!("{r}/{b}")) {
        Some(v) => axum::Json(v.clone()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn protection_patch(
    State(s): State<S>,
    h: HeaderMap,
    Path((_o, r, b)): Path<(String, String, String)>,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    if let Some(e) = check_auth(&s, &h) {
        return e;
    }
    let mut f = s.lock().unwrap();
    let rule = f.protections.get_mut(&format!("{r}/{b}")).unwrap();
    for k in ["enable_push", "enable_force_push"] {
        rule[k] = body[k].clone();
    }
    axum::Json(rule.clone()).into_response()
}

async fn protection_post(
    State(s): State<S>,
    h: HeaderMap,
    Path((_o, r)): Path<(String, String)>,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    if let Some(e) = check_auth(&s, &h) {
        return e;
    }
    let b = body["rule_name"].as_str().unwrap().to_owned();
    let rule = json!({"rule_name": b, "enable_push": body["enable_push"], "enable_force_push": body["enable_force_push"]});
    s.lock()
        .unwrap()
        .protections
        .insert(format!("{r}/{b}"), rule.clone());
    (StatusCode::CREATED, axum::Json(rule)).into_response()
}

async fn collab_put(
    State(s): State<S>,
    h: HeaderMap,
    Path((_o, r, u)): Path<(String, String, String)>,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    if let Some(e) = check_auth(&s, &h) {
        return e;
    }
    assert_eq!(body["permission"], json!("write"));
    s.lock()
        .unwrap()
        .collaborators
        .entry(r)
        .or_default()
        .push(u);
    StatusCode::NO_CONTENT.into_response()
}

async fn collab_delete(
    State(s): State<S>,
    h: HeaderMap,
    Path((_o, r, u)): Path<(String, String, String)>,
) -> Response {
    if let Some(e) = check_auth(&s, &h) {
        return e;
    }
    let mut f = s.lock().unwrap();
    let list = f.collaborators.entry(r).or_default();
    if list.contains(&u) {
        list.retain(|x| x != &u);
        StatusCode::NO_CONTENT.into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

async fn collab_list(
    State(s): State<S>,
    h: HeaderMap,
    Path((_o, r)): Path<(String, String)>,
) -> Response {
    if let Some(e) = check_auth(&s, &h) {
        return e;
    }
    let f = s.lock().unwrap();
    let list: Vec<Value> = f
        .collaborators
        .get(&r)
        .map(|l| l.iter().map(|u| user_json(1002, u)).collect())
        .unwrap_or_default();
    axum::Json(list).into_response()
}

struct Server {
    state: S,
    address: HostAddress,
}

fn start(expires_in: i64) -> Server {
    let state: S = Arc::new(Mutex::new(Fake {
        expires_in,
        ..Fake::default()
    }));
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(openid))
        .route("/api/v1/version", get(version))
        .route("/login/oauth/access_token", post(token))
        .route("/api/v1/user", get(me))
        .route("/api/v1/users/{login}", get(user_by_name))
        .route("/api/v1/user/repos", get(list_repos).post(create_repo))
        .route("/api/v1/repos/{o}/{r}", get(get_repo))
        .route("/api/v1/repos/{o}/{r}/raw/{*path}", get(raw_file))
        .route(
            "/api/v1/repos/{o}/{r}/branch_protections",
            post(protection_post),
        )
        .route(
            "/api/v1/repos/{o}/{r}/branch_protections/{b}",
            get(protection_get).patch(protection_patch),
        )
        .route("/api/v1/repos/{o}/{r}/collaborators", get(collab_list))
        .route(
            "/api/v1/repos/{o}/{r}/collaborators/{u}",
            put(collab_put).delete(collab_delete),
        )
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
    Server {
        state,
        address: HostAddress::parse_dev_loopback_http(&format!("http://127.0.0.1:{port}")).unwrap(),
    }
}

/// The browser: the host "shows consent", the user agrees, the host redirects to the
/// loopback listener with a code bound to the challenge.
fn browser_approves(server: &Server, authorize_url: &str) {
    let u = Url::parse(authorize_url).unwrap();
    let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
    assert_eq!(q["client_id"], CLIENT_ID);
    assert_eq!(q["response_type"], "code");
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["scope"], "write:repository write:user");
    assert!(!q.contains_key("code_verifier"));
    let code = format!("fake-code-{}", q["state"].len());
    server.state.lock().unwrap().codes.insert(
        code.clone(),
        (q["code_challenge"].clone(), q["redirect_uri"].clone()),
    );
    let mut cb = Url::parse(&q["redirect_uri"]).unwrap();
    cb.query_pairs_mut()
        .append_pair("code", &code)
        .append_pair("state", &q["state"]);
    let mut s = std::net::TcpStream::connect(("127.0.0.1", cb.port().unwrap())).unwrap();
    write!(
        s,
        "GET {}?{} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        cb.path(),
        cb.query().unwrap()
    )
    .unwrap();
    let mut page = String::new();
    s.read_to_string(&mut page).unwrap();
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
}

fn sign_in(server: &Server, store: Arc<dyn CredentialStore>) -> (GiteaHost, Account) {
    let host = GiteaHost::new(&server.address, &TlsOptions::system(), CLIENT_ID).unwrap();
    let pending = host.start_sign_in(SignInOptions::default()).unwrap();
    let url = pending.authorize_url().to_owned();
    let cancel = AtomicBool::new(false);
    let code = std::thread::scope(|sc| {
        let w = sc.spawn(|| pending.wait(&cancel));
        browser_approves(server, &url);
        w.join().unwrap()
    })
    .unwrap();
    let (account, user) = host.finish_sign_in(&code, store).unwrap();
    assert_eq!(user.login, "test-leader");
    assert_eq!(user.id, 1001);
    (host, account)
}

#[test]
fn probe_finds_gitea_and_its_endpoints() {
    let server = start(3600);
    let p = gitea::probe(&server.address, &TlsOptions::system()).unwrap();
    assert!(p.pkce_s256);
    assert_eq!(p.version, None, "API needs sign-in like the dev server");
    assert_eq!(
        p.token_endpoint,
        server.address.url("/login/oauth/access_token")
    );
}

#[test]
fn sign_in_stores_the_credential_and_calls_the_api() {
    let server = start(3600);
    let store = Arc::new(MemoryStore::new());
    let (host, account) = sign_in(&server, store.clone());
    let key = CredentialKey::new(&server.address, 1001);
    assert_eq!(account.key(), &key);
    assert!(key.entry_name().starts_with("git:127.0.0.1:"));
    let cred = store.load(&key).unwrap().unwrap();
    assert_eq!(cred.login, "test-leader");
    assert!(cred.refresh_token.is_some());
    let me = account.call(|t| host.current_user(t)).unwrap();
    assert_eq!(me.id, 1001);
    assert_eq!(server.state.lock().unwrap().refreshes, 0);

    account.sign_out().unwrap();
    assert!(store.load(&key).unwrap().is_none());
    assert_eq!(
        account.call(|t| host.current_user(t)).unwrap_err(),
        HostError::SignInRequired
    );
}

#[test]
fn expiring_token_is_refreshed_and_stored_before_use() {
    let server = start(60); // within the 5 minute margin
    let store = Arc::new(MemoryStore::new());
    let (host, account) = sign_in(&server, store.clone());
    let before = account.credential().unwrap();
    let t = account.access_token().unwrap();
    assert_ne!(t, before.access_token);
    assert_eq!(server.state.lock().unwrap().refreshes, 1);
    let after = account.credential().unwrap();
    assert_eq!(after.access_token, t, "new pair written to the store");
    assert_ne!(after.refresh_token, before.refresh_token);
    host.current_user(&t).unwrap();
}

#[test]
fn unauthorized_refreshes_once_then_succeeds() {
    let server = start(3600);
    let (host, account) = sign_in(&server, Arc::new(MemoryStore::new()));
    // The host drops the access token (e.g. expired early); the refresh token still works.
    server.state.lock().unwrap().access.clear();
    let me = account.call(|t| host.current_user(t)).unwrap();
    assert_eq!(me.login, "test-leader");
    assert_eq!(server.state.lock().unwrap().refreshes, 1);
}

#[test]
fn revoked_grant_means_sign_in_again_and_keeps_the_entry() {
    let server = start(3600);
    let store = Arc::new(MemoryStore::new());
    let (host, account) = sign_in(&server, store.clone());
    {
        let mut f = server.state.lock().unwrap();
        f.access.clear();
        f.refresh.clear();
    }
    let err = account.call(|t| host.current_user(t)).unwrap_err();
    assert_eq!(err, HostError::SignInRequired);
    assert!(
        store.load(account.key()).unwrap().is_some(),
        "nothing deleted"
    );
}

#[test]
fn concurrent_callers_share_one_refresh() {
    let server = start(60);
    let (host, account) = sign_in(&server, Arc::new(MemoryStore::new()));
    server.state.lock().unwrap().refresh_delay_ms = 300;
    let tokens: Vec<_> = std::thread::scope(|sc| {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let a = account.clone();
                sc.spawn(move || a.access_token().unwrap())
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(server.state.lock().unwrap().refreshes, 1);
    assert!(tokens.windows(2).all(|w| w[0] == w[1]));
    host.current_user(&tokens[0]).unwrap();
}

#[test]
fn repository_collaborators_and_protection() {
    let server = start(3600);
    let (host, account) = sign_in(&server, Arc::new(MemoryStore::new()));
    let repo = account
        .call(|t| host.create_private_repo(t, "cs-band-test", "Centerstage band library"))
        .unwrap();
    assert!(repo.private);
    assert_eq!(repo.default_branch, "main");
    let r = repo.repo.clone();
    assert_eq!(r.full_name(), "test-leader/cs-band-test");
    assert!(matches!(
        account.call(|t| host.create_private_repo(t, "cs-band-test", "")),
        Err(HostError::AlreadyExists(_))
    ));

    account
        .call(|t| host.protect_branch(t, &r, "main"))
        .unwrap();
    // Idempotent (second run takes the PATCH path).
    account
        .call(|t| host.protect_branch(t, &r, "main"))
        .unwrap();
    let rule = server.state.lock().unwrap().protections["cs-band-test/main"].clone();
    assert_eq!(rule["enable_force_push"], json!(false));

    assert!(
        account
            .call(|t| host.find_user(t, "test-member1"))
            .unwrap()
            .is_some()
    );
    assert!(
        account
            .call(|t| host.find_user(t, "nobody-here"))
            .unwrap()
            .is_none()
    );
    let added = account
        .call(|t| host.add_collaborator(t, &r, "test-member1", Permission::Write))
        .unwrap();
    assert_eq!(added, CollaboratorAdded::Added);
    let list = account.call(|t| host.list_collaborators(t, &r)).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].login, "test-member1");
    account
        .call(|t| host.remove_collaborator(t, &r, "test-member1"))
        .unwrap();
    // Removing again is fine while the repository is reachable.
    account
        .call(|t| host.remove_collaborator(t, &r, "test-member1"))
        .unwrap();
    let gone = RepoRef::new("test-leader", "no-such-repo").unwrap();
    assert_eq!(
        account
            .call(|t| host.remove_collaborator(t, &gone, "test-member1"))
            .unwrap_err(),
        HostError::NotFound
    );
}

#[test]
fn repositories_are_listed_by_page_with_their_default_branch() {
    let server = start(3600);
    let (host, account) = sign_in(&server, Arc::new(MemoryStore::new()));
    let empty = account.call(|t| host.list_repos(t, 1)).unwrap();
    assert!(empty.repos.is_empty());
    assert_eq!(empty.next_page, None);
    {
        let mut f = server.state.lock().unwrap();
        for i in 0..52u64 {
            let name = format!("centerstage-band-{i:02}");
            let branch = if i == 3 { "trunk" } else { "main" };
            f.repos.insert(
                name.clone(),
                json!({
                    "id": 1000 + i, "name": name, "owner": {"login": "test-leader"},
                    "private": true, "empty": false, "default_branch": branch, "size": 1,
                    "clone_url": format!("https://fake.invalid/test-leader/{name}.git"),
                }),
            );
        }
        // A name outside the app's rules is skipped, not an error for the whole page.
        f.repos.insert(
            "zz-bad".into(),
            json!({"id": 9, "name": "bad name", "owner": {"login": "test-leader"},
                   "private": true, "default_branch": "main"}),
        );
    }
    let first = account.call(|t| host.list_repos(t, 0)).unwrap();
    assert_eq!(first.repos.len(), cs_host::REPO_PAGE_LIMIT as usize);
    assert_eq!(first.next_page, Some(2));
    assert_eq!(
        first.repos[0].repo.full_name(),
        "test-leader/centerstage-band-00"
    );
    let second = account.call(|t| host.list_repos(t, 2)).unwrap();
    assert_eq!(second.next_page, None);
    let names: Vec<String> = second
        .repos
        .iter()
        .map(|r| r.repo.name().to_owned())
        .collect();
    assert_eq!(names, ["centerstage-band-50", "centerstage-band-51"]);

    let r = RepoRef::new("test-leader", "centerstage-band-03").unwrap();
    assert_eq!(
        account.call(|t| host.default_branch(t, &r)).unwrap(),
        "trunk"
    );
    let gone = RepoRef::new("test-leader", "no-such-repo").unwrap();
    assert_eq!(
        account.call(|t| host.default_branch(t, &gone)).unwrap_err(),
        HostError::NotFound
    );
    server
        .state
        .lock()
        .unwrap()
        .repos
        .get_mut("centerstage-band-04")
        .unwrap()["default_branch"] = json!("");
    let blank = RepoRef::new("test-leader", "centerstage-band-04").unwrap();
    assert!(matches!(
        account
            .call(|t| host.default_branch(t, &blank))
            .unwrap_err(),
        HostError::UnexpectedResponse(_)
    ));
}

#[test]
fn small_files_are_read_from_the_branch() {
    let server = start(3600);
    let (host, account) = sign_in(&server, Arc::new(MemoryStore::new()));
    server.state.lock().unwrap().files.insert(
        ("centerstage-band".into(), "manifest.json".into()),
        br#"{"format":"cs-repo"}"#.to_vec(),
    );
    let r = RepoRef::new("test-leader", "centerstage-band").unwrap();
    assert_eq!(
        account
            .call(|t| host.read_file(t, &r, "main", "manifest.json", 1024))
            .unwrap()
            .as_deref(),
        Some(&br#"{"format":"cs-repo"}"#[..])
    );
    // Missing file or branch: `None`.
    assert_eq!(
        account
            .call(|t| host.read_file(t, &r, "main", "band.json", 1024))
            .unwrap(),
        None
    );
    assert_eq!(
        account
            .call(|t| host.read_file(t, &r, "other", "manifest.json", 1024))
            .unwrap(),
        None
    );
    // Too large, or a path outside the rules (checked before any request).
    assert!(matches!(
        account
            .call(|t| host.read_file(t, &r, "main", "manifest.json", 4))
            .unwrap_err(),
        HostError::UnexpectedResponse(_)
    ));
    for bad in ["../x", "a//b", "", "a b", "x?ref=y"] {
        assert!(matches!(
            account
                .call(|t| host.read_file(t, &r, "main", bad, 1024))
                .unwrap_err(),
            HostError::InvalidInput(_)
        ));
    }
}

#[test]
fn a_public_repository_is_refused() {
    let server = start(3600);
    let (host, account) = sign_in(&server, Arc::new(MemoryStore::new()));
    server.state.lock().unwrap().make_repos_public = true;
    assert_eq!(
        account
            .call(|t| host.create_private_repo(t, "cs-band-public", ""))
            .unwrap_err(),
        HostError::NotPrivate {
            full_name: "test-leader/cs-band-public".into()
        }
    );
}

#[test]
fn no_secret_reaches_an_error_or_debug_output() {
    let server = start(3600);
    let store = Arc::new(MemoryStore::new());
    let host = GiteaHost::new(&server.address, &TlsOptions::system(), CLIENT_ID).unwrap();

    // A sign-in whose code exchange fails with the verifier echoed back.
    let pending = host.start_sign_in(SignInOptions::default()).unwrap();
    let url = pending.authorize_url().to_owned();
    let state: String = Url::parse(&url)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "state")
        .unwrap()
        .1
        .into_owned();
    let pending_dbg = format!("{pending:?}");
    let cancel = AtomicBool::new(false);
    let mut code = std::thread::scope(|sc| {
        let w = sc.spawn(|| pending.wait(&cancel));
        browser_approves(&server, &url);
        w.join().unwrap()
    })
    .unwrap();
    let verifier = code.verifier.expose().to_owned();
    let code_value = code.code.expose().to_owned();
    code.verifier = cs_host::Secret::new(format!("{verifier}-wrong"));
    let wrong_verifier = code.verifier.expose().to_owned();
    let exchange_err = host.finish_sign_in(&code, store.clone()).unwrap_err();
    assert!(
        matches!(exchange_err, HostError::OAuth { .. }),
        "{exchange_err:?}"
    );

    // A real sign-in, then a 401 that echoes the token, then a refused refresh that echoes
    // the refresh token.
    let (_, account) = sign_in(&server, store.clone());
    let cred = account.credential().unwrap();
    let access = cred.access_token.expose().to_owned();
    let refresh = cred.refresh_token.as_ref().unwrap().expose().to_owned();
    let unauthorized = host.current_user(&cred.access_token).map(|_| ());
    server.state.lock().unwrap().access.clear();
    let raw_401 = host.current_user(&cred.access_token).unwrap_err();
    let refused = {
        use cs_host::TokenRefresher;
        server.state.lock().unwrap().refresh.clear();
        host.refresh(cred.refresh_token.as_ref().unwrap())
            .unwrap_err()
    };
    let call_err = account.call(|t| host.current_user(t)).unwrap_err();

    let outputs = [
        format!("{exchange_err} {exchange_err:?}"),
        format!("{raw_401} {raw_401:?}"),
        format!("{refused} {refused:?}"),
        format!("{call_err} {call_err:?}"),
        format!("{unauthorized:?}"),
        format!("{account:?} {cred:?} {code:?} {host:?}"),
        pending_dbg,
    ];
    for out in &outputs {
        for secret in [
            &access,
            &refresh,
            &verifier,
            &wrong_verifier,
            &code_value,
            &state,
        ] {
            assert!(!out.contains(secret.as_str()), "secret leaked in: {out}");
        }
        assert!(!out.contains("eyJhbGci"), "JWT leaked in: {out}");
    }
}

#[test]
fn http_is_refused_for_typed_addresses() {
    assert!(HostAddress::parse("http://127.0.0.1:3000").is_err());
}

#[test]
fn sign_in_can_be_cancelled_from_another_thread() {
    let server = start(3600);
    let host = GiteaHost::new(&server.address, &TlsOptions::system(), CLIENT_ID).unwrap();
    let pending = host.start_sign_in(SignInOptions::default()).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let w = std::thread::spawn(move || pending.wait(&c2));
    std::thread::sleep(Duration::from_millis(100));
    cancel.store(true, Ordering::SeqCst);
    assert_eq!(w.join().unwrap().unwrap_err(), HostError::Cancelled);
}
