//! HTTPS client: rustls (aws-lc-rs provider) with the OS trust store, an optional
//! development-only leaf pin, no redirects, bounded bodies, status → [`HostError`].

use crate::redact::{Secret, redact_text, redact_with};
use crate::{HostAddress, HostError};
use reqwest::blocking::{Client, RequestBuilder};
use rustls::DigitallySignedStruct;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

/// Largest response body read from a host (larger answers are cut and fail to parse).
const MAX_BODY_BYTES: u64 = 4 * 1024 * 1024;

/// TLS and connection options for one host.
#[derive(Clone, Default)]
pub struct TlsOptions {
    pin_sha256: Option<[u8; 32]>,
}

impl std::fmt::Debug for TlsOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TlsOptions")
            .field("pinned", &self.pin_sha256.is_some())
            .finish()
    }
}

impl TlsOptions {
    /// OS trust store only (release behaviour).
    pub fn system() -> Self {
        Self::default()
    }

    /// Development builds only: also accept the leaf certificate whose DER bytes hash to
    /// `sha256_hex` (64 hex digits, `:` allowed) for this client's host – the self-signed
    /// development Gitea (M4.1 V12). Same rule as `cs-sync`'s `pin_certificate`: release
    /// builds return [`HostError::DevelopmentOnly`].
    pub fn pin_certificate(mut self, sha256_hex: &str) -> Result<Self, HostError> {
        if !cfg!(debug_assertions) {
            return Err(HostError::DevelopmentOnly("certificate pinning".into()));
        }
        let hex = sha256_hex.to_ascii_lowercase().replace(':', "");
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(HostError::InvalidInput(
                "a certificate pin is a SHA-256 in hex (64 characters)".into(),
            ));
        }
        let mut pin = [0u8; 32];
        for (i, b) in pin.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
                .map_err(|_| HostError::InvalidInput("invalid hex in the pin".into()))?;
        }
        self.pin_sha256 = Some(pin);
        Ok(self)
    }
}

/// Accepts a pinned leaf for exactly one host name (development builds), else the OS trust
/// store through rustls-platform-verifier.
#[derive(Debug)]
struct PinOrPlatform {
    pin: Option<([u8; 32], String)>,
    platform: rustls_platform_verifier::Verifier,
    provider: Arc<CryptoProvider>,
}

/// Whether the pin accepts `der` presented for `server_name`.
fn pin_accepts(pin: Option<&([u8; 32], String)>, server_name: &str, der: &[u8]) -> bool {
    let Some((digest, host)) = pin else {
        return false;
    };
    cfg!(debug_assertions)
        && host.eq_ignore_ascii_case(server_name)
        && Sha256::digest(der).as_slice() == digest.as_slice()
}

fn server_name_str(name: &ServerName<'_>) -> String {
    match name {
        ServerName::DnsName(d) => d.as_ref().to_owned(),
        ServerName::IpAddress(ip) => std::net::IpAddr::from(*ip).to_string(),
        _ => String::new(),
    }
}

impl ServerCertVerifier for PinOrPlatform {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if pin_accepts(
            self.pin.as_ref(),
            &server_name_str(server_name),
            end_entity.as_ref(),
        ) {
            return Ok(ServerCertVerified::assertion());
        }
        self.platform
            .verify_server_cert(end_entity, intermediates, server_name, ocsp, now)
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn tls_config(host: &str, opts: &TlsOptions) -> Result<rustls::ClientConfig, HostError> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let platform = rustls_platform_verifier::Verifier::new(provider.clone())
        .map_err(|e| HostError::Tls(format!("cannot load the system trust store: {e}")))?;
    let verifier = Arc::new(PinOrPlatform {
        pin: opts.pin_sha256.map(|p| (p, host.to_owned())),
        platform,
        provider: provider.clone(),
    });
    let mut cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| HostError::Tls(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(cfg)
}

/// A request body.
pub(crate) enum Body<'a> {
    None,
    Json(serde_json::Value),
    Form(&'a [(&'a str, &'a str)]),
}

/// A response with a successful (2xx) status.
pub(crate) struct Response {
    pub body: Vec<u8>,
}

impl Response {
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, HostError> {
        serde_json::from_slice(&self.body)
            .map_err(|e| HostError::UnexpectedResponse(format!("cannot read the answer: {e}")))
    }
}

/// A blocking HTTPS client bound to one host address.
pub(crate) struct Http {
    client: Client,
    address: HostAddress,
    accept: &'static str,
    headers: Vec<(&'static str, &'static str)>,
}

impl Http {
    pub fn new(address: &HostAddress, tls: &TlsOptions) -> Result<Self, HostError> {
        let builder = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .no_proxy()
            .user_agent(concat!("Centerstage/", env!("CARGO_PKG_VERSION")));
        // Always our TLS config (reqwest has no provider of its own: `rustls-no-provider`).
        let builder = builder
            .tls_backend_preconfigured(tls_config(address.host(), tls)?)
            .https_only(address.is_https());
        let client = builder
            .build()
            .map_err(|e| HostError::Network(redact_text(&e.without_url().to_string())))?;
        Ok(Self {
            client,
            address: address.clone(),
            accept: "application/json",
            headers: Vec::new(),
        })
    }

