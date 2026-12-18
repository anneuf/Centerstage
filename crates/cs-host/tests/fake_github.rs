//! cs-host against a fake GitHub (website + API under `/api/v3` on 127.0.0.1, plain HTTP –
//! development builds only): probe, device flow and its edge cases, refresh, the 401 path,
//! API calls with invitations, rulesets, redaction, rate limits.
#![allow(clippy::unwrap_used)] // tests: a panic is the failure report

#[path = "support/fake_github.rs"]
mod fake;

use cs_host::github::{self, GITHUB_APP_CLIENT_ID};
use cs_host::{
    Account, CollaboratorAdded, CredentialKey, CredentialStore, DeviceFlowOptions, GitHost,
    GitHubEndpoints, GitHubHost, HostAddress, HostError, HostKind, MemoryStore, Permission,
    RepoRef, Secret, TlsOptions, TokenRefresher,
};
use fake::{CLIENT_ID, DeviceMode, LEADER, MEMBER, OTHER, RefreshMode, Server, USER_CODE};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const UNIT: Duration = Duration::from_millis(10);

fn opts() -> DeviceFlowOptions {
    DeviceFlowOptions {
        time_unit: UNIT,
        ..DeviceFlowOptions::default()
    }
}

fn host(server: &Server) -> GitHubHost {
    GitHubHost::new(&server.endpoints, &TlsOptions::system(), CLIENT_ID).unwrap()
}

fn sign_in(server: &Server, user: u64, store: Arc<dyn CredentialStore>) -> (GitHubHost, Account) {
    server.st().device_user = user;
    let h = host(server);
    let pending = h.start_device_sign_in(&opts()).unwrap();
    let (account, u) = h
        .finish_device_sign_in(pending, &AtomicBool::new(false), store)
        .unwrap();
    assert_eq!(u.id, user);
    (h, account)
}

fn session(server: &Server, user: u64) -> (GitHubHost, Account) {
    sign_in(server, user, Arc::new(MemoryStore::new()))
}

#[test]
fn probe_endpoints_and_configuration() {
    let server = fake::start(Some(28_800));
    let p = github::probe(&server.endpoints, &TlsOptions::system()).unwrap();
    assert_eq!(p.address, server.web);
    assert_eq!(p.device_code_endpoint, server.web.url("/login/device/code"));

    // github.com only for now; the API never on a third host.
    let gh = HostAddress::parse("github.com").unwrap();
    assert!(GitHubEndpoints::is_github_com(&gh));
    let e = GitHubEndpoints::for_address(&gh).unwrap();
    assert_eq!(e.api().base_url(), "https://api.github.com");
    assert_eq!(e.web().origin(), "https://github.com");
    assert!(matches!(
        GitHubEndpoints::for_address(&HostAddress::parse("ghe.example.org").unwrap()),
        Err(HostError::Unsupported(_))
    ));
    assert!(
        GitHubEndpoints::custom(gh.clone(), HostAddress::parse("api.evil.example").unwrap())
            .is_err()
    );

    // The built-in client ID is a placeholder until the owner registers the app.
    if GITHUB_APP_CLIENT_ID.is_empty() {
        let e = GitHubHost::github_com(&TlsOptions::system()).unwrap_err();
        assert!(matches!(e, HostError::NotConfigured(_)), "{e:?}");
        assert!(e.to_string().contains("not configured"));
    }
    assert!(matches!(
        GitHubHost::new(&server.endpoints, &TlsOptions::system(), "bad id/../"),
        Err(HostError::InvalidInput(_))
    ));
    let h = host(&server);
    assert_eq!(h.kind(), HostKind::GitHub);
    assert_eq!(h.address(), &server.web);
    assert!(
        h.applications_page()
            .ends_with("/settings/apps/authorizations")
    );
    assert!(
        h.clone()
            .oauth_app()
            .applications_page()
            .ends_with("/settings/applications")
    );
}

