//! Remote addresses and credentials.
//!
//! - A [`RemoteUrl`] never contains user info, a query or a fragment: credentials are only
//!   supplied through a [`CredentialSource`] at the moment the host asks for them, never stored
//!   in the clone's configuration, never read from the user's Git configuration, credential
//!   helpers or the environment.
//! - `https://` is the production scheme. TLS is verified by libgit2 against the system trust
//!   store (WinHTTP on Windows, SecureTransport on macOS, OpenSSL with the system CA bundle on
//!   Linux); there is no "trust anyway" and no pinned-certificate exception (ADR-0019 §1.3,
//!   threat T23).
//! - `http://` exists only in debug builds and only with [`RemotePolicy::allow_plain_http`]
//!   (development Gitea without TLS, ADR-0019 V12). A release build refuses it whatever the
//!   policy says.
//! - Absolute local paths (bare repositories on disk) need [`RemotePolicy::allow_local`]; used
//!   by the tests and possibly a later "sync through a folder" feature.

use std::fmt;
use std::path::Path;

use crate::SyncError;

/// What a [`RemoteUrl`] points to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteKind {
    /// `https://host[:port]/path`.
    Https,
    /// `http://host[:port]/path` – debug builds only.
    Http,
    /// An absolute path to a (bare) repository on disk.
    Local,
}

/// Which kinds of remote addresses are accepted besides `https://`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RemotePolicy {
    /// Absolute local paths.
    pub allow_local: bool,
    /// `http://` (ignored in release builds: always refused there).
    pub allow_plain_http: bool,
}

impl RemotePolicy {
    /// Production: `https://` only.
    pub const HTTPS_ONLY: Self = Self {
        allow_local: false,
        allow_plain_http: false,
    };
    /// `https://` and local paths (tests, folder remotes).
    pub const WITH_LOCAL: Self = Self {
        allow_local: true,
        allow_plain_http: false,
    };
}

/// A validated, normalized remote address (no credentials in it, ever).
#[derive(Clone, PartialEq, Eq)]
pub struct RemoteUrl {
    kind: RemoteKind,
    /// Normalized: lowercase scheme and authority; for local remotes the path as given.
    url: String,
    /// `host[:port]`, lowercase (empty for local remotes).
    authority: String,
}

impl fmt::Debug for RemoteUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RemoteUrl({})", self.url)
    }
}

impl fmt::Display for RemoteUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.url)
    }
}

fn invalid(why: &str) -> SyncError {
    SyncError::InvalidRemote(why.to_owned())
}

impl RemoteUrl {
    /// Parses and validates a remote address under `policy`.
    pub fn parse(s: &str, policy: RemotePolicy) -> Result<Self, SyncError> {
        if s.is_empty() {
            return Err(invalid("empty address"));
        }
        if s.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(invalid("whitespace or control character in the address"));
        }
        let lower = s.to_ascii_lowercase();
        let (kind, rest) = if lower.starts_with("https://") {
            (RemoteKind::Https, &s["https://".len()..])
        } else if lower.starts_with("http://") {
            if !(cfg!(debug_assertions) && policy.allow_plain_http) {
                return Err(invalid(
                    "http:// is not allowed (https:// only; debug builds may allow it)",
                ));
            }
            (RemoteKind::Http, &s["http://".len()..])
        } else if s.contains("://") || lower.starts_with("file:") {
            return Err(invalid("unsupported scheme (https:// only)"));
        } else {
            if !policy.allow_local {
                return Err(invalid("local paths are not allowed here"));
            }
            if !Path::new(s).is_absolute() {
                return Err(invalid("a local remote must be an absolute path"));
            }
            return Ok(Self {
                kind: RemoteKind::Local,
                url: s.to_owned(),
                authority: String::new(),
            });
        };
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let authority = check_authority(authority)?;
        check_path(path)?;
        let scheme = if kind == RemoteKind::Https {
            "https"
        } else {
            "http"
        };
        Ok(Self {
            kind,
            url: format!("{scheme}://{authority}{path}"),
            authority,
        })
    }

    /// A local repository path (needs no policy: the caller chose a path explicitly).
    pub fn local(path: &Path) -> Result<Self, SyncError> {
        let s = path
            .to_str()
            .ok_or_else(|| invalid("the path is not valid UTF-8"))?;
        Self::parse(s, RemotePolicy::WITH_LOCAL)
    }

    /// The normalized address as given to libgit2.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.url
    }

    #[must_use]
    pub fn kind(&self) -> RemoteKind {
        self.kind
    }

    /// `host[:port]` (lowercase) of a network remote; `None` for local paths.
    #[must_use]
    pub fn authority(&self) -> Option<&str> {
        (self.kind != RemoteKind::Local).then_some(self.authority.as_str())
    }

    /// `scheme://host[:port]` (lowercase; the scheme's default port left out), `None` for
    /// local remotes. Two remotes with the same origin get the same credentials.
    #[must_use]
    pub fn origin(&self) -> Option<String> {
        let (scheme, default_port) = match self.kind {
            RemoteKind::Https => ("https", ":443"),
            RemoteKind::Http => ("http", ":80"),
            RemoteKind::Local => return None,
        };
        let authority = self
            .authority
            .strip_suffix(default_port)
            .unwrap_or(&self.authority);
        Some(format!("{scheme}://{authority}"))
    }

    /// Whether `requested` (a URL libgit2 is about to send credentials to) is on this remote's
    /// scheme and host. Anything else (a redirect, an `insteadOf` rewrite) gets no token.
    pub(crate) fn same_origin(&self, requested: &str) -> bool {
        let prefix = match self.kind {
            RemoteKind::Https => format!("https://{}/", self.authority),
            RemoteKind::Http => format!("http://{}/", self.authority),
            RemoteKind::Local => return false,
        };
        requested.len() >= prefix.len()
            && requested.is_char_boundary(prefix.len())
            && requested[..prefix.len()].eq_ignore_ascii_case(&prefix)
    }
}

