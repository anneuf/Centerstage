//! A fake Git host for screenshots and tests (M4.5b). **Debug builds only** (the module is
//! compiled out of release builds; enabled by `CS_DESKTOP_DEBUG_FAKE_HOST=<dir>`, read in
//! `lib.rs`, or by tests through `AppState::open_with_fake_host`).
//!
//! It implements `cs_host::GitHost` with band libraries in local bare repositories below
//! `<dir>/host/`, so sharing, joining, inviting and synchronizing run the real `cs-app` code
//! end to end without a network. Its state (repositories, collaborators) is a JSON file in
//! `<dir>`, so a second app process (another data dir, the "member") sees what the first one
//! shared. Users are synthetic: 1 `alex`, 2 `sam`, 3 `kim`. Tokens are `tok-<user id>`.
//!
//! `<dir>/mode.txt` (read on every call; missing = defaults), one `key=value` per line:
//! `user=<login>` who signs in (default `alex`); `fail=offline` every host call and transfer
//! fails like a lost connection; `fail=public` the host creates repositories as public;
//! `delay_ms=<n>` each host call waits (progress becomes visible); `sign_in_ms=<n>` how long
//! the "browser" takes (default 1500); `device_flow=1` the test host signs in with a code like
//! GitHub (`device_expires_s=<n>` its lifetime, default 900; `user=nobody` = declined);
//! `invitation=pending|expired` + `invited=<login>` an open invitation of that user to every
//! band library (GitHub's "invited, not accepted yet"). `read_file` (M4.5c, "join with a code") reads from the
//! bare repositories.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use cs_host::{
    CollaboratorAdded, Credential, CredentialKey, CredentialKind, CredentialStore, GitHost,
    HostAddress, HostError, HostInvitation, HostKind, HostRepo, HostUser, Permission, RepoPage,
    RepoRef, Secret,
};
use cs_sync::{CommitId, Git2Transport, LibraryRepo, SyncError, Transport};
use serde::{Deserialize, Serialize};

/// The fake host's address (`.example` is reserved, RFC 2606).
pub const FAKE_HOST: &str = "https://band-host.example";
/// Public client ID the fake accepts (any non-empty value works).
pub const FAKE_CLIENT_ID: &str = "fake-client";
/// The code the fake device flow shows.
pub const FAKE_USER_CODE: &str = "WDJB-MJHT";

const USERS: [(u64, &str, &str); 3] = [
    (1, "alex", "Alex Leader"),
    (2, "sam", "Sam Drums"),
    (3, "kim", "Kim Keys"),
];

fn user(id: u64) -> Option<HostUser> {
    USERS
        .iter()
        .find(|u| u.0 == id)
        .map(|&(id, login, full)| HostUser {
            id,
            login: login.into(),
            full_name: full.into(),
            avatar_url: String::new(),
        })
}

fn user_by_login(login: &str) -> Option<HostUser> {
    USERS
        .iter()
        .find(|u| u.1.eq_ignore_ascii_case(login))
        .and_then(|u| user(u.0))
}

/// `mode.txt`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mode {
    pub user: Option<String>,
    pub fail: Option<String>,
    pub delay_ms: u64,
    pub sign_in_ms: Option<u64>,
    pub device_flow: bool,
    pub device_expires_s: Option<u64>,
    pub invitation: Option<String>,
    pub invited: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RepoState {
    owner: String,
    name: String,
    id: u64,
    private: bool,
    collaborators: BTreeSet<u64>,
    protected: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct State {
    next_id: u64,
    repos: Vec<RepoState>,
}

/// The fake host (see the module documentation).
pub struct FakeHost {
    root: PathBuf,
    address: HostAddress,
    lock: Mutex<()>,
}

impl std::fmt::Debug for FakeHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeHost")
            .field("root", &self.root)
            .finish()
    }
}

impl FakeHost {
    /// The fake host keeping its state in `root` (created if missing).
    pub fn new(root: &Path) -> Result<Self, HostError> {
        std::fs::create_dir_all(root.join("host"))
            .map_err(|e| HostError::Network(format!("fake host folder: {e}")))?;
        Ok(Self {
            root: root.to_path_buf(),
            address: HostAddress::parse(FAKE_HOST)?,
            lock: Mutex::new(()),
        })
    }

