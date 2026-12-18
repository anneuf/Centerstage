//! M4.7: resilience and convergence against a Gitea server (ADR-0019 section 7). Opt-in; without
//! the switch every test returns at once, so the normal gate is unaffected.
//!
//! Runs against the public beta server https://git.neuf.wtf by default, or any Gitea 1.25 or
//! newer that has a public OAuth client:
//!
//! ```text
//! CS_TEST_GITEA=1 CS_TEST_GITEA_CREDS=/path/to/creds.txt \
//!   cargo test -p cs-resilience --test gitea_m47 -- --nocapture --test-threads=1
//! ```
//!
//! Environment: `CS_TEST_GITEA=1` (alias `CS_HOST_DEV_GITEA=1`) enables the tests;
//! `CS_TEST_GITEA_URL` (alias `CS_HOST_DEV_GITEA_URL`) overrides the server;
//! `CS_TEST_GITEA_CREDS` (alias `CS_HOST_DEV_GITEA_CREDS`) is the credentials file with lines
//! `<login> <password>` and `oauth_client_id <id>`; it has no default and the tests skip without
//! it. `CS_TEST_GITEA_LEADER`, `CS_TEST_GITEA_MEMBER` and `CS_TEST_GITEA_MEMBER2` name the
//! accounts (defaults `test1`, `test2`, `test3`). The three-clone test needs all three accounts;
//! with only two in the credentials file it skips with a message, the other tests need two.
//! `CS_DEV_TLS_PIN` (`host[:port]=<sha256>`) is only for servers with a self-signed
//! certificate; by default the normal trust store is used for the host API and Git transport.
//!
//! Sign-in uses personal access tokens made for the run from the accounts' passwords.
//! **Passwords and tokens are never printed**; child processes get their token through their
//! environment and their output is scrubbed.
//!
//! Interruption tests re-run this test binary as a child process (`m47_child_entry`, selected
//! by `CS_M47_CHILD`), let it run a share, join or sync until it reports a given step, and kill
//! it there (TerminateProcess), or after a fixed time. The parent then reopens the library,
//! resumes and checks convergence, no lost edits and no stray lock files.
//!
//! Every test runs under one mutex (shared repositories of the leader) and removes its
//! repositories (`centerstage-cs-m47-*`, bands are named `cs-m47-<tag>`) and tokens at the
//! end, also when it fails (drop guard).
#![allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
#![allow(clippy::too_many_lines)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use cs_app::bands::NewBand;
use cs_app::dev_tls::DevTls;
use cs_app::edit::SongInput;
use cs_app::invite::Invite;
use cs_app::library::{Library, parse_band_id};
use cs_app::review::{RemovalChoice, VersionChoice};
use cs_app::sharing::{
    HostSession, InviteRequest, JoinOptions, SetupError, SetupStep, ShareOptions,
};
use cs_domain::id::BandId;
use cs_domain::library::BandLibrary;
use cs_host::{Account, CredentialStore, GiteaHost, HostAddress, MemoryStore, Secret};
use cs_sync::{
    Git2Transport, LocalLibrary, RemotePolicy, Step, SyncError, SyncOptions, SyncOutcome,
    SyncReport,
};
use reqwest::blocking::Client;
use rustls::DigitallySignedStruct;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use sha2::{Digest, Sha256};

const DEFAULT_URL: &str = "https://git.neuf.wtf";

/// First set, non-empty variable of `names`.
fn env_any(names: &[&str]) -> Option<String> {
    names
        .iter()
        .find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty()))
}

fn account_name(
    cell: &'static std::sync::OnceLock<String>,
    var: &str,
    default: &str,
) -> &'static str {
    cell.get_or_init(|| env_any(&[var]).unwrap_or_else(|| default.into()))
}

fn leader_login() -> &'static str {
    static C: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    account_name(&C, "CS_TEST_GITEA_LEADER", "test1")
}

fn member1_login() -> &'static str {
    static C: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    account_name(&C, "CS_TEST_GITEA_MEMBER", "test2")
}

fn member2_login() -> &'static str {
    static C: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    account_name(&C, "CS_TEST_GITEA_MEMBER2", "test3")
}
/// Repository names are `centerstage-<band slug>`; bands are named `cs-m47-<tag>`.
const REPO_PREFIX: &str = "centerstage-cs-m47-";
const ACK: &str = "M47ACK ";
const CHILD_TIMEOUT: Duration = Duration::from_secs(90);

static SERIAL: Mutex<()> = Mutex::new(());

