//! M4.10: opt-in checks against a Gitea server, by default the public beta server
//! https://git.neuf.wtf (or any Gitea 1.25 or newer with a public OAuth client).
//! ADR-0019 V5 (OIDC/PKCE/no device flow, interactive sign-in) and V11 (40 MiB push through
//! the reverse proxy), plus one happy-path run (the leader shares, the member joins).
//!
//! Every test returns at once unless `CS_TEST_GITEA=1` (alias `CS_BETA_GITEA=1`) and
//! `CS_TEST_GITEA_CREDS` (alias `CS_BETA_GITEA_CREDS`; no default path) are set;
//! `beta_v5_oauth_interactive` also needs `CS_TEST_GITEA_OAUTH=1` (alias `CS_BETA_GITEA_OAUTH=1`;
//! the owner must approve in a browser). The server is `https://git.neuf.wtf` (override:
//! `CS_TEST_GITEA_URL`, alias `CS_BETA_GITEA_URL`), publicly trusted TLS, no pin. The accounts
//! are `CS_TEST_GITEA_LEADER` and `CS_TEST_GITEA_MEMBER` (defaults `test1`, `test2`).
//! The credentials file has lines `<leader> <password>`, `<member> <password>` and
//! `oauth_client_id <id>`. Passwords, tokens, codes and refresh tokens are never printed.
//! Repositories are named `centerstage-cs-m410-*`; they and the personal access tokens made for
//! the run (`cs-m410-*`) are deleted at the start and the end (also on failure: drop guard).
//! Output: lines `V<n>/<step>: PASS|FAIL|INFO <detail>`, `DELETED <name>` or
//! `CLEANUP NEEDED <name>`.
//!
//! Run (from the repository root; `--nocapture` is needed to see the lines and the URL):
//!
//! ```text
//! # read-only, no owner action
//! CS_TEST_GITEA=1 CS_TEST_GITEA_CREDS=creds.txt cargo test -p cs-resilience --test beta_gitea beta_v5_readonly -- --nocapture
//! # V11: one 40 MiB push (creates and deletes a private repo of the leader)
//! CS_TEST_GITEA=1 CS_TEST_GITEA_CREDS=creds.txt cargo test -p cs-resilience --test beta_gitea beta_v11_push_40mib -- --nocapture
//! # happy path (the leader shares, the member joins)
//! CS_TEST_GITEA=1 CS_TEST_GITEA_CREDS=creds.txt cargo test -p cs-resilience --test beta_gitea beta_happy_path -- --nocapture
//! # interactive sign-in: open the printed URL signed in as the leader and approve
//! CS_TEST_GITEA=1 CS_TEST_GITEA_OAUTH=1 CS_TEST_GITEA_CREDS=creds.txt cargo test -p cs-resilience --test beta_gitea beta_v5_oauth_interactive -- --nocapture
//! ```
#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
#![allow(clippy::too_many_lines)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use cs_app::bands::NewBand;
use cs_app::edit::SongInput;
use cs_app::invite::Invite;
use cs_app::library::{Library, parse_band_id};
use cs_app::sharing::{HostSession, InviteRequest, JoinOptions, ShareOptions, git_transport};
use cs_host::{
    CredentialStore, GiteaHost, HostAddress, MemoryStore, Secret, SignInOptions, TlsOptions,
};
use cs_sync::{LocalLibrary, RemotePolicy, SyncOptions};
use reqwest::blocking::Client;

const DEFAULT_URL: &str = "https://git.neuf.wtf";

/// First set, non-empty variable of `names`.
fn env_any(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty()))
}

fn user1() -> &'static str {
    static C: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    C.get_or_init(|| env_any(&["CS_TEST_GITEA_LEADER"]).unwrap_or_else(|| "test1".into()))
}

fn user2() -> &'static str {
    static C: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    C.get_or_init(|| env_any(&["CS_TEST_GITEA_MEMBER"]).unwrap_or_else(|| "test2".into()))
}
const REPO_PREFIX: &str = "centerstage-cs-m410-";
const TOKEN_PREFIX: &str = "cs-m410-";

static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn now() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap()
}

fn flush_say(line: &str) {
    eprintln!("{line}");
    let _ = std::io::stderr().flush();
}

// ------------------------------------------------------------------------------ reporting

