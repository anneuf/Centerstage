//! Sharing a band on GitHub (M4.9a, ADR-0019 §2–§3) against the fake GitHub HTTP server of
//! cs-host's tests: device flow sign-in, share (private repository, ruleset), invite (GitHub
//! invitation), the member's join accepts it, both synchronize. The real `GitHubHost` makes
//! every HTTP call; only two things are test-specific: the band libraries are local bare
//! repositories (the fake's clone addresses), and the host presents itself to cs-app as
//! `https://github.com` (invites are https-only; the fake is plain HTTP on 127.0.0.1).
//! Synthetic fixtures only; no network beyond 127.0.0.1.

#[path = "../../cs-host/tests/support/fake_github.rs"]
mod fake;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use cs_app::edit::SongInput;
use cs_app::invite::Invite;
use cs_app::library::Library;
use cs_app::sharing::{
    HostSession, InviteRequest, JoinAccess, JoinOptions, SetupError, ShareOptions,
};
use cs_domain::id::BandId;
use cs_domain::library::BandLibrary;
use cs_fixture_gen::{Spec, generate};
use cs_host::{
    Account, CollaboratorAdded, DeviceFlowOptions, GitHost, GitHubHost, HostAddress, HostError,
    HostInvitation, HostKind, HostRepo, HostUser, MemoryStore, Permission, ReceivedInvitation,
    RepoPage, RepoRef, Secret, TlsOptions,
};
use cs_sync::{Git2Transport, LocalLibrary, RemotePolicy, SyncOptions};
use fake::{CLIENT_ID, LEADER, MEMBER, OTHER, Server};

/// The real GitHub client, presented to cs-app at `https://github.com`.
struct AsGitHubCom {
    inner: GitHubHost,
    address: HostAddress,
}

impl GitHost for AsGitHubCom {
    fn kind(&self) -> HostKind {
        self.inner.kind()
    }
    fn address(&self) -> &HostAddress {
        &self.address
    }
    fn current_user(&self, t: &Secret) -> Result<HostUser, HostError> {
        self.inner.current_user(t)
    }
    fn find_user(&self, t: &Secret, login: &str) -> Result<Option<HostUser>, HostError> {
        self.inner.find_user(t, login)
    }
    fn create_private_repo(&self, t: &Secret, n: &str, d: &str) -> Result<HostRepo, HostError> {
        self.inner.create_private_repo(t, n, d)
    }
    fn get_repo(&self, t: &Secret, r: &RepoRef) -> Result<HostRepo, HostError> {
        self.inner.get_repo(t, r)
    }
    fn list_repos(&self, t: &Secret, page: u32) -> Result<RepoPage, HostError> {
        self.inner.list_repos(t, page)
    }
    fn protect_branch(&self, t: &Secret, r: &RepoRef, b: &str) -> Result<(), HostError> {
        self.inner.protect_branch(t, r, b)
    }
    fn add_collaborator(
        &self,
        t: &Secret,
        r: &RepoRef,
        login: &str,
        p: Permission,
    ) -> Result<CollaboratorAdded, HostError> {
        self.inner.add_collaborator(t, r, login, p)
    }
    fn list_collaborators(&self, t: &Secret, r: &RepoRef) -> Result<Vec<HostUser>, HostError> {
        self.inner.list_collaborators(t, r)
    }
    fn remove_collaborator(&self, t: &Secret, r: &RepoRef, login: &str) -> Result<(), HostError> {
        self.inner.remove_collaborator(t, r, login)
    }
    fn list_invitations(&self, t: &Secret, r: &RepoRef) -> Result<Vec<HostInvitation>, HostError> {
        self.inner.list_invitations(t, r)
    }
    fn received_invitations(&self, t: &Secret) -> Result<Vec<ReceivedInvitation>, HostError> {
        self.inner.received_invitations(t)
    }
    fn accept_invitation(&self, t: &Secret, r: &RepoRef) -> Result<bool, HostError> {
        self.inner.accept_invitation(t, r)
    }
    fn read_file(
        &self,
        t: &Secret,
        r: &RepoRef,
        b: &str,
        p: &str,
        max: usize,
    ) -> Result<Option<Vec<u8>>, HostError> {
        self.inner.read_file(t, r, b, p, max)
    }
}

struct World {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    server: Server,
    host: AsGitHubCom,
    transport: Git2Transport,
    band: BandId,
}