fn log(line: &str) {
    eprintln!("[m47] {line}");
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

// ------------------------------------------------------------------------------- host API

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

fn pinned_client(pin_hex: Option<&str>) -> Client {
    let Some(pin_hex) = pin_hex else {
        return Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap();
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
    Client::builder()
        .tls_backend_preconfigured(cfg)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap()
}

fn load_creds(path: &str) -> (HashMap<String, String>, String) {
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
    (passwords, client_id.expect("oauth_client_id line"))
}

/// Everything a test needs from the dev Gitea; removes its repositories and tokens when done
/// ([`Env::finish`]) or dropped (a failed test).
struct Env {
    base: String,
    client_id: String,
    /// `host[:port]=<sha256>` from `CS_DEV_TLS_PIN`, if set (also handed to child processes).
    pin_value: Option<String>,
    dev: DevTls,
    api: Client,
    passwords: HashMap<String, String>,
    tokens: HashMap<String, (u64, Secret)>,
    tag: String,
    cleaned: bool,
    _serial: MutexGuard<'static, ()>,
}

impl Env {
    /// `None` when the opt-in variable is not set.
    fn new(test: &str) -> Option<Env> {
        if env_any(&["CS_TEST_GITEA", "CS_HOST_DEV_GITEA"]).as_deref() != Some("1") {
            eprintln!("skipped {test}: set CS_TEST_GITEA=1 to run against a Gitea server");
            return None;
        }
        let Some(creds_path) = env_any(&["CS_TEST_GITEA_CREDS", "CS_HOST_DEV_GITEA_CREDS"]) else {
            eprintln!("skipped {test}: set CS_TEST_GITEA_CREDS to a credentials file");
            return None;
        };
        let serial = SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let url = env_any(&["CS_TEST_GITEA_URL", "CS_HOST_DEV_GITEA_URL"])
            .unwrap_or_else(|| DEFAULT_URL.into());
        let address = HostAddress::parse(&url).unwrap();
        let base = address.base_url();
        let pin_value = env_any(&[cs_app::dev_tls::DEV_TLS_PIN_ENV]);
        let dev = match &pin_value {
            Some(v) => DevTls::parse(v).unwrap(),
            None => DevTls::default(),
        };
        let pin_hex = pin_value
            .as_deref()
            .map(|v| v.rsplit_once('=').unwrap().1.trim().to_owned());
        let (passwords, client_id) = load_creds(&creds_path);
        let mut rnd = [0u8; 3];
        getrandom::fill(&mut rnd).unwrap();
        let tag: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
        let mut env = Env {
            base,
            client_id,
            pin_value,
            dev,
            api: pinned_client(pin_hex.as_deref()),
            passwords,
            tokens: HashMap::new(),
            tag,
            cleaned: false,
            _serial: serial,
        };
        let leftovers = env.delete_repos();
        log(&format!(
            "{test}: leftover m47 repositories deleted: {leftovers:?}"
        ));
        for user in [leader_login(), member1_login(), member2_login()] {
            if !env.passwords.contains_key(user) {
                eprintln!("{test}: no password for an account in the credentials file");
                continue;
            }
            let t = env.create_token(user);
            env.tokens.insert(user.to_owned(), t);
        }
        Some(env)
    }

    fn password(&self, user: &str) -> &str {
        self.passwords.get(user).expect("test user password")
    }

    fn create_token(&self, user: &str) -> (u64, Secret) {
        let r = self
            .api
            .post(format!("{}/api/v1/users/{user}/tokens", self.base))
            .basic_auth(user, Some(self.password(user)))
            .json(&serde_json::json!({
                "name": format!("cs-m47-{}", self.tag),
                "scopes": ["write:repository", "write:user"]
            }))
            .send()
            .expect("token request");
        assert_eq!(r.status().as_u16(), 201, "create a token for {user}");
        let v: serde_json::Value = r.json().expect("token json");
        (
            v["id"].as_u64().expect("token id"),
            Secret::new(v["sha1"].as_str().expect("token").to_owned()),
        )
    }

    fn token(&self, user: &str) -> Secret {
        self.tokens.get(user).expect("token").1.clone()
    }

    /// Names of the leader's repositories with the m47 prefix.
    fn list_repos(&self) -> Result<Vec<String>, String> {
        let mut names = Vec::new();
        for page in 1..=10 {
            let r = self
                .api
                .get(format!(
                    "{}/api/v1/user/repos?limit=50&page={page}",
                    self.base
                ))
                .basic_auth(leader_login(), Some(self.password(leader_login())))
                .send()
                .map_err(|e| format!("list repos: {e}"))?;
            if r.status().as_u16() != 200 {
                return Err(format!("list repos: HTTP {}", r.status()));
            }
            let repos: Vec<serde_json::Value> = r.json().map_err(|e| e.to_string())?;
            let n = repos.len();
            for repo in repos {
                let owner = repo["owner"]["login"].as_str().unwrap_or("");
                let name = repo["name"].as_str().unwrap_or("");
                if owner == leader_login() && name.starts_with(REPO_PREFIX) {
                    names.push(name.to_owned());
                }
            }
            if n < 50 {
                break;
            }
        }
        Ok(names)
    }

    fn delete_repos(&self) -> Vec<String> {
        let mut deleted = Vec::new();
        for name in self.list_repos().unwrap_or_default() {
            let d = self
                .api
                .delete(format!(
                    "{}/api/v1/repos/{}/{name}",
                    self.base,
                    leader_login()
                ))
                .basic_auth(leader_login(), Some(self.password(leader_login())))
                .send();
            match d {
                Ok(r) if r.status().as_u16() == 204 => deleted.push(name),
                Ok(r) => log(&format!("could not delete {name}: HTTP {}", r.status())),
                Err(e) => log(&format!("could not delete {name}: {e}")),
            }
        }
        deleted
    }

    /// Repositories of this run for the band slug `slug` (`<slug>` and `<slug>-<n>`).
    fn repos_for_slug(&self, slug: &str) -> Vec<String> {
        let exact = format!("centerstage-{slug}");
        self.list_repos()
            .expect("list repos")
            .into_iter()
            .filter(|n| {
                n == &exact
                    || n.strip_prefix(&format!("{exact}-"))
                        .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
            })
            .collect()
    }

    /// Deletes the repositories and tokens; `Err` lists what could not be removed.
    fn cleanup(&mut self) -> Result<(), String> {
        if self.cleaned {
            return Ok(());
        }
        self.cleaned = true;
        let mut problems = Vec::new();
        let deleted = self.delete_repos();
        log(&format!("repositories deleted at the end: {deleted:?}"));
        match self.list_repos() {
            Ok(rest) if rest.is_empty() => {}
            Ok(rest) => problems.push(format!("repositories left: {rest:?}")),
            Err(e) => problems.push(e),
        }
        for (user, (id, _)) in std::mem::take(&mut self.tokens) {
            let r = self
                .api
                .delete(format!("{}/api/v1/users/{user}/tokens/{id}", self.base))
                .basic_auth(&user, Some(self.password(&user)))
                .send();
            match r {
                Ok(r) if r.status().as_u16() == 204 => {}
                Ok(r) => problems.push(format!("token of {user}: HTTP {}", r.status())),
                Err(e) => problems.push(format!("token of {user}: {e}")),
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("; "))
        }
    }

    fn finish(mut self) {
        if let Err(e) = self.cleanup() {
            panic!("cleanup on the dev Gitea failed: {e}");
        }
    }

    fn rig(&self, login: &str) -> Rig {
        Rig::new(
            &self.base,
            &self.client_id,
            &self.dev,
            login,
            self.token(login),
        )
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        if !self.cleaned
            && let Err(e) = self.cleanup()
        {
            log(&format!("cleanup after a failure also failed: {e}"));
        }
    }
}

// ------------------------------------------------------------------- session and devices

/// A signed-in account with the host API and the Git transport (dev pin applied).
struct Rig {
    host: GiteaHost,
    account: Account,
    transport: Git2Transport,
}

impl Rig {
    fn new(base: &str, client_id: &str, dev: &DevTls, login: &str, token: Secret) -> Rig {
        let address = HostAddress::parse(base).unwrap();
        let tls = dev.tls_options(&address).unwrap();
        let host = GiteaHost::new(&address, &tls, client_id).unwrap();
        let store: Arc<dyn CredentialStore> = Arc::new(MemoryStore::new());
        let (account, user) = host.sign_in_with_token(token, store).unwrap();
        assert_eq!(user.login, login);
        let transport = dev.git_transport(&account, login).unwrap();
        Rig {
            host,
            account,
            transport,
        }
    }

    fn session(&self) -> HostSession<'_> {
        HostSession {
            host: &self.host,
            account: self.account.clone(),
            transport: &self.transport,
            remote_policy: RemotePolicy::HTTPS_ONLY,
        }
    }
}

/// One clone: a data directory and the account that uses it.
struct Node {
    login: &'static str,
    dir: PathBuf,
    rig: Rig,
}

impl Node {
    fn new(env: &Env, login: &'static str, dir: PathBuf) -> Node {
        Node {
            login,
            dir,
            rig: env.rig(login),
        }
    }

    fn lib(&self) -> Library {
        Library::open(&self.dir).expect("open library")
    }

    fn sync(&self, band: BandId) -> Result<SyncReport, SetupError> {
        let lib = self.lib();
        let id = lib.device_identity(band)?.expect("device identity");
        lib.sync_linked_band(band, &self.rig.session(), SyncOptions::new(&id, now()))
    }

    fn sync_ok(&self, band: BandId) -> SyncReport {
        self.sync(band)
            .unwrap_or_else(|e| panic!("sync of {}: {} ({e})", self.login, e.code()))
    }

    fn snapshot(&self, band: BandId) -> BandLibrary {
        let lib = self.lib();
        lib.sync_target(band)
            .snapshot()
            .expect("snapshot")
            .library
            .expect("band")
    }

    fn add_song(&self, band: BandId, title: &str) -> String {
        self.lib()
            .create_song(
                band,
                &SongInput {
                    title: title.into(),
                    ..SongInput::default()
                },
                "Standard",
            )
            .expect("create song")
            .value
            .id
    }

    fn rename(&self, band: BandId, song: &str, title: &str) {
        let lib = self.lib();
        let id = song.parse().expect("song id");
        let d = lib.song_detail(band, id).expect("detail");
        lib.update_song(
            band,
            id,
            &d.revision,
            &SongInput {
                title: title.into(),
                ..SongInput::default()
            },
        )
        .expect("update song");
    }

    fn delete_song(&self, band: BandId, song: &str) {
        let lib = self.lib();
        let id = song.parse().expect("song id");
        let d = lib.song_detail(band, id).expect("detail");
        lib.delete_song(band, id, &d.revision).expect("delete song");
    }

    fn titles(&self, band: BandId) -> Vec<String> {
        let mut t: Vec<String> = self
            .lib()
            .list_songs(band, None)
            .expect("songs")
            .into_iter()
            .map(|s| s.title)
            .collect();
        t.sort();
        t
    }

    fn song_id(&self, band: BandId, title: &str) -> String {
        self.lib()
            .list_songs(band, None)
            .expect("songs")
            .into_iter()
            .find(|s| s.title == title)
            .unwrap_or_else(|| panic!("song {title:?} on {}", self.login))
            .id
    }

    fn join(&self, link: &str, opts: &JoinOptions<'_>) -> Result<(), SetupError> {
        let invite = Invite::find_in(&format!("Join us: {link}")).expect("invite link");
        self.lib().join_band(&invite, &self.rig.session(), opts)?;
        Ok(())
    }

    fn pending(&self, band: BandId) -> usize {
        self.lib().pending_changes(band).expect("pending").len()
    }

    fn library_dir(&self, band: BandId) -> PathBuf {
        self.lib().band_library_dir(band)
    }
}

/// Libgit2 lock files in the clone's `.git` other than the OS-lock file of the sync.
fn stray_locks(library_dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "lock")
                && p.file_name().is_some_and(|n| n != "centerstage-sync.lock")
            {
                out.push(p.display().to_string());
            }
        }
    }
    let mut out = Vec::new();
    walk(&library_dir.join(".git"), &mut out);
    out
}