    /// Another `Accept` value (GitHub: `application/vnd.github+json`).
    pub fn with_accept(mut self, accept: &'static str) -> Self {
        self.accept = accept;
        self
    }

    /// A fixed header sent with every request (GitHub: `X-GitHub-Api-Version`).
    pub fn with_header(mut self, name: &'static str, value: &'static str) -> Self {
        self.headers.push((name, value));
        self
    }

    pub fn address(&self) -> &HostAddress {
        &self.address
    }

    /// Sends `method path` (path relative to the host address) and maps the status: 2xx →
    /// `Ok`, everything else → the matching [`HostError`].
    pub fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        token: Option<&Secret>,
        body: Body<'_>,
    ) -> Result<Response, HostError> {
        let raw = self.send_raw(method, path, token, body)?;
        if (200..300).contains(&raw.status) {
            return Ok(Response { body: raw.body });
        }
        let known: Vec<&str> = token.map(Secret::expose).into_iter().collect();
        Err(raw.into_error(&known))
    }

    /// Like [`Http::send`] without status mapping (OAuth token endpoint errors carry an
    /// `error` code the caller needs).
    pub fn send_raw(
        &self,
        method: reqwest::Method,
        path: &str,
        token: Option<&Secret>,
        body: Body<'_>,
    ) -> Result<RawResponse, HostError> {
        let mut rb: RequestBuilder = self
            .client
            .request(method, self.address.url(path))
            .header("Accept", self.accept);
        for (name, value) in &self.headers {
            rb = rb.header(*name, *value);
        }
        if let Some(t) = token {
            rb = rb.bearer_auth(t.expose());
        }
        rb = match body {
            Body::None => rb,
            Body::Json(v) => rb.json(&v),
            Body::Form(f) => rb.form(f),
        };
        let resp = rb.send().map_err(map_reqwest_error)?;
        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        // GitHub's primary rate limit: `x-ratelimit-remaining: 0` with a 403 or 429, the
        // reset time in Unix seconds.
        let header_u64 = |name: &str| {
            resp.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
        };
        let rate_limit_reset = (header_u64("x-ratelimit-remaining") == Some(0))
            .then(|| header_u64("x-ratelimit-reset").unwrap_or(0));
        let mut body = Vec::new();
        resp.take(MAX_BODY_BYTES)
            .read_to_end(&mut body)
            .map_err(|e| HostError::Network(redact_text(&e.to_string())))?;
        Ok(RawResponse {
            status,
            body,
            retry_after,
            rate_limit_reset,
        })
    }
}

/// Any response, status not yet mapped.
pub(crate) struct RawResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub retry_after: Option<u64>,
    /// `Some(reset)` when the host said its rate limit is used up (`x-ratelimit-remaining: 0`;
    /// reset in Unix seconds, 0 if not given).
    pub rate_limit_reset: Option<u64>,
}

impl RawResponse {
    /// The typed error; `known` secrets (sent with the request) are redacted from messages.
    /// A 403 that is a rate limit (GitHub: `x-ratelimit-remaining: 0`, or a secondary limit
    /// with `retry-after`) is [`HostError::RateLimited`].
    pub fn into_error(self, known: &[&str]) -> HostError {
        if matches!(self.status, 403 | 429)
            && (self.rate_limit_reset.is_some() || self.retry_after.is_some())
        {
            let from_reset = self.rate_limit_reset.filter(|r| *r > 0).map(|reset| {
                let now = u64::try_from(crate::account::now_unix()).unwrap_or(0);
                reset.saturating_sub(now)
            });
            return HostError::RateLimited {
                retry_after_secs: self.retry_after.or(from_reset),
            };
        }
        status_error(self.status, &self.body, self.retry_after, known)
    }
}

