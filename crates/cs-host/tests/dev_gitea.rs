//! cs-host against a Gitea server (opt-in).
//!
//! Runs against the public beta server https://git.neuf.wtf by default, or any Gitea 1.25 or
//! newer that has a public OAuth client. Without the opt-in switch the test returns at once.
//!
//! ```text
//! CS_TEST_GITEA=1 CS_TEST_GITEA_CREDS=/path/to/creds.txt \
//!   cargo test -p cs-host --test dev_gitea -- --nocapture
//! ```
//!
//! Environment: `CS_TEST_GITEA=1` (alias `CS_HOST_DEV_GITEA=1`) enables the test;
//! `CS_TEST_GITEA_URL` (alias `CS_HOST_DEV_GITEA_URL`) overrides the server;
//! `CS_TEST_GITEA_CREDS` (alias `CS_HOST_DEV_GITEA_CREDS`) is the credentials file and has no
//! default (the test skips without it); `CS_TEST_GITEA_LEADER` and `CS_TEST_GITEA_MEMBER` name
//! the two accounts (defaults `test1`, `test2`). `CS_DEV_TLS_PIN` (a SHA-256 certificate
//! fingerprint, optionally `host[:port]=<hex>`) is only for servers with a self-signed
//! certificate; the "untrusted certificate is refused" check runs only when it is set.
//!
//! The credentials file has lines `<login> <password>` and `oauth_client_id <id>`.
//! The browser is scripted over HTTP: log in on `/user/login`, open the authorize URL, post
//! the consent form, follow the redirect to the loopback listener. Passwords and tokens are
//! never printed. The real OS credential store is used under a test service name and emptied
//! again. Repositories it creates are named `cs-m4-host-*` and deleted at the end (and
//! leftovers at the start).
#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

use cs_host::{
    CollaboratorAdded, CredentialStore, GitHost, GiteaHost, HostAddress, HostError, KeyringStore,
    Permission, Secret, SignInOptions, TlsOptions, gitea,
};
use reqwest::blocking::Client;
use rustls::DigitallySignedStruct;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const DEFAULT_URL: &str = "https://git.neuf.wtf";
const TEST_SERVICE: &str = "de.centerstage.desktop.cs-host-test";

/// First set, non-empty variable of `names`.
fn env_any(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty()))
}

fn leader_name() -> String {
    env_any(&["CS_TEST_GITEA_LEADER"]).unwrap_or_else(|| "test1".into())
}

fn member_name() -> String {
    env_any(&["CS_TEST_GITEA_MEMBER"]).unwrap_or_else(|| "test2".into())
}

/// The optional certificate pin (`CS_DEV_TLS_PIN`, bare hex or `host[:port]=<hex>`).
fn dev_pin() -> Option<String> {
    let v = env_any(&["CS_DEV_TLS_PIN"])?;
    Some(
        v.rsplit_once('=')
            .map_or(v.as_str(), |x| x.1)
            .trim()
            .to_owned(),
    )
}

struct Creds {
    passwords: HashMap<String, String>,
    client_id: String,
}

fn load_creds(path: &str) -> Creds {
    let text = std::fs::read_to_string(path).expect("Gitea credentials file readable");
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
    Creds {
        passwords,
        client_id: client_id.expect("oauth_client_id line"),
    }
}

// ------------------------------------------------------------- scripted browser (test only)

#[derive(Debug)]
struct PinOnly {
    pin: Vec<u8>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for PinOnly {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if Sha256::digest(end_entity.as_ref()).as_slice() == self.pin.as_slice() {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "certificate does not match the pin".into(),
            ))
        }
    }
    fn verify_tls12_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            m,
            c,
            d,
            &self.provider.signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        m: &[u8],
        c: &CertificateDer<'_>,
        d: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            m,
            c,
            d,
            &self.provider.signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

struct Browser {
    client: Client,
    base: String,
    cookies: HashMap<String, String>,
}

struct Page {
    status: u16,
    location: Option<String>,
    text: String,
}