#[test]
fn device_flow_honours_interval_and_slow_down_and_stores_the_credential() {
    let server = fake::start(Some(28_800));
    server.st().device_script.extend([
        "authorization_pending",
        "slow_down",
        "authorization_pending",
        "http_500",
    ]);
    let h = host(&server);
    let started = Instant::now();
    let pending = h.start_device_sign_in(&opts()).unwrap();
    assert_eq!(pending.user_code(), USER_CODE);
    assert_eq!(pending.verification_uri(), server.web.url("/login/device"));
    assert_eq!(pending.interval_secs(), 5);
    assert!(pending.expires_in() > Duration::from_secs(8));
    let dbg = format!("{pending:?}");
    assert!(
        !dbg.contains("devicecode") && !dbg.contains(USER_CODE),
        "{dbg}"
    );

    let store = Arc::new(MemoryStore::new());
    let (account, user) = h
        .finish_device_sign_in(pending, &AtomicBool::new(false), store.clone())
        .unwrap();
    assert_eq!(user.login, "cs-leader");
    assert_eq!(user.full_name, "Lea Leader");

    let polls = server.st().polls.clone();
    assert_eq!(polls.len(), 5);
    let gap = |i: usize| polls[i] - if i == 0 { started } else { polls[i - 1] };
    assert!(gap(0) >= UNIT * 5, "first poll after the interval");
    assert!(gap(1) >= UNIT * 5);
    assert!(gap(2) >= UNIT * 10, "slow_down adds 5 s: {:?}", gap(2));
    assert!(gap(3) >= UNIT * 10, "the slower interval stays");
    assert!(
        gap(4) >= UNIT * 20,
        "a server error backs off: {:?}",
        gap(4)
    );

    let key = CredentialKey::new(&server.web, LEADER);
    assert_eq!(account.key(), &key);
    let cred = store.load(&key).unwrap().unwrap();
    assert!(cred.access_token.expose().starts_with("ghu_"));
    assert!(cred.refresh_token.is_some());
    assert!(cred.expires_at.is_some());
    assert_eq!(account.call(|t| h.current_user(t)).unwrap().id, LEADER);
    assert_eq!(server.st().web_auth_headers, 0, "no token to the website");
}

#[test]
fn device_flow_edge_cases() {
    let server = fake::start(Some(28_800));
    let h = host(&server);
    let wait = |h: &GitHubHost| {
        let mut p = h.start_device_sign_in(&opts()).unwrap();
        h.wait_for_token(&mut p, &AtomicBool::new(false))
    };

    server
        .st()
        .device_script
        .extend(["authorization_pending", "access_denied"]);
    assert_eq!(wait(&h).unwrap_err(), HostError::SignInDenied);

    server.st().device_script.extend(["expired_token"]);
    assert_eq!(wait(&h).unwrap_err(), HostError::SignInTimedOut);

    // The code expires locally (3 units) before the first poll is due (5 units).
    server.st().device_expires_in = 3;
    assert_eq!(wait(&h).unwrap_err(), HostError::SignInTimedOut);
    server.st().device_expires_in = 900;

    // A timeout shorter than the code's lifetime.
    let short = DeviceFlowOptions {
        timeout: Duration::from_millis(120),
        time_unit: UNIT,
    };
    server
        .st()
        .device_script
        .extend(["authorization_pending"; 50]);
    let mut p = h.start_device_sign_in(&short).unwrap();
    assert_eq!(
        h.wait_for_token(&mut p, &AtomicBool::new(false))
            .unwrap_err(),
        HostError::SignInTimedOut
    );

    // Cancel while waiting.
    let mut p = h.start_device_sign_in(&opts()).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(80));
        c2.store(true, Ordering::SeqCst);
    });
    let started = Instant::now();
    assert_eq!(
        h.wait_for_token(&mut p, &cancel).unwrap_err(),
        HostError::Cancelled
    );
    assert!(started.elapsed() < Duration::from_secs(2));
    t.join().unwrap();
    server.st().device_script.clear();

    // Registration problems are "not configured".
    server.st().device_mode = DeviceMode::Disabled;
    assert!(matches!(
        h.start_device_sign_in(&opts()),
        Err(HostError::NotConfigured(_))
    ));
    server.st().device_mode = DeviceMode::Normal;
    let unknown = GitHubHost::new(&server.endpoints, &TlsOptions::system(), "Iv1.unknown").unwrap();
    assert!(matches!(
        unknown.start_device_sign_in(&opts()),
        Err(HostError::NotConfigured(_))
    ));

    // A verification page on another site is refused (the user would type the code there).
    server.st().device_mode = DeviceMode::ForeignUri;
    assert!(matches!(
        h.start_device_sign_in(&opts()),
        Err(HostError::UnexpectedResponse(_))
    ));
}

