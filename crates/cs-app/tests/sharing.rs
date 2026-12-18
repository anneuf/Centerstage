//! Sharing a band (M4.4, ADR-0019 §2–§4) against a fake Git host (the `GitHost` trait) whose
//! repositories are local bare repositories: share, resume after an interruption at every
//! step, join from an invite, invite and remove members, undo of `create_band` refused once
//! shared. Synthetic fixtures only (`cs-fixture-gen`); no network.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use cs_app::bands::NewBand;
use cs_app::edit::{EditAction, SongInput};
use cs_app::invite::{Invite, InviteCode};
use cs_app::library::{Library, LibraryError, parse_band_id};
use cs_app::sharing::{
    DownloadLimits, HostSession, InviteRequest, JoinAccess, JoinOptions, MemberChoice, SetupError,
    SetupStep, ShareOptions,
};
use cs_domain::band::MemberRole;
use cs_domain::id::{BandId, MemberId};
use cs_domain::library::BandLibrary;
use cs_fixture_gen::{Spec, generate};
use cs_host::{
    Account, CollaboratorAdded, Credential, CredentialKey, CredentialKind, CredentialStore,
    GitHost, HostAddress, HostError, HostKind, HostRepo, HostUser, MemoryStore, Permission,
    RepoPage, RepoRef, Secret,
};
use cs_sync::{
    CommitId, Git2Transport, LibraryRepo, LocalLibrary, RemotePolicy, Step, SyncError, SyncOptions,
    Transport,
};

const HOST: &str = "https://git.example.test";
const LEADER: u64 = 1;
const BOB: u64 = 2;
const CAROL: u64 = 3;

// ------------------------------------------------------------------------------ fake host

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fail {
    /// The repository is created, then the answer is lost (network error).
    CreateThenNetwork,
    /// The host creates repositories as public.
    CreatePublic,
    /// Branch protection is not available.
    ProtectForbidden,
}

struct FakeRepo {
    id: u64,
    private: bool,
    collaborators: BTreeSet<u64>,
    protected: bool,
    path: PathBuf,
}

#[derive(Default)]
struct FakeState {
    repos: BTreeMap<(String, String), FakeRepo>,
    next_id: u64,
    fails: Vec<Fail>,
    /// Users `find_user` does not find (Gitea private visibility).
    hidden: BTreeSet<String>,
    creates: u32,
    /// `read_file` calls.
    reads: std::cell::Cell<u32>,
}

struct FakeHost {
    address: HostAddress,
    root: PathBuf,
    users: Vec<HostUser>,
    state: Mutex<FakeState>,
    /// Size the host reports for every repository (KiB).
    size_kib: AtomicU64,
    /// A clone address the host reports instead of the repository's path.
    clone_url: Mutex<Option<String>>,
}

fn user(id: u64, login: &str, full: &str) -> HostUser {
    HostUser {
        id,
        login: login.into(),
        full_name: full.into(),
        avatar_url: String::new(),
    }
}

impl FakeHost {
    fn new(root: &Path) -> Self {
        Self {
            address: HostAddress::parse(HOST).expect("address"),
            root: root.to_path_buf(),
            users: vec![
                user(LEADER, "alice", "Alice Leader"),
                user(BOB, "bob", "Bob Bass"),
                user(CAROL, "carol", ""),
            ],
            state: Mutex::new(FakeState {
                next_id: 100,
                ..FakeState::default()
            }),
            size_kib: AtomicU64::new(0),
            clone_url: Mutex::new(None),
        }
    }

    fn st(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.state.lock().expect("lock")
    }

    fn fail_once(&self, f: Fail) {
        self.st().fails.push(f);
    }

    fn take_fail(&self, f: Fail) -> bool {
        let mut st = self.st();
        if let Some(i) = st.fails.iter().position(|x| *x == f) {
            st.fails.remove(i);
            true
        } else {
            false
        }
    }

    fn me(&self, token: &Secret) -> Result<HostUser, HostError> {
        let id: u64 = token
            .expose()
            .strip_prefix("tok-")
            .and_then(|s| s.parse().ok())
            .ok_or(HostError::Unauthorized)?;
        self.users
            .iter()
            .find(|u| u.id == id)
            .cloned()
            .ok_or(HostError::Unauthorized)
    }

    fn repo_json(&self, owner: &str, name: &str, r: &FakeRepo) -> HostRepo {
        HostRepo {
            id: r.id,
            repo: RepoRef::new(owner, name).expect("ref"),
            private: r.private,
            empty: true,
            default_branch: "main".into(),
            clone_url: self
                .clone_url
                .lock()
                .expect("lock")
                .clone()
                .unwrap_or_else(|| r.path.to_str().expect("utf-8").to_owned()),
            size_kib: self.size_kib.load(Ordering::SeqCst),
        }
    }

    /// A repository with foreign content (a README, no band library).
    fn plant_foreign(&self, owner: &str, name: &str) {
        let path = self.root.join(owner).join(format!("{name}.git"));
        let repo = git2::Repository::init_bare(&path).expect("bare");
        let blob = repo.blob(b"my holiday photos\n").expect("blob");
        let mut tb = repo.treebuilder(None).expect("tb");
        tb.insert("README.md", blob, 0o100_644).expect("insert");
        let tree = repo.find_tree(tb.write().expect("tree")).expect("tree");
        let sig = git2::Signature::now("x", "x@example.invalid").expect("sig");
        repo.commit(Some("refs/heads/main"), &sig, &sig, "init", &tree, &[])
            .expect("commit");
        let mut st = self.st();
        st.next_id += 1;
        let id = st.next_id;
        st.repos.insert(
            (owner.into(), name.into()),
            FakeRepo {
                id,
                private: true,
                collaborators: BTreeSet::new(),
                protected: false,
                path,
            },
        );
    }

    fn repo_names(&self) -> Vec<String> {
        self.st()
            .repos
            .keys()
            .map(|(o, n)| format!("{o}/{n}"))
            .collect()
    }

    /// A second repository with the same content (e.g. a copy of the band library).
    fn duplicate(&self, owner: &str, name: &str, new_name: &str) {
        let src = self.st().repos[&(owner.to_owned(), name.to_owned())]
            .path
            .clone();
        let path = self.root.join(owner).join(format!("{new_name}.git"));
        let repo = git2::Repository::init_bare(&path).expect("bare");
        repo.remote_anonymous(src.to_str().expect("utf-8"))
            .expect("remote")
            .fetch(&["+refs/heads/main:refs/heads/main"], None, None)
            .expect("fetch");
        let mut st = self.st();
        st.next_id += 1;
        let id = st.next_id;
        let collaborators = st.repos[&(owner.to_owned(), name.to_owned())]
            .collaborators
            .clone();
        st.repos.insert(
            (owner.into(), new_name.into()),
            FakeRepo {
                id,
                private: true,
                collaborators,
                protected: false,
                path,
            },
        );
    }

    fn repo_path(&self, owner: &str, name: &str) -> PathBuf {
        self.st().repos[&(owner.to_owned(), name.to_owned())]
            .path
            .clone()
    }

    fn has_main(&self, owner: &str, name: &str) -> bool {
        let st = self.st();
        let r = &st.repos[&(owner.to_owned(), name.to_owned())];
        git2::Repository::open_bare(&r.path)
            .expect("open")
            .find_reference("refs/heads/main")
            .is_ok()
    }
}

impl GitHost for FakeHost {
    fn kind(&self) -> HostKind {
        HostKind::Gitea
    }

    fn address(&self) -> &HostAddress {
        &self.address
    }

    fn current_user(&self, token: &Secret) -> Result<HostUser, HostError> {
        self.me(token)
    }

    fn find_user(&self, token: &Secret, login: &str) -> Result<Option<HostUser>, HostError> {
        self.me(token)?;
        if self.st().hidden.contains(login) {
            return Ok(None);
        }
        Ok(self.users.iter().find(|u| u.login == login).cloned())
    }

