//! Development-build certificate pins for a self-signed development Git server (M4.5c; M4.1
//! V12), one configuration for both connections the app makes to a host: the host API
//! (`cs-host`, [`DevTls::tls_options`]) and the Git transport (`cs-sync`,
//! [`DevTls::git_transport`]).
//!
//! - **Source:** the environment variable [`DEV_TLS_PIN_ENV`] (`CS_DEV_TLS_PIN`), read only by
//!   development builds: `host[:port]=<SHA-256 of the leaf certificate's DER bytes>`, several
//!   separated by `,` (e.g. `git.example.test:8443=bb3b…5e`). A pin is not a secret.
//! - **Release builds** never read the variable ([`DevTls::from_env`] is empty) and never
//!   apply a pin, even one parsed by hand: [`DevTls::tls_options`] is then the OS trust store
//!   and [`DevTls::git_transport`] has no pin. (`cs-host` and `cs-sync` refuse pins in release
//!   builds on their own as well.)
//! - **Scope:** a pin accepts exactly one certificate for exactly one `host[:port]`; every
//!   other host is verified normally.

use cs_host::{Account, HostAddress, HostError, TlsOptions};
use cs_sync::{Git2Transport, SyncError};

use crate::library::LibraryError;
use crate::sharing::AccountCredentials;

/// Environment variable with the development pins (development builds only).
pub const DEV_TLS_PIN_ENV: &str = "CS_DEV_TLS_PIN";

/// One pin: the server's `host[:port]` (lowercase, as in a host address) and the SHA-256 of
/// its leaf certificate (64 lowercase hex digits).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pin {
    host: String,
    port: Option<u16>,
    sha256_hex: String,
}

impl Pin {
    fn authority(&self) -> String {
        match self.port {
            Some(p) => format!("{}:{p}", self.host),
            None => self.host.clone(),
        }
    }
}

/// Development certificate pins (module documentation). [`DevTls::default`] = none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DevTls {
    pins: Vec<Pin>,
}

impl DevTls {
    /// The pins of [`DEV_TLS_PIN_ENV`] in development builds; always none in release builds
    /// (the variable is not read). A malformed value is an error, not silently ignored.
    pub fn from_env() -> Result<Self, LibraryError> {
        if !cfg!(debug_assertions) {
            return Ok(Self::default());
        }
        let value = std::env::var(DEV_TLS_PIN_ENV).ok();
        Self::for_build(value.as_deref(), true)
    }

    /// [`DevTls::from_env`] with the value and the build kind given (testable in any build).
    fn for_build(value: Option<&str>, debug_build: bool) -> Result<Self, LibraryError> {
        match value {
            Some(v) if debug_build && !v.trim().is_empty() => Self::parse(v),
            _ => Ok(Self::default()),
        }
    }