#[test]
fn refresh_rotates_and_a_required_secret_is_reported() {
    let server = fake::start(Some(60)); // within the 5 minute margin
    let store = Arc::new(MemoryStore::new());
    let (h, account) = sign_in(&server, LEADER, store.clone());
    let before = account.credential().unwrap();
    let t = account.access_token().unwrap();
    assert_ne!(t, before.access_token);
    assert_eq!(server.st().refreshes, 1);
    let after = account.credential().unwrap();
    assert_eq!(after.access_token, t, "new pair stored before use");
    assert_ne!(after.refresh_token, before.refresh_token);

    // A used (rotated) refresh token: sign in again; nothing of it in the error.
    let e = h
        .refresh(before.refresh_token.as_ref().unwrap())
        .unwrap_err();
    assert_eq!(e, HostError::SignInRequired);

    // GitHub wants the client secret (V4): a distinct error; the still valid token is used.
    server.st().refresh_mode = RefreshMode::NeedsSecret;
    let current = account.credential().unwrap().access_token;
    assert_eq!(
        account.refresh_after(&current).unwrap_err(),
        HostError::RefreshNeedsClientSecret
    );
    assert_eq!(account.access_token().unwrap(), current);
}

#[test]
fn a_revoked_token_is_refreshed_once_on_401() {
    let server = fake::start(Some(28_800));
    let (h, account) = session(&server, LEADER);
    let old = account.credential().unwrap().access_token;
    server.st().tokens.remove(old.expose());
    let me = account.call(|t| h.current_user(t)).unwrap();
    assert_eq!(me.id, LEADER);
    assert_eq!(server.st().refreshes, 1);

    // Non-expiring tokens (no refresh token): a 401 means sign in again.
    let server = fake::start(None);
    let (h, account) = session(&server, LEADER);
    assert!(account.credential().unwrap().refresh_token.is_none());
    let t = account.credential().unwrap().access_token;
    server.st().tokens.remove(t.expose());
    assert_eq!(
        account.call(|t| h.current_user(t)).unwrap_err(),
        HostError::SignInRequired
    );
}

#[test]
fn errors_never_carry_tokens_and_rate_limits_are_typed() {
    let server = fake::start(Some(28_800));
    let h = host(&server);
    let bogus = Secret::new("ghu_bogusTokenValue0123456789abcdef");
    let e = h.current_user(&bogus).unwrap_err();
    assert_eq!(e, HostError::Unauthorized);
    assert!(!format!("{e:?} {e}").contains("bogusToken"));

    let (h, account) = session(&server, LEADER);
    server.st().rate_limited_once = true;
    let e = account.call(|t| h.current_user(t)).unwrap_err();
    assert!(matches!(e, HostError::RateLimited { .. }), "{e:?}");
}