/// Rounds of sync over all nodes until they hold the same band, nothing is pending and
/// nothing waits for review.
fn converge(nodes: &[&Node], band: BandId) {
    for round in 1..=5 {
        for n in nodes {
            n.sync_ok(band);
        }
        let first = nodes[0].snapshot(band);
        let same = nodes.iter().all(|n| n.snapshot(band) == first);
        let idle = nodes.iter().all(|n| n.pending(band) == 0);
        if same && idle {
            log(&format!("converged after {round} round(s)"));
            return;
        }
    }
    let first = nodes[0].snapshot(band);
    for n in nodes {
        assert_eq!(n.snapshot(band), first, "{} did not converge", n.login);
        assert_eq!(n.pending(band), 0, "{} has pending changes", n.login);
    }
}

fn assert_clean(nodes: &[&Node], band: BandId) {
    for n in nodes {
        let locks = stray_locks(&n.library_dir(band));
        assert!(locks.is_empty(), "{}: stray lock files {locks:?}", n.login);
        let st = n.lib().sync_status(band).expect("status");
        assert!(!st.pending_changes, "{}: {st:?}", n.login);
    }
}

// ----------------------------------------------------------------------------- the world

/// A shared band with the leader and invited members who joined.
struct World {
    env: Env,
    _tmp: tempfile::TempDir,
    band: BandId,
    leader: Node,
    m1: Node,
    m2: Option<Node>,
    link1: String,
    #[allow(dead_code)]
    link2: Option<String>,
}