impl Browser {
    fn new(base: &str) -> Self {
        let Some(pin_hex) = dev_pin() else {
            let client = Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .build()
                .unwrap();
            return Self {
                client,
                base: base.to_owned(),
                cookies: HashMap::new(),
            };
        };
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let pin: Vec<u8> = (0..32)
            .map(|i| u8::from_str_radix(&pin_hex[i * 2..i * 2 + 2], 16).unwrap())
            .collect();
        let mut cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinOnly { pin, provider }))
            .with_no_client_auth();
        cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
        let client = Client::builder()
            .tls_backend_preconfigured(cfg)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .unwrap();
        Self {
            client,
            base: base.to_owned(),
            cookies: HashMap::new(),
        }
    }

    fn go(
        &mut self,
        method: reqwest::Method,
        url: &str,
        form: Option<&[(String, String)]>,
    ) -> Page {
        let abs = if url.starts_with("http") {
            url.to_owned()
        } else {
            format!("{}{url}", self.base)
        };
        let mut rb = self.client.request(method, &abs);
        if abs.starts_with(&self.base) && !self.cookies.is_empty() {
            let c: Vec<String> = self
                .cookies
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            rb = rb.header("Cookie", c.join("; "));
        }
        if let Some(f) = form {
            rb = rb
                .header("Origin", &self.base)
                .header("Sec-Fetch-Site", "same-origin")
                .form(f);
        }
        let r = rb.send().expect("browser request");
        for v in r.headers().get_all("set-cookie") {
            let kv = v.to_str().unwrap_or("").split(';').next().unwrap_or("");
            if let Some((k, val)) = kv.split_once('=') {
                self.cookies
                    .insert(k.trim().to_owned(), val.trim().to_owned());
            }
        }
        let status = r.status().as_u16();
        let location = r
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        Page {
            status,
            location,
            text: r.text().unwrap_or_default(),
        }
    }
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&#34;", "\"")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn attrs(tag: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut rest = tag;
    while let Some(eq) = rest.find("=\"") {
        let name = rest[..eq]
            .rsplit(|c: char| c.is_whitespace())
            .next()
            .unwrap_or("")
            .to_owned();
        let after = &rest[eq + 2..];
        let Some(end) = after.find('"') else { break };
        out.insert(name, unescape(&after[..end]));
        rest = &after[end + 1..];
    }
    out
}

/// (action, hidden fields [+ the button `name=value`]) of the first form whose action
/// contains `action_part`.
fn form(
    html: &str,
    action_part: &str,
    button: Option<(&str, &str)>,
) -> Option<(String, Vec<(String, String)>)> {
    for (start, _) in html.match_indices("<form") {
        let after = &html[start..];
        let tag_end = after.find('>')?;
        let a = attrs(&after[..tag_end]);
        if !a.get("action").is_some_and(|x| x.contains(action_part)) {
            continue;
        }
        let body_end = after.find("</form>").unwrap_or(after.len());
        let body = &after[tag_end..body_end];
        let mut fields = Vec::new();
        for kind in ["<input", "<button"] {
            for (i, _) in body.match_indices(kind) {
                let t = &body[i..];
                let e = t.find('>').unwrap_or(t.len());
                let at = attrs(&t[..e]);
                let Some(name) = at.get("name") else {
                    continue;
                };
                let value = at.get("value").cloned().unwrap_or_default();
                let hidden =
                    kind == "<input" && at.get("type").map(String::as_str) == Some("hidden");
                let pressed = kind == "<button" && button == Some((name.as_str(), value.as_str()));
                if hidden || pressed {
                    fields.push((name.clone(), value));
                }
            }
        }
        return Some((a["action"].clone(), fields));
    }
    None
}