struct Report {
    name: &'static str,
    pass: u32,
    fail: u32,
}

impl Report {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            pass: 0,
            fail: 0,
        }
    }

    fn step(&mut self, v: &str, step: &str, ok: bool, detail: &str) {
        if ok {
            self.pass += 1;
        } else {
            self.fail += 1;
        }
        flush_say(&format!(
            "{v}/{step}: {} {detail}",
            if ok { "PASS" } else { "FAIL" }
        ));
    }

    fn info(&self, v: &str, step: &str, detail: &str) {
        flush_say(&format!("{v}/{step}: INFO {detail}"));
    }

    fn finish(&self) {
        flush_say(&format!(
            "SUMMARY {}: {} passed, {} failed",
            self.name, self.pass, self.fail
        ));
        assert_eq!(self.fail, 0, "{} step(s) failed", self.fail);
    }
}

// ------------------------------------------------------------------------------ setup

struct Creds {
    passwords: HashMap<String, String>,
    client_id: String,
}

fn load_creds() -> Creds {
    let path = env_any(&["CS_TEST_GITEA_CREDS", "CS_BETA_GITEA_CREDS"]).expect("credentials path");
    let text = std::fs::read_to_string(&path).expect("Gitea credentials file readable");
    let mut passwords = HashMap::new();
    let mut client_id = None;
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() != 2 {
            continue;
        }
        if f[0] == "oauth_client_id" {
            client_id = Some(f[1].to_owned());
        } else {
            passwords.insert(f[0].to_owned(), f[1].to_owned());
        }
    }
    assert!(
        passwords.contains_key(user1()) && passwords.contains_key(user2()),
        "a password line for the leader and for the member"
    );
    Creds {
        passwords,
        client_id: client_id.expect("oauth_client_id line"),
    }
}

fn enabled(also: Option<&str>) -> bool {
    if env_any(&["CS_TEST_GITEA", "CS_BETA_GITEA"]).as_deref() != Some("1") {
        eprintln!("skipped: set CS_TEST_GITEA=1 to run against a Gitea server");
        return false;
    }
    if env_any(&["CS_TEST_GITEA_CREDS", "CS_BETA_GITEA_CREDS"]).is_none() {
        eprintln!("skipped: set CS_TEST_GITEA_CREDS to a credentials file");
        return false;
    }
    if let Some(extra) = also
        && env_any(&[extra, &extra.replace("CS_BETA", "CS_TEST")]).as_deref() != Some("1")
    {
        eprintln!("skipped: also set CS_TEST_GITEA_OAUTH=1");
        return false;
    }
    true
}

fn base_url() -> String {
    let input =
        env_any(&["CS_TEST_GITEA_URL", "CS_BETA_GITEA_URL"]).unwrap_or_else(|| DEFAULT_URL.into());
    HostAddress::parse(&input).unwrap().base_url()
}

/// HTTP client with the OS trust store (no pin), no redirects, no proxy.
fn client() -> Client {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verifier = rustls_platform_verifier::Verifier::new(provider.clone()).unwrap();
    let mut cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Client::builder()
        .tls_backend_preconfigured(cfg)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(600))
        .build()
        .unwrap()
}

/// Deletes the run's repositories and tokens at the start and the end (also when dropped).
struct Guard {
    base: String,
    passwords: HashMap<String, String>,
    tokens: RefCell<Vec<(String, u64, String)>>,
    done: Cell<bool>,
}

impl Guard {
    fn new(base: &str, creds: &Creds) -> Self {
        let g = Self {
            base: base.to_owned(),
            passwords: creds.passwords.clone(),
            tokens: RefCell::new(Vec::new()),
            done: Cell::new(false),
        };
        g.sweep("start");
        g
    }

    fn password(&self, user: &str) -> &str {
        self.passwords.get(user).unwrap()
    }

