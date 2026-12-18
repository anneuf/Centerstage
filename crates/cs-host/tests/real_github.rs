//! ADR-0019 V1–V4 against the real github.com with the registered GitHub App
//! (`GITHUB_APP_CLIENT_ID`, slug `centerstage-attrar`). Opt-in and interactive: the owner types
//! the printed user code at <https://github.com/login/device> within 10 minutes.
//!
//! ```text
//! CS_HOST_REAL_GITHUB=1 cargo test -p cs-host --test real_github -- --nocapture --test-threads=1
//! ```
//!
//! Every check prints one line `V<n> <check>: PASS|FAIL <detail>` and a summary table at the
//! end. Tokens, device codes and refresh tokens stay in memory and are never printed (the
//! 8-character user code is printed on purpose). V3 creates one private repository
//! `centerstage-cs-m49c-<UTC yyyymmdd-hhmmss>` under the signed-in user and deletes it again,
//! also on failure or panic (drop guard); it prints `DELETED <name>` or, loudly,
//! `CLEANUP NEEDED <name>`.
//!
//! Git over HTTPS: cs-host has no Git library, so V2 checks the smart-HTTP handshake
//! (`info/refs` for upload-pack and receive-pack) with each candidate username, and V3 adds
//! its commit through the contents API (a real push is covered by cs-sync tests later).
#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

use base64::Engine as _;
use cs_host::github::{self, GITHUB_API_VERSION, GITHUB_APP_SLUG};
use cs_host::{
    DeviceFlowOptions, GITHUB_APP_CLIENT_ID, GitHost, GitHubEndpoints, GitHubHost, HostError,
    Secret, TlsOptions, TokenRefresher, TokenSet,
};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::io::Write as _;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const ENV: &str = "CS_HOST_REAL_GITHUB";
const WEB: &str = "https://github.com";
const API: &str = "https://api.github.com";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
/// Shaped like a GitHub App client ID, but not registered.
const BOGUS_CLIENT_ID: &str = "Iv23liCsM49cNoSuchApp";
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(600);
const FILE_PATH: &str = "cs-m49c-validation.txt";
const FILE_BODY: &[u8] = b"Centerstage M4.9c validation file (synthetic, temporary)\n";
const GIT_UA: &str = "git/2.47.0 (centerstage-m49c-validation)";

// ------------------------------------------------------------------------------ reporting

fn say(line: &str) {
    println!("{line}");
    let _ = std::io::stdout().flush();
}

#[derive(Default)]
struct Report {
    rows: Vec<(String, String, bool, String)>,
}

impl Report {
    fn record(&mut self, step: &str, check: &str, pass: bool, detail: impl Into<String>) {
        let detail = detail.into();
        let verdict = if pass { "PASS" } else { "FAIL" };
        say(&format!("{step} {check}: {verdict} {detail}"));
        self.rows
            .push((step.to_owned(), check.to_owned(), pass, detail));
    }

    fn failed(&self) -> usize {
        self.rows.iter().filter(|r| !r.2).count()
    }

    fn print_summary(&self) {
        let w = self
            .rows
            .iter()
            .map(|r| r.1.len())
            .max()
            .unwrap_or(5)
            .max(5);
        say("");
        say("==================== SUMMARY (ADR-0019 V1-V4, github.com) ====================");
        say(&format!(
            "{:<4} {:<w$} {:<6} detail",
            "step", "check", "result"
        ));
        for (step, check, pass, detail) in &self.rows {
            let verdict = if *pass { "PASS" } else { "FAIL" };
            say(&format!("{step:<4} {check:<w$} {verdict:<6} {detail}"));
        }
        say(&format!(
            "{} checks, {} failed",
            self.rows.len(),
            self.failed()
        ));
    }
}

// -------------------------------------------------------------------------- raw HTTP (test)

/// A plain HTTPS client (OS trust store) for the observations the library does not expose:
/// raw statuses, error bodies, the Git smart-HTTP handshake, repository deletion.
fn raw_client() -> Client {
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
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .user_agent("Centerstage-validation/m49c")
        .build()
        .unwrap()
}

struct Raw {
    status: u16,
    content_type: String,
    json: Value,
    body: Vec<u8>,
}

fn net_err(e: reqwest::Error) -> String {
    format!("network: {}", e.without_url())
}

fn finish(resp: reqwest::blocking::Response) -> Result<Raw, String> {
    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let body = resp.bytes().map_err(net_err)?.to_vec();
    let json = serde_json::from_slice(&body).unwrap_or(Value::Null);
    Ok(Raw {
        status,
        content_type,
        json,
        body,
    })
}