fn invite(env: &Env, leader: &Node, band: BandId, login: &str, name: &str) -> String {
    leader
        .lib()
        .invite_member(
            band,
            &leader.rig.session(),
            &InviteRequest {
                display_name: name.into(),
                login: login.into(),
                member_id: None,
                client_id: Some(env.client_id.clone()),
            },
            now(),
        )
        .expect("invite")
        .link
}

fn new_band(node: &Node, name: &str, song: &str) -> BandId {
    let created = node
        .lib()
        .create_band(
            &serde_json::from_value::<NewBand>(serde_json::json!({"name": name, "locale": "en"}))
                .unwrap(),
        )
        .expect("create band");
    let band = parse_band_id(&created.value.band_id).unwrap();
    node.add_song(band, song);
    band
}

fn world(env: Env, members: usize) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let slug = format!("cs-m47-{}", env.tag);
    let leader = Node::new(&env, leader_login(), tmp.path().join("leader"));
    let band = new_band(&leader, &slug, "Synthetic song A");
    leader
        .lib()
        .share_band(
            band,
            &leader.rig.session(),
            &ShareOptions {
                now_unix_s: now(),
                ..ShareOptions::default()
            },
        )
        .expect("share");
    let link1 = invite(&env, &leader, band, member1_login(), "Member One");
    let link2 = (members > 1).then(|| invite(&env, &leader, band, member2_login(), "Member Two"));
    leader.sync_ok(band);
    let join_opts = JoinOptions {
        now_unix_s: now(),
        ..JoinOptions::default()
    };
    let m1 = Node::new(&env, member1_login(), tmp.path().join("m1"));
    m1.join(&link1, &join_opts).expect("member1 joins");
    let m2 = link2.as_ref().map(|l| {
        let n = Node::new(&env, member2_login(), tmp.path().join("m2"));
        n.join(l, &join_opts).expect("member2 joins");
        n
    });
    assert_eq!(env.repos_for_slug(&slug).len(), 1, "one repository");
    World {
        env,
        _tmp: tmp,
        band,
        leader,
        m1,
        m2,
        link1,
        link2,
    }
}

// ------------------------------------------------------------------------ child process

#[derive(Clone, Copy)]
enum Kill<'a> {
    /// Kill when the child has reported this step (`setup:<Step>` / `sync:<Step>`).
    At(&'a str),
    /// Kill after this many milliseconds (if it is still running).
    AfterMs(u64),
}

struct ChildRun {
    killed: bool,
    finished_ok: bool,
    acks: Vec<String>,
    stderr: String,
}

#[derive(Default)]
struct ChildArgs<'a> {
    mode: &'a str,
    dir: Option<&'a Path>,
    login: &'a str,
    band: Option<BandId>,
    invite: Option<&'a str>,
}