/// Logs `user` in and approves the authorize URL; the loopback listener gets the redirect.
fn browser_sign_in(base: &str, user: &str, password: &str, authorize_url: &str) {
    let mut b = Browser::new(base);
    let login = b.go(reqwest::Method::GET, "/user/login", None);
    let (_, mut fields) = form(&login.text, "/user/login", None).expect("login form");
    fields.push(("user_name".into(), user.into()));
    fields.push(("password".into(), password.into()));
    let r = b.go(reqwest::Method::POST, "/user/login", Some(&fields));
    let loc = r.location.clone().unwrap_or_default();
    assert!(
        matches!(r.status, 302 | 303) && !loc.contains("/user/login"),
        "web login as {user} failed with status {}",
        r.status
    );
    let a = b.go(reqwest::Method::GET, authorize_url, None);
    let redirect = if matches!(a.status, 302 | 303) {
        a.location.expect("redirect location")
    } else {
        assert_eq!(a.status, 200, "authorize page status");
        let (action, fields) =
            form(&a.text, "oauth/grant", Some(("granted", "true"))).expect("consent form");
        let g = b.go(reqwest::Method::POST, &action, Some(&fields));
        assert!(matches!(g.status, 302 | 303), "grant status {}", g.status);
        g.location.expect("grant redirect")
    };
    assert!(
        redirect.starts_with("http://127.0.0.1:"),
        "redirect to the loopback listener"
    );
    let cb = b.go(reqwest::Method::GET, &redirect, None);
    assert_eq!(cb.status, 200);
}

// ------------------------------------------------------------- helpers using the token

fn api(base: &str, token: &Secret, method: reqwest::Method, path: &str) -> (u16, String) {
    let b = Browser::new(base);
    let r = b
        .client
        .request(method, format!("{base}{path}"))
        .bearer_auth(token.expose())
        .send()
        .expect("api request");
    (r.status().as_u16(), r.text().unwrap_or_default())
}

fn delete_test_repos(base: &str, leader: &str, token: &Secret) -> Vec<String> {
    let (status, body) = api(
        base,
        token,
        reqwest::Method::GET,
        "/api/v1/user/repos?limit=50",
    );
    assert_eq!(status, 200);
    let repos: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();
    let mut deleted = Vec::new();
    for r in repos {
        let owner = r["owner"]["login"].as_str().unwrap_or("");
        let name = r["name"].as_str().unwrap_or("");
        if owner == leader && name.starts_with("cs-m4-host-") {
            let (s, _) = api(
                base,
                token,
                reqwest::Method::DELETE,
                &format!("/api/v1/repos/{owner}/{name}"),
            );
            assert_eq!(s, 204, "delete {name}");
            deleted.push(name.to_owned());
        }
    }
    deleted
}