/// An OAuth endpoint on the website (form body, JSON answer).
fn oauth_post(c: &Client, path: &str, form: &[(&str, &str)]) -> Result<Raw, String> {
    let resp = c
        .post(format!("{WEB}{path}"))
        .header("Accept", "application/json")
        .form(form)
        .send()
        .map_err(net_err)?;
    finish(resp)
}

/// A REST API call with the user token.
fn api(
    c: &Client,
    method: reqwest::Method,
    path: &str,
    token: &Secret,
    body: Option<Value>,
) -> Result<Raw, String> {
    let mut rb = c
        .request(method, format!("{API}{path}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", GITHUB_API_VERSION)
        .bearer_auth(token.expose());
    if let Some(b) = body {
        rb = rb.json(&b);
    }
    finish(rb.send().map_err(net_err)?)
}

/// `GET /<owner>/<repo>.git/info/refs?service=<service>` – the first request of `git
/// ls-remote` / `git push` over HTTPS.
fn info_refs(
    c: &Client,
    full_name: &str,
    service: &str,
    auth: Option<(&str, &str)>,
) -> Result<Raw, String> {
    let mut rb = c
        .get(format!("{WEB}/{full_name}.git/info/refs?service={service}"))
        .header("User-Agent", GIT_UA);
    if let Some((user, password)) = auth {
        rb = rb.basic_auth(user, Some(password));
    }
    finish(rb.send().map_err(net_err)?)
}

fn str_field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("-")
}

fn num_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_u64)
        .map_or_else(|| "-".to_owned(), |n| n.to_string())
}

fn now_unix() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap()
}

/// UTC `yyyymmdd-hhmmss`.
fn stamp() -> String {
    let s = now_unix();
    let (days, sod) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    // Civil from days (H. Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        sod / 3600,
        sod % 3600 / 60,
        sod % 60
    )
}

// ----------------------------------------------------------------------------------- V1

/// An unknown client ID: raw answer and the library's error.
fn v1_unknown_client(c: &Client, rep: &mut Report) {
    match oauth_post(c, "/login/device/code", &[("client_id", BOGUS_CLIENT_ID)]) {
        Ok(r) => rep.record(
            "V1",
            "unknown client ID (raw)",
            r.status != 200 || r.json.get("error").is_some(),
            format!(
                "HTTP {} error={} ({})",
                r.status,
                str_field(&r.json, "error"),
                str_field(&r.json, "error_description")
            ),
        ),
        Err(e) => rep.record("V1", "unknown client ID (raw)", false, e),
    }
    let host = GitHubHost::new(
        &GitHubEndpoints::github_com().unwrap(),
        &TlsOptions::system(),
        BOGUS_CLIENT_ID,
    )
    .unwrap();
    match host.start_device_sign_in(&DeviceFlowOptions::default()) {
        Err(HostError::NotConfigured(m)) => rep.record(
            "V1",
            "unknown client ID (library)",
            true,
            format!("NotConfigured: {m}"),
        ),
        Err(e) => rep.record(
            "V1",
            "unknown client ID (library)",
            false,
            format!("expected NotConfigured, got {e:?}"),
        ),
        Ok(p) => rep.record(
            "V1",
            "unknown client ID (library)",
            false,
            format!("GitHub issued a device code: {p:?}"),
        ),
    }
}