    fn create_private_repo(
        &self,
        token: &Secret,
        name: &str,
        _description: &str,
    ) -> Result<HostRepo, HostError> {
        let me = self.me(token)?;
        let public = self.take_fail(Fail::CreatePublic);
        let lost = self.take_fail(Fail::CreateThenNetwork);
        let mut st = self.st();
        let key = (me.login.clone(), name.to_owned());
        if st.repos.contains_key(&key) {
            return Err(HostError::AlreadyExists(name.into()));
        }
        let path = self.root.join(&me.login).join(format!("{name}.git"));
        git2::Repository::init_bare(&path).expect("bare");
        st.next_id += 1;
        st.creates += 1;
        let r = FakeRepo {
            id: st.next_id,
            private: !public,
            collaborators: BTreeSet::new(),
            protected: false,
            path,
        };
        let out = self.repo_json(&me.login, name, &r);
        st.repos.insert(key, r);
        if lost {
            return Err(HostError::Network("connection reset".into()));
        }
        if public {
            return Err(HostError::NotPrivate {
                full_name: format!("{}/{name}", me.login),
            });
        }
        Ok(out)
    }

    fn get_repo(&self, token: &Secret, repo: &RepoRef) -> Result<HostRepo, HostError> {
        let me = self.me(token)?;
        let st = self.st();
        let r = st
            .repos
            .get(&(repo.owner().to_owned(), repo.name().to_owned()))
            .ok_or(HostError::NotFound)?;
        if repo.owner() != me.login && !r.collaborators.contains(&me.id) {
            return Err(HostError::NotFound);
        }
        Ok(self.repo_json(repo.owner(), repo.name(), r))
    }

    fn list_repos(&self, token: &Secret, page: u32) -> Result<RepoPage, HostError> {
        let me = self.me(token)?;
        let st = self.st();
        let repos = st
            .repos
            .iter()
            .filter(|((o, _), r)| *o == me.login || r.collaborators.contains(&me.id))
            .map(|((o, n), r)| self.repo_json(o, n, r))
            .skip(usize::try_from(page.max(1) - 1).expect("page") * 50)
            .take(50)
            .collect();
        Ok(RepoPage {
            repos,
            next_page: None,
        })
    }

    fn protect_branch(
        &self,
        token: &Secret,
        repo: &RepoRef,
        _branch: &str,
    ) -> Result<(), HostError> {
        self.me(token)?;
        if self.take_fail(Fail::ProtectForbidden) {
            return Err(HostError::Forbidden("not on this plan".into()));
        }
        let mut st = self.st();
        let r = st
            .repos
            .get_mut(&(repo.owner().to_owned(), repo.name().to_owned()))
            .ok_or(HostError::NotFound)?;
        r.protected = true;
        Ok(())
    }

    fn add_collaborator(
        &self,
        token: &Secret,
        repo: &RepoRef,
        login: &str,
        permission: Permission,
    ) -> Result<CollaboratorAdded, HostError> {
        let me = self.me(token)?;
        assert_eq!(permission, Permission::Write, "every member needs write");
        let u = self
            .users
            .iter()
            .find(|u| u.login == login)
            .ok_or(HostError::NotFound)?;
        let mut st = self.st();
        let r = st
            .repos
            .get_mut(&(repo.owner().to_owned(), repo.name().to_owned()))
            .ok_or(HostError::NotFound)?;
        if repo.owner() != me.login {
            return Err(HostError::Forbidden("only the owner".into()));
        }
        r.collaborators.insert(u.id);
        Ok(CollaboratorAdded::Added)
    }

    fn list_collaborators(
        &self,
        token: &Secret,
        repo: &RepoRef,
    ) -> Result<Vec<HostUser>, HostError> {
        self.me(token)?;
        let st = self.st();
        let r = st
            .repos
            .get(&(repo.owner().to_owned(), repo.name().to_owned()))
            .ok_or(HostError::NotFound)?;
        Ok(self
            .users
            .iter()
            .filter(|u| r.collaborators.contains(&u.id))
            .cloned()
            .collect())
    }