fn run_child(env: &Env, a: &ChildArgs<'_>, kill: Kill<'_>) -> ChildRun {
    let token = env.token(a.login);
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--exact",
        "m47_child_entry",
        "--nocapture",
        "--test-threads=1",
    ])
    .env("CS_M47_CHILD", a.mode)
    .env("CS_M47_URL", &env.base)
    .env("CS_M47_CLIENT_ID", &env.client_id)
    .env("CS_M47_LOGIN", a.login)
    .env("CS_M47_TOKEN", token.expose())
    .env("CS_M47_DIR", a.dir.expect("dir"))
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    if let Some(pin) = &env.pin_value {
        cmd.env(cs_app::dev_tls::DEV_TLS_PIN_ENV, pin);
    }
    if let Some(b) = a.band {
        cmd.env("CS_M47_BAND", b.to_string());
    }
    if let Some(i) = a.invite {
        cmd.env("CS_M47_INVITE", i);
    }
    if let Kill::At(step) = kill {
        cmd.env("CS_M47_KILL_AT", step);
    }
    let mut child = cmd.spawn().expect("spawn child");
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let (tx, rx) = channel::<String>();
    let out = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if let Some(a) = line.strip_prefix(ACK) {
                let _ = tx.send(a.to_owned());
            }
        }
    });
    let err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let started = Instant::now();
    let mut acks = Vec::new();
    let mut killed = false;
    loop {
        let wait = match kill {
            Kill::AfterMs(ms) => Duration::from_millis(ms).saturating_sub(started.elapsed()),
            Kill::At(_) => CHILD_TIMEOUT.saturating_sub(started.elapsed()),
        };
        match rx.recv_timeout(wait) {
            Ok(line) => {
                let hit = matches!(kill, Kill::At(s) if s == line);
                acks.push(line);
                if hit {
                    let _ = child.kill();
                    killed = true;
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if child.try_wait().ok().flatten().is_none() {
                    let _ = child.kill();
                    killed = matches!(kill, Kill::AfterMs(_));
                }
                break;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().expect("wait for child");
    out.join().unwrap();
    // Anything acknowledged but not yet received.
    while let Ok(line) = rx.try_recv() {
        acks.push(line);
    }
    let stderr = err.join().unwrap().replace(token.expose(), "***");
    let finished_ok = !killed && status.success() && acks.last().is_some_and(|l| l == "done");
    ChildRun {
        killed,
        finished_ok,
        acks,
        stderr,
    }
}

fn ack(line: &str) {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{ACK}{line}").unwrap();
    out.flush().unwrap();
}

fn hang_if(kill_at: Option<&str>, step: &str) {
    ack(step);
    if kill_at == Some(step) {
        // The parent kills this process now; never run on.
        let until = Instant::now() + CHILD_TIMEOUT;
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// Entry of the child process (see the module documentation). A no-op in a normal run.
#[test]
fn m47_child_entry() {
    let Ok(mode) = std::env::var("CS_M47_CHILD") else {
        return;
    };
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("child needs {k}"));
    let dev = DevTls::from_env().unwrap();
    let login = var("CS_M47_LOGIN");
    let rig = Rig::new(
        &var("CS_M47_URL"),
        &var("CS_M47_CLIENT_ID"),
        &dev,
        &login,
        Secret::new(var("CS_M47_TOKEN")),
    );
    ack("init:signed-in");
    let lib = Library::open(Path::new(&var("CS_M47_DIR"))).unwrap();
    ack("init:library-open");
    let kill_at = std::env::var("CS_M47_KILL_AT").ok();
    let kill = kill_at.as_deref();
    let on_setup = |s: SetupStep| -> Result<(), SetupError> {
        hang_if(kill, &format!("setup:{s:?}"));
        Ok(())
    };
    let on_sync = |s: Step| -> Result<(), SyncError> {
        hang_if(kill, &format!("sync:{s:?}"));
        Ok(())
    };
    let session = rig.session();
    match mode.as_str() {
        "share" => {
            let band = parse_band_id(&var("CS_M47_BAND")).unwrap();
            lib.share_band(
                band,
                &session,
                &ShareOptions {
                    now_unix_s: now(),
                    on_step: Some(&on_setup),
                    sync_on_step: Some(&on_sync),
                    ..ShareOptions::default()
                },
            )
            .unwrap_or_else(|e| panic!("share: {} ({e})", e.code()));
        }
        "join" => {
            let invite = Invite::find_in(&var("CS_M47_INVITE")).unwrap();
            lib.join_band(
                &invite,
                &session,
                &JoinOptions {
                    now_unix_s: now(),
                    on_step: Some(&on_setup),
                    sync_on_step: Some(&on_sync),
                    ..JoinOptions::default()
                },
            )
            .unwrap_or_else(|e| panic!("join: {} ({e})", e.code()));
        }
        "sync" => {
            let band = parse_band_id(&var("CS_M47_BAND")).unwrap();
            let id = lib.device_identity(band).unwrap().unwrap();
            let mut opts = SyncOptions::new(&id, now());
            opts.on_step = Some(&on_sync);
            lib.sync_linked_band(band, &session, opts)
                .unwrap_or_else(|e| panic!("sync: {} ({e})", e.code()));
        }
        other => panic!("unknown child mode {other}"),
    }
    ack("done");
}

// ------------------------------------------------------------------------------- tests

/// Scenario 1: Leader + two members converge after concurrent edits: a different-versions item resolved
/// "keep both", and a removal stop resolved "restore".
#[test]
fn three_clones_converge_with_review_and_removal_stop() {
    let Some(env) = Env::new("three_clones") else {
        return;
    };
    if !env.tokens.contains_key(member2_login()) {
        eprintln!("skipped three_clones: needs three accounts (leader, member, member2)");
        return;
    }
    let t0 = Instant::now();
    let w = world(env, 2);
    let (band, leader, m1) = (w.band, &w.leader, &w.m1);
    let m2 = w.m2.as_ref().unwrap();
    let all = [leader, m1, m2];
    converge(&all, band);
    assert_eq!(leader.titles(band), vec!["Synthetic song A".to_owned()]);

    // Concurrent edits: leader and member1 rename the same song, member2 adds one.
    let song = leader.song_id(band, "Synthetic song A");
    leader.rename(band, &song, "Title from leader");
    m1.rename(band, &song, "Title from member1");
    m2.add_song(band, "Song from member2");
    for n in [leader, m1, m2, leader, m1, m2] {
        n.sync_ok(band);
    }
    let versions: Vec<_> = all
        .iter()
        .map(|n| n.lib().review_items(band).unwrap().versions.len())
        .collect();
    log(&format!(
        "different-versions items (leader, m1, m2): {versions:?}"
    ));
    assert!(
        versions.iter().any(|v| *v >= 1),
        "a different-versions item must exist somewhere: {versions:?}"
    );
    // Resolve on the first device that has the item: keep both.
    let resolver = all
        .iter()
        .find(|n| !n.lib().review_items(band).unwrap().versions.is_empty())
        .unwrap();
    let item = resolver
        .lib()
        .review_items(band)
        .unwrap()
        .versions
        .into_iter()
        .find(|v| v.record_id == song && v.field == "title")
        .expect("title item");
    assert!(item.can_keep_both);
    let res = resolver
        .lib()
        .resolve_versions(
            band,
            &item.id,
            VersionChoice::KeepBoth,
            Some("Copy of the other version"),
        )
        .expect("resolve keep both");
    assert!(res.copy.is_some());
    converge(&all, band);
    for n in all {
        assert!(
            n.lib().review_items(band).unwrap().versions.is_empty(),
            "{}: nothing left to review",
            n.login
        );
    }
    let titles = leader.titles(band);
    log(&format!("titles after keep both: {titles:?}"));
    assert_eq!(titles.len(), 3, "{titles:?}");
    assert!(titles.contains(&"Song from member2".to_owned()));
    assert!(titles.contains(&"Copy of the other version".to_owned()));
    assert!(
        titles.contains(&"Title from leader".to_owned())
            || titles.contains(&"Title from member1".to_owned())
    );

    // Removal stop: the leader creates 12 songs, everyone has them, the leader removes them.
    let ids: Vec<String> = (0..12)
        .map(|i| leader.add_song(band, &format!("Removal test {i}")))
        .collect();
    converge(&all, band);
    assert_eq!(m2.titles(band).len(), 15);
    for id in &ids {
        leader.delete_song(band, id);
    }
    leader.sync_ok(band);
    let r = m2.sync_ok(band);
    assert!(matches!(r.outcome, SyncOutcome::NeedsReview(_)), "{r:?}");
    let st = m2.lib().sync_status(band).unwrap();
    assert!(st.needs_review && st.review.removals_waiting, "{st:?}");
    let stop = m2.lib().review_items(band).unwrap().removals.expect("stop");
    assert_eq!(stop.removed.songs, 12);
    assert!(
        m2.lib()
            .resolve_removals(band, &stop.id, RemovalChoice::Restore)
            .unwrap()
    );
    converge(&all, band);
    for n in all {
        assert_eq!(n.titles(band).len(), 15, "{}: songs restored", n.login);
        let st = n.lib().sync_status(band).unwrap();
        assert!(!st.needs_review, "{}: {st:?}", n.login);
    }
    assert_clean(&all, band);
    log(&format!("three_clones: {:.1}s", t0.elapsed().as_secs_f64()));
    w.env.finish();
}

/// Moves a linked band's remote to a port nobody listens on (device DB and working copy), or
/// back. The clone address is stored with the band; this is how a host that stopped answering
/// looks to the app.
fn point_remote_at(node: &Node, band: BandId, from: &str, to: &str) {
    let lib_dir = node.library_dir(band);
    let db = node.dir.join("library.sqlite3");
    let conn = rusqlite::Connection::open(&db).expect("open library db");
    let (json, n): (String, usize) = {
        let json: String = conn
            .query_row(
                "SELECT remote FROM band_remotes WHERE band_id = ?1",
                [band.to_string()],
                |r| r.get(0),
            )
            .or_else(|_| {
                conn.query_row("SELECT remote FROM band_remotes", [], |r| {
                    r.get::<_, String>(0)
                })
            })
            .expect("band remote row");
        let n = json.matches(from).count();
        (json.replace(from, to), n)
    };
    assert!(n >= 1, "remote row mentions {from}");
    let updated = conn
        .execute("UPDATE band_remotes SET remote = ?1", [&json])
        .expect("update remote");
    assert_eq!(updated, 1);
    drop(conn);
    let repo = git2::Repository::open(&lib_dir).expect("open working copy");
    let url = repo
        .find_remote("origin")
        .unwrap()
        .url()
        .unwrap()
        .replace(from, to);
    repo.remote_set_url("origin", &url).unwrap();
}

/// Scenario 2: A member edits while the host is unreachable; the status says offline; the edit is
/// kept; the next sync converges.
#[test]
fn offline_member_edits_then_syncs_and_converges() {
    let Some(env) = Env::new("offline") else {
        return;
    };
    let t0 = Instant::now();
    let w = world(env, 1);
    let (band, leader, m1) = (w.band, &w.leader, &w.m1);
    converge(&[leader, m1], band);

    m1.add_song(band, "Edit while offline");
    leader.add_song(band, "Edit by leader meanwhile");
    leader.sync_ok(band);
    let host_port = w.env.base.trim_start_matches("https://").to_owned();
    let (good, bad) = (
        host_port.clone(),
        host_port
            .rsplit_once(':')
            .map_or_else(|| format!("{host_port}:1"), |(h, _)| format!("{h}:1")),
    );
    point_remote_at(m1, band, &good, &bad);

    for attempt in 1..=2u32 {
        let t = Instant::now();
        let e = m1.sync(band).expect_err("host is unreachable");
        log(&format!(
            "offline attempt {attempt}: code {} after {:.1}s",
            e.code(),
            t.elapsed().as_secs_f64()
        ));
        assert_eq!(e.code(), "offline", "{e}");
        let st = m1.lib().sync_status(band).unwrap();
        assert_eq!(st.last_error.as_deref(), Some("offline"), "{st:?}");
        assert_eq!(st.consecutive_failures, attempt, "{st:?}");
        assert!(st.pending_changes, "the edit is still pending: {st:?}");
        assert!(st.last_success_ms.is_some());
    }
    assert!(m1.titles(band).contains(&"Edit while offline".to_owned()));
    assert!(stray_locks(&m1.library_dir(band)).is_empty());

    point_remote_at(m1, band, &bad, &good);
    converge(&[leader, m1], band);
    let st = m1.lib().sync_status(band).unwrap();
    assert_eq!(st.last_error, None, "{st:?}");
    assert_eq!(st.consecutive_failures, 0);
    let titles = leader.titles(band);
    assert!(
        titles.contains(&"Edit while offline".to_owned()),
        "{titles:?}"
    );
    assert!(titles.contains(&"Edit by leader meanwhile".to_owned()));
    assert_clean(&[leader, m1], band);
    log(&format!("offline: {:.1}s", t0.elapsed().as_secs_f64()));
    w.env.finish();
}

/// Scenario 3a: A share killed after each recorded step (and inside the upload sync) resumes, creates
/// exactly one repository, keeps every edit and a member joins the converged library.
#[test]
fn share_killed_at_every_step_resumes_and_converges() {
    let Some(env) = Env::new("share_kills") else {
        return;
    };
    let t0 = Instant::now();
    let tmp = tempfile::tempdir().unwrap();
    let points = [
        "setup:NameChosen",
        "setup:Created",
        "setup:Protected",
        "setup:MemberReady",
        "sync:LocalCommitted",
        "sync:Pushed",
        "setup:Uploaded",
    ];
    for (i, point) in points.iter().enumerate() {
        let t = Instant::now();
        let slug = format!("cs-m47-{}-s{i}", env.tag);
        let leader = Node::new(&env, leader_login(), tmp.path().join(format!("l{i}")));
        let band = new_band(&leader, &slug, &format!("Edit before share {i}"));
        let run = run_child(
            &env,
            &ChildArgs {
                mode: "share",
                dir: Some(&leader.dir),
                login: leader_login(),
                band: Some(band),
                ..ChildArgs::default()
            },
            Kill::At(point),
        );
        assert!(
            run.killed,
            "{point}: not reached: {:?} {}",
            run.acks, run.stderr
        );
        // Reopen: the interrupted setup is recorded and resumable; the edit is there.
        let st = leader
            .lib()
            .setup_status(band)
            .unwrap()
            .expect("setup recorded");
        assert!(st.resumable && st.kind == "share", "{st:?}");
        leader.add_song(band, &format!("Edit while interrupted {i}"));
        let linked = leader
            .lib()
            .share_band(
                band,
                &leader.rig.session(),
                &ShareOptions {
                    now_unix_s: now(),
                    ..ShareOptions::default()
                },
            )
            .unwrap_or_else(|e| panic!("{point}: resume: {} ({e})", e.code()));
        assert_eq!(linked.remote.name, format!("centerstage-{slug}"));
        assert!(leader.lib().setup_status(band).unwrap().is_none());
        assert_eq!(
            env.repos_for_slug(&slug).len(),
            1,
            "{point}: exactly one repository"
        );
        // A member joins: the band library holds both edits.
        let link = invite(&env, &leader, band, member1_login(), "Member One");
        leader.sync_ok(band);
        let m1 = Node::new(&env, member1_login(), tmp.path().join(format!("m{i}")));
        m1.join(
            &link,
            &JoinOptions {
                now_unix_s: now(),
                ..JoinOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{point}: join: {} ({e})", e.code()));
        converge(&[&leader, &m1], band);
        let titles = m1.titles(band);
        assert!(
            titles.contains(&format!("Edit before share {i}")),
            "{titles:?}"
        );
        assert!(
            titles.contains(&format!("Edit while interrupted {i}")),
            "{titles:?}"
        );
        assert_clean(&[&leader, &m1], band);
        log(&format!(
            "share killed after {point}: resumed and converged in {:.1}s",
            t.elapsed().as_secs_f64()
        ));
    }
    log(&format!("share_kills: {:.1}s", t0.elapsed().as_secs_f64()));
    env.finish();
}

/// Scenario 3b: A join killed after each recorded step resumes with the same invite; the member's edit
/// made while interrupted survives and everybody converges.
#[test]
fn join_killed_at_every_step_resumes_and_converges() {
    let Some(env) = Env::new("join_kills") else {
        return;
    };
    let t0 = Instant::now();
    let w = world(env, 1);
    let (band, leader) = (w.band, &w.leader);
    converge(&[leader, &w.m1], band);
    let points = [
        ("setup:SignedIn", true),
        ("sync:Fetched", true),
        ("sync:Published", false),
        ("sync:Materialized", false),
        ("setup:Downloaded", true),
    ];
    let tmp = tempfile::tempdir().unwrap();
    for (i, (point, required)) in points.iter().enumerate() {
        let t = Instant::now();
        let m = Node::new(&w.env, member1_login(), tmp.path().join(format!("j{i}")));
        let run = run_child(
            &w.env,
            &ChildArgs {
                mode: "join",
                dir: Some(&m.dir),
                login: member1_login(),
                invite: Some(&w.link1),
                ..ChildArgs::default()
            },
            Kill::At(point),
        );
        if !run.killed {
            assert!(
                !required,
                "{point}: not reached: {:?} {}",
                run.acks, run.stderr
            );
            log(&format!(
                "join: step {point} not reached by this join ({:?})",
                run.acks
            ));
            continue;
        }
        let lib = m.lib();
        assert!(lib.join_resumable(band).unwrap(), "{point}: join resumable");
        let st = lib.setup_status(band).unwrap();
        log(&format!("join killed after {point}: setup {st:?}"));
        drop(lib);
        // After the download the band is already usable: edit while the join is unfinished.
        let edited = m.lib().list_songs(band, None).is_ok();
        let edit_title = format!("Member edit during join {i}");
        if edited && *point == "setup:Downloaded" {
            m.add_song(band, &edit_title);
        }
        m.join(
            &w.link1,
            &JoinOptions {
                now_unix_s: now(),
                ..JoinOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{point}: resume: {} ({e})", e.code()));
        assert!(m.lib().setup_status(band).unwrap().is_none());
        if *point != "setup:Downloaded" {
            m.add_song(band, &edit_title);
        }
        converge(&[leader, &m], band);
        assert!(
            leader.titles(band).contains(&edit_title),
            "{point}: edit kept"
        );
        assert_clean(&[leader, &m], band);
        log(&format!(
            "join killed after {point}: resumed and converged in {:.1}s",
            t.elapsed().as_secs_f64()
        ));
    }
    log(&format!("join_kills: {:.1}s", t0.elapsed().as_secs_f64()));
    w.env.finish();
}

/// Scenario 3c: A member's sync (with local edits, diverged from the leader) killed after each sync
/// step and at fixed times: reopen, local edits still there, resync converges.
#[test]
fn sync_killed_at_every_step_and_at_random_times_converges() {
    let Some(env) = Env::new("sync_kills") else {
        return;
    };
    let t0 = Instant::now();
    let w = world(env, 1);
    let (band, leader, m1) = (w.band, &w.leader, &w.m1);
    converge(&[leader, m1], band);
    let steps = [
        "sync:LocalCommitted",
        "sync:Fetched",
        "sync:MergeCommitted",
        "sync:Published",
        "sync:Materialized",
        "sync:Pushed",
        "sync:OutboxCleared",
    ];
    let mut kills: Vec<(String, Kill<'_>)> = steps
        .iter()
        .map(|s| ((*s).to_owned(), Kill::At(s)))
        .collect();
    for ms in [20u64, 80, 200, 450, 900, 1800] {
        kills.push((format!("after {ms} ms"), Kill::AfterMs(ms)));
    }
    let mut killed_count = 0;
    for (i, (name, kill)) in kills.iter().enumerate() {
        let t = Instant::now();
        let (lt, mt) = (format!("Leader edit {i}"), format!("Member edit {i}"));
        leader.add_song(band, &lt);
        leader.sync_ok(band);
        m1.add_song(band, &mt);
        let run = run_child(
            &w.env,
            &ChildArgs {
                mode: "sync",
                dir: Some(&m1.dir),
                login: member1_login(),
                band: Some(band),
                ..ChildArgs::default()
            },
            *kill,
        );
        match kill {
            Kill::At(_) => assert!(
                run.killed,
                "{name}: not reached: {:?} {}",
                run.acks, run.stderr
            ),
            Kill::AfterMs(_) => {
                assert!(
                    run.killed || run.finished_ok,
                    "{name}: neither killed nor finished: {} {}",
                    run.acks.join(","),
                    run.stderr
                );
            }
        }
        if run.killed {
            killed_count += 1;
        }
        assert!(m1.titles(band).contains(&mt), "{name}: local edit kept");
        m1.sync_ok(band);
        converge(&[leader, m1], band);
        for n in [leader, m1] {
            let titles = n.titles(band);
            assert!(
                titles.contains(&lt) && titles.contains(&mt),
                "{name}: {titles:?}"
            );
        }
        assert_clean(&[leader, m1], band);
        log(&format!(
            "sync killed ({name}): {}; converged in {:.1}s",
            if run.killed { "killed" } else { "had finished" },
            t.elapsed().as_secs_f64()
        ));
    }
    log(&format!(
        "sync_kills: {killed_count}/{} runs killed in flight, {:.1}s",
        kills.len(),
        t0.elapsed().as_secs_f64()
    ));
    assert!(killed_count >= steps.len());
    w.env.finish();
}

/// Scenario 4: A stopped join, discarded with `discard_setup`, can be joined again, at three different
/// points; the member edits and everybody converges.
#[test]
fn stopped_join_discarded_then_joined_again() {
    let Some(env) = Env::new("discard") else {
        return;
    };
    let t0 = Instant::now();
    let w = world(env, 1);
    let (band, leader) = (w.band, &w.leader);
    converge(&[leader, &w.m1], band);
    let tmp = tempfile::tempdir().unwrap();

    #[derive(Clone, Copy)]
    enum Stop {
        Setup(SetupStep),
        Sync(Step),
    }
    let cases = [
        ("after SignedIn", Stop::Setup(SetupStep::SignedIn)),
        ("at Fetched", Stop::Sync(Step::Fetched)),
        ("after Downloaded", Stop::Setup(SetupStep::Downloaded)),
    ];
    for (i, (name, stop)) in cases.iter().enumerate() {
        let m = Node::new(&w.env, member1_login(), tmp.path().join(format!("d{i}")));
        let on_setup = |s: SetupStep| -> Result<(), SetupError> {
            match stop {
                Stop::Setup(x) if *x == s => Err(SetupError::Interrupted(s)),
                _ => Ok(()),
            }
        };
        let on_sync = |s: Step| -> Result<(), SyncError> {
            match stop {
                Stop::Sync(x) if *x == s => Err(SyncError::Cancelled),
                _ => Ok(()),
            }
        };
        let r = m.join(
            &w.link1,
            &JoinOptions {
                now_unix_s: now(),
                on_step: Some(&on_setup),
                sync_on_step: Some(&on_sync),
                ..JoinOptions::default()
            },
        );
        assert!(r.is_err(), "{name}: join must stop");
        let st = m.lib().setup_status(band).unwrap().expect("setup recorded");
        // Stop it from the UI: stopped, kept; then discard it.
        let c = m.lib().cancel_setup(band).unwrap().expect("cancelled");
        assert_eq!(c.kind, "join");
        assert!(m.lib().setup_status(band).unwrap().unwrap().stopped);
        let d = m.lib().discard_setup(band).unwrap().expect("discarded");
        log(&format!(
            "discard {name}: step {:?}, resumable after discard: {}",
            st.step, d.resumable
        ));
        assert!(
            m.lib().setup_status(band).unwrap().is_none(),
            "{name}: setup gone"
        );
        // Join again with the same invite.
        m.join(
            &w.link1,
            &JoinOptions {
                now_unix_s: now(),
                ..JoinOptions::default()
            },
        )
        .unwrap_or_else(|e| panic!("{name}: join again: {} ({e})", e.code()));
        assert!(
            m.lib().band_remote(band).unwrap().is_some(),
            "{name}: linked"
        );
        let title = format!("Member edit after rejoin {i}");
        m.add_song(band, &title);
        converge(&[leader, &m], band);
        assert!(leader.titles(band).contains(&title));
        assert_clean(&[leader, &m], band);
    }
    log(&format!("discard: {:.1}s", t0.elapsed().as_secs_f64()));
    w.env.finish();
}

/// Sanity of the harness itself without a server: the child entry is a no-op in a normal run
/// and the stray-lock scan finds only libgit2 lock files.
#[test]
fn harness_helpers_work_without_a_server() {
    let tmp = tempfile::tempdir().unwrap();
    let git = tmp.path().join(".git");
    std::fs::create_dir_all(git.join("refs/heads")).unwrap();
    std::fs::write(git.join("centerstage-sync.lock"), "").unwrap();
    assert!(stray_locks(tmp.path()).is_empty());
    std::fs::write(git.join("refs/heads/main.lock"), "").unwrap();
    assert_eq!(stray_locks(tmp.path()).len(), 1);
}