fn check_authority(authority: &str) -> Result<String, SyncError> {
    if authority.is_empty() {
        return Err(invalid("missing host"));
    }
    if authority.contains('@') {
        return Err(invalid(
            "user info in the address is not allowed (credentials are supplied separately)",
        ));
    }
    let lower = authority.to_ascii_lowercase();
    let (host, port) = match lower.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (lower.as_str(), None),
    };
    let label_ok = |l: &str| {
        !l.is_empty()
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    if host.len() > 253 || !host.split('.').all(label_ok) {
        return Err(invalid("invalid host name"));
    }
    if let Some(p) = port {
        let ok = !p.is_empty()
            && p.len() <= 5
            && p.chars().all(|c| c.is_ascii_digit())
            && p.parse::<u32>().is_ok_and(|n| (1..=65535).contains(&n));
        if !ok {
            return Err(invalid("invalid port"));
        }
    }
    Ok(lower)
}

fn check_path(path: &str) -> Result<(), SyncError> {
    if path.len() <= 1 {
        return Err(invalid("missing repository path"));
    }
    if path.contains('?') || path.contains('#') {
        return Err(invalid("query or fragment in the address"));
    }
    if !path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-._~/%+".contains(c))
    {
        return Err(invalid("invalid character in the repository path"));
    }
    for seg in path[1..].split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(invalid("empty, '.' or '..' segment in the repository path"));
        }
    }
    Ok(())
}

/// A token (OAuth access token or personal access token). `Debug` never shows it; there is no
/// `Display`. Only the credential callback reads it.
#[derive(Clone)]
pub struct SecretToken(String);

impl SecretToken {
    #[must_use]
    pub fn new(token: impl Into<String>) -> Self {
        Self(token.into())
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretToken(<redacted>)")
    }
}

/// Username + token for Git over HTTPS (`Cred::userpass_plaintext`; GitHub accepts any
/// username with a user token, Gitea the login – ADR-0019 §1.5, to be verified V2/V5).
#[derive(Debug, Clone)]
pub struct HttpsCredentials {
    pub username: String,
    pub token: SecretToken,
}

/// Supplies credentials for a remote when the host asks for them. Implemented by the app on
/// top of the OS credential store; called at most once per operation (a second request in the
/// same operation means the host refused the first: [`SyncError::AuthenticationFailed`]).
pub trait CredentialSource {
    /// The credentials for `remote`, or `None` if the app has none (→
    /// [`SyncError::AuthenticationRequired`]).
    fn credentials_for(&self, remote: &RemoteUrl) -> Option<HttpsCredentials>;
}

impl CredentialSource for HttpsCredentials {
    fn credentials_for(&self, _remote: &RemoteUrl) -> Option<HttpsCredentials> {
        Some(self.clone())
    }
}