    /// A personal access token for `user` (basic auth); deleted by [`Guard::sweep`].
    fn create_token(&self, user: &str) -> Secret {
        let mut rnd = [0u8; 4];
        getrandom::fill(&mut rnd).unwrap();
        let tag: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
        let name = format!("{TOKEN_PREFIX}{tag}");
        let r = client()
            .post(format!("{}/api/v1/users/{user}/tokens", self.base))
            .basic_auth(user, Some(self.password(user)))
            .json(&serde_json::json!({"name": name, "scopes": ["write:repository", "write:user"]}))
            .send()
            .expect("token request");
        assert_eq!(r.status().as_u16(), 201, "create a token for {user}");
        let v: serde_json::Value = r.json().expect("token json");
        let id = v["id"].as_u64().expect("token id");
        self.tokens.borrow_mut().push((user.to_owned(), id, name));
        Secret::new(v["sha1"].as_str().expect("token").to_owned())
    }

    /// Deletes `centerstage-cs-m410-*` repositories and `cs-m410-*` tokens of both users.
    fn sweep(&self, when: &str) {
        let c = client();
        for user in [user1(), user2()] {
            let pw = self.password(user);
            // Repositories.
            if let Ok(r) = c
                .get(format!("{}/api/v1/user/repos?limit=50", self.base))
                .basic_auth(user, Some(pw))
                .send()
                && r.status().as_u16() == 200
                && let Ok(repos) = r.json::<Vec<serde_json::Value>>()
            {
                for repo in repos {
                    let owner = repo["owner"]["login"].as_str().unwrap_or("");
                    let name = repo["name"].as_str().unwrap_or("");
                    if owner == user && name.starts_with(REPO_PREFIX) {
                        let ok = c
                            .delete(format!("{}/api/v1/repos/{owner}/{name}", self.base))
                            .basic_auth(user, Some(pw))
                            .send()
                            .is_ok_and(|d| d.status().as_u16() == 204);
                        if ok {
                            flush_say(&format!("DELETED {owner}/{name} ({when})"));
                        } else {
                            flush_say(&format!("CLEANUP NEEDED {owner}/{name}"));
                        }
                    }
                }
            } else {
                flush_say(&format!(
                    "CLEANUP NEEDED (cannot list repositories of {user})"
                ));
            }
            // Tokens named cs-m410-* (also leftovers of an earlier crashed run).
            if let Ok(r) = c
                .get(format!("{}/api/v1/users/{user}/tokens", self.base))
                .basic_auth(user, Some(pw))
                .send()
                && r.status().as_u16() == 200
                && let Ok(list) = r.json::<Vec<serde_json::Value>>()
            {
                for t in list {
                    let name = t["name"].as_str().unwrap_or("");
                    let Some(id) = t["id"].as_u64() else { continue };
                    if name.starts_with(TOKEN_PREFIX) {
                        let ok = c
                            .delete(format!("{}/api/v1/users/{user}/tokens/{id}", self.base))
                            .basic_auth(user, Some(pw))
                            .send()
                            .is_ok_and(|d| d.status().as_u16() == 204);
                        if ok {
                            flush_say(&format!("DELETED token {user}/{name} ({when})"));
                        } else {
                            flush_say(&format!("CLEANUP NEEDED token {user}/{name}"));
                        }
                    }
                }
            } else {
                flush_say(&format!("CLEANUP NEEDED (cannot list tokens of {user})"));
            }
        }
        self.tokens.borrow_mut().clear();
    }