    fn read_file(
        &self,
        token: &Secret,
        repo: &RepoRef,
        branch: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, HostError> {
        let me = self.me(token)?;
        cs_host::api::check_file_path(path)?;
        let st = self.st();
        let r = st
            .repos
            .get(&(repo.owner().to_owned(), repo.name().to_owned()))
            .ok_or(HostError::NotFound)?;
        if repo.owner() != me.login && !r.collaborators.contains(&me.id) {
            return Err(HostError::NotFound);
        }
        st.reads.set(st.reads.get() + 1);
        let git = git2::Repository::open_bare(&r.path).expect("open");
        let Ok(head) = git.find_reference(&format!("refs/heads/{branch}")) else {
            return Ok(None);
        };
        let tree = head.peel_to_tree().expect("tree");
        let Ok(entry) = tree.get_path(Path::new(path)) else {
            return Ok(None);
        };
        let blob = git.find_blob(entry.id()).expect("blob");
        if blob.content().len() > max_bytes {
            return Err(HostError::UnexpectedResponse("too large".into()));
        }
        Ok(Some(blob.content().to_vec()))
    }

    fn remove_collaborator(
        &self,
        token: &Secret,
        repo: &RepoRef,
        login: &str,
    ) -> Result<(), HostError> {
        self.me(token)?;
        let id = self.users.iter().find(|u| u.login == login).map(|u| u.id);
        let mut st = self.st();
        let r = st
            .repos
            .get_mut(&(repo.owner().to_owned(), repo.name().to_owned()))
            .ok_or(HostError::NotFound)?;
        if let Some(id) = id {
            r.collaborators.remove(&id);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------- test world

fn account(host: &FakeHost, id: u64) -> Account {
    let u = host.users.iter().find(|u| u.id == id).expect("user");
    let store: Arc<dyn CredentialStore> = Arc::new(MemoryStore::new());
    let key = CredentialKey::new(&host.address, id);
    store
        .save(
            &key,
            &Credential {
                kind: CredentialKind::Pat,
                access_token: Secret::new(format!("tok-{id}")),
                refresh_token: None,
                expires_at: None,
                login: u.login.clone(),
                user_id: id,
            },
        )
        .expect("save");
    Account::new(key, store, None)
}

struct World {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    host: FakeHost,
    transport: Git2Transport,
    band: BandId,
    /// `centerstage-<slug>` of the fixture band.
    repo: String,
}

impl World {
    /// A leader library with the small fixture band imported (and exported: outbox empty).
    fn new() -> Self {
        let tmp = tempfile::tempdir().expect("tmp");
        let root = tmp.path().to_path_buf();
        let fixture = generate(&Spec::default()).expect("fixture");
        let b = &fixture.bands[0];
        b.write_repo(&root.join("folder")).expect("folder");
        let band = b.data.library.band.id;
        let repo = format!(
            "centerstage-{}",
            cs_app::sharing::repo_slug(&b.data.library.band.name)
        );
        let lib = Library::open(&root.join("alice")).expect("open");
        lib.import_repository(&root.join("folder")).expect("import");
        lib.sync_target(band).clear_outbox(i64::MAX).expect("clear");
        std::fs::create_dir_all(root.join("host")).expect("host dir");
        let host = FakeHost::new(&root.join("host"));
        Self {
            _tmp: tmp,
            root,
            host,
            transport: Git2Transport::new(),
            band,
            repo,
        }
    }

    fn lib(&self, name: &str) -> Library {
        Library::open(&self.root.join(name)).expect("open")
    }

    fn session(&self, user: u64) -> HostSession<'_> {
        HostSession {
            host: &self.host,
            account: account(&self.host, user),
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

fn share(w: &World, lib: &Library) -> cs_app::sharing::Linked {
    lib.share_band(w.band, &w.session(LEADER), &ShareOptions::default())
        .expect("share")
}

fn interrupt_at(step: SetupStep) -> impl Fn(SetupStep) -> Result<(), SetupError> {
    move |s| {
        if s == step {
            Err(SetupError::Interrupted(s))
        } else {
            Ok(())
        }
    }
}

fn song(title: &str) -> SongInput {
    SongInput {
        title: title.into(),
        ..SongInput::default()
    }
}

fn invite_bob(w: &World, lib: &Library) -> Invite {
    let r = lib
        .invite_member(
            w.band,
            &w.session(LEADER),
            &InviteRequest {
                display_name: "Bob".into(),
                login: "bob".into(),
                member_id: None,
                client_id: None,
            },
            1_700_000_000,
        )
        .expect("invite");
    assert!(r.access_effective);
    Invite::parse(&r.link).expect("parse")
}

// ---------------------------------------------------------------------------------- tests

#[test]
fn leader_shares_member_joins_and_both_synchronize() {
    let w = World::new();
    let alice = w.lib("alice");
    let linked = share(&w, &alice);
    assert_eq!(linked.remote.full_name(), format!("alice/{}", w.repo));
    assert_eq!(linked.protected, Some(true));
    assert!(w.host.has_main("alice", &w.repo));
    assert!(alice.setup_status(w.band).expect("status").is_none());
    // Sharing again returns the link and changes nothing.
    assert_eq!(share(&w, &alice).remote, linked.remote);
    assert_eq!(w.host.st().creates, 1);

    // The leader's member record: admin, mapped to the host account, this device.
    let members = alice.member_list(w.band).expect("members");
    let me = members
        .iter()
        .find(|m| m.id == linked.member_id)
        .expect("leader member");
    assert_eq!(me.role, MemberRole::Admin);
    assert_eq!(me.display_name, "Alice Leader");
    assert!(me.device_account);
    assert_eq!(me.host_accounts[0].login, "alice");
    assert_eq!(me.host_accounts[0].host, HOST);
    assert!(alice.pending_changes(w.band).expect("pending").is_empty());

    // Invite Bob, whose profile is private on the host (lookup finds nothing).
    w.host.st().hidden.insert("bob".into());
    assert!(
        alice
            .find_host_user(&w.session(LEADER), "bob")
            .expect("lookup")
            .is_none()
    );
    let invite = invite_bob(&w, &alice);
    assert_eq!(invite.login, "bob");
    assert_eq!(invite.from, "Alice Leader");
    sync(&alice, w.band, &w.session(LEADER));

    // Bob joins with the pasted message.
    let bob = w.lib("bob");
    let msg = format!(
        "Join my band in Centerstage: {} (code {})",
        invite.to_link(),
        invite.code()
    );
    let invite = Invite::find_in(&msg).expect("find");
    let joined = bob
        .join_band(&invite, &w.session(BOB), &JoinOptions::default())
        .expect("join");
    assert_eq!(joined.member_id, invite.member_id.to_string());
    assert_eq!(library(&bob, w.band), library(&alice, w.band));
    assert!(bob.pending_changes(w.band).expect("pending").is_empty());

    // Joining again is refused: already on this computer.
    assert!(matches!(
        bob.join_band(&invite, &w.session(BOB), &JoinOptions::default()),
        Err(SetupError::AlreadyLinked)
    ));

    // Both edit and synchronize; the libraries converge.
    bob.create_song(w.band, &song("From Bob"), "Standard")
        .expect("song");
    alice
        .create_song(w.band, &song("From Alice"), "Standard")
        .expect("song");
    sync(&bob, w.band, &w.session(BOB));
    sync(&alice, w.band, &w.session(LEADER));
    sync(&bob, w.band, &w.session(BOB));
    assert_eq!(library(&bob, w.band), library(&alice, w.band));
    let titles: Vec<_> = library(&alice, w.band)
        .songs
        .iter()
        .map(|s| s.title.clone())
        .collect();
    assert!(titles.contains(&"From Bob".to_owned()) && titles.contains(&"From Alice".to_owned()));

    // ADR-0017 open point 2: trash entries are never purged by export or sync.
    let s = alice.list_songs(w.band, None).expect("songs");
    let gone: cs_domain::id::SongId = s[0].id.parse().expect("id");
    let rev = alice.song_detail(w.band, gone).expect("detail").revision;
    alice.delete_song(w.band, gone, &rev).expect("delete");
    sync(&alice, w.band, &w.session(LEADER));
    sync(&bob, w.band, &w.session(BOB));
    sync(&alice, w.band, &w.session(LEADER));
    for lib in [&alice, &bob] {
        assert!(
            lib.deleted_items(w.band)
                .expect("trash")
                .iter()
                .any(|e| e.action == EditAction::DeleteSong
                    && e.song_id.as_deref() == Some(&gone.to_string())),
            "the deleted song stays in the trash"
        );
    }
}

#[test]
fn share_resumes_after_an_interruption_at_every_step() {
    for step in [
        SetupStep::SignedIn,
        SetupStep::NameChosen,
        SetupStep::Created,
        SetupStep::Protected,
        SetupStep::MemberReady,
        SetupStep::Uploaded,
        SetupStep::Linked,
    ] {
        let w = World::new();
        let alice = w.lib("alice");
        let hook = interrupt_at(step);
        let err = alice
            .share_band(
                w.band,
                &w.session(LEADER),
                &ShareOptions {
                    on_step: Some(&hook),
                    ..ShareOptions::default()
                },
            )
            .expect_err("interrupted");
        assert!(
            matches!(err, SetupError::Interrupted(s) if s == step),
            "{err:?}"
        );
        if step != SetupStep::Linked {
            let st = alice
                .setup_status(w.band)
                .expect("status")
                .expect("running");
            assert_eq!(st.step, step);
            assert_eq!(st.kind, "share");
        }
        // Work continues meanwhile; the edit is uploaded with the band.
        alice
            .create_song(w.band, &song("During setup"), "Standard")
            .expect("song");
        drop(alice);
        // The app restarts and continues.
        let alice = w.lib("alice");
        let linked = share(&w, &alice);
        assert_eq!(
            w.host.repo_names(),
            [format!("alice/{}", w.repo)],
            "{step:?}"
        );
        assert_eq!(w.host.st().creates, 1, "{step:?}");
        let admins: Vec<_> = alice
            .member_list(w.band)
            .expect("members")
            .into_iter()
            .filter(|m| !m.host_accounts.is_empty())
            .collect();
        assert_eq!(admins.len(), 1, "one leader record after {step:?}");
        sync(&alice, w.band, &w.session(LEADER));
        assert!(alice.pending_changes(w.band).expect("pending").is_empty());

        // A member sees everything, including the edit made during the setup.
        alice
            .invite_member(
                w.band,
                &w.session(LEADER),
                &InviteRequest {
                    display_name: "Bob".into(),
                    login: "bob".into(),
                    member_id: None,
                    client_id: None,
                },
                1_700_000_000,
            )
            .expect("invite");
        sync(&alice, w.band, &w.session(LEADER));
        let link = alice
            .invite_for(w.band, bob_member(&alice, w.band), None, 1_700_000_000)
            .expect("again")
            .link;
        let bob = w.lib("bob");
        bob.join_band(
            &Invite::parse(&link).expect("invite"),
            &w.session(BOB),
            &JoinOptions::default(),
        )
        .expect("join");
        assert_eq!(library(&bob, w.band), library(&alice, w.band), "{step:?}");
        assert!(
            library(&bob, w.band)
                .songs
                .iter()
                .any(|s| s.title == "During setup")
        );
        assert_eq!(linked.remote.owner, "alice");
    }
}

fn bob_member(lib: &Library, band: BandId) -> MemberId {
    lib.member_list(band)
        .expect("members")
        .into_iter()
        .find(|m| m.host_accounts.iter().any(|a| a.login == "bob"))
        .expect("bob")
        .id
        .parse()
        .expect("id")
}

#[test]
fn share_resumes_after_interruptions_inside_host_calls_and_the_upload() {
    // The create reached the host but its answer was lost: the repository is adopted.
    let w = World::new();
    let alice = w.lib("alice");
    w.host.fail_once(Fail::CreateThenNetwork);
    let err = alice
        .share_band(w.band, &w.session(LEADER), &ShareOptions::default())
        .expect_err("lost answer");
    assert_eq!(err.code(), "offline");
    share(&w, &alice);
    assert_eq!(w.host.repo_names(), [format!("alice/{}", w.repo)]);

    // The upload stops after every durable sync step; the next run completes it.
    for at in [Step::LocalCommitted, Step::Fetched, Step::Pushed] {
        let w = World::new();
        let alice = w.lib("alice");
        let hook = move |s: Step| {
            if s == at {
                Err(SyncError::Cancelled)
            } else {
                Ok(())
            }
        };
        let err = alice
            .share_band(
                w.band,
                &w.session(LEADER),
                &ShareOptions {
                    sync_on_step: Some(&hook),
                    ..ShareOptions::default()
                },
            )
            .expect_err("stopped");
        assert!(
            matches!(err, SetupError::Sync(SyncError::Cancelled)),
            "{at:?}: {err:?}"
        );
        share(&w, &alice);
        let bob_lib = w.lib("bob");
        let invite = invite_bob(&w, &alice);
        sync(&alice, w.band, &w.session(LEADER));
        bob_lib
            .join_band(&invite, &w.session(BOB), &JoinOptions::default())
            .expect("join");
        assert_eq!(library(&bob_lib, w.band), library(&alice, w.band), "{at:?}");
    }
}

#[test]
fn taken_names_public_repositories_and_missing_protection() {
    // A foreign repository with the name → the next free name.
    let w = World::new();
    w.host.plant_foreign("alice", &w.repo);
    let alice = w.lib("alice");
    w.host.fail_once(Fail::ProtectForbidden);
    let linked = share(&w, &alice);
    assert_eq!(linked.remote.name, format!("{}-2", w.repo));
    assert_eq!(linked.protected, Some(false), "best effort");

    // A host that creates public repositories: stop, nothing uploaded, never deleted.
    let w = World::new();
    let alice = w.lib("alice");
    w.host.fail_once(Fail::CreatePublic);
    let err = alice
        .share_band(w.band, &w.session(LEADER), &ShareOptions::default())
        .expect_err("public");
    assert_eq!(err.code(), "not_private");
    assert!(!w.host.has_main("alice", &w.repo));
    assert_eq!(w.host.repo_names().len(), 1, "never deleted by the app");
    let cancelled = alice
        .cancel_setup(w.band)
        .expect("cancel")
        .expect("was running");
    assert_eq!(cancelled.left_on_host, None, "no repository was recorded");
    assert!(alice.setup_status(w.band).expect("status").is_none());

    // Another account cannot continue somebody else's setup.
    let w = World::new();
    let alice = w.lib("alice");
    let hook = interrupt_at(SetupStep::Created);
    let _ = alice.share_band(
        w.band,
        &w.session(LEADER),
        &ShareOptions {
            on_step: Some(&hook),
            ..ShareOptions::default()
        },
    );
    assert!(matches!(
        alice.share_band(w.band, &w.session(CAROL), &ShareOptions::default()),
        Err(SetupError::AccountMismatch { .. })
    ));
    let cancelled = alice
        .cancel_setup(w.band)
        .expect("cancel")
        .expect("running");
    assert_eq!(cancelled.left_on_host, Some(format!("alice/{}", w.repo)));
    assert_eq!(w.host.repo_names().len(), 1);
}

#[test]
fn undo_of_create_band_is_refused_once_sharing_started() {
    let w = World::new();
    let alice = w.lib("alice");
    let created = alice
        .create_band(
            &serde_json::from_value::<NewBand>(
                serde_json::json!({"name": "Fresh", "locale": "en"}),
            )
            .expect("input"),
        )
        .expect("create");
    let band = parse_band_id(&created.value.band_id).expect("id");
    let undo = created.undo.expect("undo");
    let hook = interrupt_at(SetupStep::SignedIn);
    let _ = alice.share_band(
        band,
        &w.session(LEADER),
        &ShareOptions {
            on_step: Some(&hook),
            ..ShareOptions::default()
        },
    );
    let err = alice.undo(band, undo.id).expect_err("refused");
    assert!(matches!(err, LibraryError::UndoShared(_)), "{err:?}");
    assert_eq!(err.code(), "undo_not_possible");
    assert_eq!(err.reason(), Some("shared"));

    // Cancelled before anything was created: the band is local again and undo works.
    alice.cancel_setup(band).expect("cancel");
    alice.undo(band, undo.id).expect("undo");

    // Shared completely: refused.
    let created = alice
        .create_band(
            &serde_json::from_value::<NewBand>(
                serde_json::json!({"name": "Fresh", "locale": "en"}),
            )
            .expect("input"),
        )
        .expect("create");
    let band = parse_band_id(&created.value.band_id).expect("id");
    let linked = alice
        .share_band(band, &w.session(LEADER), &ShareOptions::default())
        .expect("share");
    assert_eq!(linked.remote.name, "centerstage-fresh");
    let err = alice
        .undo(band, created.undo.expect("undo").id)
        .expect_err("refused");
    assert_eq!(err.reason(), Some("shared"));
}

#[test]
fn join_checks_account_access_and_local_state_and_resumes() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let invite = invite_bob(&w, &alice);
    sync(&alice, w.band, &w.session(LEADER));

    // The leader's own library already has the band.
    let other = w.lib("alice-2");
    other
        .import_repository(&w.root.join("folder"))
        .expect("import");
    assert!(matches!(
        other.join_band(&invite, &w.session(BOB), &JoinOptions::default()),
        Err(SetupError::BandAlreadyLocal)
    ));

    let bob = w.lib("bob");
    // Signed in as somebody else.
    let err = bob
        .join_band(&invite, &w.session(CAROL), &JoinOptions::default())
        .expect_err("wrong account");
    assert!(
        matches!(&err, SetupError::WrongAccount { expected, actual } if expected == "bob" && actual == "carol"),
        "{err:?}"
    );
    // An invite for Carol that the leader never sent: no access.
    let mut forged = invite.clone();
    forged.login = "carol".into();
    forged.user_id = None;
    assert!(matches!(
        bob.join_band(&forged, &w.session(CAROL), &JoinOptions::default()),
        Err(SetupError::NoAccess)
    ));
    // Another host.
    let mut elsewhere = invite.clone();
    elsewhere.host = HostAddress::parse("https://other.example.test").expect("addr");
    assert!(matches!(
        bob.join_band(&elsewhere, &w.session(BOB), &JoinOptions::default()),
        Err(SetupError::HostMismatch { .. })
    ));
    assert!(
        bob.list_bands().expect("bands").is_empty(),
        "nothing written"
    );

    // Interrupted after every step, then continued.
    for step in [
        SetupStep::SignedIn,
        SetupStep::Downloaded,
        SetupStep::Linked,
    ] {
        let lib = w.lib(&format!("bob-{step:?}"));
        let hook = interrupt_at(step);
        let err = lib
            .join_band(
                &invite,
                &w.session(BOB),
                &JoinOptions {
                    on_step: Some(&hook),
                    ..JoinOptions::default()
                },
            )
            .expect_err("interrupted");
        assert!(matches!(err, SetupError::Interrupted(_)), "{err:?}");
        if step == SetupStep::Linked {
            assert!(matches!(
                lib.join_band(&invite, &w.session(BOB), &JoinOptions::default()),
                Err(SetupError::AlreadyLinked)
            ));
        } else {
            assert_eq!(
                lib.setup_status(w.band)
                    .expect("status")
                    .expect("running")
                    .kind,
                "join"
            );
            lib.join_band(&invite, &w.session(BOB), &JoinOptions::default())
                .expect("continue");
        }
        assert_eq!(library(&lib, w.band), library(&alice, w.band), "{step:?}");
        assert!(lib.band_remote(w.band).expect("remote").is_some());
    }
    // Interrupted inside the download (sync step), then continued.
    let lib = w.lib("bob-sync");
    let hook = |s: Step| {
        if s == Step::Fetched {
            Err(SyncError::Cancelled)
        } else {
            Ok(())
        }
    };
    assert!(
        lib.join_band(
            &invite,
            &w.session(BOB),
            &JoinOptions {
                sync_on_step: Some(&hook),
                ..JoinOptions::default()
            },
        )
        .is_err()
    );
    lib.join_band(&invite, &w.session(BOB), &JoinOptions::default())
        .expect("continue");
    assert_eq!(library(&lib, w.band), library(&alice, w.band));
}

#[test]
fn join_cancelled_after_the_download_is_resumed_and_keeps_local_edits() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let invite = invite_bob(&w, &alice);
    sync(&alice, w.band, &w.session(LEADER));

    let bob = w.lib("bob");
    let hook = interrupt_at(SetupStep::Downloaded);
    let err = bob
        .join_band(
            &invite,
            &w.session(BOB),
            &JoinOptions {
                on_step: Some(&hook),
                ..JoinOptions::default()
            },
        )
        .expect_err("interrupted");
    assert!(matches!(err, SetupError::Interrupted(_)), "{err:?}");
    let cancelled = bob.cancel_setup(w.band).expect("cancel").expect("running");
    assert_eq!(cancelled.kind, "join");
    assert!(cancelled.resumable);
    let status = bob.setup_status(w.band).expect("status").expect("kept");
    assert!(status.stopped && status.resumable);
    assert_eq!(status.step, SetupStep::Downloaded);
    assert!(bob.join_resumable(w.band).expect("resumable"));
    assert!(bob.band_remote(w.band).expect("remote").is_none());
    assert_eq!(
        library(&bob, w.band),
        library(&alice, w.band),
        "band stays local"
    );

    // Edits on both sides while Bob's copy is unlinked.
    bob.create_song(w.band, &song("Written while unlinked"), "Standard")
        .expect("bob edit");
    alice
        .create_song(w.band, &song("Written by the leader"), "Standard")
        .expect("alice edit");
    sync(&alice, w.band, &w.session(LEADER));

    // Another band library's invite for the same band ID is still refused.
    let leader_token = Secret::new("tok-1");
    let elsewhere = w
        .host
        .create_private_repo(&leader_token, "somewhere-else", "")
        .expect("other repo");
    w.host
        .add_collaborator(&leader_token, &elsewhere.repo, "bob", Permission::Write)
        .expect("add");
    let mut other = invite.clone();
    other.repo = elsewhere.repo;
    assert!(matches!(
        bob.join_band(&other, &w.session(BOB), &JoinOptions::default()),
        Err(SetupError::BandAlreadyLocal)
    ));

    // Joining again resumes: linked, nothing lost.
    let linked = bob
        .join_band(&invite, &w.session(BOB), &JoinOptions::default())
        .expect("resumed");
    assert_eq!(linked.member_id, invite.member_id.to_string());
    assert!(bob.band_remote(w.band).expect("remote").is_some());
    let titles: Vec<String> = library(&bob, w.band)
        .songs
        .iter()
        .map(|s| s.title.clone())
        .collect();
    assert!(
        titles.iter().any(|t| t == "Written while unlinked"),
        "{titles:?}"
    );
    assert!(
        titles.iter().any(|t| t == "Written by the leader"),
        "{titles:?}"
    );
    sync(&alice, w.band, &w.session(LEADER));
    assert_eq!(library(&bob, w.band), library(&alice, w.band));

    // A band that never came from a join (no working copy) is still refused.
    let carol = w.lib("carol");
    carol
        .import_repository(&w.root.join("folder"))
        .expect("import");
    let mut for_carol = invite.clone();
    for_carol.login = "carol".into();
    for_carol.user_id = Some(CAROL);
    assert!(matches!(
        carol.join_band(&for_carol, &w.session(CAROL), &JoinOptions::default()),
        Err(SetupError::BandAlreadyLocal)
    ));
}

#[test]
fn join_compares_the_account_id_when_it_is_known() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let invite = invite_bob(&w, &alice);
    assert_eq!(invite.user_id, Some(BOB));
    assert!(invite.issued.is_some());
    sync(&alice, w.band, &w.session(LEADER));

    // The login was renamed after the invite: the account ID still matches.
    let mut renamed = invite.clone();
    renamed.login = "bob-old-name".into();
    // The login matches (case-insensitively) but the ID belongs to someone else.
    let mut taken = invite.clone();
    taken.login = "CAROL".into();
    taken.user_id = Some(BOB);
    let carol = w.lib("carol");
    let err = carol
        .join_band(&taken, &w.session(CAROL), &JoinOptions::default())
        .expect_err("other account");
    assert!(matches!(err, SetupError::WrongAccount { .. }), "{err:?}");

    // Without an ID (older link): the login, case-insensitively.
    let mut old = invite.clone();
    old.user_id = None;
    old.login = "BOB".into();
    let bob_old = w.lib("bob-old");
    bob_old
        .join_band(&old, &w.session(BOB), &JoinOptions::default())
        .expect("login match");

    let bob = w.lib("bob");
    bob.join_band(&renamed, &w.session(BOB), &JoinOptions::default())
        .expect("id match");
    assert!(bob.band_remote(w.band).expect("remote").is_some());
}

#[test]
fn who_are_you_when_the_invited_member_is_unknown() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let mut invite = invite_bob(&w, &alice);
    // Carol is added at the host without a member record (e.g. a code-only join).
    let repo = RepoRef::new("alice", &w.repo).expect("ref");
    w.host
        .add_collaborator(&Secret::new("tok-1"), &repo, "carol", Permission::Write)
        .expect("add");
    sync(&alice, w.band, &w.session(LEADER));
    invite.login = "carol".into();
    invite.user_id = None;
    invite.member_id = MemberId::new_v7();
    let carol = w.lib("carol");
    let err = carol
        .join_band(&invite, &w.session(CAROL), &JoinOptions::default())
        .expect_err("who");
    let SetupError::WhoAreYou(candidates) = err else {
        panic!("{err:?}");
    };
    assert!(
        candidates.iter().all(|c| c.display_name != "Bob"),
        "mapped members are not offered"
    );
    let linked = carol
        .join_band(
            &invite,
            &w.session(CAROL),
            &JoinOptions {
                member: Some(MemberChoice::New),
                ..JoinOptions::default()
            },
        )
        .expect("join as new");
    let me = carol
        .member_list(w.band)
        .expect("members")
        .into_iter()
        .find(|m| m.id == linked.member_id)
        .expect("member");
    assert_eq!(
        me.display_name, "carol",
        "login when the profile has no name"
    );
    assert_eq!(me.host_accounts[0].user_id, CAROL);
    assert_eq!(carol.pending_changes(w.band).expect("pending").len(), 1);
    sync(&carol, w.band, &w.session(CAROL));
    sync(&alice, w.band, &w.session(LEADER));
    assert_eq!(library(&carol, w.band), library(&alice, w.band));
}

#[test]
fn inviting_twice_reuses_the_member_and_removing_keeps_the_record() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let first = invite_bob(&w, &alice);
    let second = invite_bob(&w, &alice);
    assert_eq!(first.member_id, second.member_id, "no duplicate member");
    assert_eq!(first.code().to_string(), second.code().to_string());

    // An unknown login is refused at the host.
    let err = alice
        .invite_member(
            w.band,
            &w.session(LEADER),
            &InviteRequest {
                display_name: "Nobody".into(),
                login: "nobody".into(),
                member_id: None,
                client_id: None,
            },
            1_700_000_000,
        )
        .expect_err("unknown");
    assert!(matches!(err, SetupError::UnknownHostUser(_)), "{err:?}");

    // Mapping an existing member record instead of creating one.
    let existing = alice
        .member_list(w.band)
        .expect("members")
        .into_iter()
        .find(|m| m.host_accounts.is_empty())
        .expect("fixture member");
    let r = alice
        .invite_member(
            w.band,
            &w.session(LEADER),
            &InviteRequest {
                display_name: String::new(),
                login: "carol".into(),
                member_id: Some(existing.id.clone()),
                client_id: Some("public-client-id".into()),
            },
            1_700_000_000,
        )
        .expect("invite carol");
    assert_eq!(r.member_id, existing.id);
    let carol_invite = Invite::parse(&r.link).expect("parse");
    assert_eq!(carol_invite.client_id.as_deref(), Some("public-client-id"));

    // Remove Bob: access withdrawn at the host, the record stays (inactive).
    let bob_id = bob_member(&alice, w.band);
    let rev = alice
        .member_list(w.band)
        .expect("members")
        .into_iter()
        .find(|m| m.id == bob_id.to_string())
        .expect("bob")
        .revision;
    let removed = alice
        .remove_member(w.band, bob_id, &rev, &w.session(LEADER))
        .expect("remove");
    assert!(!removed.active);
    assert_eq!(removed.host_accounts[0].login, "bob");
    let repo = RepoRef::new("alice", &w.repo).expect("ref");
    assert!(
        w.host
            .list_collaborators(&Secret::new("tok-1"), &repo)
            .expect("list")
            .iter()
            .all(|u| u.login != "bob")
    );
    let bob = w.lib("bob");
    assert!(matches!(
        bob.join_band(&first, &w.session(BOB), &JoinOptions::default()),
        Err(SetupError::NoAccess)
    ));

    // The leader cannot remove themselves.
    let me = alice
        .member_list(w.band)
        .expect("members")
        .into_iter()
        .find(|m| m.device_account)
        .expect("me");
    let err = alice
        .remove_member(
            w.band,
            me.id.parse().expect("id"),
            &me.revision,
            &w.session(LEADER),
        )
        .expect_err("self");
    assert_eq!(err.code(), "refused");

    // Member edits through the form keep the host accounts.
    let carol_rec = alice
        .member_list(w.band)
        .expect("members")
        .into_iter()
        .find(|m| m.id == existing.id)
        .expect("carol");
    let updated = alice
        .update_member(
            w.band,
            carol_rec.id.parse().expect("id"),
            &carol_rec.revision,
            &cs_app::members::MemberInput {
                display_name: "Carol Keys".into(),
                instruments: vec![],
                role: MemberRole::Member,
                active: true,
            },
        )
        .expect("update");
    assert_eq!(updated.value.host_accounts.len(), 1);
}

#[test]
fn imports_write_the_outbox() {
    let w = World::new();
    let lib = w.lib("fresh");
    lib.import_repository(&w.root.join("folder"))
        .expect("import");
    let pending = lib.pending_changes(w.band).expect("pending");
    let summary = lib.summary(w.band).expect("summary");
    let songs = pending.iter().filter(|p| p.record_type == "song").count();
    assert_eq!(songs, summary.songs);
    assert!(pending.iter().any(|p| p.record_type == "band"));
    // Importing the same folder again changes nothing and adds nothing.
    lib.sync_target(w.band)
        .clear_outbox(i64::MAX)
        .expect("clear");
    lib.import_repository(&w.root.join("folder"))
        .expect("again");
    assert!(lib.pending_changes(w.band).expect("pending").is_empty());
}

// ------------------------------------------------------------------------ M4.5c additions

#[test]
fn join_with_only_the_code_finds_the_band_library() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let link = invite_bob(&w, &alice);
    sync(&alice, w.band, &w.session(LEADER));
    let code = InviteCode::for_band(w.band);
    // Other repositories the account sees: foreign content is skipped.
    w.host.plant_foreign("alice", "holiday-photos");
    let leader_token = Secret::new("tok-1");
    w.host
        .add_collaborator(
            &leader_token,
            &RepoRef::new("alice", "holiday-photos").expect("ref"),
            "bob",
            Permission::Write,
        )
        .expect("add");

