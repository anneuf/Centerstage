//! Credentials in the OS credential store (ADR-0019 §1.5, M4.1 V9).
//!
//! One entry per host account: service [`SERVICE`], account `git:<host key>:<user id>`.
//! Content: UTF-8 JSON `{ v, kind, access_token, refresh_token?, expires_at?, login,
//! user_id }` written as **raw bytes** (`set_secret`): Windows stores `set_password` as UTF-16
//! with a limit of 1280 characters, too small for two Gitea JWTs; raw bytes allow 2560.
//! **No plain-file fallback**: without a store the caller keeps a [`MemoryStore`] for the
//! session.

use crate::redact::Secret;
use crate::{HostAddress, HostError};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

/// Credential store service name of the desktop app (`de.centerstage.desktop`).
pub const SERVICE: &str = "de.centerstage.desktop";

/// Largest credential written (Windows Credential Manager blob limit, M4.1 V9). Checked on
/// every platform so behaviour does not differ.
pub const MAX_CREDENTIAL_BYTES: usize = 2560;

/// Names one credential: a host account.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CredentialKey {
    host_key: String,
    user_id: u64,
}

impl CredentialKey {
    pub fn new(address: &HostAddress, user_id: u64) -> Self {
        Self {
            host_key: address.key(),
            user_id,
        }
    }

    /// `git:<host key>:<user id>` – the credential store account name and the value of
    /// `band_accounts.credential_ref`.
    pub fn entry_name(&self) -> String {
        format!("git:{}:{}", self.host_key, self.user_id)
    }

    pub fn user_id(&self) -> u64 {
        self.user_id
    }

    /// The host part, `host[:port][/path]` ([`HostAddress::key`]).
    pub fn host_key(&self) -> &str {
        &self.host_key
    }
}

/// How the token was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CredentialKind {
    /// OAuth sign-in (may have a refresh token).
    Oauth,
    /// Personal access token pasted by the user (no refresh).
    Pat,
}

/// A stored credential. `Debug` shows no token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credential {
    pub kind: CredentialKind,
    pub access_token: Secret,
    pub refresh_token: Option<Secret>,
    /// Unix seconds.
    pub expires_at: Option<i64>,
    pub login: String,
    pub user_id: u64,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    v: u32,
    kind: CredentialKind,
    access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expires_at: Option<i64>,
    login: String,
    user_id: u64,
}

impl Credential {
    /// The stored bytes. Fails with [`HostError::CredentialTooLarge`] above
    /// [`MAX_CREDENTIAL_BYTES`] (checked before anything is written).
    pub fn to_bytes(&self) -> Result<Vec<u8>, HostError> {
        let stored = Stored {
            v: 1,
            kind: self.kind,
            access_token: self.access_token.expose().to_owned(),
            refresh_token: self.refresh_token.as_ref().map(|s| s.expose().to_owned()),
            expires_at: self.expires_at,
            login: self.login.clone(),
            user_id: self.user_id,
        };
        let bytes = serde_json::to_vec(&stored)
            .map_err(|e| HostError::CredentialStore(format!("cannot encode: {e}")))?;
        if bytes.len() > MAX_CREDENTIAL_BYTES {
            return Err(HostError::CredentialTooLarge {
                bytes: bytes.len(),
                limit: MAX_CREDENTIAL_BYTES,
            });
        }
        Ok(bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, HostError> {
        // The serde error never contains the input, but stay on the safe side: no detail.
        let s: Stored = serde_json::from_slice(bytes).map_err(|_| {
            HostError::CredentialStore("the stored credential cannot be read".into())
        })?;
        if s.v != 1 {
            return Err(HostError::CredentialStore(format!(
                "unknown credential format version {}",
                s.v
            )));
        }
        Ok(Self {
            kind: s.kind,
            access_token: Secret::new(s.access_token),
            refresh_token: s.refresh_token.map(Secret::new),
            expires_at: s.expires_at,
            login: s.login,
            user_id: s.user_id,
        })
    }
}

/// Where credentials live.
pub trait CredentialStore: Send + Sync {
    fn load(&self, key: &CredentialKey) -> Result<Option<Credential>, HostError>;
    /// Replaces the entry. The size check runs before anything is written.
    fn save(&self, key: &CredentialKey, credential: &Credential) -> Result<(), HostError>;
    /// Deletes the entry; absent is `Ok`.
    fn delete(&self, key: &CredentialKey) -> Result<(), HostError>;
}

/// The OS credential store through `keyring` (Windows Credential Manager, macOS Keychain,
/// Secret Service).
#[derive(Debug, Clone)]
pub struct KeyringStore {
    service: String,
}

impl Default for KeyringStore {
    fn default() -> Self {
        Self::new(SERVICE)
    }
}

impl KeyringStore {
    /// A store under `service` (tests use their own service name).
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }

    /// Whether the platform store could be initialised (not whether it is unlocked).
    pub fn available() -> Result<(), HostError> {
        keyring::Entry::store_status()
            .as_ref()
            .map(|_| ())
            .map_err(map_keyring_error)
    }

    fn entry(&self, key: &CredentialKey) -> Result<keyring::Entry, HostError> {
        keyring::Entry::new(&self.service, &key.entry_name()).map_err(|e| map_keyring_error(&e))
    }
}

impl CredentialStore for KeyringStore {
    fn load(&self, key: &CredentialKey) -> Result<Option<Credential>, HostError> {
        match self.entry(key)?.get_secret() {
            Ok(bytes) => Credential::from_bytes(&bytes).map(Some),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_keyring_error(&e)),
        }
    }