    #[must_use]
    pub fn host_address(&self) -> &HostAddress {
        &self.address
    }

    /// The current `mode.txt`.
    #[must_use]
    pub fn mode(&self) -> Mode {
        let text = std::fs::read_to_string(self.root.join("mode.txt")).unwrap_or_default();
        let mut m = Mode::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "user" if !v.is_empty() => m.user = Some(v.to_owned()),
                "fail" if !v.is_empty() => m.fail = Some(v.to_owned()),
                "delay_ms" => m.delay_ms = v.parse().unwrap_or(0),
                "sign_in_ms" => m.sign_in_ms = v.parse().ok(),
                "device_flow" => m.device_flow = v == "1",
                "device_expires_s" => m.device_expires_s = v.parse().ok(),
                "invitation" if !v.is_empty() => m.invitation = Some(v.to_owned()),
                "invited" if !v.is_empty() => m.invited = Some(v.to_owned()),
                _ => {}
            }
        }
        m
    }

    fn offline(&self) -> bool {
        self.mode().fail.as_deref() == Some("offline")
    }

    /// Waits `delay_ms` and fails when offline (every host call starts with this).
    fn enter(&self) -> Result<(), HostError> {
        let mode = self.mode();
        if mode.delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(mode.delay_ms.min(5_000)));
        }
        if mode.fail.as_deref() == Some("offline") {
            return Err(HostError::Network("no connection (simulated)".into()));
        }
        Ok(())
    }

    /// Fails like a lost connection when `mode.txt` says so (the device flow's first call).
    pub fn enter_public(&self) -> Result<(), HostError> {
        self.enter()
    }

    /// The "browser" part of a sign-in: waits `sign_in_ms` (or until `cancel`), then signs in
    /// as `user`.
    pub fn sign_in(&self, cancel: &AtomicBool) -> Result<HostUser, HostError> {
        let mode = self.mode();
        let until = Instant::now() + Duration::from_millis(mode.sign_in_ms.unwrap_or(1_500));
        while Instant::now() < until {
            if cancel.load(Ordering::SeqCst) {
                return Err(HostError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        self.enter()?;
        user_by_login(mode.user.as_deref().unwrap_or("alex")).ok_or(HostError::SignInDenied)
    }

    /// A personal access token sign-in: `tok-<id>` of a known user.
    pub fn sign_in_with_token(&self, token: &Secret) -> Result<HostUser, HostError> {
        self.enter()?;
        self.me(token).map_err(|_| HostError::SignInRequired)
    }

    fn state_path(&self) -> PathBuf {
        self.root.join("fake-host.json")
    }

    fn load(&self) -> State {
        std::fs::read(self.state_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(State {
                next_id: 100,
                repos: Vec::new(),
            })
    }

    fn save(&self, st: &State) -> Result<(), HostError> {
        let bytes = serde_json::to_vec_pretty(st)
            .map_err(|e| HostError::UnexpectedResponse(e.to_string()))?;
        let tmp = self.state_path().with_extension("json.tmp");
        std::fs::write(&tmp, bytes)
            .and_then(|()| std::fs::rename(&tmp, self.state_path()))
            .map_err(|e| HostError::Network(format!("fake host state: {e}")))
    }

    fn with_state<T>(
        &self,
        f: impl FnOnce(&mut State) -> Result<T, HostError>,
    ) -> Result<T, HostError> {
        let _g = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut st = self.load();
        let out = f(&mut st)?;
        self.save(&st)?;
        Ok(out)
    }

    fn me(&self, token: &Secret) -> Result<HostUser, HostError> {
        token
            .expose()
            .strip_prefix("tok-")
            .and_then(|s| s.parse().ok())
            .and_then(user)
            .ok_or(HostError::Unauthorized)
    }

    fn repo_path(&self, owner: &str, name: &str) -> PathBuf {
        self.root
            .join("host")
            .join(owner)
            .join(format!("{name}.git"))
    }

    fn repo_json(&self, r: &RepoState) -> Result<HostRepo, HostError> {
        Ok(HostRepo {
            id: r.id,
            repo: RepoRef::new(&r.owner, &r.name)?,
            private: r.private,
            empty: true,
            default_branch: "main".into(),
            clone_url: self
                .repo_path(&r.owner, &r.name)
                .to_str()
                .ok_or_else(|| HostError::UnexpectedResponse("path".into()))?
                .to_owned(),
            size_kib: 0,
        })
    }

    fn find<'a>(st: &'a mut State, repo: &RepoRef) -> Option<&'a mut RepoState> {
        st.repos
            .iter_mut()
            .find(|r| r.owner == repo.owner() && r.name == repo.name())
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
        self.enter()?;
        self.me(token)
    }

    fn find_user(&self, token: &Secret, login: &str) -> Result<Option<HostUser>, HostError> {
        self.enter()?;
        self.me(token)?;
        Ok(user_by_login(login))
    }

    fn create_private_repo(
        &self,
        token: &Secret,
        name: &str,
        _description: &str,
    ) -> Result<HostRepo, HostError> {
        self.enter()?;
        let me = self.me(token)?;
        let public = self.mode().fail.as_deref() == Some("public");
        let path = self.repo_path(&me.login, name);
        let repo = self.with_state(|st| {
            if st
                .repos
                .iter()
                .any(|r| r.owner == me.login && r.name == name)
            {
                return Err(HostError::AlreadyExists(name.into()));
            }
            git2::Repository::init_bare(&path)
                .map_err(|e| HostError::UnexpectedResponse(format!("fake host: {e}")))?;
            st.next_id += 1;
            let r = RepoState {
                owner: me.login.clone(),
                name: name.to_owned(),
                id: st.next_id,
                private: !public,
                collaborators: BTreeSet::new(),
                protected: false,
            };
            st.repos.push(r.clone());
            Ok(r)
        })?;
        if public {
            return Err(HostError::NotPrivate {
                full_name: format!("{}/{name}", me.login),
            });
        }
        self.repo_json(&repo)
    }

    fn get_repo(&self, token: &Secret, repo: &RepoRef) -> Result<HostRepo, HostError> {
        self.enter()?;
        let me = self.me(token)?;
        let st = self.load();
        let r = st
            .repos
            .iter()
            .find(|r| r.owner == repo.owner() && r.name == repo.name())
            .ok_or(HostError::NotFound)?;
        if r.owner != me.login && !r.collaborators.contains(&me.id) {
            return Err(HostError::NotFound);
        }
        self.repo_json(r)
    }

    fn list_repos(&self, token: &Secret, page: u32) -> Result<RepoPage, HostError> {
        self.enter()?;
        let me = self.me(token)?;
        let st = self.load();
        let repos = if page <= 1 {
            st.repos
                .iter()
                .filter(|r| r.owner == me.login || r.collaborators.contains(&me.id))
                .map(|r| self.repo_json(r))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            Vec::new()
        };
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
        self.enter()?;
        self.me(token)?;
        self.with_state(|st| {
            Self::find(st, repo).ok_or(HostError::NotFound)?.protected = true;
            Ok(())
        })
    }

    fn add_collaborator(
        &self,
        token: &Secret,
        repo: &RepoRef,
        login: &str,
        _permission: Permission,
    ) -> Result<CollaboratorAdded, HostError> {
        self.enter()?;
        let me = self.me(token)?;
        let u = user_by_login(login).ok_or(HostError::NotFound)?;
        self.with_state(|st| {
            let r = Self::find(st, repo).ok_or(HostError::NotFound)?;
            if r.owner != me.login {
                return Err(HostError::Forbidden("only the owner".into()));
            }
            r.collaborators.insert(u.id);
            Ok(CollaboratorAdded::Added)
        })
    }

    fn list_collaborators(
        &self,
        token: &Secret,
        repo: &RepoRef,
    ) -> Result<Vec<HostUser>, HostError> {
        self.enter()?;
        self.me(token)?;
        let mut st = self.load();
        let r = Self::find(&mut st, repo).ok_or(HostError::NotFound)?;
        Ok(r.collaborators.iter().filter_map(|id| user(*id)).collect())
    }

    fn list_invitations(
        &self,
        token: &Secret,
        repo: &RepoRef,
    ) -> Result<Vec<HostInvitation>, HostError> {
        self.enter()?;
        self.me(token)?;
        let mode = self.mode();
        let invitee = mode.invited.as_deref().and_then(user_by_login);
        Ok(match (mode.invitation, invitee) {
            (Some(state), Some(invitee)) => vec![HostInvitation {
                id: 1,
                repo: repo.clone(),
                invitee,
                permission: "write".into(),
                expired: state == "expired",
            }],
            _ => Vec::new(),
        })
    }

    fn remove_collaborator(
        &self,
        token: &Secret,
        repo: &RepoRef,
        login: &str,
    ) -> Result<(), HostError> {
        self.enter()?;
        self.me(token)?;
        let id = user_by_login(login).map(|u| u.id);
        self.with_state(|st| {
            let r = Self::find(st, repo).ok_or(HostError::NotFound)?;
            if let Some(id) = id {
                r.collaborators.remove(&id);
            }
            Ok(())
        })
    }

    /// A file at the tip of `branch` of a band library the account can see (M4.5c: "join with
    /// a code" reads `manifest.json`).
    fn read_file(
        &self,
        token: &Secret,
        repo: &RepoRef,
        branch: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, HostError> {
        cs_host::api::check_file_path(path)?;
        self.get_repo(token, repo)?;
        let bad = |e: git2::Error| HostError::UnexpectedResponse(format!("fake host: {e}"));
        let git =
            git2::Repository::open_bare(self.repo_path(repo.owner(), repo.name())).map_err(bad)?;
        let Ok(reference) = git.find_reference(&format!("refs/heads/{branch}")) else {
            return Ok(None);
        };
        let tree = reference.peel_to_tree().map_err(bad)?;
        let Ok(entry) = tree.get_path(Path::new(path)) else {
            return Ok(None);
        };
        let Ok(blob) = entry.to_object(&git).and_then(|o| o.peel_to_blob()) else {
            return Ok(None);
        };
        if blob.content().len() > max_bytes {
            return Err(HostError::UnexpectedResponse("file too large".into()));
        }
        Ok(Some(blob.content().to_vec()))
    }
}

/// Credentials of the fake host: always `tok-<user id>` for a known user, until signed out
/// in this process (nothing is written to the OS credential store).
#[derive(Debug, Default)]
pub struct FakeStore {
    signed_out: Mutex<BTreeMap<String, ()>>,
}

impl CredentialStore for FakeStore {
    fn load(&self, key: &CredentialKey) -> Result<Option<Credential>, HostError> {
        if self
            .signed_out
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(&key.entry_name())
        {
            return Ok(None);
        }
        Ok(user(key.user_id()).map(|u| Credential {
            kind: CredentialKind::Pat,
            access_token: Secret::new(format!("tok-{}", u.id)),
            refresh_token: None,
            expires_at: None,
            login: u.login,
            user_id: u.id,
        }))
    }

    fn save(&self, key: &CredentialKey, _credential: &Credential) -> Result<(), HostError> {
        self.signed_out
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&key.entry_name());
        Ok(())
    }

    fn delete(&self, key: &CredentialKey) -> Result<(), HostError> {
        self.signed_out
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.entry_name(), ());
        Ok(())
    }
}

/// The local-repository transport of the fake host; fails like a lost connection while
/// `fail=offline`.
pub struct FakeTransport {
    pub host: std::sync::Arc<FakeHost>,
    pub inner: Git2Transport,
}

impl FakeTransport {
    fn check(&self) -> Result<(), SyncError> {
        if self.host.offline() {
            return Err(SyncError::Network("no connection (simulated)".into()));
        }
        Ok(())
    }
}

impl Transport for FakeTransport {
    fn remote_head(&self, repo: &LibraryRepo) -> Result<Option<CommitId>, SyncError> {
        self.check()?;
        self.inner.remote_head(repo)
    }

    fn fetch(&self, repo: &LibraryRepo) -> Result<Option<CommitId>, SyncError> {
        self.check()?;
        self.inner.fetch(repo)
    }

    fn push(
        &self,
        repo: &LibraryRepo,
        commit: &CommitId,
        last_seen: Option<&CommitId>,
    ) -> Result<(), SyncError> {
        self.check()?;
        self.inner.push(repo, commit, last_seen)
    }
}