/// A throwaway device code for the real app (never shown to the user): the code's lifetime
/// and interval as GitHub sends them, and how polling errors arrive (HTTP status + `error`),
/// including `slow_down` when polling too fast.
fn v1_polling_errors(c: &Client, rep: &mut Report) {
    let r = match oauth_post(
        c,
        "/login/device/code",
        &[("client_id", GITHUB_APP_CLIENT_ID)],
    ) {
        Ok(r) => r,
        Err(e) => return rep.record("V1", "device code (raw)", false, e),
    };
    let device_code = Secret::new(str_field(&r.json, "device_code"));
    let ok = r.status == 200 && device_code.expose() != "-";
    rep.record(
        "V1",
        "device code (raw)",
        ok,
        format!(
            "HTTP {} expires_in={}s interval={}s verification_uri={} error={}",
            r.status,
            num_field(&r.json, "expires_in"),
            num_field(&r.json, "interval"),
            str_field(&r.json, "verification_uri"),
            str_field(&r.json, "error"),
        ),
    );
    if !ok {
        return;
    }
    let form = [
        ("client_id", GITHUB_APP_CLIENT_ID),
        ("device_code", device_code.expose()),
        ("grant_type", DEVICE_GRANT),
    ];
    // Two polls back to back: the second is faster than the interval.
    let mut seen = Vec::new();
    for _ in 0..2 {
        match oauth_post(c, "/login/oauth/access_token", &form) {
            Ok(p) => seen.push((
                p.status,
                str_field(&p.json, "error").to_owned(),
                num_field(&p.json, "interval"),
            )),
            Err(e) => return rep.record("V1", "polling errors (raw)", false, e),
        }
    }
    let all_200 = seen.iter().all(|s| s.0 == 200);
    let detail = seen
        .iter()
        .enumerate()
        .map(|(i, (s, e, iv))| format!("poll{}: HTTP {s} error={e} interval={iv}", i + 1))
        .collect::<Vec<_>>()
        .join("; ");
    rep.record(
        "V1",
        "polling errors (raw)",
        seen.iter().all(|s| s.1 != "-"),
        format!(
            "errors in HTTP 200 bodies: {}; {detail}",
            if all_200 { "yes" } else { "no" }
        ),
    );
}

/// Probe, then the real device sign-in through the library (the owner types the code).
fn v1_sign_in(host: &GitHubHost, rep: &mut Report) -> Option<TokenSet> {
    match github::probe(
        &GitHubEndpoints::github_com().unwrap(),
        &TlsOptions::system(),
    ) {
        Ok(p) => rep.record(
            "V1",
            "probe",
            true,
            format!("device endpoint {}", p.device_code_endpoint),
        ),
        Err(e) => rep.record("V1", "probe", false, format!("{e:?}")),
    }
    let opts = DeviceFlowOptions {
        timeout: SIGN_IN_TIMEOUT,
        ..DeviceFlowOptions::default()
    };
    let mut pending = match host.start_device_sign_in(&opts) {
        Ok(p) => p,
        Err(e) => {
            rep.record("V1", "start sign-in", false, format!("{e:?}"));
            return None;
        }
    };
    say("");
    say("************************************************************");
    say(&format!(
        "USER CODE: {} at {}",
        pending.user_code(),
        pending.verification_uri()
    ));
    say(&format!(
        "(approve within {} min; the test polls every {}s)",
        pending.expires_in().as_secs() / 60,
        pending.interval_secs()
    ));
    say("************************************************************");
    rep.record(
        "V1",
        "start sign-in",
        true,
        format!(
            "interval={}s, wait limited to {}s (code lifetime: see 'device code (raw)')",
            pending.interval_secs(),
            pending.expires_in().as_secs()
        ),
    );
    let started = Instant::now();
    match host.wait_for_token(&mut pending, &AtomicBool::new(false)) {
        Ok(t) => {
            let expires = t
                .expires_at
                .map_or_else(|| "none".to_owned(), |at| format!("{}s", at - now_unix()));
            rep.record(
                "V1",
                "device sign-in (no secret)",
                true,
                format!(
                    "token after {}s; final interval {}s; access token expires in {expires}; refresh token: {}",
                    started.elapsed().as_secs(),
                    pending.interval_secs(),
                    if t.refresh_token.is_some() { "yes" } else { "no" }
                ),
            );
            Some(t)
        }
        Err(e) => {
            rep.record(
                "V1",
                "device sign-in (no secret)",
                false,
                format!("after {}s: {e:?}", started.elapsed().as_secs()),
            );
            None
        }
    }
}

// ----------------------------------------------------------------------------------- V2