#[test]
fn repository_invitations_rulesets_and_files() {
    let server = fake::start(Some(28_800));
    let (h, leader) = session(&server, LEADER);
    let (_, member) = session(&server, MEMBER);
    let (_, other) = session(&server, OTHER);

    let repo = leader
        .call(|t| h.create_private_repo(t, "centerstage-the-band", "Band library"))
        .unwrap();
    assert!(repo.private);
    assert_eq!(repo.repo.full_name(), "cs-leader/centerstage-the-band");
    assert_eq!(
        repo.clone_url,
        server.web.url("/cs-leader/centerstage-the-band.git")
    );
    let r = repo.repo.clone();
    assert!(matches!(
        leader.call(|t| h.create_private_repo(t, "centerstage-the-band", "")),
        Err(HostError::AlreadyExists(_))
    ));
    server.st().make_public = true;
    assert!(matches!(
        leader.call(|t| h.create_private_repo(t, "centerstage-public", "")),
        Err(HostError::NotPrivate { .. })
    ));
    server.st().make_public = false;
    assert_eq!(leader.call(|t| h.default_branch(t, &r)).unwrap(), "main");
    let page = leader.call(|t| h.list_repos(t, 1)).unwrap();
    assert_eq!(page.repos.len(), 2);
    assert_eq!(page.next_page, None);

    // Rulesets: created, then updated in place; refused on GitHub Free.
    leader.call(|t| h.protect_branch(t, &r, "main")).unwrap();
    leader.call(|t| h.protect_branch(t, &r, "main")).unwrap();
    server.st().rulesets_forbidden = true;
    assert!(matches!(
        leader.call(|t| h.protect_branch(t, &r, "main")),
        Err(HostError::Forbidden(_))
    ));

    // Lookup and invitation.
    let m = leader
        .call(|t| h.find_user(t, "cs-member"))
        .unwrap()
        .unwrap();
    assert_eq!((m.id, m.full_name.as_str()), (MEMBER, ""));
    assert!(leader.call(|t| h.find_user(t, "nobody")).unwrap().is_none());
    assert_eq!(
        leader
            .call(|t| h.add_collaborator(t, &r, "cs-member", Permission::Write))
            .unwrap(),
        CollaboratorAdded::Invited
    );
    let inv = leader.call(|t| h.list_invitations(t, &r)).unwrap();
    assert_eq!(inv.len(), 1);
    assert_eq!(inv[0].invitee.id, MEMBER);
    assert!(!inv[0].expired);
    assert!(
        leader
            .call(|t| h.list_collaborators(t, &r))
            .unwrap()
            .is_empty()
    );
    // Not yet accepted: the member cannot see the repository.
    assert_eq!(
        member.call(|t| h.get_repo(t, &r)).unwrap_err(),
        HostError::NotFound
    );
    // ... but sees the invitation: repository, inviter, private (join preview, M4.8 L3).
    let received = member.call(|t| h.received_invitations(t)).unwrap();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].repo, r);
    assert_eq!(received[0].inviter.as_ref().map(|u| u.id), Some(LEADER));
    assert_eq!(received[0].private, Some(true));
    assert!(!received[0].expired);
    assert!(
        leader
            .call(|t| h.received_invitations(t))
            .unwrap()
            .is_empty()
    );
    assert!(member.call(|t| h.accept_invitation(t, &r)).unwrap());
    assert!(
        member
            .call(|t| h.received_invitations(t))
            .unwrap()
            .is_empty()
    );
    assert!(!member.call(|t| h.accept_invitation(t, &r)).unwrap());
    assert_eq!(member.call(|t| h.get_repo(t, &r)).unwrap().id, repo.id);
    let collaborators = leader.call(|t| h.list_collaborators(t, &r)).unwrap();
    assert_eq!(
        collaborators.iter().map(|u| u.id).collect::<Vec<_>>(),
        vec![MEMBER],
        "the owner is not listed"
    );
    assert_eq!(
        leader
            .call(|t| h.add_collaborator(t, &r, "cs-member", Permission::Write))
            .unwrap(),
        CollaboratorAdded::Added
    );

    // Files on `main`.
    assert_eq!(
        member
            .call(|t| h.read_file(t, &r, "main", "manifest.json", 1024))
            .unwrap(),
        None,
        "empty repository"
    );
    let content = br#"{"format":"cs-repo","band":"synthetic"}"#.repeat(5);
    server.st().files.insert(
        (
            "cs-leader/centerstage-the-band".into(),
            "manifest.json".into(),
        ),
        content.clone(),
    );
    assert_eq!(
        member
            .call(|t| h.read_file(t, &r, "main", "manifest.json", 1024))
            .unwrap(),
        Some(content)
    );
    assert_eq!(
        member
            .call(|t| h.read_file(t, &r, "main", "missing.json", 1024))
            .unwrap(),
        None
    );
    assert!(matches!(
        member.call(|t| h.read_file(t, &r, "main", "manifest.json", 10)),
        Err(HostError::UnexpectedResponse(_))
    ));

    // Removing: the member, then someone removed before accepting (invitation withdrawn).
    leader
        .call(|t| h.remove_collaborator(t, &r, "cs-member"))
        .unwrap();
    assert_eq!(
        member.call(|t| h.get_repo(t, &r)).unwrap_err(),
        HostError::NotFound
    );
    leader
        .call(|t| h.add_collaborator(t, &r, "cs-other", Permission::Write))
        .unwrap();
    leader
        .call(|t| h.remove_collaborator(t, &r, "cs-other"))
        .unwrap();
    assert!(
        leader
            .call(|t| h.list_invitations(t, &r))
            .unwrap()
            .is_empty()
    );
    assert!(!other.call(|t| h.accept_invitation(t, &r)).unwrap());

    // An expired invitation.
    leader
        .call(|t| h.add_collaborator(t, &r, "cs-other", Permission::Write))
        .unwrap();
    for repo in server.st().repos.values_mut() {
        for i in &mut repo.invitations {
            i.expired = true;
        }
    }
    assert_eq!(
        other.call(|t| h.accept_invitation(t, &r)).unwrap_err(),
        HostError::InvitationExpired
    );
    assert!(leader.call(|t| h.list_invitations(t, &r)).unwrap()[0].expired);

    // Names are checked before they reach a URL.
    assert!(matches!(
        leader.call(|t| h.get_repo(t, &RepoRef::new("cs-leader", "x")?)),
        Err(HostError::NotFound)
    ));
    assert!(leader.call(|t| h.find_user(t, "../x")).is_err());
}
