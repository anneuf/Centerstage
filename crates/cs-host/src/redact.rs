//! Secrets and redaction.
//!
//! Every token, code, PKCE verifier and `state` value is held in a [`Secret`], whose `Debug`
//! never shows the value and which has no `Display`. Text that comes from a host (error
//! bodies, OAuth error descriptions) passes through [`redact_text`] before it is put into a
//! [`crate::HostError`]: JWT-shaped strings and the values of sensitive keys are replaced,
//! **before** the text is shortened, so a secret cut in half can never leak.

use std::fmt;

/// A secret string (token, authorization code, PKCE verifier, `state`).
///
/// `Debug` prints `Secret(<redacted, N chars>)`; there is no `Display`. Use
/// [`Secret::expose`] only where the value is sent to the host or stored.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The secret value. Only for sending it to the host or writing it to the credential store.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Secret(<redacted, {} chars>)", self.0.len())
    }
}

/// Keys whose values are always redacted in query strings, form bodies and JSON.
const SENSITIVE_KEYS: &[&str] = &[
    "access_token",
    "refresh_token",
    "id_token",
    "token",
    "code",
    "code_verifier",
    "device_code",
    "state",
    "password",
    "client_secret",
    "sha1",
    "token_last_eight",
    "_csrf",
    "authorization",
];

/// Maximum length of host-provided text kept in an error (after redaction).
pub const MAX_MESSAGE_CHARS: usize = 300;

/// Redacts secrets from `text` and shortens it to [`MAX_MESSAGE_CHARS`] (after redacting).
pub fn redact_text(text: &str) -> String {
    redact_with(text, &[])
}

/// Like [`redact_text`], and also replaces every occurrence of the `known` secrets (the
/// values the request sent, in case the host echoes them in free text).
pub fn redact_with(text: &str, known: &[&str]) -> String {
    let mut text = text.to_owned();
    let mut known: Vec<&str> = known.iter().copied().filter(|k| k.len() >= 4).collect();
    known.sort_by_key(|k| std::cmp::Reverse(k.len()));
    for k in known {
        text = text.replace(k, "<redacted>");
    }
    let redacted = redact_values(&redact_github_tokens(&redact_jwts(&text)));
    let flat: String = redacted.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = flat.chars().take(MAX_MESSAGE_CHARS).collect();
    if flat.chars().count() > MAX_MESSAGE_CHARS {
        out.push('…');
    }
    out
}

fn is_b64url(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'=' || b == b'+' || b == b'/'
}

