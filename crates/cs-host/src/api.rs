//! Host-neutral API types and the [`GitHost`] trait (Gitea, GitHub).

use crate::redact::Secret;
use crate::{HostAddress, HostError};

/// Which kind of host this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HostKind {
    /// Gitea and compatible servers (authorization code + PKCE + loopback).
    Gitea,
    /// GitHub (device flow, RFC 8628).
    GitHub,
}

/// A host account. `id` is authoritative (logins can be renamed, ADR-0019 §3.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostUser {
    pub id: u64,
    pub login: String,
    pub full_name: String,
    pub avatar_url: String,
}

/// `owner/name` of a repository. Both parts are checked by [`RepoRef::new`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RepoRef {
    owner: String,
    name: String,
}

impl RepoRef {
    pub fn new(owner: &str, name: &str) -> Result<Self, HostError> {
        check_login(owner)?;
        check_repo_name(name)?;
        Ok(Self {
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// A repository as the host reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRepo {
    pub id: u64,
    pub repo: RepoRef,
    pub private: bool,
    /// Lags behind pushes on Gitea (M4.1 V10): never use it to decide whether an upload ran.
    pub empty: bool,
    pub default_branch: String,
    /// HTTPS clone address (for `cs-sync`; never contains credentials).
    pub clone_url: String,
    /// Size in KiB as reported (lags behind pushes).
    pub size_kib: u64,
}

/// Repositories per page of [`GitHost::list_repos`].
pub const REPO_PAGE_LIMIT: u32 = 50;

/// One page of [`GitHost::list_repos`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoPage {
    pub repos: Vec<HostRepo>,
    /// The page to ask for next; `None` on the last page.
    pub next_page: Option<u32>,
}

/// What adding a collaborator did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollaboratorAdded {
    /// Access is effective now (Gitea).
    Added,
    /// An invitation was created that the member must accept (GitHub).
    Invited,
}

/// An open invitation to a repository. GitHub adds collaborators by invitation: access is
/// effective only after the invitee accepted it ([`GitHost::accept_invitation`]); until then
/// the leader sees it here ("invitation pending" / "expired"). Hosts that add collaborators
/// at once (Gitea) have none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostInvitation {
    pub id: u64,
    pub repo: RepoRef,
    pub invitee: HostUser,
    /// The host's permission name (GitHub: `read`, `write`, `admin`, ...).
    pub permission: String,
    /// Expired invitations cannot be accepted; invite again.
    pub expired: bool,
}

/// An invitation the signed-in user received (member side, not accepted yet): what the host
/// says about the repository before the user can see it (GitHub). Hosts without invitations
/// have none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedInvitation {
    pub id: u64,
    pub repo: RepoRef,
    /// Who invited (as the host reports it).
    pub inviter: Option<HostUser>,
    /// Whether the repository is private, when the host says so.
    pub private: Option<bool>,
    pub expired: bool,
}

/// Collaborator permission. Every band member needs `Write` (ADR-0019 §3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Read,
    Write,
    Admin,
}

impl Permission {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::Admin => "admin",
        }
    }
}

/// Access and refresh tokens from a token endpoint.
#[derive(Debug, Clone)]
pub struct TokenSet {
    pub access_token: Secret,
    pub refresh_token: Option<Secret>,
    /// Unix seconds when the access token expires, if the host says.
    pub expires_at: Option<i64>,
}

/// Exchanges a refresh token for a new [`TokenSet`]. Host-specific (token endpoint with
/// `client_id`, no secret; GitHub may refuse that: [`HostError::RefreshNeedsClientSecret`]).
pub trait TokenRefresher: Send + Sync {
    /// Refreshes. An `invalid_grant` answer (expired or revoked) is
    /// [`HostError::SignInRequired`]; network errors stay network errors.
    fn refresh(&self, refresh_token: &Secret) -> Result<TokenSet, HostError>;
}

/// The host API the app needs after sign-in. Every call takes the access token; use
/// [`crate::Account::call`] for refresh and the 401 path.
pub trait GitHost: Send + Sync {
    fn kind(&self) -> HostKind;
    fn address(&self) -> &HostAddress;

    /// The signed-in user (`GET /api/v1/user` on Gitea). Also the check "is the token still
    /// good?" after a Git failure (M4.1: git2 on WinHTTP reports no 401).
    fn current_user(&self, token: &Secret) -> Result<HostUser, HostError>;

    /// Looks up an account by login. `Ok(None)` when the host answers 404 – which Gitea also
    /// does for users with private visibility (M4.1 V10), so "not found" is not proof.
    fn find_user(&self, token: &Secret, login: &str) -> Result<Option<HostUser>, HostError>;

    /// Creates a **private**, empty repository with default branch `main` under the
    /// signed-in user, reads it back and fails with [`HostError::NotPrivate`] if the host
    /// reports it as public. A taken name is [`HostError::AlreadyExists`].
    fn create_private_repo(
        &self,
        token: &Secret,
        name: &str,
        description: &str,
    ) -> Result<HostRepo, HostError>;

    /// Reads a repository. [`HostError::NotFound`] also when access was removed.
    fn get_repo(&self, token: &Secret, repo: &RepoRef) -> Result<HostRepo, HostError>;

