//! Opening the system browser (M4.5b, ADR-0019 §1.1, SECURITY.md "Browser").
//!
//! The only way the app opens a URL outside its own window: sign-in at a Git host, the host's
//! "Applications" page (personal access token, withdrawing access) and the band library's page
//! on the host website. The URL is always **built in Rust** from a validated host address (or
//! comes from `cs-host`'s sign-in, which builds it the same way); the webview never supplies a
//! URL. Only `https://` URLs without user info are opened. No opener plugin, no shell: the
//! platform's own URL handler is started directly with the URL as one argument.

use std::process::Command;

use tauri::Url;

/// Why a URL was not opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// Not an absolute `https://` URL with a host and without user info.
    Refused(String),
    /// The platform's URL handler could not be started.
    Failed(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(m) => write!(f, "the address was not opened: {m}"),
            Self::Failed(m) => write!(f, "the browser could not be opened: {m}"),
        }
    }
}

/// The URL as it will be opened, or why it is refused: `https` only, a host, no user name or
/// password. Returns the normalized form (spaces and quotes percent-encoded by the parser).
pub fn checked(url: &str) -> Result<Url, OpenError> {
    let parsed = Url::parse(url).map_err(|e| OpenError::Refused(e.to_string()))?;
    if parsed.scheme() != "https" {
        return Err(OpenError::Refused("only https addresses are opened".into()));
    }
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err(OpenError::Refused("no host".into()));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(OpenError::Refused("user info in the address".into()));
    }
    Ok(parsed)
}

/// Opens `url` in the system browser after [`checked`]. Does not wait for the browser.
pub fn open_https(url: &str) -> Result<(), OpenError> {
    let url = checked(url)?;
    let mut cmd = opener(url.as_str());
    let mut child = cmd.spawn().map_err(|e| OpenError::Failed(e.to_string()))?;
    // Reap the helper process when it exits (it hands the URL to the browser and ends).
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(windows)]
fn opener(url: &str) -> Command {
    // `url.dll,FileProtocolHandler` hands the URL to the default browser (no `cmd /c start`,
    // so `&` in the query is not interpreted by a shell).
    let mut c = Command::new("rundll32.exe");
    c.arg("url.dll,FileProtocolHandler").arg(url);
    c
}

#[cfg(target_os = "macos")]
fn opener(url: &str) -> Command {
    let mut c = Command::new("/usr/bin/open");
    c.arg(url);
    c
}

#[cfg(all(unix, not(target_os = "macos")))]
fn opener(url: &str) -> Command {
    let mut c = Command::new("xdg-open");
    c.arg(url);
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_https_addresses_are_opened() {
        let ok =
            checked("https://host.example/login/oauth/authorize?a=1&b=two%20words").expect("https");
        assert_eq!(ok.host_str(), Some("host.example"));
        // Spaces and quotes are encoded by the parser: one argument, no shell syntax.
        let enc = checked("https://host.example/a b\"c").expect("encoded");
        assert!(!enc.as_str().contains(' ') && !enc.as_str().contains('"'));
        for bad in [
            "http://host.example/",
            "file:///C:/Windows/",
            "javascript:alert(1)",
            "https://user:pw@host.example/",
            "https://user@host.example/",
            "centerstage:join?v=1",
            "host.example",
            "",
        ] {
            assert!(checked(bad).is_err(), "{bad}");
        }
    }
}