    fn finish(&self) {
        if !self.done.replace(true) {
            self.sweep("end");
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.finish();
    }
}

fn create_private_repo(base: &str, pat: &Secret, name: &str) -> serde_json::Value {
    let r = client()
        .post(format!("{base}/api/v1/user/repos"))
        .header("Authorization", format!("token {}", pat.expose()))
        .json(&serde_json::json!({"name": name, "private": true, "default_branch": "main"}))
        .send()
        .expect("create repo");
    assert_eq!(r.status().as_u16(), 201, "create repository {name}");
    r.json().unwrap()
}

// ------------------------------------------------------------------------------ V5 read-only

#[test]
fn beta_v5_readonly() {
    if !enabled(None) {
        return;
    }
    let _s = serial();
    let base = base_url();
    let mut rep = Report::new("beta_v5_readonly");
    let c = client();

    let r = c.get(format!("{base}/api/v1/version")).send().unwrap();
    let status = r.status().as_u16();
    let version = r
        .json::<serde_json::Value>()
        .ok()
        .and_then(|v| v["version"].as_str().map(str::to_owned));
    rep.step(
        "V5",
        "version",
        status == 200 && version.is_some(),
        &format!("HTTP {status}, version {version:?}"),
    );

    let r = c
        .get(format!("{base}/.well-known/openid-configuration"))
        .send()
        .unwrap();
    let status = r.status().as_u16();
    let cfg: serde_json::Value = r.json().unwrap_or(serde_json::Value::Null);
    rep.step(
        "V5",
        "discovery",
        status == 200 && cfg.is_object(),
        &format!("HTTP {status}"),
    );
    let list = |key: &str| -> Vec<String> {
        cfg[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let methods = list("code_challenge_methods_supported");
    rep.step(
        "V5",
        "pkce_s256",
        methods.iter().any(|m| m == "S256"),
        &format!("code_challenge_methods_supported = {methods:?}"),
    );
    let grants = list("grant_types_supported");
    rep.info(
        "V5",
        "grants",
        &format!("grant_types_supported = {grants:?}"),
    );
    rep.step(
        "V5",
        "code_and_refresh_grants",
        grants.iter().any(|g| g == "authorization_code")
            && grants.iter().any(|g| g == "refresh_token"),
        "authorization_code and refresh_token offered",
    );
    let device_in_discovery = cfg.get("device_authorization_endpoint").is_some()
        || grants.iter().any(|g| g.contains("device_code"));
    rep.step(
        "V5",
        "no_device_flow",
        !device_in_discovery,
        &format!("device flow advertised: {device_in_discovery}"),
    );

    // The same checks through cs-host's probe (what the app does).
    let address = HostAddress::parse(&base).unwrap();
    match cs_host::gitea::probe(&address, &TlsOptions::system()) {
        Ok(p) => rep.step(
            "V5",
            "cs_host_probe",
            p.pkce_s256,
            &format!(
                "kind {:?}, version {:?}, pkce_s256 {}",
                p.kind, p.version, p.pkce_s256
            ),
        ),
        Err(e) => rep.step("V5", "cs_host_probe", false, &format!("{e}")),
    }
    rep.finish();
}

// ------------------------------------------------------------------------------ V5 interactive

/// Payload of a JWT-shaped token (`header.payload.signature`), best effort, claims only.
fn jwt_claims(token: &str) -> Option<serde_json::Value> {
    let part = token.split('.').nth(1)?;
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = Vec::new();
    for ch in part.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => continue,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push(u8::try_from((bits >> n) & 0xff).ok()?);
        }
    }
    serde_json::from_slice(&out).ok()
}

fn lifetime_of(token: &str) -> String {
    match jwt_claims(token).and_then(|c| c["exp"].as_i64()) {
        Some(exp) => {
            let secs = exp - now();
            format!(
                "about {secs} s ({:.1} days) from now (JWT exp)",
                secs as f64 / 86400.0
            )
        }
        None => "not readable from the token".into(),
    }
}

#[test]
fn beta_v5_oauth_interactive() {
    if !enabled(Some("CS_BETA_GITEA_OAUTH")) {
        return;
    }
    let _s = serial();
    let base = base_url();
    let creds = load_creds();
    let guard = Guard::new(&base, &creds);
    let mut rep = Report::new("beta_v5_oauth_interactive");
    let address = HostAddress::parse(&base).unwrap();
    let host = GiteaHost::new(&address, &TlsOptions::system(), &creds.client_id).unwrap();

    let pending = host.start_sign_in(SignInOptions::default()).unwrap();
    let redirect = pending.redirect_uri().to_owned();
    flush_say(&format!("OPEN THIS URL: {}", pending.authorize_url()));
    flush_say("Open it in a browser signed in as the leader account and approve (5 minutes).");
    let code = pending.wait(&AtomicBool::new(false));
    let code = match code {
        Ok(c) => c,
        Err(e) => {
            rep.step("V5", "authorize", false, &format!("{e}"));
            rep.finish();
            return;
        }
    };
    rep.step(
        "V5",
        "authorize",
        true,
        "authorization code received on the loopback",
    );

    // PKCE enforcement: redeem the code WITHOUT code_verifier first. A refusal leaves the code
    // usable (Gitea checks the verifier before it consumes the grant); a success means PKCE
    // is not enforced and these tokens are used further.
    let c = client();
    let started = now();
    let raw = c
        .post(format!("{base}/login/oauth/access_token"))
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code.code.expose()),
            ("redirect_uri", code.redirect_uri.as_str()),
            ("client_id", creds.client_id.as_str()),
        ])
        .send()
        .unwrap();
    let raw_status = raw.status().as_u16();
    let raw_json: serde_json::Value = raw.json().unwrap_or(serde_json::Value::Null);
    let (access, refresh, expires_in) = if raw_status == 200 {
        rep.step(
            "V5",
            "pkce_enforced",
            false,
            "NOT enforced: a token was issued without code_verifier",
        );
        (
            Secret::new(raw_json["access_token"].as_str().unwrap_or("").to_owned()),
            raw_json["refresh_token"]
                .as_str()
                .map(|s| Secret::new(s.to_owned())),
            raw_json["expires_in"].as_i64(),
        )
    } else {
        rep.step(
            "V5",
            "pkce_enforced",
            true,
            &format!(
                "token request without code_verifier refused: HTTP {raw_status}, error {:?}",
                raw_json["error"].as_str().unwrap_or("?")
            ),
        );
        match host.exchange_code(&code) {
            Ok(t) => {
                rep.step(
                    "V5",
                    "token_exchange",
                    true,
                    "code + verifier accepted, no client secret",
                );
                (
                    t.access_token,
                    t.refresh_token,
                    t.expires_at.map(|e| e - started),
                )
            }
            Err(e) => {
                rep.step("V5", "token_exchange", false, &format!("{e}"));
                rep.finish();
                return;
            }
        }
    };
    rep.info(
        "V5",
        "access_lifetime",
        &format!(
            "expires_in {:?} s; token claims: {}",
            expires_in,
            lifetime_of(access.expose())
        ),
    );
    let Some(refresh) = refresh else {
        rep.step("V5", "refresh_token_issued", false, "no refresh token");
        rep.finish();
        return;
    };
    rep.info(
        "V5",
        "refresh_lifetime",
        &format!("refresh token expiry: {}", lifetime_of(refresh.expose())),
    );

    // Refresh without a client secret.
    let mut current = access.clone();
    match host.refresher().refresh(&refresh) {
        Ok(t) => {
            rep.step(
                "V5",
                "refresh_without_secret",
                !t.access_token.expose().is_empty(),
                &format!(
                    "new access token, new refresh token issued: {}, expires_in {:?} s",
                    t.refresh_token.is_some(),
                    t.expires_at.map(|e| e - now())
                ),
            );
            current = t.access_token;
        }
        Err(e) => rep.step("V5", "refresh_without_secret", false, &format!("{e}")),
    }

    // The token as Git HTTPS password against a private repository of the leader.
    let who = c
        .get(format!("{base}/api/v1/user"))
        .header("Authorization", format!("Bearer {}", current.expose()))
        .send()
        .unwrap();
    let who_status = who.status().as_u16();
    let login = who
        .json::<serde_json::Value>()
        .ok()
        .and_then(|v| v["login"].as_str().map(str::to_owned))
        .unwrap_or_default();
    rep.step(
        "V5",
        "api_with_token",
        who_status == 200 && login == user1(),
        &format!(
            "HTTP {who_status}, signed in as {login:?} (expected {})",
            user1()
        ),
    );
    let pat = guard.create_token(user1());
    let repo_name = format!("{REPO_PREFIX}oauth");
    create_private_repo(&base, &pat, &repo_name);
    let refs_url = format!(
        "{base}/{}/{repo_name}.git/info/refs?service=git-upload-pack",
        user1()
    );
    let anon = c.get(&refs_url).send().unwrap().status().as_u16();
    let with = c
        .get(&refs_url)
        .basic_auth(&login, Some(current.expose()))
        .send()
        .unwrap()
        .status()
        .as_u16();
    rep.step(
        "V5",
        "token_as_git_password",
        with == 200 && anon != 200,
        &format!("info/refs upload-pack: with OAuth token HTTP {with}, anonymous HTTP {anon}"),
    );
    let _ = redirect;

    guard.finish();
    flush_say(&format!(
        "OWNER ACTION: Gitea has no API to revoke an OAuth grant. Revoke the app at {} (signed in as the leader account).",
        host.applications_page()
    ));
    rep.finish();
}