    let bob = w.lib("bob");
    let found = bob
        .find_invite_by_code(&w.session(BOB), code)
        .expect("found");
    assert_eq!(found.repo, link.repo);
    assert_eq!(found.band_id, w.band);
    assert_eq!(found.host, link.host);
    assert_eq!(found.login, "bob");
    assert_eq!(found.user_id, Some(BOB));
    assert_eq!(found.band_name, link.band_name);
    assert_eq!(found.from, "alice");
    assert_eq!(found.code(), code);
    assert_eq!(
        w.host.st().reads.get(),
        1,
        "centerstage-* libraries first, the others only if none matches"
    );

    // Joining with it: the member mapped to Bob's account is found (no member ID in a code).
    let linked = bob
        .join_band(&found, &w.session(BOB), &JoinOptions::default())
        .expect("join");
    assert_eq!(linked.member_id, link.member_id.to_string());
    assert_eq!(library(&bob, w.band), library(&alice, w.band));

    // Carol sees no band library: not found (after looking at every repository).
    let err = w
        .lib("carol")
        .find_invite_by_code(&w.session(CAROL), code)
        .expect_err("none");
    assert!(matches!(err, SetupError::CodeNotFound), "{err:?}");
    assert_eq!(err.code(), "code_not_found");

    // Another code: not found, although Bob sees two repositories.
    let other = InviteCode::for_band(BandId::from_uuid(uuid::Uuid::from_u128(5)));
    assert!(matches!(
        w.lib("bob2").find_invite_by_code(&w.session(BOB), other),
        Err(SetupError::CodeNotFound)
    ));

