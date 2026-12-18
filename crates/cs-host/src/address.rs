//! Server addresses (ADR-0019 §1.3): what the user types, normalised.

use crate::HostError;
use reqwest::Url;

/// A normalised Git host address: `https://host[:port][/sub/path]`, lowercase host, no
/// trailing slash, no user info, query or fragment.
///
/// `http://` is refused, except by [`HostAddress::parse_dev_loopback_http`] in development
/// builds for `127.0.0.1` (test servers).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HostAddress {
    url: Url,
}

impl HostAddress {
    /// Parses what a user typed, e.g. `music.example.org`, `https://Git.Example.org/`,
    /// `example.test:8443/gitea`. A missing scheme means `https://`.
    pub fn parse(input: &str) -> Result<Self, HostError> {
        let url = Self::parse_url(input)?;
        if url.scheme() != "https" {
            return Err(HostError::InvalidAddress(
                "only https:// addresses are allowed".into(),
            ));
        }
        Ok(Self { url })
    }

    /// Development builds only: `http://127.0.0.1:<port>[/path]` for local test servers.
    /// Release builds return [`HostError::DevelopmentOnly`].
    pub fn parse_dev_loopback_http(input: &str) -> Result<Self, HostError> {
        if !cfg!(debug_assertions) {
            return Err(HostError::DevelopmentOnly("an http:// address".into()));
        }
        let url = Self::parse_url(input)?;
        if url.scheme() != "http" || url.host_str() != Some("127.0.0.1") {
            return Err(HostError::InvalidAddress(
                "only http://127.0.0.1 is allowed here".into(),
            ));
        }
        Ok(Self { url })
    }

    fn parse_url(input: &str) -> Result<Url, HostError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(HostError::InvalidAddress("empty".into()));
        }
        let with_scheme = if trimmed.contains("://") {
            trimmed.to_owned()
        } else {
            format!("https://{trimmed}")
        };
        let mut url = Url::parse(&with_scheme)
            .map_err(|e| HostError::InvalidAddress(format!("cannot parse the address: {e}")))?;
        if !matches!(url.scheme(), "https" | "http") {
            return Err(HostError::InvalidAddress(
                "only https:// addresses are allowed".into(),
            ));
        }
        if url.host_str().is_none_or(str::is_empty) {
            return Err(HostError::InvalidAddress("no host name".into()));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(HostError::InvalidAddress(
                "user names or passwords in the address are not allowed".into(),
            ));
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err(HostError::InvalidAddress(
                "the address must not contain ? or #".into(),
            ));
        }
        let path = url.path().trim_end_matches('/').to_owned();
        if path.split('/').any(|seg| seg == "." || seg == "..") {
            return Err(HostError::InvalidAddress("invalid path".into()));
        }
        url.set_path(&path);
        Ok(url)
    }

    /// `https://host[:port][/path]` without a trailing slash.
    pub fn base_url(&self) -> String {
        self.url.as_str().trim_end_matches('/').to_owned()
    }

    /// The host name (lowercase; IP literals as written by the URL parser).
    pub fn host(&self) -> &str {
        self.url.host_str().unwrap_or_default()
    }

    /// The port if it is not the scheme's default.
    pub fn port(&self) -> Option<u16> {
        self.url.port()
    }

    /// `host[:port][/path]`: the normalised host part of credential entry names
    /// (`git:<key>:<user id>`, ADR-0019 §1.5).
    pub fn key(&self) -> String {
        let base = self.base_url();
        base.split_once("://")
            .map(|(_, rest)| rest.to_owned())
            .unwrap_or(base)
    }

    /// `scheme://host[:port]` (no path; the port only when it is not the scheme's default):
    /// where Git credentials for this host may go.
    pub fn origin(&self) -> String {
        url_origin(&self.url)
    }

    /// Whether this is an `https://` address.
    pub fn is_https(&self) -> bool {
        self.url.scheme() == "https"
    }

    /// The absolute URL of `path` (which starts with `/`) on this host.
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url())
    }
}

/// `scheme://host[:port]` of any URL, built like [`HostAddress::origin`] (lowercase host,
/// the port only when it is not the scheme's default).
pub(crate) fn url_origin(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(p) => format!("{}://{host}:{p}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    }
}

impl std::fmt::Display for HostAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.base_url())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn normalises_user_input() {
        let a = HostAddress::parse(" Git.Example.ORG/ ").unwrap();
        assert_eq!(a.base_url(), "https://git.example.org");
        assert_eq!(a.key(), "git.example.org");
        let a = HostAddress::parse("https://git.example.test:8443/gitea/").unwrap();
        assert_eq!(a.base_url(), "https://git.example.test:8443/gitea");
        assert_eq!(a.key(), "git.example.test:8443/gitea");
        assert_eq!(a.host(), "git.example.test");
        assert_eq!(a.origin(), "https://git.example.test:8443");
        assert_eq!(
            a.url("/api/v1/user"),
            "https://git.example.test:8443/gitea/api/v1/user"
        );
        let a = HostAddress::parse("https://example.org:443").unwrap();
        assert_eq!(a.base_url(), "https://example.org");
        assert_eq!(a.origin(), "https://example.org");
    }

    #[test]
    fn refuses_unsafe_addresses() {
        for bad in [
            "",
            "http://example.org",
            "ftp://example.org",
            "https://user:pw@example.org",
            "https://example.org/?x=1",
            "https://example.org/#x",
            "https://",
        ] {
            assert!(HostAddress::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn loopback_http_only_in_development_builds() {
        let r = HostAddress::parse_dev_loopback_http("http://127.0.0.1:8080");
        if cfg!(debug_assertions) {
            assert_eq!(r.unwrap().base_url(), "http://127.0.0.1:8080");
            assert!(HostAddress::parse_dev_loopback_http("http://example.org").is_err());
        } else {
            assert!(matches!(r, Err(HostError::DevelopmentOnly(_))));
        }
    }
}