/// The decision of the credential callback, separated from libgit2 for testing.
pub(crate) fn decide_credentials(
    remote: &RemoteUrl,
    requested_url: &str,
    user_pass_allowed: bool,
    attempt: u32,
    source: Option<&dyn CredentialSource>,
) -> Result<HttpsCredentials, SyncError> {
    if remote.kind() == RemoteKind::Local {
        return Err(SyncError::AuthenticationRequired);
    }
    if !remote.same_origin(requested_url) {
        return Err(SyncError::RemoteUrlRewritten);
    }
    if !user_pass_allowed {
        return Err(SyncError::AuthenticationRequired);
    }
    if attempt > 1 {
        return Err(SyncError::AuthenticationFailed);
    }
    source
        .and_then(|s| s.credentials_for(remote))
        .ok_or(SyncError::AuthenticationRequired)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn https(s: &str) -> Result<RemoteUrl, SyncError> {
        RemoteUrl::parse(s, RemotePolicy::HTTPS_ONLY)
    }

    #[test]
    fn origin_is_scheme_host_and_port() {
        let o = |s: &str| https(s).unwrap().origin();
        assert_eq!(
            o("https://Git.Example.org/a/b.git").as_deref(),
            Some("https://git.example.org")
        );
        assert_eq!(
            o("https://git.example.org:443/a.git"),
            o("https://git.example.org/b.git")
        );
        assert_eq!(
            o("https://git.example.org:8443/a.git").as_deref(),
            Some("https://git.example.org:8443")
        );
        let local = RemoteUrl::parse(
            if cfg!(windows) { "C:/r.git" } else { "/r.git" },
            RemotePolicy::WITH_LOCAL,
        )
        .unwrap();
        assert_eq!(local.origin(), None);
    }

    #[test]
    fn accepts_and_normalizes_https() {
        let r = https("HTTPS://Git.Example.ORG:8443/alice/centerstage-the-band.git").unwrap();
        assert_eq!(
            r.as_str(),
            "https://git.example.org:8443/alice/centerstage-the-band.git"
        );
        assert_eq!(r.authority(), Some("git.example.org:8443"));
        assert_eq!(r.kind(), RemoteKind::Https);
        assert!(https("https://git.neuf.wtf/a/b").is_ok());
    }

    #[test]
    fn refuses_credentials_and_odd_addresses() {
        for bad in [
            "",
            "https://bob:secret@git.example.org/a/b.git",
            "https://token@git.example.org/a/b.git",
            "https://git.example.org/a/b.git?x=1",
            "https://git.example.org/a/b.git#f",
            "https://git.example.org",
            "https://git.example.org/",
            "https://git.example.org/a//b",
            "https://git.example.org/a/../b",
            "https://git.example.org/a b",
            "https://git.example.org:0/a",
            "https://git.example.org:99999/a",
            "https://-bad.example.org/a",
            "https://[::1]/a",
            "ssh://git@git.example.org/a/b.git",
            "git@git.example.org:a/b.git",
            "file:///tmp/x",
            "ftp://h/a",
        ] {
            assert!(https(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn local_paths_need_the_policy() {
        let p = std::env::temp_dir().join("remote.git");
        let s = p.to_str().unwrap();
        assert!(https(s).is_err());
        let r = RemoteUrl::parse(s, RemotePolicy::WITH_LOCAL).unwrap();
        assert_eq!(r.kind(), RemoteKind::Local);
        assert_eq!(r.authority(), None);
        assert!(RemoteUrl::parse("relative/remote.git", RemotePolicy::WITH_LOCAL).is_err());
    }

    #[test]
    fn plain_http_only_in_debug_builds_with_the_policy() {
        let dev = RemotePolicy {
            allow_local: false,
            allow_plain_http: true,
        };
        assert!(https("http://git.example.test:3000/a/b.git").is_err());
        let r = RemoteUrl::parse("http://git.example.test:3000/a/b.git", dev);
        assert_eq!(r.is_ok(), cfg!(debug_assertions));
    }

    #[test]
    fn credentials_only_for_the_same_origin_once() {
        struct Src;
        impl CredentialSource for Src {
            fn credentials_for(&self, _: &RemoteUrl) -> Option<HttpsCredentials> {
                Some(HttpsCredentials {
                    username: "bob".into(),
                    token: SecretToken::new("t0ken"),
                })
            }
        }
        let r = https("https://git.example.org/a/b.git").unwrap();
        let src: &dyn CredentialSource = &Src;
        let ok = decide_credentials(
            &r,
            "https://GIT.example.org/a/b.git/info/refs",
            true,
            1,
            Some(src),
        )
        .unwrap();
        assert_eq!(ok.username, "bob");
        assert_eq!(ok.token.expose(), "t0ken");
        assert!(!format!("{ok:?}").contains("t0ken"));
        // Another host (redirect, insteadOf): never a token.
        for other in [
            "https://evil.example.org/a/b.git",
            "https://git.example.org.evil.org/a",
            "http://git.example.org/a/b.git",
            "https://git.example.org:444/a/b.git",
        ] {
            assert!(matches!(
                decide_credentials(&r, other, true, 1, Some(src)),
                Err(SyncError::RemoteUrlRewritten)
            ));
        }
        assert!(matches!(
            decide_credentials(&r, "https://git.example.org/a", true, 2, Some(src)),
            Err(SyncError::AuthenticationFailed)
        ));
        assert!(matches!(
            decide_credentials(&r, "https://git.example.org/a", false, 1, Some(src)),
            Err(SyncError::AuthenticationRequired)
        ));
        assert!(matches!(
            decide_credentials(&r, "https://git.example.org/a", true, 1, None),
            Err(SyncError::AuthenticationRequired)
        ));
    }
}
