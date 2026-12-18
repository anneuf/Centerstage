//! Browser sign-in with authorization code + PKCE S256 and a loopback redirect
//! (RFC 8252; ADR-0019 §1.1).
//!
//! 1. [`PendingSignIn::start`] generates `state` (128 bit) and a PKCE verifier (256 bit),
//!    binds `127.0.0.1:0` **before** the browser is opened and builds the authorize URL.
//! 2. The caller opens [`PendingSignIn::authorize_url`] in the system browser (never in the
//!    webview).
//! 3. [`PendingSignIn::wait`] accepts requests until one hits `/callback` with the matching
//!    `state`; other paths get 404, a wrong `state` gets 400 and waiting continues. Time limit
//!    and cancel flag. The listener closes when `wait` returns.

use crate::HostError;
use crate::redact::{Secret, redact_text};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Options of one browser sign-in.
#[derive(Debug, Clone)]
pub struct SignInOptions {
    /// How long to wait for the browser (ADR: 5 minutes).
    pub timeout: Duration,
    /// Text of the page the browser shows after the redirect (in the UI language).
    pub success_message: String,
    /// Text of the page when the host reported an error.
    pub failure_message: String,
}

impl Default for SignInOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(5 * 60),
            success_message: "You can return to Centerstage.".into(),
            failure_message: "Sign-in was not completed. You can return to Centerstage.".into(),
        }
    }
}

/// The result of the browser part: the code and what the token exchange needs.
#[derive(Debug)]
pub struct AuthorizationCode {
    pub code: Secret,
    pub verifier: Secret,
    pub redirect_uri: String,
}

/// A started sign-in: listener bound, URL built, waiting for the browser.
pub struct PendingSignIn {
    listener: TcpListener,
    redirect_uri: String,
    state: Secret,
    verifier: Secret,
    authorize_url: String,
    options: SignInOptions,
}

impl std::fmt::Debug for PendingSignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingSignIn")
            .field("redirect_uri", &self.redirect_uri)
            .finish_non_exhaustive()
    }
}

fn random_b64(bytes: usize) -> Result<Secret, HostError> {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b)
        .map_err(|e| HostError::Unsupported(format!("a random number source ({e})")))?;
    Ok(Secret::new(B64.encode(&b)))
}

/// S256 challenge of a PKCE verifier (RFC 7636).
pub fn pkce_challenge(verifier: &str) -> String {
    B64.encode(Sha256::digest(verifier.as_bytes()))
}