    /// Reads `host[:port]=<sha256 hex>[,…]` (hex may contain `:`; case-insensitive).
    pub fn parse(value: &str) -> Result<Self, LibraryError> {
        let bad = |m: &str| LibraryError::InvalidArgument(format!("{DEV_TLS_PIN_ENV}: {m}"));
        let mut pins = Vec::new();
        for item in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (authority, hex) = item
                .rsplit_once('=')
                .ok_or_else(|| bad("expected host[:port]=sha256"))?;
            let authority = authority.trim();
            if authority.contains(['/', '?', '#', '@', '\\']) {
                return Err(bad("only host[:port], no path"));
            }
            let address = HostAddress::parse(&format!("https://{authority}"))
                .map_err(|_| bad("not a host[:port]"))?;
            if address.base_url() != format!("https://{}", authority.to_ascii_lowercase()) {
                return Err(bad("only host[:port], no path"));
            }
            let hex = hex.trim().to_ascii_lowercase().replace(':', "");
            if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(bad("a pin is a SHA-256 in hex (64 characters)"));
            }
            pins.push(Pin {
                host: address.host().to_owned(),
                port: address.port(),
                sha256_hex: hex,
            });
        }
        Ok(Self { pins })
    }

    /// Whether any pin is configured.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pins.is_empty()
    }

    /// The pin for `address` that a build of this kind applies (none in release builds).
    fn pin_for(&self, address: &HostAddress, debug_build: bool) -> Option<&Pin> {
        if !debug_build {
            return None;
        }
        self.pins
            .iter()
            .find(|p| p.host == address.host() && p.port == address.port())
    }

    /// The pins a build of this kind applies to a Git transport (none in release builds).
    fn transport_pins(&self, debug_build: bool) -> &[Pin] {
        if debug_build { &self.pins } else { &[] }
    }

    /// TLS options for the host API at `address`: the OS trust store, plus this host's pin in
    /// development builds.
    pub fn tls_options(&self, address: &HostAddress) -> Result<TlsOptions, HostError> {
        match self.pin_for(address, cfg!(debug_assertions)) {
            Some(pin) => TlsOptions::system().pin_certificate(&pin.sha256_hex),
            None => Ok(TlsOptions::system()),
        }
    }

    /// Adds the pins to a Git transport (development builds; each pin only accepts its own
    /// host's certificate, so the band library's clone address may use any configured host).
    pub fn pin_transport(&self, mut transport: Git2Transport) -> Result<Git2Transport, SyncError> {
        for pin in self.transport_pins(cfg!(debug_assertions)) {
            transport = transport.pin_certificate(&pin.authority(), &pin.sha256_hex)?;
        }
        Ok(transport)
    }

    /// A Git transport that authenticates as `account` (`login` = the host login), with the
    /// development pins ([`crate::sharing::git_transport`] plus [`DevTls::pin_transport`]).
    pub fn git_transport(
        &self,
        account: &Account,
        login: &str,
    ) -> Result<Git2Transport, SyncError> {
        self.pin_transport(
            Git2Transport::new()
                .with_credentials(Box::new(AccountCredentials::new(account.clone(), login))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX: &str = "bb3b2a6d74ebf68112bf42b5bff823add762b1c7485ed952177197ff41e4c25e";

    fn addr(s: &str) -> HostAddress {
        HostAddress::parse(s).expect("address")
    }

    #[test]
    fn pins_are_parsed_strictly() {
        let t = DevTls::parse(&format!(
            "git.example.test:8443={HEX}, Git.Example.org={}",
            HEX.to_ascii_uppercase()
        ))
        .expect("parse");
        assert_eq!(t.pins.len(), 2);
        assert_eq!(t.pins[0].authority(), "git.example.test:8443");
        assert_eq!(t.pins[1].authority(), "git.example.org");
        assert_eq!(t.pins[1].sha256_hex, HEX);
        for bad in [
            "git.example.test:8443",
            "git.example.test:8443=abc",
            &format!("host/path={HEX}"),
            &format!("bad host!={HEX}"),
            &format!("https://h={HEX}"),
        ] {
            assert!(DevTls::parse(bad).is_err(), "{bad}");
        }
        assert!(DevTls::parse("").expect("empty").is_empty());
    }

    #[test]
    fn a_pin_applies_only_to_its_host_and_port() {
        let t = DevTls::parse(&format!("git.example.test:8443={HEX}")).expect("parse");
        assert!(
            t.pin_for(&addr("https://git.example.test:8443"), true)
                .is_some()
        );
        assert!(t.pin_for(&addr("https://git.example.test"), true).is_none());
        assert!(
            t.pin_for(&addr("https://other.example.test:8443"), true)
                .is_none()
        );
    }

    /// Release builds ignore the pin: the variable is not read and a parsed pin is never
    /// applied (to the host API or to the Git transport).
    #[test]
    fn release_builds_ignore_the_pin() {
        let value = format!("git.example.test:8443={HEX}");
        assert!(
            DevTls::for_build(Some(&value), false)
                .expect("release")
                .is_empty()
        );
        assert!(
            !DevTls::for_build(Some(&value), true)
                .expect("debug")
                .is_empty()
        );
        let t = DevTls::parse(&value).expect("parse");
        let a = addr("https://git.example.test:8443");
        assert!(t.pin_for(&a, false).is_none());
        assert!(t.transport_pins(false).is_empty());
        assert_eq!(t.transport_pins(true).len(), 1);

        // The real build: release → OS trust store only, debug → pinned.
        let opts = t.tls_options(&a).expect("options");
        assert_eq!(
            format!("{opts:?}").contains("pinned: true"),
            cfg!(debug_assertions)
        );
        assert!(t.pin_transport(Git2Transport::new()).is_ok());
        if !cfg!(debug_assertions) {
            assert!(DevTls::from_env().expect("release").is_empty());
        }
    }
}