/// Which Git username works over HTTPS with the user token (password = token).
fn v2_git_username(c: &Client, rep: &mut Report, full_name: &str, login: &str, token: &Secret) {
    let describe = |r: &Result<Raw, String>| match r {
        Ok(r) => {
            let refs = r.status == 200 && String::from_utf8_lossy(&r.body).contains("refs/heads/");
            format!(
                "HTTP {}{}",
                r.status,
                if refs { " (refs listed)" } else { "" }
            )
        }
        Err(e) => e.clone(),
    };
    let smart_ok = |r: &Result<Raw, String>, service: &str| {
        r.as_ref().is_ok_and(|r| {
            r.status == 200 && r.content_type == format!("application/x-{service}-advertisement")
        })
    };
    let anonymous = info_refs(c, full_name, "git-upload-pack", None);
    let wrong = info_refs(
        c,
        full_name,
        "git-upload-pack",
        Some(("x-access-token", "not-a-token")),
    );
    let controls_ok =
        !smart_ok(&anonymous, "git-upload-pack") && !smart_ok(&wrong, "git-upload-pack");
    let mut working = Vec::new();
    let mut parts = vec![
        format!("anonymous {}", describe(&anonymous)),
        format!("wrong token {}", describe(&wrong)),
    ];
    for user in ["x-access-token", login] {
        let fetch = info_refs(
            c,
            full_name,
            "git-upload-pack",
            Some((user, token.expose())),
        );
        let push = info_refs(
            c,
            full_name,
            "git-receive-pack",
            Some((user, token.expose())),
        );
        parts.push(format!(
            "'{user}': fetch {} / push {}",
            describe(&fetch),
            describe(&push)
        ));
        if smart_ok(&fetch, "git-upload-pack") && smart_ok(&push, "git-receive-pack") {
            working.push(user.to_owned());
        }
    }
    rep.record(
        "V2",
        "Git HTTPS username",
        controls_ok && !working.is_empty(),
        format!("works: [{}]; {}", working.join(", "), parts.join("; ")),
    );
}

// ----------------------------------------------------------------------------------- V3

/// Deletes the test repository when dropped (failure, panic) unless already cleaned up.
struct RepoGuard<'a> {
    client: &'a Client,
    token: Secret,
    owner: String,
    name: String,
    done: bool,
}

impl RepoGuard<'_> {
    /// Deletes the repository and checks it is gone. Never panics.
    fn cleanup(&mut self) -> Result<String, String> {
        self.done = true;
        let path = format!("/repos/{}/{}", self.owner, self.name);
        let del = api(
            self.client,
            reqwest::Method::DELETE,
            &path,
            &self.token,
            None,
        );
        let del_status = del
            .as_ref()
            .map_or_else(Clone::clone, |r| format!("HTTP {}", r.status));
        let gone = api(self.client, reqwest::Method::GET, &path, &self.token, None)
            .is_ok_and(|r| r.status == 404);
        if gone {
            if del.as_ref().is_ok_and(|r| r.status == 204) {
                say(&format!("DELETED {}", self.name));
            } else {
                say(&format!(
                    "NOT PRESENT {} (DELETE answered {del_status}; nothing to clean up)",
                    self.name
                ));
            }
            Ok(format!("DELETE {del_status}, GET afterwards 404"))
        } else {
            let msg = format!(
                "CLEANUP NEEDED {} (DELETE answered {del_status}) – delete it by hand: {WEB}/{}/{}/settings",
                self.name, self.owner, self.name
            );
            say("");
            say("!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!");
            say(&msg);
            say("!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!!");
            eprintln!("{msg}");
            Err(msg)
        }
    }
}

impl Drop for RepoGuard<'_> {
    fn drop(&mut self) {
        if !self.done {
            say(&format!("V3 cleanup (failure or panic): {}", self.name));
            let _ = self.cleanup();
        }
    }
}

