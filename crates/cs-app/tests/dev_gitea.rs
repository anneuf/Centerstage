//! Share, invite, join and sync against a Gitea server (opt-in). M4.4, ADR-0019 section 7.
//!
//! Runs against the public beta server https://git.neuf.wtf by default, or any Gitea 1.25 or
//! newer that has a public OAuth client. Without the opt-in switch the test returns at once.
//!
//! ```text
//! CS_TEST_GITEA=1 CS_TEST_GITEA_CREDS=/path/to/creds.txt \
//!   cargo test -p cs-app --test dev_gitea -- --nocapture
//! ```
//!
//! Environment: `CS_TEST_GITEA=1` (alias `CS_HOST_DEV_GITEA=1`) enables the test;
//! `CS_TEST_GITEA_URL` (alias `CS_HOST_DEV_GITEA_URL`) overrides the server;
//! `CS_TEST_GITEA_CREDS` (alias `CS_HOST_DEV_GITEA_CREDS`) is the credentials file and has no
//! default (the test skips without it); `CS_TEST_GITEA_LEADER` and `CS_TEST_GITEA_MEMBER` name the
//! two accounts (defaults `test1`, `test2`). `CS_DEV_TLS_PIN` (a SHA-256 certificate fingerprint,
//! optionally `host[:port]=<hex>`) is only for servers with a self-signed certificate.
//!
//! The credentials file has lines `<login> <password>` and `oauth_client_id <id>`.
//! The leader creates a band, shares it (`centerstage-cs-m4-<random>`), invites the member, who
//! joins from the invite link; both edit and sync once each way. Sign-in uses personal access
//! tokens created for the run with the passwords and deleted at the end; the OAuth browser flow
//! itself is covered by `cs-host`'s test. Passwords and tokens are never printed. Repositories
//! named `centerstage-cs-m4-*` of the leader are deleted at the start and the end.
#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

use std::collections::HashMap;
use std::sync::Arc;

use cs_app::bands::NewBand;
use cs_app::edit::SongInput;
use cs_app::invite::Invite;
use cs_app::library::{Library, parse_band_id};
use cs_app::sharing::{HostSession, InviteRequest, JoinOptions, ShareOptions, git_transport};
use cs_host::{CredentialStore, GiteaHost, HostAddress, MemoryStore, Secret, TlsOptions};
use cs_sync::{LocalLibrary, RemotePolicy, SyncOptions};
use reqwest::blocking::Client;
use rustls::DigitallySignedStruct;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use sha2::{Digest, Sha256};

const DEFAULT_URL: &str = "https://git.neuf.wtf";
const PREFIX: &str = "centerstage-cs-m4-";

/// First set variable of `names`.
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