/// Replaces `eyJ…` strings with three base64url parts (JWTs: Gitea tokens are RS256 JWTs).
fn redact_jwts(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut copied = 0;
    while i + 3 <= bytes.len() {
        // No word-boundary check: over-redacting inside a longer string is harmless.
        if &bytes[i..i + 3] == b"eyJ" {
            let mut j = i;
            let mut dots = 0;
            while j < bytes.len() && (is_b64url(bytes[j]) || bytes[j] == b'.') {
                if bytes[j] == b'.' {
                    dots += 1;
                }
                j += 1;
            }
            if dots >= 2 && j - i >= 20 {
                out.push_str(&text[copied..i]);
                out.push_str("<redacted jwt>");
                copied = j;
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[copied..]);
    out
}

/// GitHub token prefixes (user-to-server, refresh, OAuth, classic PAT, installation,
/// fine-grained PAT).
const GITHUB_TOKEN_PREFIXES: &[&str] = &["ghu_", "ghr_", "gho_", "ghp_", "ghs_", "github_pat_"];

/// Replaces GitHub tokens (`ghu_…`, `github_pat_…`: prefix plus at least 16 token
/// characters) wherever they appear.
fn redact_github_tokens(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut copied = 0;
    while i < bytes.len() {
        if let Some(p) = GITHUB_TOKEN_PREFIXES
            .iter()
            .find(|p| bytes[i..].starts_with(p.as_bytes()))
        {
            let mut j = i + p.len();
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j - i - p.len() >= 16 {
                out.push_str(&text[copied..i]);
                out.push_str("<redacted token>");
                copied = j;
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[copied..]);
    out
}

/// Replaces the values of [`SENSITIVE_KEYS`] in `key=value` (query/form) and `"key":"value"`
/// (JSON) forms. Key matching is case-insensitive and whole-word.
fn redact_values(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    // Byte-wise, so a position inside a multi-byte character never panics.
    let lower = text.to_ascii_lowercase().into_bytes();
    let mut i = 0;
    let mut copied = 0;
    while i < bytes.len() {
        let word_start = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        let key = if word_start {
            SENSITIVE_KEYS
                .iter()
                .filter(|k| lower[i..].starts_with(k.as_bytes()))
                .max_by_key(|k| k.len())
        } else {
            None
        };
        if let Some(key) = key {
            let mut j = i + key.len();
            if j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                i += 1;
                continue;
            }
            // Optional closing quote of a JSON key, then `=` or `:` with optional spaces.
            if j < bytes.len() && bytes[j] == b'"' {
                j += 1;
            }
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j < bytes.len() && (bytes[j] == b'=' || bytes[j] == b':') {
                j += 1;
                while j < bytes.len() && bytes[j] == b' ' {
                    j += 1;
                }
                let quoted = j < bytes.len() && bytes[j] == b'"';
                if quoted {
                    j += 1;
                }
                let start = j;
                while j < bytes.len() {
                    let b = bytes[j];
                    let end = if quoted {
                        b == b'"'
                    } else {
                        b == b'&' || b == b',' || b == b'}' || b == b';' || b.is_ascii_whitespace()
                    };
                    if end {
                        break;
                    }
                    j += 1;
                }
                if j > start {
                    out.push_str(&text[copied..start]);
                    out.push_str("<redacted>");
                    copied = j;
                }
                i = j.max(i + 1);
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[copied..]);
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    const JWT: &str = "eyJhbGciOiJSUzI1NiJ9.eyJleHAiOjE3MDAwMDAwMDB9.c2lnbmF0dXJlX2J5dGVzX2hlcmU";

    #[test]
    fn secret_debug_hides_the_value() {
        let s = Secret::new("super-secret-token");
        let d = format!("{s:?}");
        assert!(!d.contains("super-secret-token"));
        assert!(d.contains("18 chars"));
    }

    #[test]
    fn jwts_are_redacted() {
        let t = format!("token {JWT} is bad");
        let r = redact_text(&t);
        assert!(!r.contains("eyJhbGci"), "{r}");
        assert!(r.contains("<redacted jwt>"));
        assert!(r.ends_with("is bad"));
    }

    #[test]
    fn sensitive_values_are_redacted_in_query_form_and_json() {
        let q = "http://127.0.0.1:5/callback?code=abc123&state=xyz789&other=keep";
        let r = redact_text(q);
        assert!(!r.contains("abc123") && !r.contains("xyz789"), "{r}");
        assert!(r.contains("other=keep"));

        let j =
            r#"{"access_token": "opaque-access", "refresh_token":"opaque-refresh","login":"bob"}"#;
        let r = redact_text(j);
        assert!(
            !r.contains("opaque-access") && !r.contains("opaque-refresh"),
            "{r}"
        );
        assert!(r.contains("bob"));

        let f = "grant_type=refresh_token&refresh_token=rt-value&client_id=cid";
        let r = redact_text(f);
        assert!(!r.contains("rt-value"), "{r}");
        assert!(r.contains("client_id=cid"));
    }

    #[test]
    fn github_tokens_and_device_codes_are_redacted() {
        let r = redact_text(
            "bad credentials ghu_16C7e42F292c6912E7710c838347Ae178B4a and github_pat_11ABCDEFG0123456789_abcdefghij; ghp_short",
        );
        assert!(!r.contains("16C7e42F") && !r.contains("11ABCDEFG"), "{r}");
        assert!(r.contains("ghp_short"), "short strings stay: {r}");
        let r =
            redact_text("client_id=Iv1.abc&device_code=3584d83530557fdd1f46af8289938c8ef79f9dc5");
        assert!(!r.contains("3584d835"), "{r}");
        assert!(r.contains("client_id=Iv1.abc"));
    }

    #[test]
    fn keys_inside_other_words_are_not_touched() {
        let r = redact_text("encode=1 barcode: x statement=ok");
        assert_eq!(r, "encode=1 barcode: x statement=ok");
        let r = redact_text("Zugriff verweigert: “code=geheim” äöü");
        assert!(!r.contains("geheim"), "{r}");
    }

    #[test]
    fn known_secrets_are_redacted_in_free_text() {
        let r = redact_with("token opaque-abc is revoked", &["opaque-abc", "ab"]);
        assert_eq!(r, "token <redacted> is revoked");
    }

    #[test]
    fn redaction_happens_before_truncation() {
        let long = format!("{}{JWT}", "x".repeat(MAX_MESSAGE_CHARS - 10));
        let r = redact_text(&long);
        assert!(!r.contains("eyJhbGci"));
        assert!(!r.contains("eyJ"), "{r}");
    }
}