    /// Repositories the signed-in user can access (own, collaborator, organisations), one
    /// page of at most [`REPO_PAGE_LIMIT`] (`page` starts at 1; 0 is read as 1). Used to pick
    /// an existing band library (e.g. joining with only the short code).
    fn list_repos(&self, token: &Secret, page: u32) -> Result<RepoPage, HostError>;

    /// The repository's default branch as the host reports it. [`HostError::NotFound`] also
    /// when access was removed; an empty name is [`HostError::UnexpectedResponse`].
    fn default_branch(&self, token: &Secret, repo: &RepoRef) -> Result<String, HostError> {
        let r = self.get_repo(token, repo)?;
        if r.default_branch.trim().is_empty() {
            return Err(HostError::UnexpectedResponse(
                "the repository has no default branch".into(),
            ));
        }
        Ok(r.default_branch)
    }

    /// Protects `branch` against force pushes (and deletion); pushes stay allowed for
    /// collaborators with write access. Idempotent; verified by reading the rule back.
    fn protect_branch(&self, token: &Secret, repo: &RepoRef, branch: &str)
    -> Result<(), HostError>;

    /// Adds `login` as collaborator.
    fn add_collaborator(
        &self,
        token: &Secret,
        repo: &RepoRef,
        login: &str,
        permission: Permission,
    ) -> Result<CollaboratorAdded, HostError>;

    /// Lists the collaborators (not the owner).
    fn list_collaborators(
        &self,
        token: &Secret,
        repo: &RepoRef,
    ) -> Result<Vec<HostUser>, HostError>;

    /// Removes `login`'s access. Removing someone who is no collaborator is `Ok`.
    fn remove_collaborator(
        &self,
        token: &Secret,
        repo: &RepoRef,
        login: &str,
    ) -> Result<(), HostError>;

    /// Open invitations to `repo` (leader side). Hosts without invitations: empty.
    fn list_invitations(
        &self,
        token: &Secret,
        repo: &RepoRef,
    ) -> Result<Vec<HostInvitation>, HostError> {
        let _ = (token, repo);
        Ok(Vec::new())
    }

    /// The invitations the signed-in user received and has not accepted yet (member side).
    /// Hosts without invitations: empty.
    fn received_invitations(&self, token: &Secret) -> Result<Vec<ReceivedInvitation>, HostError> {
        let _ = token;
        Ok(Vec::new())
    }

    /// Accepts the signed-in user's open invitation to `repo` (member side, before the
    /// first download). `Ok(true)`: accepted now; `Ok(false)`: none open (already a
    /// collaborator, or a host without invitations); an expired one is
    /// [`HostError::InvitationExpired`].
    fn accept_invitation(&self, token: &Secret, repo: &RepoRef) -> Result<bool, HostError> {
        let _ = (token, repo);
        Ok(false)
    }

    /// The bytes of a small file at the tip of `branch` (e.g. a band library's
    /// `manifest.json`, to recognise a library by its band ID without downloading it).
    /// `Ok(None)` when the file, the branch or the repository content does not exist; a file
    /// larger than `max_bytes` is [`HostError::UnexpectedResponse`]. `path` must pass
    /// [`check_file_path`]. Hosts without this API return [`HostError::Unsupported`].
    fn read_file(
        &self,
        token: &Secret,
        repo: &RepoRef,
        branch: &str,
        path: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, HostError> {
        let _ = (token, repo, branch, path, max_bytes);
        Err(HostError::Unsupported(
            "reading files from a repository".into(),
        ))
    }
}

/// Repository file paths for [`GitHost::read_file`]: `/`-separated segments of ASCII
/// letters, digits, `-`, `_`, `.` (not `.`/`..`), at most 200 characters.
pub fn check_file_path(path: &str) -> Result<(), HostError> {
    if path.is_empty() || path.len() > 200 {
        return Err(HostError::InvalidInput(
            "file path: 1 to 200 characters".into(),
        ));
    }
    for seg in path.split('/') {
        check_segment(seg, 200, "file path")?;
    }
    Ok(())
}

/// Logins: ASCII letters, digits, `-`, `_`, `.`; 1–64 characters; not `.`/`..`.
pub fn check_login(login: &str) -> Result<(), HostError> {
    check_segment(login, 64, "user name")
}

/// Repository names: ASCII letters, digits, `-`, `_`, `.`; 1–100 characters; not
/// `.`/`..`, not ending in `.git`.
pub fn check_repo_name(name: &str) -> Result<(), HostError> {
    check_segment(name, 100, "repository name")?;
    if name.to_ascii_lowercase().ends_with(".git") {
        return Err(HostError::InvalidInput(
            "a repository name must not end in .git".into(),
        ));
    }
    Ok(())
}

fn check_segment(s: &str, max: usize, what: &str) -> Result<(), HostError> {
    let ok = !s.is_empty()
        && s.len() <= max
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    if ok {
        Ok(())
    } else {
        Err(HostError::InvalidInput(format!(
            "{what} may only contain letters, digits, '-', '_' and '.' (1–{max} characters)"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_checked_before_they_reach_a_url() {
        assert!(RepoRef::new("alice", "centerstage-the-band").is_ok());
        for (o, n) in [
            ("alice", "../x"),
            ("al/ice", "x"),
            ("alice", "x?y"),
            ("alice", ""),
            ("..", "x"),
            ("alice", "x.git"),
            ("alice", "a b"),
        ] {
            assert!(RepoRef::new(o, n).is_err(), "{o}/{n}");
        }
    }
}