// ------------------------------------------------------------------------------ V11

#[test]
fn beta_v11_push_40mib() {
    if !enabled(None) {
        return;
    }
    use git2::{Cred, PushOptions, RemoteCallbacks, Repository, RepositoryInitOptions, Signature};
    let _s = serial();
    let base = base_url();
    let creds = load_creds();
    let guard = Guard::new(&base, &creds);
    let mut rep = Report::new("beta_v11_push_40mib");
    let pat = guard.create_token(user1());
    let repo_name = format!("{REPO_PREFIX}push40");
    let made = create_private_repo(&base, &pat, &repo_name);
    rep.step(
        "V11",
        "create_repo",
        made["private"].as_bool() == Some(true),
        &format!("{}/{repo_name} private", user1()),
    );

    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init_opts(
        dir.path(),
        RepositoryInitOptions::new().initial_head("main"),
    )
    .unwrap();
    {
        let mut f = std::fs::File::create(dir.path().join("blob.bin")).unwrap();
        let mut buf = vec![0u8; 1024 * 1024];
        for _ in 0..40 {
            getrandom::fill(&mut buf).unwrap(); // incompressible
            f.write_all(&buf).unwrap();
        }
    }
    let mut index = repo.index().unwrap();
    index.add_path(std::path::Path::new("blob.bin")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = Signature::now("cs-test", "cs-test@example.invalid").unwrap();
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "synthetic 40 MiB blob",
        &tree,
        &[],
    )
    .unwrap();

    let url = format!("{base}/{}/{repo_name}.git", user1());
    let mut remote = repo.remote("origin", &url).unwrap();
    let asked = Cell::new(0u32);
    let rejected: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let rejected_cb = rejected.clone();
    let mut cb = RemoteCallbacks::new();
    cb.credentials(|_, _, _| {
        asked.set(asked.get() + 1);
        if asked.get() > 2 {
            return Err(git2::Error::from_str("credentials refused"));
        }
        Cred::userpass_plaintext(user1(), pat.expose())
    });
    cb.push_update_reference(move |name, status| {
        if let Some(s) = status {
            *rejected_cb.borrow_mut() = Some(format!("{name}: {s}"));
        }
        Ok(())
    });
    let mut opts = PushOptions::new();
    opts.remote_callbacks(cb);
    let started = Instant::now();
    let result = remote.push(&["refs/heads/main:refs/heads/main"], Some(&mut opts));
    let took = started.elapsed();
    match &result {
        Ok(()) if rejected.borrow().is_none() => rep.step(
            "V11",
            "push_40mib",
            true,
            &format!(
                "accepted in {:.1} s ({:.2} MiB/s)",
                took.as_secs_f64(),
                40.0 / took.as_secs_f64()
            ),
        ),
        Ok(()) => rep.step(
            "V11",
            "push_40mib",
            false,
            &format!(
                "ref rejected: {:?} after {:.1} s",
                rejected.borrow(),
                took.as_secs_f64()
            ),
        ),
        Err(e) => rep.step(
            "V11",
            "push_40mib",
            false,
            &format!(
                "failed after {:.1} s: {} (413 here means the proxy limit is below 40 MiB)",
                took.as_secs_f64(),
                e.message()
            ),
        ),
    }
    if result.is_ok() {
        let head = client()
            .get(format!(
                "{base}/api/v1/repos/{}/{repo_name}/branches/main",
                user1()
            ))
            .header("Authorization", format!("token {}", pat.expose()))
            .send()
            .unwrap()
            .status()
            .as_u16();
        rep.step(
            "V11",
            "branch_visible",
            head == 200,
            &format!("branch main HTTP {head}"),
        );
    }
    guard.finish();
    rep.finish();
}

