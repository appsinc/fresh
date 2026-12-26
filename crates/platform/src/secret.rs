//! A secret that outlives the process, in whatever store the host provides.
//!
//! The desktop holds a refresh token between launches. On a Mac that is the
//! Keychain; the same API covers the Windows Credential Manager and the Linux
//! Secret Service for v1.1 (D-026). **No target-specific type crosses this
//! boundary** — callers never learn which store answered.
//!
//! On wasm there is no credential store, and this says so rather than falling
//! back to something weaker. A refresh token in `localStorage` is readable by
//! any script on the origin, so "degrade gracefully" here would mean degrading
//! the one secret that is worth stealing.

use core::fmt;

/// The product's entry in the host's credential store.
///
/// Reverse-DNS because that is what the Keychain expects to see, and stable
/// because changing it orphans every token already stored.
const SERVICE: &str = "ai.freshdesign.fresh";

/// Why a secret could not be read or written.
///
/// Deliberately small: a caller can retry, prompt, or give up, and nothing
/// else is actionable. The underlying message is carried for logs only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    /// This host has no credential store. Not a failure to be retried.
    Unsupported,
    /// The store refused or was unavailable — locked keychain, denied prompt.
    Store(String),
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("no credential store on this host"),
            Self::Store(why) => write!(f, "credential store: {why}"),
        }
    }
}

impl core::error::Error for SecretError {}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::{SERVICE, SecretError};

    fn entry(account: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(SERVICE, account).map_err(|e| SecretError::Store(e.to_string()))
    }

    pub(super) fn store(account: &str, secret: &str) -> Result<(), SecretError> {
        entry(account)?
            .set_password(secret)
            .map_err(|e| SecretError::Store(e.to_string()))
    }

    pub(super) fn load(account: &str) -> Result<Option<String>, SecretError> {
        match entry(account)?.get_password() {
            Ok(v) => Ok(Some(v)),
            // A missing entry is an answer, not a failure: first launch has none.
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(SecretError::Store(e.to_string())),
        }
    }

    pub(super) fn delete(account: &str) -> Result<(), SecretError> {
        match entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(SecretError::Store(e.to_string())),
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::SecretError;

    pub(super) fn store(_account: &str, _secret: &str) -> Result<(), SecretError> {
        Err(SecretError::Unsupported)
    }
    pub(super) fn load(_account: &str) -> Result<Option<String>, SecretError> {
        Err(SecretError::Unsupported)
    }
    pub(super) fn delete(_account: &str) -> Result<(), SecretError> {
        Err(SecretError::Unsupported)
    }
}

/// Write a secret, replacing whatever was stored for `account`.
pub fn store(account: &str, secret: &str) -> Result<(), SecretError> {
    imp::store(account, secret)
}

/// Read a secret. `Ok(None)` means the host has a store and nothing is in it.
pub fn load(account: &str) -> Result<Option<String>, SecretError> {
    imp::load(account)
}

/// Remove a secret. Deleting what is not there succeeds — sign-out must be
/// idempotent, or signing out twice becomes an error a user cannot act on.
pub fn delete(account: &str) -> Result<(), SecretError> {
    imp::delete(account)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// The round trip against the host's **real** store.
    ///
    /// Deliberately not a mock: the thing worth knowing is whether this Mac's
    /// Keychain accepts and returns the token, and a fake store would answer
    /// a question nobody asked. Uses its own account name so it cannot read or
    /// clobber a developer's real session.
    #[test]
    fn a_secret_survives_a_round_trip_and_can_be_deleted() {
        let account = "test-round-trip";
        let _ = delete(account);

        assert_eq!(load(account), Ok(None), "nothing stored yet");

        store(account, "sh-token-value").expect("store");
        assert_eq!(load(account), Ok(Some("sh-token-value".to_owned())));

        // Overwriting replaces rather than appending a second entry.
        store(account, "second").expect("overwrite");
        assert_eq!(load(account), Ok(Some("second".to_owned())));

        delete(account).expect("delete");
        assert_eq!(load(account), Ok(None), "gone after delete");

        // Sign-out must be idempotent: deleting nothing is not an error.
        delete(account).expect("second delete is a no-op");
    }
}