fn client() -> Client {
    let Some(pin_hex) = dev_pin() else {
        return Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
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
        .build()
        .unwrap()
}

/// A personal access token for `user` (basic auth with the password); returns (id, token).
fn create_token(base: &str, user: &str, password: &str, name: &str) -> (u64, Secret) {
    let r = client()
        .post(format!("{base}/api/v1/users/{user}/tokens"))
        .basic_auth(user, Some(password))
        .json(&serde_json::json!({"name": name, "scopes": ["write:repository", "write:user"]}))
        .send()
        .expect("token request");
    assert_eq!(r.status().as_u16(), 201, "create a token for {user}");
    let v: serde_json::Value = r.json().expect("token json");
    (
        v["id"].as_u64().expect("token id"),
        Secret::new(v["sha1"].as_str().expect("token").to_owned()),
    )
}

fn delete_token(base: &str, user: &str, password: &str, id: u64) {
    let r = client()
        .delete(format!("{base}/api/v1/users/{user}/tokens/{id}"))
        .basic_auth(user, Some(password))
        .send()
        .expect("delete token");
    assert_eq!(r.status().as_u16(), 204, "delete the token of {user}");
}

fn delete_test_repos(base: &str, leader: &str, user: &str, password: &str) -> Vec<String> {
    let c = client();
    let r = c
        .get(format!("{base}/api/v1/user/repos?limit=50"))
        .basic_auth(user, Some(password))
        .send()
        .expect("list repos");
    assert_eq!(r.status().as_u16(), 200);
    let repos: Vec<serde_json::Value> = r.json().unwrap();
    let mut deleted = Vec::new();
    for repo in repos {
        let owner = repo["owner"]["login"].as_str().unwrap_or("");
        let name = repo["name"].as_str().unwrap_or("");
        if owner == leader && name.starts_with(PREFIX) {
            let d = c
                .delete(format!("{base}/api/v1/repos/{owner}/{name}"))
                .basic_auth(user, Some(password))
                .send()
                .expect("delete repo");
            assert_eq!(d.status().as_u16(), 204, "delete {name}");
            deleted.push(name.to_owned());
        }
    }
    deleted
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

#[test]
fn dev_gitea_leader_shares_member_joins_both_sync() {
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
    let (leader_login, member_login) = (leader_login.as_str(), member_login.as_str());
    let address = HostAddress::parse(&base_input).unwrap();
    let base = address.base_url();
    let authority = base
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    let pin = dev_pin();
    let tls = match &pin {
        Some(p) => TlsOptions::system().pin_certificate(p).unwrap(),
        None => TlsOptions::system(),
    };
    let host = GiteaHost::new(&address, &tls, &creds.client_id).unwrap();
    let pw_leader = creds
        .passwords
        .get(leader_login)
        .expect("leader password")
        .clone();
    let pw_member = creds
        .passwords
        .get(member_login)
        .expect("member password")
        .clone();

    let leftovers = delete_test_repos(&base, leader_login, leader_login, &pw_leader);
    eprintln!("leftover test repositories deleted at start: {leftovers:?}");

    let mut rnd = [0u8; 4];
    getrandom::fill(&mut rnd).unwrap();
    let tag: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
    let (leader_token_id, leader_token) =
        create_token(&base, leader_login, &pw_leader, &format!("cs-m4-app-{tag}"));
    let (member_token_id, member_token) =
        create_token(&base, member_login, &pw_member, &format!("cs-m4-app-{tag}"));

    let tmp = tempfile::tempdir().unwrap();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let store: Arc<dyn CredentialStore> = Arc::new(MemoryStore::new());
        let (leader_acc, leader_user) = host
            .sign_in_with_token(leader_token.clone(), store.clone())
            .unwrap();
        let (member_acc, member_user) = host
            .sign_in_with_token(member_token.clone(), store)
            .unwrap();
        assert_eq!(leader_user.login, leader_login);
        assert_eq!(member_user.login, member_login);
        let pinned = |t: cs_sync::Git2Transport| match &pin {
            Some(p) => t.pin_certificate(&authority, p).unwrap(),
            None => t,
        };
        let t_leader = pinned(git_transport(&leader_acc, leader_login));
        let t_member = pinned(git_transport(&member_acc, member_login));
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

        // Leader: a new band with a song, shared.
        let alice = Library::open(&tmp.path().join("l")).unwrap();
        let created = alice
            .create_band(
                &serde_json::from_value::<NewBand>(
                    serde_json::json!({"name": format!("cs-m4-{tag}"), "locale": "en"}),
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
        eprintln!(
            "shared as {} (protected: {:?})",
            linked.remote.full_name(),
            linked.protected
        );
        assert_eq!(linked.remote.name, format!("{PREFIX}{tag}"));

        // Invite member1 (may have private visibility: the fallback path), sync, join.
        let found = alice.find_host_user(&leader, member_login).unwrap();
        eprintln!("find_host_user({member_login}) found: {}", found.is_some());
        let inv = alice
            .invite_member(
                band,
                &leader,
                &InviteRequest {
                    display_name: "Member One".into(),
                    login: member_login.into(),
                    member_id: None,
                    client_id: Some(creds.client_id.clone()),
                },
                now(),
            )
            .unwrap();
        assert!(inv.access_effective);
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

        // Both edit and sync once each way.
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
        assert_eq!(la, lb, "converged");
        assert_eq!(la.songs.len(), 2);
        assert!(alice.pending_changes(band).unwrap().is_empty());
        assert!(bob.pending_changes(band).unwrap().is_empty());
        eprintln!(
            "converged: {} songs, {} members",
            la.songs.len(),
            la.members.len()
        );
    }));

    let deleted = delete_test_repos(&base, leader_login, leader_login, &pw_leader);
    eprintln!("test repositories deleted at the end: {deleted:?}");
    delete_token(&base, leader_login, &pw_leader, leader_token_id);
    delete_token(&base, member_login, &pw_member, member_token_id);
    if let Err(p) = outcome {
        std::panic::resume_unwind(p);
    }
    assert!(deleted.iter().any(|d| d.starts_with(PREFIX)));
}