fn v3_repository(host: &GitHubHost, c: &Client, rep: &mut Report, login: &str, token: &Secret) {
    let name = format!("centerstage-cs-m49c-{}", stamp());
    let full_name = format!("{login}/{name}");
    let mut guard = RepoGuard {
        client: c,
        token: token.clone(),
        owner: login.to_owned(),
        name: name.clone(),
        done: false,
    };
    say(&format!(
        "REPO {full_name} (creating; deleted at the end of V3)"
    ));

    // Create (private, read back by the library).
    let created = host.create_private_repo(
        token,
        &name,
        "Centerstage M4.9c validation (temporary; deleted by the test)",
    );
    let repo = match created {
        Ok(r) => {
            rep.record(
                "V3",
                "create private repo",
                r.private,
                format!(
                    "{} private={} empty={} default_branch='{}'",
                    r.repo.full_name(),
                    r.private,
                    r.empty,
                    r.default_branch
                ),
            );
            r.repo
        }
        Err(e) => {
            rep.record("V3", "create private repo", false, format!("{e:?}"));
            let res = guard.cleanup();
            rep.record("V3", "delete repo", res.is_ok(), res.unwrap_or_else(|e| e));
            return;
        }
    };

    // Branch protection as used by share (ruleset on `main`).
    let protect = host.protect_branch(token, &repo, "main");
    let readback = api(
        c,
        reqwest::Method::GET,
        &format!("/repos/{full_name}/rulesets"),
        token,
        None,
    )
    .map_or_else(
        |e| e,
        |r| {
            let n = r.json.as_array().map_or(0, Vec::len);
            format!("read back: HTTP {} with {n} ruleset(s)", r.status)
        },
    );
    match protect {
        Ok(()) => rep.record(
            "V3",
            "ruleset protection",
            true,
            format!("stored; {readback}"),
        ),
        Err(HostError::Forbidden(m)) => rep.record(
            "V3",
            "ruleset protection",
            true,
            format!("403 Forbidden (expected on GitHub Free private repos): {m}; {readback}"),
        ),
        Err(e) => rep.record(
            "V3",
            "ruleset protection",
            false,
            format!("{e:?}; {readback}"),
        ),
    }

    // The repository list contains it.
    let mut found = false;
    let mut page = 1;
    let mut list_err = None;
    for _ in 0..40 {
        match host.list_repos(token, page) {
            Ok(p) => {
                found = p
                    .repos
                    .iter()
                    .any(|r| r.repo.name().eq_ignore_ascii_case(&name));
                match p.next_page {
                    Some(n) if !found => page = n,
                    _ => break,
                }
            }
            Err(e) => {
                list_err = Some(format!("{e:?}"));
                break;
            }
        }
    }
    rep.record(
        "V3",
        "list_repos contains it",
        found,
        list_err.unwrap_or_else(|| format!("searched {page} page(s)")),
    );

    // read_file on the empty repository: the raw status and the library's answer.
    let raw_empty = api(
        c,
        reqwest::Method::GET,
        &format!("/repos/{full_name}/contents/{FILE_PATH}?ref=main"),
        token,
        None,
    )
    .map_or_else(
        |e| e,
        |r| {
            format!(
                "raw HTTP {} message='{}'",
                r.status,
                str_field(&r.json, "message")
            )
        },
    );
    match host.read_file(token, &repo, "main", FILE_PATH, 4096) {
        Ok(None) => rep.record(
            "V3",
            "read_file on empty repo",
            true,
            format!("None; {raw_empty}"),
        ),
        other => rep.record(
            "V3",
            "read_file on empty repo",
            false,
            format!(
                "expected Ok(None), got {:?}; {raw_empty}",
                other.map(|o| o.map(|b| b.len()))
            ),
        ),
    }

    // Collaborators: does GitHub list the owner? (The library filters the owner out.)
    let raw_collab = api(
        c,
        reqwest::Method::GET,
        &format!("/repos/{full_name}/collaborators?affiliation=direct"),
        token,
        None,
    );
    let raw_detail = match &raw_collab {
        Ok(r) => {
            let logins: Vec<&str> = r
                .json
                .as_array()
                .map(|a| a.iter().filter_map(|u| u.get("login")?.as_str()).collect())
                .unwrap_or_default();
            format!(
                "raw HTTP {}: {} entr(y/ies), owner included: {}",
                r.status,
                logins.len(),
                if logins.iter().any(|l| l.eq_ignore_ascii_case(login)) {
                    "yes"
                } else {
                    "no"
                }
            )
        }
        Err(e) => e.clone(),
    };
    match host.list_collaborators(token, &repo) {
        Ok(list) => rep.record(
            "V3",
            "collaborators",
            list.is_empty(),
            format!("library: {} (owner filtered); {raw_detail}", list.len()),
        ),
        Err(e) => rep.record("V3", "collaborators", false, format!("{e:?}; {raw_detail}")),
    }

    // One small commit (contents API; cs-host has no Git library), then read_file sees it.
    let put = api(
        c,
        reqwest::Method::PUT,
        &format!("/repos/{full_name}/contents/{FILE_PATH}"),
        token,
        Some(json!({
            "message": "Add the M4.9c validation file",
            "content": base64::engine::general_purpose::STANDARD.encode(FILE_BODY),
        })),
    );
    let committed = match &put {
        Ok(r) if r.status == 201 || r.status == 200 => {
            rep.record(
                "V3",
                "commit (contents API)",
                true,
                format!("HTTP {}", r.status),
            );
            true
        }
        Ok(r) => {
            rep.record(
                "V3",
                "commit (contents API)",
                false,
                format!(
                    "HTTP {} message='{}'",
                    r.status,
                    str_field(&r.json, "message")
                ),
            );
            false
        }
        Err(e) => {
            rep.record("V3", "commit (contents API)", false, e.clone());
            false
        }
    };
    if committed {
        let branch = host
            .default_branch(token, &repo)
            .unwrap_or_else(|_| "main".to_owned());
        match host.read_file(token, &repo, &branch, FILE_PATH, 4096) {
            Ok(Some(b)) if b == FILE_BODY => rep.record(
                "V3",
                "read_file sees the commit",
                true,
                format!("{} bytes on '{branch}'", b.len()),
            ),
            other => rep.record(
                "V3",
                "read_file sees the commit",
                false,
                format!("on '{branch}': {:?}", other.map(|o| o.map(|b| b.len()))),
            ),
        }
    }

    // V2 (needs a repository): the Git username for HTTPS with the user token.
    v2_git_username(c, rep, &full_name, login, token);

    let res = guard.cleanup();
    rep.record("V3", "delete repo", res.is_ok(), res.unwrap_or_else(|e| e));
}