    // A copy of the same band library: ambiguous, both named.
    w.host
        .duplicate("alice", &w.repo, &format!("{}-copy", w.repo));
    let err = w
        .lib("bob3")
        .find_invite_by_code(&w.session(BOB), code)
        .expect_err("ambiguous");
    let SetupError::CodeAmbiguous(names) = &err else {
        panic!("{err:?}")
    };
    assert_eq!(names.len(), 2, "{names:?}");
    assert_eq!(err.code(), "code_ambiguous");
}

#[test]
fn a_join_stopped_during_the_download_stays_resumable() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let invite = invite_bob(&w, &alice);
    sync(&alice, w.band, &w.session(LEADER));

    let bob = w.lib("bob");
    // The user stops while the library downloads (before anything reached the library).
    let hook = |s: Step| {
        if s == Step::Fetched {
            Err(SyncError::Cancelled)
        } else {
            Ok(())
        }
    };
    assert!(
        bob.join_band(
            &invite,
            &w.session(BOB),
            &JoinOptions {
                sync_on_step: Some(&hook),
                ..JoinOptions::default()
            },
        )
        .is_err()
    );
    assert!(bob.list_bands().expect("bands").is_empty());
    let cancelled = bob.cancel_setup(w.band).expect("cancel").expect("running");
    assert!(cancelled.resumable);
    // Idempotent.
    assert!(
        bob.cancel_setup(w.band)
            .expect("again")
            .expect("kept")
            .resumable
    );
    let status = bob.setup_status(w.band).expect("status").expect("kept");
    assert_eq!(status.kind, "join");
    assert!(status.stopped && status.resumable);
    assert!(bob.join_resumable(w.band).expect("resumable"));
    assert!(
        bob.band_library_dir(w.band).join(".git").is_dir(),
        "what was fetched is kept"
    );
    // The band is not in the library yet: it cannot be shared from here.
    assert!(
        bob.share_band(w.band, &w.session(BOB), &ShareOptions::default())
            .is_err()
    );

    // Joining again continues and finishes.
    bob.join_band(&invite, &w.session(BOB), &JoinOptions::default())
        .expect("continued");
    assert!(bob.setup_status(w.band).expect("status").is_none());
    assert!(!bob.join_resumable(w.band).expect("linked"));
    assert_eq!(library(&bob, w.band), library(&alice, w.band));

    // Discarding a stopped join before the download removes it completely.
    let carol_lib = w.lib("bob-discard");
    assert!(
        carol_lib
            .join_band(
                &invite,
                &w.session(BOB),
                &JoinOptions {
                    sync_on_step: Some(&hook),
                    ..JoinOptions::default()
                },
            )
            .is_err()
    );
    carol_lib.cancel_setup(w.band).expect("stop");
    let discarded = carol_lib
        .discard_setup(w.band)
        .expect("discard")
        .expect("was kept");
    assert!(!discarded.resumable);
    assert!(carol_lib.setup_status(w.band).expect("status").is_none());
    assert!(!carol_lib.join_resumable(w.band).expect("gone"));
    assert!(!carol_lib.band_library_dir(w.band).exists());
    // A fresh join works.
    carol_lib
        .join_band(&invite, &w.session(BOB), &JoinOptions::default())
        .expect("fresh join");
}