#[test]
fn dev_gitea_sign_in_refresh_repo_collaborators() {
    if env_any(&["CS_TEST_GITEA", "CS_HOST_DEV_GITEA"]).as_deref() != Some("1") {
        eprintln!("skipped: set CS_TEST_GITEA=1 to run against a Gitea server");
        return;
    }
    let Some(creds_path) = env_any(&["CS_TEST_GITEA_CREDS", "CS_HOST_DEV_GITEA_CREDS"]) else {
        eprintln!("skipped: set CS_TEST_GITEA_CREDS to a credentials file");
        return;
    };
    let base_input = env_any(&["CS_TEST_GITEA_URL", "CS_HOST_DEV_GITEA_URL"])
        .unwrap_or_else(|| DEFAULT_URL.into());
    let creds = load_creds(&creds_path);
    let (leader_login, member_login) = (leader_name(), member_name());
    let address = HostAddress::parse(&base_input).unwrap();
    let base = address.base_url();
    let tls = match dev_pin() {
        Some(p) => {
            // Without the pin the OS trust store refuses the self-signed certificate.
            let refused = gitea::probe(&address, &TlsOptions::system()).unwrap_err();
            assert!(matches!(refused, HostError::Tls(_)), "{refused}");
            TlsOptions::system().pin_certificate(&p).unwrap()
        }
        None => TlsOptions::system(),
    };

    let probe = gitea::probe(&address, &tls).unwrap();
    assert!(probe.pkce_s256);
    eprintln!("probe: version (anonymous) = {:?}", probe.version);

    let host = GiteaHost::new(&address, &tls, &creds.client_id).unwrap();
    let store: Arc<dyn CredentialStore> = Arc::new(KeyringStore::new(TEST_SERVICE));

    let pending = host.start_sign_in(SignInOptions::default()).unwrap();
    let url = pending.authorize_url().to_owned();
    let cancel = AtomicBool::new(false);
    let password = creds
        .passwords
        .get(&leader_login)
        .expect("leader password")
        .clone();
    let code = std::thread::scope(|s| {
        let w = s.spawn(|| pending.wait(&cancel));
        browser_sign_in(&base, &leader_login, &password, &url);
        w.join().unwrap()
    })
    .unwrap();
    let (account, user) = host.finish_sign_in(&code, store.clone()).unwrap();
    assert_eq!(user.login, leader_login);
    let stored = store
        .load(account.key())
        .unwrap()
        .expect("credential in the OS store");
    assert!(stored.refresh_token.is_some());
    eprintln!(
        "signed in as {} (id {}), entry {}, credential {} bytes",
        user.login,
        user.id,
        account.key().entry_name(),
        stored.to_bytes().unwrap().len()
    );

    let version = account.call(|t| host.server_version(t)).unwrap();
    eprintln!("server version (signed in) = {version}");

    // Forced refresh: new pair stored, the API accepts the new token. Gitea JWTs carry
    // second-resolution `iat`, so wait a moment for a different token.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let fresh = account.refresh_after(&stored.access_token).unwrap();
    assert_ne!(fresh, stored.access_token);
    assert_eq!(account.credential().unwrap().access_token, fresh);
    assert_eq!(account.call(|t| host.current_user(t)).unwrap().id, user.id);

    let token = account.access_token().unwrap();
    let leftovers = delete_test_repos(&base, &leader_login, &token);
    eprintln!("leftover test repositories deleted at start: {leftovers:?}");

    let mut rnd = [0u8; 4];
    getrandom::fill(&mut rnd).unwrap();
    let name = format!(
        "cs-m4-host-{}",
        rnd.iter().map(|b| format!("{b:02x}")).collect::<String>()
    );
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let repo = account
            .call(|t| host.create_private_repo(t, &name, "cs-host M4.3 test (deleted again)"))
            .unwrap();
        assert!(repo.private);
        assert_eq!(repo.default_branch, "main");
        let r = repo.repo.clone();
        account
            .call(|t| host.protect_branch(t, &r, "main"))
            .unwrap();
        account
            .call(|t| host.protect_branch(t, &r, "main"))
            .unwrap(); // idempotent
        let found = account.call(|t| host.find_user(t, &member_login)).unwrap();
        eprintln!(
            "find_user({member_login}) = {:?} (404 expected with private visibility)",
            found.map(|u| u.login)
        );
        assert_eq!(
            account
                .call(|t| host.add_collaborator(t, &r, &member_login, Permission::Write))
                .unwrap(),
            CollaboratorAdded::Added
        );
        let list = account.call(|t| host.list_collaborators(t, &r)).unwrap();
        assert!(list.iter().any(|u| u.login == member_login));
        account
            .call(|t| host.remove_collaborator(t, &r, &member_login))
            .unwrap();
        let list = account.call(|t| host.list_collaborators(t, &r)).unwrap();
        assert!(list.iter().all(|u| u.login != member_login));
        assert!(matches!(
            account.call(|t| host.create_private_repo(t, &name, "")),
            Err(HostError::AlreadyExists(_))
        ));
    }));

    let token = account.access_token().unwrap();
    let deleted = delete_test_repos(&base, &leader_login, &token);
    eprintln!("test repositories deleted at the end: {deleted:?}");
    account.sign_out().unwrap();
    assert!(
        store.load(account.key()).unwrap().is_none(),
        "sign-out deletes the entry"
    );
    if let Err(p) = outcome {
        std::panic::resume_unwind(p);
    }
    assert!(deleted.contains(&name));
}