// ----------------------------------------------------------------------------------- V4

fn v4_refresh(host: &GitHubHost, c: &Client, rep: &mut Report, tokens: &TokenSet, login: &str) {
    let Some(rt) = &tokens.refresh_token else {
        return rep.record(
            "V4",
            "refresh without secret",
            true,
            "no refresh token issued (token expiration is off for the app): nothing to refresh",
        );
    };
    match host.refresh(rt) {
        Ok(new) => {
            let expires = new
                .expires_at
                .map_or_else(|| "none".to_owned(), |at| format!("{}s", at - now_unix()));
            let rotated = match &new.refresh_token {
                Some(n) if n != rt => "rotated",
                Some(_) => "unchanged",
                None => "none returned",
            };
            rep.record(
                "V4",
                "refresh without secret",
                true,
                format!("new access token expires in {expires}; refresh token {rotated}"),
            );
            match host.current_user(&new.access_token) {
                Ok(u) => rep.record(
                    "V4",
                    "new token works",
                    u.login == login,
                    format!("GET user -> {} (id {})", u.login, u.id),
                ),
                Err(e) => rep.record("V4", "new token works", false, format!("{e:?}")),
            }
            let old = api(c, reqwest::Method::GET, "/user", &tokens.access_token, None)
                .map_or_else(|e| e, |r| format!("HTTP {}", r.status));
            say(&format!(
                "V4 info: old access token after refresh: GET user -> {old}"
            ));
        }
        Err(HostError::RefreshNeedsClientSecret) => rep.record(
            "V4",
            "refresh without secret",
            false,
            "RefreshNeedsClientSecret: turn off user-token expiration for the app (ADR-0019 §3)",
        ),
        Err(e) => rep.record("V4", "refresh without secret", false, format!("{e:?}")),
    }
}

// ----------------------------------------------------------------------------------- test

#[test]
fn real_github_v1_to_v4() {
    if std::env::var(ENV).as_deref() != Ok("1") {
        eprintln!("skipped: set {ENV}=1 to validate against github.com (interactive)");
        return;
    }
    assert!(
        !GITHUB_APP_CLIENT_ID.is_empty(),
        "no GitHub App client ID built in"
    );
    say(&format!(
        "GitHub App '{GITHUB_APP_SLUG}', client ID {GITHUB_APP_CLIENT_ID} (public; no secret used)"
    ));
    let c = raw_client();
    let mut rep = Report::default();
    let host = GitHubHost::github_com(&TlsOptions::system()).unwrap();

    // V1: unknown client first (separate request), then the real app.
    v1_unknown_client(&c, &mut rep);
    v1_polling_errors(&c, &mut rep);
    let Some(tokens) = v1_sign_in(&host, &mut rep) else {
        rep.print_summary();
        panic!("V1 sign-in failed; V2-V4 not run");
    };

    // V2: the signed-in user.
    let login = match host.current_user(&tokens.access_token) {
        Ok(u) => {
            rep.record(
                "V2",
                "GET user",
                true,
                format!("login={} id={}", u.login, u.id),
            );
            u.login
        }
        Err(e) => {
            rep.record("V2", "GET user", false, format!("{e:?}"));
            rep.print_summary();
            panic!("V2 GET user failed; V3-V4 not run");
        }
    };

    // V3 (and the V2 Git username check, which needs a repository). Deletes its repository.
    v3_repository(&host, &c, &mut rep, &login, &tokens.access_token);

    // V4 last: refreshing may invalidate the first access token.
    v4_refresh(&host, &c, &mut rep, &tokens, &login);

    rep.print_summary();
    assert_eq!(rep.failed(), 0, "some checks failed (see the summary)");
}