#[test]
fn a_join_discarded_after_the_download_is_still_resumable() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let invite = invite_bob(&w, &alice);
    sync(&alice, w.band, &w.session(LEADER));
    let bob = w.lib("bob");
    let hook = interrupt_at(SetupStep::Downloaded);
    let _ = bob.join_band(
        &invite,
        &w.session(BOB),
        &JoinOptions {
            on_step: Some(&hook),
            ..JoinOptions::default()
        },
    );
    let d = bob
        .discard_setup(w.band)
        .expect("discard")
        .expect("running");
    assert!(d.resumable, "the band and its working copy stay");
    assert!(bob.setup_status(w.band).expect("status").is_none());
    assert!(bob.join_resumable(w.band).expect("resumable"));
    bob.join_band(&invite, &w.session(BOB), &JoinOptions::default())
        .expect("resumed");
    assert!(bob.band_remote(w.band).expect("remote").is_some());
}

#[test]
fn sync_status_is_recorded_per_band() {
    let w = World::new();
    let alice = w.lib("alice");
    // Before sharing: never attempted, not due (not linked).
    let s = alice.sync_status(w.band).expect("status");
    assert_eq!(s.last_attempt_ms, None);
    assert!(!alice.sync_due(w.band, 0, 0).expect("due"));
    // The share's upload is a successful sync (M4.9d): not "not synchronized yet".
    let ts = 1_699_999_000;
    alice
        .share_band(
            w.band,
            &w.session(LEADER),
            &ShareOptions {
                now_unix_s: ts,
                ..ShareOptions::default()
            },
        )
        .expect("share");
    let s = alice.sync_status(w.band).expect("status");
    assert_eq!(s.last_attempt_ms, Some(ts * 1000));
    assert_eq!(s.last_success_ms, Some(ts * 1000));
    assert_eq!((s.last_error, s.consecutive_failures), (None, 0));
    assert!(!alice.sync_due(w.band, ts * 1000 + 1, 0).expect("due"));
    assert!(
        alice
            .sync_due(w.band, ts * 1000 + 1, ts * 1000 + 1)
            .expect("due on start"),
        "still due when the app starts again"
    );

    // The join's download likewise.
    let invite = invite_bob(&w, &alice);
    sync(&alice, w.band, &w.session(LEADER));
    let bob = w.lib("bob");
    let tj = ts + 30;
    bob.join_band(
        &invite,
        &w.session(BOB),
        &JoinOptions {
            now_unix_s: tj,
            ..JoinOptions::default()
        },
    )
    .expect("join");
    let s = bob.sync_status(w.band).expect("status");
    assert_eq!(s.last_attempt_ms, Some(tj * 1000));
    assert_eq!(s.last_success_ms, Some(tj * 1000));
    assert_eq!((s.last_error, s.consecutive_failures), (None, 0));
    assert!(!s.pending_changes);

    let id = alice.device_identity(w.band).expect("id").expect("linked");
    let t0 = 1_700_000_000;
    alice
        .sync_linked_band(w.band, &w.session(LEADER), SyncOptions::new(&id, t0))
        .expect("sync");
    let s = alice.sync_status(w.band).expect("status");
    assert_eq!(s.last_attempt_ms, Some(t0 * 1000));
    assert_eq!(s.last_success_ms, Some(t0 * 1000));
    assert_eq!(s.last_error, None);
    assert_eq!(s.consecutive_failures, 0);
    assert!(!s.pending_changes);
    let started = t0 * 1000 - 1;
    assert!(
        !alice
            .sync_due(w.band, t0 * 1000 + 60_000, started)
            .expect("due")
    );
    assert!(
        alice
            .sync_due(w.band, t0 * 1000 + 15 * 60_000, started)
            .expect("due")
    );

    // An edit: pending at once (read live), due after 5 minutes.
    alice
        .create_song(w.band, &song("Pending"), "Standard")
        .expect("edit");
    assert!(alice.sync_status(w.band).expect("status").pending_changes);
    assert!(
        alice
            .sync_due(w.band, t0 * 1000 + 5 * 60_000, started)
            .expect("due")
    );

    // The band library is gone (host unreachable for Git): failure recorded, success kept.
    let path = w.host.repo_path("alice", &w.repo);
    let moved = path.with_extension("moved");
    std::fs::rename(&path, &moved).expect("move away");
    let t1 = t0 + 600;
    let err = alice
        .sync_linked_band(w.band, &w.session(LEADER), SyncOptions::new(&id, t1))
        .expect_err("fails");
    let s = alice.sync_status(w.band).expect("status");
    assert_eq!(s.last_attempt_ms, Some(t1 * 1000));
    assert_eq!(s.last_success_ms, Some(t0 * 1000));
    assert_eq!(s.last_error.as_deref(), Some(err.code()));
    assert_eq!(s.consecutive_failures, 1);
    assert!(s.pending_changes);
    // Back-off: retried after 1 minute.
    assert!(
        !alice
            .sync_due(w.band, t1 * 1000 + 59_999, started)
            .expect("due")
    );
    assert!(
        alice
            .sync_due(w.band, t1 * 1000 + 60_000, started)
            .expect("due")
    );

    // Back again: success resets the failures and nothing is pending.
    std::fs::rename(&moved, &path).expect("move back");
    let t2 = t1 + 60;
    alice
        .sync_linked_band(w.band, &w.session(LEADER), SyncOptions::new(&id, t2))
        .expect("sync");
    let s = alice.sync_status(w.band).expect("status");
    assert_eq!(s.last_success_ms, Some(t2 * 1000));
    assert_eq!(s.last_error, None);
    assert_eq!(s.consecutive_failures, 0);
    assert!(!s.pending_changes);

    // A cancelled sync records the attempt only.
    let cancel = |_: Step| Err(SyncError::Cancelled);
    let t3 = t2 + 60;
    let mut opts = SyncOptions::new(&id, t3);
    opts.on_step = Some(&cancel);
    alice
        .create_song(w.band, &song("Another"), "Standard")
        .expect("edit");
    let err = alice
        .sync_linked_band(w.band, &w.session(LEADER), opts)
        .expect_err("cancelled");
    assert_eq!(err.code(), "cancelled");
    let s = alice.sync_status(w.band).expect("status");
    assert_eq!(s.last_attempt_ms, Some(t3 * 1000));
    assert_eq!(s.last_success_ms, Some(t2 * 1000));
    assert_eq!(s.consecutive_failures, 0);
}