impl PendingSignIn {
    /// Binds the loopback listener and builds the authorize URL for `authorize_endpoint`
    /// (absolute; built by the host client from the validated address).
    pub fn start(
        authorize_endpoint: &str,
        client_id: &str,
        scope: &str,
        options: SignInOptions,
    ) -> Result<Self, HostError> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|e| HostError::Network(format!("cannot open the sign-in listener: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| HostError::Network(e.to_string()))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|e| HostError::Network(e.to_string()))?;
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");
        let state = random_b64(16)?;
        let verifier = random_b64(32)?;
        let mut url =
            Url::parse(authorize_endpoint).map_err(|e| HostError::InvalidAddress(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("state", state.expose())
            .append_pair("code_challenge", &pkce_challenge(verifier.expose()))
            .append_pair("code_challenge_method", "S256")
            .append_pair("scope", scope);
        Ok(Self {
            listener,
            redirect_uri,
            state,
            verifier,
            authorize_url: url.into(),
            options,
        })
    }

    /// The URL to open in the system browser. Contains `state` and the PKCE challenge (not
    /// the verifier): do not log it.
    pub fn authorize_url(&self) -> &str {
        &self.authorize_url
    }

    /// `http://127.0.0.1:<port>/callback`.
    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    /// Waits for the browser. `cancel` is polled about every 50 ms.
    pub fn wait(self, cancel: &AtomicBool) -> Result<AuthorizationCode, HostError> {
        let deadline = Instant::now() + self.options.timeout;
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err(HostError::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(HostError::SignInTimedOut);
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Some(result) = self.handle(stream) {
                        return result.map(|code| AuthorizationCode {
                            code,
                            verifier: self.verifier.clone(),
                            redirect_uri: self.redirect_uri.clone(),
                        });
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(HostError::Network(format!("sign-in listener: {e}"))),
            }
        }
    }

    /// One HTTP request. `None`: not our callback, keep waiting.
    fn handle(&self, mut stream: TcpStream) -> Option<Result<Secret, HostError>> {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
        let Some(target) = read_request_target(&mut stream) else {
            respond(&mut stream, 400, "Bad request");
            return None;
        };
        let Ok(url) = Url::parse(&format!("http://127.0.0.1{target}")) else {
            respond(&mut stream, 400, "Bad request");
            return None;
        };
        if url.path() != "/callback" {
            respond(&mut stream, 404, "Not found");
            return None;
        }
        let mut state = None;
        let mut code = None;
        let mut error = None;
        let mut description = String::new();
        for (k, v) in url.query_pairs() {
            match k.as_ref() {
                "state" => state = Some(v.into_owned()),
                "code" => code = Some(v.into_owned()),
                "error" => error = Some(v.into_owned()),
                "error_description" => description = v.into_owned(),
                _ => {}
            }
        }
        if !state.is_some_and(|s| constant_time_eq(s.as_bytes(), self.state.expose().as_bytes())) {
            // A stale tab or a foreign request: refuse, keep waiting for the real one.
            respond(&mut stream, 400, &self.options.failure_message);
            return None;
        }
        if let Some(error) = error {
            respond(&mut stream, 200, &self.options.failure_message);
            return Some(Err(oauth_error(&error, &description)));
        }
        match code {
            Some(c) if !c.is_empty() => {
                respond(&mut stream, 200, &self.options.success_message);
                Some(Ok(Secret::new(c)))
            }
            _ => {
                respond(&mut stream, 200, &self.options.failure_message);
                Some(Err(HostError::OAuth {
                    error: "invalid_request".into(),
                    description: "no authorization code in the redirect".into(),
                }))
            }
        }
    }
}

/// Maps an OAuth `error` (+ description) from the redirect or the token endpoint.
pub(crate) fn oauth_error(error: &str, description: &str) -> HostError {
    if error == "access_denied" {
        return HostError::SignInDenied;
    }
    if description.contains("different scope") {
        return HostError::ScopeConflict;
    }
    HostError::OAuth {
        error: redact_text(error),
        description: redact_text(description),
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Reads the request head (at most 8 KiB) and returns the target of a `GET` request line.
fn read_request_target(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 8192 {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&buf);
    let line = head.lines().next()?;
    let mut parts = line.split(' ');
    if parts.next()? != "GET" {
        return None;
    }
    let target = parts.next()?;
    target.starts_with('/').then(|| target.to_owned())
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn respond(stream: &mut TcpStream, status: u16, message: &str) {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Bad Request",
    };
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Centerstage</title></head>\
         <body><p>{}</p></body></html>",
        html_escape(message)
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\nContent-Security-Policy: default-src 'none'\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.flush();
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;

    #[test]
    fn pkce_challenge_is_base64url_sha256() {
        // Cross-checked with `openssl dgst -sha256 -binary | base64` (url-safe, no padding).
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mJ0kZWrsDu-1jKhv8HEyhaM12-0qmg"),
            "qQp7pRQVE4MvpjpBsFbnoaDCUHgKZuuAPvoy0Qzmjks"
        );
    }

    fn get(url: &str) -> String {
        let u = Url::parse(url).unwrap();
        let mut s = TcpStream::connect(("127.0.0.1", u.port().unwrap())).unwrap();
        let target = match u.query() {
            Some(q) => format!("{}?{q}", u.path()),
            None => u.path().to_owned(),
        };
        write!(s, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    fn params(p: &PendingSignIn) -> HashMap<String, String> {
        Url::parse(p.authorize_url())
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect()
    }

    #[test]
    fn wrong_state_and_other_paths_do_not_end_the_wait() {
        let p = PendingSignIn::start(
            "https://git.example.org/login/oauth/authorize",
            "cid",
            "write:repository write:user",
            SignInOptions::default(),
        )
        .unwrap();
        let q = params(&p);
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["scope"], "write:repository write:user");
        assert_eq!(q["redirect_uri"], p.redirect_uri());
        assert!(p.redirect_uri().starts_with("http://127.0.0.1:"));
        let redirect = p.redirect_uri().to_owned();
        let state = q["state"].clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        let waiter = std::thread::spawn(move || p.wait(&c2));
        let favicon = get(&redirect.replace("/callback", "/favicon.ico"));
        assert!(favicon.starts_with("HTTP/1.1 404"));
        let wrong = get(&format!("{redirect}?code=c0de&state=wrong"));
        assert!(wrong.starts_with("HTTP/1.1 400"));
        let ok = get(&format!("{redirect}?code=the-code&state={state}"));
        assert!(ok.starts_with("HTTP/1.1 200"), "{ok}");
        assert!(ok.contains("You can return to Centerstage."));
        assert!(!ok.contains("the-code"));
        let code = waiter.join().unwrap().unwrap();
        assert_eq!(code.code.expose(), "the-code");
        assert_eq!(code.redirect_uri, redirect);
        assert!(!format!("{code:?}").contains("the-code"));
    }

    #[test]
    fn host_errors_in_the_redirect_are_typed() {
        for (err, desc, expected) in [
            ("access_denied", "", HostError::SignInDenied),
            (
                "server_error",
                "a grant exists with different scope",
                HostError::ScopeConflict,
            ),
        ] {
            let p = PendingSignIn::start(
                "https://git.example.org/login/oauth/authorize",
                "cid",
                "s",
                SignInOptions::default(),
            )
            .unwrap();
            let state = params(&p)["state"].clone();
            let redirect = p.redirect_uri().to_owned();
            let waiter = std::thread::spawn(move || p.wait(&AtomicBool::new(false)));
            let mut u = Url::parse(&redirect).unwrap();
            u.query_pairs_mut()
                .append_pair("error", err)
                .append_pair("error_description", desc)
                .append_pair("state", &state);
            get(u.as_str());
            assert_eq!(waiter.join().unwrap().unwrap_err(), expected);
        }
    }

    #[test]
    fn timeout_and_cancel() {
        let opts = SignInOptions {
            timeout: Duration::from_millis(200),
            ..SignInOptions::default()
        };
        let p = PendingSignIn::start("https://h.example/a", "c", "s", opts).unwrap();
        assert_eq!(
            p.wait(&AtomicBool::new(false)).unwrap_err(),
            HostError::SignInTimedOut
        );
        let p = PendingSignIn::start("https://h.example/a", "c", "s", SignInOptions::default())
            .unwrap();
        assert_eq!(
            p.wait(&AtomicBool::new(true)).unwrap_err(),
            HostError::Cancelled
        );
    }
}