impl World {
    fn new() -> Self {
        let tmp = tempfile::tempdir().expect("tmp");
        let root = tmp.path().to_path_buf();
        let fixture = generate(&Spec::default()).expect("fixture");
        let b = &fixture.bands[0];
        b.write_repo(&root.join("folder")).expect("folder");
        let band = b.data.library.band.id;
        let lib = Library::open(&root.join("leader")).expect("open");
        lib.import_repository(&root.join("folder")).expect("import");
        lib.sync_target(band).clear_outbox(i64::MAX).expect("clear");
        let server = fake::start(Some(28_800));
        let bare_root = root.join("github");
        server.st().clone_url = Some(Arc::new(move |owner: &str, name: &str| {
            let path = bare_root.join(owner).join(format!("{name}.git"));
            git2::Repository::init_bare(&path).expect("bare");
            path.to_str().expect("utf-8").to_owned()
        }));
        let inner =
            GitHubHost::new(&server.endpoints, &TlsOptions::system(), CLIENT_ID).expect("host");
        Self {
            _tmp: tmp,
            root,
            host: AsGitHubCom {
                inner,
                address: HostAddress::parse("https://github.com").expect("address"),
            },
            server,
            transport: Git2Transport::new(),
            band,
        }
    }

    fn lib(&self, name: &str) -> Library {
        Library::open(&self.root.join(name)).expect("open")
    }

    /// Device flow sign-in of `user` (the fake approves after one pending answer).
    fn sign_in(&self, user: u64) -> Account {
        {
            let mut st = self.server.st();
            st.device_user = user;
            st.device_script.push_back("authorization_pending");
        }
        let opts = DeviceFlowOptions {
            time_unit: Duration::from_millis(5),
            ..DeviceFlowOptions::default()
        };
        let pending = self
            .host
            .inner
            .start_device_sign_in(&opts)
            .expect("device code");
        let (account, u) = self
            .host
            .inner
            .finish_device_sign_in(
                pending,
                &AtomicBool::new(false),
                Arc::new(MemoryStore::new()),
            )
            .expect("sign-in");
        assert_eq!(u.id, user);
        account
    }

    fn session(&self, account: &Account) -> HostSession<'_> {
        HostSession {
            host: &self.host,
            account: account.clone(),
            transport: &self.transport,
            remote_policy: RemotePolicy::WITH_LOCAL,
        }
    }
}

fn library(lib: &Library, band: BandId) -> BandLibrary {
    lib.sync_target(band)
        .snapshot()
        .expect("snapshot")
        .library
        .expect("band")
}

fn sync(lib: &Library, band: BandId, s: &HostSession<'_>) {
    let id = lib.device_identity(band).expect("id").expect("linked");
    lib.sync_linked_band(band, s, SyncOptions::new(&id, 1_700_000_000))
        .expect("sync");
}

fn song(title: &str) -> SongInput {
    SongInput {
        title: title.into(),
        ..SongInput::default()
    }
}

fn invite(w: &World, lib: &Library, leader: &Account, login: &str) -> (Invite, bool) {
    let r = lib
        .invite_member(
            w.band,
            &w.session(leader),
            &InviteRequest {
                display_name: format!("Member {login}"),
                login: login.into(),
                member_id: None,
                client_id: None,
            },
            1_700_000_000,
        )
        .expect("invite");
    (Invite::parse(&r.link).expect("parse"), r.access_effective)
}