/// The host's message from an error body (`message`, `error_description`, `error`), redacted.
pub(crate) fn host_message(body: &[u8], known: &[&str]) -> String {
    let parsed: Option<serde_json::Value> = serde_json::from_slice(body).ok();
    let msg = parsed.as_ref().and_then(|j| {
        ["message", "error_description", "error"]
            .iter()
            .find_map(|k| j.get(k).and_then(|v| v.as_str()).map(str::to_owned))
    });
    match msg {
        Some(m) => redact_with(&m, known),
        None if body.is_empty() => String::new(),
        None => {
            let text = String::from_utf8_lossy(body);
            if text.trim_start().starts_with('<') {
                format!("<html, {} bytes>", body.len())
            } else {
                redact_with(&text, known)
            }
        }
    }
}

fn status_error(status: u16, body: &[u8], retry_after: Option<u64>, known: &[&str]) -> HostError {
    match status {
        401 => HostError::Unauthorized,
        403 => HostError::Forbidden(host_message(body, known)),
        404 => HostError::NotFound,
        409 => HostError::AlreadyExists(host_message(body, known)),
        429 => HostError::RateLimited {
            retry_after_secs: retry_after,
        },
        500..=599 => HostError::Server { status },
        _ => HostError::Rejected {
            status,
            message: host_message(body, known),
        },
    }
}

/// Network/TLS classification of a transport error. The URL is dropped (it carries no secret,
/// but error texts stay short); the rest is redacted.
fn map_reqwest_error(e: reqwest::Error) -> HostError {
    let e = e.without_url();
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&e);
    while let Some(s) = source {
        if let Some(t) = s.downcast_ref::<rustls::Error>() {
            return HostError::Tls(redact_text(&t.to_string()));
        }
        if let Some(io) = s.downcast_ref::<std::io::Error>()
            && let Some(inner) = io.get_ref()
            && let Some(t) = inner.downcast_ref::<rustls::Error>()
        {
            return HostError::Tls(redact_text(&t.to_string()));
        }
        source = s.source();
    }
    let mut text = e.to_string();
    let mut s = std::error::Error::source(&e);
    while let Some(inner) = s {
        text.push_str(": ");
        text.push_str(&inner.to_string());
        s = inner.source();
    }
    // The rustls error is not always reachable through `source()` (hyper-util boxes it
    // inside an io::Error); its text is stable ("invalid peer certificate: ...").
    if text.contains("invalid peer certificate") || text.contains("certificate verify") {
        return HostError::Tls(redact_text(&text));
    }
    if e.is_timeout() {
        return HostError::Network(format!("timed out ({})", redact_text(&text)));
    }
    HostError::Network(redact_text(&text))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn pin_only_for_its_host_and_bytes() {
        let der = b"synthetic certificate bytes";
        let hex: String = Sha256::digest(der)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let opts = TlsOptions::system().pin_certificate(&hex);
        if !cfg!(debug_assertions) {
            assert!(matches!(opts, Err(HostError::DevelopmentOnly(_))));
            return;
        }
        let opts = opts.unwrap();
        let pin = opts.pin_sha256.map(|p| (p, "git.example.test".to_owned()));
        assert!(pin_accepts(pin.as_ref(), "git.example.test", der));
        assert!(!pin_accepts(pin.as_ref(), "other.example.test", der));
        assert!(!pin_accepts(
            pin.as_ref(),
            "git.example.test",
            b"other bytes"
        ));
        assert!(!pin_accepts(None, "git.example.test", der));
        assert!(TlsOptions::system().pin_certificate("abc").is_err());
    }

    #[test]
    fn statuses_map_to_typed_errors() {
        assert_eq!(status_error(401, b"", None, &[]), HostError::Unauthorized);
        assert_eq!(status_error(404, b"{}", None, &[]), HostError::NotFound);
        assert_eq!(
            status_error(429, b"", Some(30), &[]),
            HostError::RateLimited {
                retry_after_secs: Some(30)
            }
        );
        assert_eq!(
            status_error(502, b"", None, &[]),
            HostError::Server { status: 502 }
        );
        let e = status_error(
            403,
            br#"{"message":"token eyJhbGciOiJSUzI1NiJ9.eyJleHAiOjE3MDB9.c2lnbmF0dXJlX2J5dGVz lacks scope"}"#,
            None,
            &[],
        );
        let HostError::Forbidden(m) = e else {
            panic!("expected Forbidden")
        };
        assert!(!m.contains("eyJ"), "{m}");
        assert!(m.contains("lacks scope"));
    }
}
