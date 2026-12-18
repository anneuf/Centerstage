//! A signed-in host account: fresh tokens, single-flight refresh, the 401 path, sign-out
//! (ADR-0019 §1.5).

use crate::HostError;
use crate::api::TokenRefresher;
use crate::credential::{Credential, CredentialKey, CredentialStore};
use crate::redact::Secret;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Refresh before use when the access token expires within this many seconds.
pub const REFRESH_MARGIN_SECS: i64 = 300;

/// One lock per credential entry, process-wide: two `Account` values for the same entry
/// never refresh at the same time (refresh tokens may rotate).
fn refresh_lock(entry: &str) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = OnceLock::new();
    let mut map = LOCKS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    map.entry(entry.to_owned()).or_default().clone()
}

pub(crate) fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// A host account whose credential lives in a [`CredentialStore`].
///
/// Cheap to clone; clones share the store and the refresher.
#[derive(Clone)]
pub struct Account {
    key: CredentialKey,
    store: Arc<dyn CredentialStore>,
    refresher: Option<Arc<dyn TokenRefresher>>,
}

impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account")
            .field("key", &self.key.entry_name())
            .field("refresher", &self.refresher.is_some())
            .finish()
    }
}

impl Account {
    /// An account for an existing credential entry (e.g. from `band_accounts.credential_ref`).
    /// `refresher` is `None` for personal access tokens.
    pub fn new(
        key: CredentialKey,
        store: Arc<dyn CredentialStore>,
        refresher: Option<Arc<dyn TokenRefresher>>,
    ) -> Self {
        Self {
            key,
            store,
            refresher,
        }
    }

    pub fn key(&self) -> &CredentialKey {
        &self.key
    }

    /// The stored credential; none stored → [`HostError::SignInRequired`].
    pub fn credential(&self) -> Result<Credential, HostError> {
        self.store.load(&self.key)?.ok_or(HostError::SignInRequired)
    }

    /// A usable access token: refreshed first when it expires within
    /// [`REFRESH_MARGIN_SECS`]. If that refresh fails for a transient reason while the token
    /// is still valid, the current token is returned.
    pub fn access_token(&self) -> Result<Secret, HostError> {
        let cred = self.credential()?;
        let now = now_unix();
        match cred.expires_at {
            Some(exp) if exp - now <= REFRESH_MARGIN_SECS => {
                match self.refresh_after(&cred.access_token) {
                    Ok(t) => Ok(t),
                    Err(e) if exp > now && !matches!(e, HostError::SignInRequired) => {
                        Ok(cred.access_token)
                    }
                    Err(e) => Err(e),
                }
            }
            _ => Ok(cred.access_token),
        }
    }

    /// Runs `f` with a fresh token. On [`HostError::Unauthorized`] the token is refreshed
    /// once (single-flight) and `f` runs again; a second 401, or a refresh the host refuses,
    /// is [`HostError::SignInRequired`].
    pub fn call<T>(&self, f: impl Fn(&Secret) -> Result<T, HostError>) -> Result<T, HostError> {
        let token = self.access_token()?;
        match f(&token) {
            Err(HostError::Unauthorized) => {
                let fresh = self.refresh_after(&token)?;
                match f(&fresh) {
                    Err(HostError::Unauthorized) => Err(HostError::SignInRequired),
                    other => other,
                }
            }
            other => other,
        }
    }

    /// Single-flight refresh: under the entry's lock, reload the credential; if another
    /// caller already replaced `stale`, use theirs; otherwise refresh and **write the new pair
    /// to the store before using it**.
    pub fn refresh_after(&self, stale: &Secret) -> Result<Secret, HostError> {
        let lock = refresh_lock(&self.key.entry_name());
        let _guard = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let cred = self.credential()?;
        if &cred.access_token != stale {
            return Ok(cred.access_token);
        }
        let (Some(refresher), Some(refresh_token)) = (&self.refresher, &cred.refresh_token) else {
            return Err(HostError::SignInRequired);
        };
        let tokens = refresher.refresh(refresh_token)?;
        let new = Credential {
            access_token: tokens.access_token.clone(),
            // Keep the old refresh token if the host did not send a new one.
            refresh_token: tokens.refresh_token.or_else(|| cred.refresh_token.clone()),
            expires_at: tokens.expires_at,
            ..cred
        };
        self.store.save(&self.key, &new)?;
        Ok(tokens.access_token)
    }

    /// Sign-out: deletes the credential entry. Band data and pending changes stay; the host
    /// grant stays too (no revocation endpoint) – the UI opens the host's Applications page.
    pub fn sign_out(&self) -> Result<(), HostError> {
        let lock = refresh_lock(&self.key.entry_name());
        let _guard = lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.store.delete(&self.key)
    }
}