#[test]
fn share_invite_accept_join_and_sync_on_github() {
    let w = World::new();
    let leader_acc = w.sign_in(LEADER);
    let member_acc = w.sign_in(MEMBER);
    let leader = w.lib("leader");

    let linked = leader
        .share_band(w.band, &w.session(&leader_acc), &ShareOptions::default())
        .expect("share");
    assert_eq!(linked.remote.host, "https://github.com");
    assert_eq!(linked.remote.host_kind, "github");
    assert!(linked.remote.name.starts_with("centerstage-"));
    assert_eq!(linked.protected, Some(true), "ruleset in place");
    {
        let st = w.server.st();
        let repo = st.repos.values().next().expect("repo");
        assert!(repo.private);
        let rs = repo.ruleset.as_ref().expect("ruleset");
        assert_eq!(
            rs["conditions"]["ref_name"]["include"][0],
            "refs/heads/main"
        );
    }

    // Invite: GitHub creates an invitation; access is not effective yet.
    let (inv, effective) = invite(&w, &leader, &leader_acc, "cs-member");
    assert!(!effective);
    let open = leader
        .member_invitations(w.band, &w.session(&leader_acc))
        .expect("invitations");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].invitee.login, "cs-member");
    sync(&leader, w.band, &w.session(&leader_acc));

    // Before joining (M4.8 L3): the repository is hidden until the invitation is accepted;
    // the preview shows the owner and inviter from the invitation, and accepts nothing.
    let member = w.lib("member");
    let p = member
        .preview_join(&w.session(&member_acc), &inv)
        .expect("preview");
    assert_eq!(p.access, JoinAccess::InvitationPending);
    assert_eq!(p.owner_login.as_deref(), Some("cs-leader"));
    assert_eq!(p.inviter_login.as_deref(), Some("cs-leader"));
    assert_eq!(p.private, Some(true));
    assert_eq!(p.repo_name, linked.remote.name);
    assert_eq!(p.owner_is_known_leader, None, "the band is not known here");
    assert_eq!(
        leader
            .member_invitations(w.band, &w.session(&leader_acc))
            .expect("invitations")
            .len(),
        1,
        "the preview accepted nothing"
    );
    // Someone not invited sees nothing.
    let other_acc = w.sign_in(OTHER);
    let p = w
        .lib("other")
        .preview_join(&w.session(&other_acc), &inv)
        .expect("preview");
    assert_eq!(p.access, JoinAccess::NotVisible);
    assert_eq!(p.owner_login, None);
    // The leader sees the repository; the owner is the band's known leader.
    let p = leader
        .preview_join(&w.session(&leader_acc), &inv)
        .expect("preview");
    assert_eq!(p.access, JoinAccess::Visible);
    assert_eq!(p.owner_is_known_leader, Some(true));

    // The member joins: their app accepts the invitation, downloads, links.
    let joined = member
        .join_band(&inv, &w.session(&member_acc), &JoinOptions::default())
        .expect("join");
    assert_eq!(joined.member_id, inv.member_id.to_string());
    assert_eq!(library(&member, w.band), library(&leader, w.band));
    let p = member
        .preview_join(&w.session(&member_acc), &inv)
        .expect("preview");
    assert_eq!(p.access, JoinAccess::Visible);
    assert_eq!(p.owner_is_known_leader, Some(true));
    assert!(
        leader
            .member_invitations(w.band, &w.session(&leader_acc))
            .expect("invitations")
            .is_empty()
    );

    // Both edit and synchronize; the libraries converge.
    member
        .create_song(w.band, &song("From the member"), "Standard")
        .expect("song");
    leader
        .create_song(w.band, &song("From the leader"), "Standard")
        .expect("song");
    sync(&member, w.band, &w.session(&member_acc));
    sync(&leader, w.band, &w.session(&leader_acc));
    sync(&member, w.band, &w.session(&member_acc));
    assert_eq!(library(&member, w.band), library(&leader, w.band));
    let titles: Vec<_> = library(&leader, w.band)
        .songs
        .iter()
        .map(|s| s.title.clone())
        .collect();
    assert!(titles.iter().any(|t| t == "From the member"));
    assert!(titles.iter().any(|t| t == "From the leader"));
}

#[test]
fn expired_invitation_unprotected_repository_and_removal_before_joining() {
    let w = World::new();
    w.server.st().rulesets_forbidden = true; // GitHub Free, private repository
    let leader_acc = w.sign_in(LEADER);
    let other_acc = w.sign_in(OTHER);
    let leader = w.lib("leader");
    let linked = leader
        .share_band(w.band, &w.session(&leader_acc), &ShareOptions::default())
        .expect("share");
    assert_eq!(linked.protected, Some(false), "best effort: not protected");

    // An invitation that expired before the member joined.
    let (inv, _) = invite(&w, &leader, &leader_acc, "cs-other");
    sync(&leader, w.band, &w.session(&leader_acc));
    for repo in w.server.st().repos.values_mut() {
        for i in &mut repo.invitations {
            i.expired = true;
        }
    }
    let other = w.lib("other");
    let err = other
        .join_band(&inv, &w.session(&other_acc), &JoinOptions::default())
        .expect_err("expired");
    assert_eq!(err.code(), "invitation_expired");
    assert!(matches!(
        err,
        SetupError::Host(HostError::InvitationExpired)
    ));

    // Removing the member withdraws the invitation; joining then finds no access.
    let member_id = inv.member_id;
    let rev = leader
        .member_list(w.band)
        .expect("members")
        .into_iter()
        .find(|m| m.id == member_id.to_string())
        .expect("member")
        .revision;
    leader
        .remove_member(w.band, member_id, &rev, &w.session(&leader_acc))
        .expect("remove");
    assert!(
        leader
            .member_invitations(w.band, &w.session(&leader_acc))
            .expect("invitations")
            .is_empty()
    );
    let err = other
        .join_band(&inv, &w.session(&other_acc), &JoinOptions::default())
        .expect_err("no access");
    assert_eq!(err.code(), "no_access");
}