/// A transport whose fetch is "aborted by the cancel": it sets the flag (the user pressed
/// Cancel during the download) and reports the network error an abandoned call may give.
struct CancelDuringFetch<'a> {
    inner: &'a Git2Transport,
    flag: &'a AtomicBool,
}

impl Transport for CancelDuringFetch<'_> {
    fn remote_head(&self, repo: &LibraryRepo) -> Result<Option<CommitId>, SyncError> {
        self.inner.remote_head(repo)
    }
    fn fetch(&self, _: &LibraryRepo) -> Result<Option<CommitId>, SyncError> {
        self.flag.store(true, Ordering::SeqCst);
        Err(SyncError::Network("connection aborted".into()))
    }
    fn fetch_limited(&self, repo: &LibraryRepo, _: u64) -> Result<Option<CommitId>, SyncError> {
        self.fetch(repo)
    }
    fn push(
        &self,
        repo: &LibraryRepo,
        commit: &CommitId,
        last_seen: Option<&CommitId>,
    ) -> Result<(), SyncError> {
        self.inner.push(repo, commit, last_seen)
    }
}

/// M4.9d: "Cancel" stops a manual sync – before it starts, between its steps, and during a
/// transfer – with the distinct code `cancelled`; only the attempt is recorded (no failure,
/// no back-off), and the next sync carries the edits.
#[test]
fn a_cancelled_sync_records_the_attempt_only() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let id = alice.device_identity(w.band).expect("id").expect("linked");
    let before = alice.sync_status(w.band).expect("status");
    alice
        .create_song(w.band, &song("Waiting"), "Standard")
        .expect("edit");
    let check = |t: i64, err: &SetupError| {
        assert_eq!(err.code(), "cancelled", "{err:?}");
        let s = alice.sync_status(w.band).expect("status");
        assert_eq!(s.last_attempt_ms, Some(t * 1000));
        assert_eq!(s.last_success_ms, before.last_success_ms);
        assert_eq!((s.last_error.as_deref(), s.consecutive_failures), (None, 0));
        assert!(s.pending_changes, "the edit still waits");
    };

    // Set before the sync starts.
    let flag = AtomicBool::new(true);
    let t1 = 1_700_000_100;
    let err = alice
        .sync_linked_band_cancellable(w.band, &w.session(LEADER), SyncOptions::new(&id, t1), &flag)
        .expect_err("cancelled");
    check(t1, &err);

    // Set by another thread while the sync runs (here: during its first step); the caller's
    // own step hook still runs until then.
    let flag = AtomicBool::new(false);
    let steps = AtomicU64::new(0);
    let on_step = |_: Step| {
        steps.fetch_add(1, Ordering::SeqCst);
        flag.store(true, Ordering::SeqCst);
        Ok(())
    };
    let t2 = t1 + 60;
    let mut opts = SyncOptions::new(&id, t2);
    opts.on_step = Some(&on_step);
    let err = alice
        .sync_linked_band_cancellable(w.band, &w.session(LEADER), opts, &flag)
        .expect_err("cancelled");
    check(t2, &err);
    assert_eq!(steps.load(Ordering::SeqCst), 1, "stopped at the next step");

    // During the download: the transport's error after the cancel is reported as cancelled.
    let flag = AtomicBool::new(false);
    let transport = CancelDuringFetch {
        inner: &w.transport,
        flag: &flag,
    };
    let session = HostSession {
        transport: &transport,
        ..w.session(LEADER)
    };
    let t3 = t2 + 60;
    let err = alice
        .sync_linked_band_cancellable(w.band, &session, SyncOptions::new(&id, t3), &flag)
        .expect_err("cancelled");
    check(t3, &err);

    // The next sync continues and carries the edit.
    let t4 = t3 + 60;
    let flag = AtomicBool::new(false);
    alice
        .sync_linked_band_cancellable(w.band, &w.session(LEADER), SyncOptions::new(&id, t4), &flag)
        .expect("sync");
    let s = alice.sync_status(w.band).expect("status");
    assert_eq!(s.last_success_ms, Some(t4 * 1000));
    assert!(!s.pending_changes);
}