// ------------------------------------------------------------------------------ happy path

#[test]
fn beta_happy_path() {
    if !enabled(None) {
        return;
    }
    let _s = serial();
    let base = base_url();
    let creds = load_creds();
    let guard = Guard::new(&base, &creds);
    let mut rep = Report::new("beta_happy_path");
    let address = HostAddress::parse(&base).unwrap();
    let host = GiteaHost::new(&address, &TlsOptions::system(), &creds.client_id).unwrap();

    let mut rnd = [0u8; 4];
    getrandom::fill(&mut rnd).unwrap();
    let tag: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
    let leader_token = guard.create_token(user1());
    let member_token = guard.create_token(user2());

    let tmp = tempfile::tempdir().unwrap();
    let store: Arc<dyn CredentialStore> = Arc::new(MemoryStore::new());
    let (leader_acc, leader_user) = host
        .sign_in_with_token(leader_token, store.clone())
        .unwrap();
    let (member_acc, member_user) = host.sign_in_with_token(member_token, store).unwrap();
    rep.step(
        "HP",
        "sign_in",
        leader_user.login == user1() && member_user.login == user2(),
        &format!("{} and {}", leader_user.login, member_user.login),
    );
    let t_leader = git_transport(&leader_acc, user1());
    let t_member = git_transport(&member_acc, user2());
    let leader = HostSession {
        host: &host,
        account: leader_acc,
        transport: &t_leader,
        remote_policy: RemotePolicy::HTTPS_ONLY,
    };
    let member = HostSession {
        host: &host,
        account: member_acc,
        transport: &t_member,
        remote_policy: RemotePolicy::HTTPS_ONLY,
    };

    let alice = Library::open(&tmp.path().join("l")).unwrap();
    let created = alice
        .create_band(
            &serde_json::from_value::<NewBand>(
                serde_json::json!({"name": format!("cs-m410-{tag}"), "locale": "en"}),
            )
            .unwrap(),
        )
        .unwrap();
    let band = parse_band_id(&created.value.band_id).unwrap();
    alice
        .create_song(
            band,
            &SongInput {
                title: "Synthetic song A".into(),
                ..SongInput::default()
            },
            "Standard",
        )
        .unwrap();
    let started = Instant::now();
    let linked = alice
        .share_band(
            band,
            &leader,
            &ShareOptions {
                now_unix_s: now(),
                ..ShareOptions::default()
            },
        )
        .unwrap();
    rep.step(
        "HP",
        "share",
        linked.remote.name == format!("{REPO_PREFIX}{tag}"),
        &format!(
            "shared as {} in {:.1} s (protected: {:?})",
            linked.remote.full_name(),
            started.elapsed().as_secs_f64(),
            linked.protected
        ),
    );

    let found = alice.find_host_user(&leader, user2()).unwrap();
    rep.info(
        "HP",
        "find_host_user",
        &format!("found: {}", found.is_some()),
    );
    let inv = alice
        .invite_member(
            band,
            &leader,
            &InviteRequest {
                display_name: "Member Two".into(),
                login: user2().into(),
                member_id: None,
                client_id: Some(creds.client_id.clone()),
            },
            now(),
        )
        .unwrap();
    rep.step("HP", "invite", inv.access_effective, "access effective");
    let id = alice.device_identity(band).unwrap().unwrap();
    alice
        .sync_linked_band(band, &leader, SyncOptions::new(&id, now()))
        .unwrap();

    let bob = Library::open(&tmp.path().join("m")).unwrap();
    let invite = Invite::find_in(&format!("Join us: {}", inv.link)).unwrap();
    bob.join_band(
        &invite,
        &member,
        &JoinOptions {
            now_unix_s: now(),
            ..JoinOptions::default()
        },
    )
    .unwrap();
    rep.step("HP", "join", true, "member joined from the invite link");

    bob.create_song(
        band,
        &SongInput {
            title: "Synthetic song B".into(),
            ..SongInput::default()
        },
        "Standard",
    )
    .unwrap();
    let id_b = bob.device_identity(band).unwrap().unwrap();
    bob.sync_linked_band(band, &member, SyncOptions::new(&id_b, now()))
        .unwrap();
    alice
        .sync_linked_band(band, &leader, SyncOptions::new(&id, now()))
        .unwrap();
    bob.sync_linked_band(band, &member, SyncOptions::new(&id_b, now()))
        .unwrap();
    let la = alice.sync_target(band).snapshot().unwrap().library.unwrap();
    let lb = bob.sync_target(band).snapshot().unwrap().library.unwrap();
    rep.step(
        "HP",
        "converged",
        la == lb && la.songs.len() == 2,
        &format!("{} songs, {} members", la.songs.len(), la.members.len()),
    );
    rep.step(
        "HP",
        "nothing_pending",
        alice.pending_changes(band).unwrap().is_empty()
            && bob.pending_changes(band).unwrap().is_empty(),
        "no pending changes on either side",
    );

    guard.finish();
    rep.finish();
}