    fn save(&self, key: &CredentialKey, credential: &Credential) -> Result<(), HostError> {
        let bytes = credential.to_bytes()?;
        self.entry(key)?
            .set_secret(&bytes)
            .map_err(|e| map_keyring_error(&e))
    }

    fn delete(&self, key: &CredentialKey) -> Result<(), HostError> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_keyring_error(&e)),
        }
    }
}

/// Keyring errors never carry our secret (BadEncoding/BadDataFormat carry the stored bytes:
/// those are dropped here).
fn map_keyring_error(e: &keyring::Error) -> HostError {
    use keyring::Error as K;
    match e {
        K::NoStorageAccess(p) => {
            HostError::CredentialStoreUnavailable(crate::redact::redact_text(&p.to_string()))
        }
        K::NoDefaultStore => {
            HostError::CredentialStoreUnavailable("no credential store on this system".into())
        }
        K::PlatformFailure(p) => {
            let text = p.to_string();
            // Locked stores seen in M4.1: Secret Service "prompt dismissed", macOS "User
            // interaction is not allowed".
            if text.contains("prompt dismissed") || text.contains("User interaction is not allowed")
            {
                HostError::CredentialStoreUnavailable(crate::redact::redact_text(&text))
            } else {
                HostError::CredentialStore(crate::redact::redact_text(&text))
            }
        }
        K::TooLong(attr, limit) => HostError::CredentialStore(format!(
            "{attr} is longer than the platform limit of {limit}"
        )),
        K::BadEncoding(_) | K::BadDataFormat(_, _) => {
            HostError::CredentialStore("the stored credential cannot be read".into())
        }
        other => HostError::CredentialStore(crate::redact::redact_text(&other.to_string())),
    }
}

/// In-memory store: tests, and the session-only fallback when no OS store is available.
#[derive(Debug, Default)]
pub struct MemoryStore {
    entries: Mutex<HashMap<String, Vec<u8>>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<u8>>> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl CredentialStore for MemoryStore {
    fn load(&self, key: &CredentialKey) -> Result<Option<Credential>, HostError> {
        self.lock()
            .get(&key.entry_name())
            .map(|b| Credential::from_bytes(b))
            .transpose()
    }

    fn save(&self, key: &CredentialKey, credential: &Credential) -> Result<(), HostError> {
        let bytes = credential.to_bytes()?;
        self.lock().insert(key.entry_name(), bytes);
        Ok(())
    }

    fn delete(&self, key: &CredentialKey) -> Result<(), HostError> {
        self.lock().remove(&key.entry_name());
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn dummy(n: usize) -> String {
        "x".repeat(n)
    }

    fn cred(access: usize, refresh: usize) -> Credential {
        Credential {
            kind: CredentialKind::Oauth,
            access_token: Secret::new(dummy(access)),
            refresh_token: Some(Secret::new(dummy(refresh))),
            expires_at: Some(1_800_000_000),
            login: "test-member1".into(),
            user_id: 123_456,
        }
    }

    #[test]
    fn gitea_sized_tokens_fit_and_round_trip() {
        // M4.1: Gitea JWTs are 858–859 characters.
        let c = cred(859, 859);
        let bytes = c.to_bytes().unwrap();
        assert!(bytes.len() < MAX_CREDENTIAL_BYTES, "{}", bytes.len());
        assert_eq!(Credential::from_bytes(&bytes).unwrap(), c);
    }

    #[test]
    fn oversized_credentials_are_refused_before_writing() {
        let store = MemoryStore::new();
        let key = CredentialKey::new(&HostAddress::parse("git.example.org").unwrap(), 7);
        let r = store.save(&key, &cred(1500, 1500));
        assert!(matches!(r, Err(HostError::CredentialTooLarge { .. })));
        assert!(store.load(&key).unwrap().is_none());
    }

    #[test]
    fn entry_names_follow_the_adr() {
        let key = CredentialKey::new(
            &HostAddress::parse("https://Git.Neuf.example/").unwrap(),
            42,
        );
        assert_eq!(key.entry_name(), "git:git.neuf.example:42");
    }

    #[test]
    fn debug_shows_no_token() {
        let c = Credential {
            access_token: Secret::new("access-secret-value"),
            refresh_token: Some(Secret::new("refresh-secret-value")),
            ..cred(1, 1)
        };
        let d = format!("{c:?}");
        assert!(!d.contains("access-secret-value") && !d.contains("refresh-secret-value"));
    }

    /// Real OS credential store with a dummy value. Opt-in (`CS_HOST_KEYRING=1`): over SSH the
    /// macOS and Secret Service stores are locked (M4.1 V9).
    #[test]
    fn os_store_round_trip_opt_in() {
        if std::env::var("CS_HOST_KEYRING").as_deref() != Ok("1") {
            return;
        }
        let store = KeyringStore::new("de.centerstage.desktop.cs-host-test");
        let key = CredentialKey::new(&HostAddress::parse("keyring-test.invalid").unwrap(), 1);
        let c = cred(859, 859);
        store.save(&key, &c).unwrap();
        let back = store.load(&key).unwrap();
        store.delete(&key).unwrap();
        assert_eq!(back, Some(c));
        assert!(store.load(&key).unwrap().is_none());
        store.delete(&key).unwrap();
    }
}