/// M4.8 L3: the join screen shows the band library's owner as the host reports it (invite
/// links are not authenticated); the preview writes nothing.
#[test]
fn preview_join_shows_the_owner_from_the_host() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let invite = invite_bob(&w, &alice);
    sync(&alice, w.band, &w.session(LEADER));
    let bob = w.lib("bob");

    // Gitea adds collaborators at once: the repository is visible.
    let p = bob.preview_join(&w.session(BOB), &invite).expect("preview");
    assert_eq!(p.access, JoinAccess::Visible);
    assert_eq!(p.host, HOST);
    assert_eq!(p.owner_login.as_deref(), Some("alice"));
    assert_eq!(p.repo_name, w.repo);
    assert_eq!(p.private, Some(true));
    assert_eq!(p.inviter_login, None);
    assert_eq!(
        p.owner_is_known_leader, None,
        "the band is not on Bob's computer"
    );
    assert_eq!(p.band_name, invite.band_name);
    assert_eq!(p.from, "Alice Leader");
    assert!(
        bob.list_bands().expect("bands").is_empty(),
        "nothing written"
    );
    assert!(!bob.band_library_dir(w.band).exists());

    // The leader's own library knows the leader.
    let p = alice
        .preview_join(&w.session(LEADER), &invite)
        .expect("preview");
    assert_eq!(p.owner_is_known_leader, Some(true));

    // Carol (not invited) sees nothing.
    let p = w
        .lib("carol")
        .preview_join(&w.session(CAROL), &invite)
        .expect("preview");
    assert_eq!(p.access, JoinAccess::NotVisible);
    assert_eq!((p.owner_login, p.private), (None, None));
    assert_eq!(p.repo_name, w.repo, "the link's name");

    // A forged link to a lookalike library owned by someone else: once Bob knows the band,
    // the owner is not its leader.
    bob.join_band(&invite, &w.session(BOB), &JoinOptions::default())
        .expect("join");
    w.host
        .create_private_repo(
            &Secret::new(String::from("tok-2")),
            "centerstage-lookalike",
            "",
        )
        .expect("create");
    let forged = Invite {
        repo: RepoRef::new("bob", "centerstage-lookalike").expect("ref"),
        ..invite.clone()
    };
    let p = bob.preview_join(&w.session(BOB), &forged).expect("preview");
    assert_eq!(p.owner_login.as_deref(), Some("bob"));
    assert_eq!(p.owner_is_known_leader, Some(false));

    // Another host: refused.
    let elsewhere = Invite {
        host: HostAddress::parse("https://other.example.test").expect("address"),
        ..invite
    };
    assert!(matches!(
        bob.preview_join(&w.session(BOB), &elsewhere),
        Err(SetupError::HostMismatch { .. })
    ));
}

// ------------------------------------------------------------------- M4.8 security fixes

/// M1: a join never takes over another account's member record or a removed member.
#[test]
fn join_refuses_a_member_of_another_account_or_a_removed_one() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let mut invite = invite_bob(&w, &alice);
    let repo = RepoRef::new("alice", &w.repo).expect("ref");
    w.host
        .add_collaborator(&Secret::new("tok-1"), &repo, "carol", Permission::Write)
        .expect("add");
    sync(&alice, w.band, &w.session(LEADER));
    let bob_id = bob_member(&alice, w.band);
    let leader_id: MemberId = alice
        .member_list(w.band)
        .expect("members")
        .into_iter()
        .find(|m| m.device_account)
        .expect("me")
        .id
        .parse()
        .expect("id");

    // Carol picks Bob's (or Alice's) record explicitly: refused.
    invite.login = "carol".into();
    invite.user_id = None;
    invite.member_id = MemberId::new_v7();
    let carol = w.lib("carol");
    for taken in [bob_id, leader_id] {
        let err = carol
            .join_band(
                &invite,
                &w.session(CAROL),
                &JoinOptions {
                    member: Some(MemberChoice::Existing(taken)),
                    ..JoinOptions::default()
                },
            )
            .expect_err("taken");
        assert!(matches!(err, SetupError::MemberTaken), "{err:?}");
        assert_eq!(err.code(), "member_taken");
    }
    // An invite naming Bob's record, redeemed by Carol (login matches the edited invite).
    let mut forged = invite.clone();
    forged.member_id = bob_id;
    let err = w
        .lib("carol-forged")
        .join_band(&forged, &w.session(CAROL), &JoinOptions::default())
        .expect_err("taken");
    assert!(matches!(err, SetupError::MemberTaken), "{err:?}");
    let bob_member_now = alice
        .member_list(w.band)
        .expect("members")
        .into_iter()
        .find(|m| m.id == bob_id.to_string())
        .expect("bob");
    assert_eq!(bob_member_now.host_accounts[0].user_id, BOB, "unchanged");

    // Bob is removed: his record cannot be chosen any more.
    let rev = bob_member_now.revision;
    alice
        .remove_member(w.band, bob_id, &rev, &w.session(LEADER))
        .expect("remove");
    sync(&alice, w.band, &w.session(LEADER));
    let carol2 = w.lib("carol2");
    let err = carol2
        .join_band(
            &invite,
            &w.session(CAROL),
            &JoinOptions {
                member: Some(MemberChoice::Existing(bob_id)),
                ..JoinOptions::default()
            },
        )
        .expect_err("inactive");
    assert!(matches!(err, SetupError::MemberInactive), "{err:?}");
    assert_eq!(err.code(), "member_inactive");
    // "I am new" still works.
    carol2
        .join_band(
            &invite,
            &w.session(CAROL),
            &JoinOptions {
                member: Some(MemberChoice::New),
                ..JoinOptions::default()
            },
        )
        .expect("join as new");
}

/// M2: a large band library needs a confirmation; the download stops above the cap.
#[test]
fn join_asks_before_a_large_download_and_stops_above_the_cap() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let invite = invite_bob(&w, &alice);
    sync(&alice, w.band, &w.session(LEADER));
    w.host.size_kib.store(2048, Ordering::SeqCst);
    let limits = DownloadLimits {
        confirm_above_kib: 1024,
        ..DownloadLimits::default()
    };
    let bob = w.lib("bob");
    let err = bob
        .join_band(
            &invite,
            &w.session(BOB),
            &JoinOptions {
                limits,
                ..JoinOptions::default()
            },
        )
        .expect_err("confirm");
    assert!(
        matches!(
            err,
            SetupError::LargeDownload {
                size_kib: 2048,
                threshold_kib: 1024
            }
        ),
        "{err:?}"
    );
    assert_eq!(err.code(), "large_download");
    assert!(!bob.band_library_dir(w.band).exists(), "nothing downloaded");

    // Confirmed, but the host sends more than the hard cap allows.
    let tiny = DownloadLimits {
        confirm_above_kib: 1024,
        hard_cap_bytes: 64,
    };
    w.host.size_kib.store(0, Ordering::SeqCst);
    let err = bob
        .join_band(
            &invite,
            &w.session(BOB),
            &JoinOptions {
                limits: tiny,
                ..JoinOptions::default()
            },
        )
        .expect_err("cap");
    assert!(
        matches!(err, SetupError::Sync(SyncError::DownloadTooLarge { .. })),
        "{err:?}"
    );
    assert_eq!(err.code(), "download_too_large");

    // Confirmed size: joins.
    w.host.size_kib.store(2048, Ordering::SeqCst);
    bob.join_band(
        &invite,
        &w.session(BOB),
        &JoinOptions {
            limits,
            confirmed_size_kib: Some(2048),
            ..JoinOptions::default()
        },
    )
    .expect("confirmed");
    assert!(bob.band_remote(w.band).expect("remote").is_some());
}

/// L2: a clone address on another host than the session's is refused before any working
/// copy exists (the account's token can only go to its own host).
#[test]
fn join_refuses_a_clone_address_on_another_host() {
    let w = World::new();
    let alice = w.lib("alice");
    share(&w, &alice);
    let invite = invite_bob(&w, &alice);
    sync(&alice, w.band, &w.session(LEADER));
    let bob = w.lib("bob");
    for foreign in [
        "https://evil.example.test/alice/library.git",
        "https://git.example.test:8443/alice/library.git",
    ] {
        *w.host.clone_url.lock().expect("lock") = Some(foreign.into());
        let err = bob
            .join_band(&invite, &w.session(BOB), &JoinOptions::default())
            .expect_err("foreign host");
        assert!(matches!(err, SetupError::HostMismatch { .. }), "{err:?}");
        assert!(!bob.band_library_dir(w.band).exists());
    }
}
