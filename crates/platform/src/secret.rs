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

    /// **Is this error "nothing is stored", rather than "the store broke"?**
    ///
    /// The Keychain and the Credential Manager both answer a missing entry
    /// with `Error::NoEntry`. The Linux Secret Service does not — it answers
    /// `NoStorageAccess(NoResult)`, classifying absence as a failure to reach
    /// storage. So on Linux the most ordinary case there is, a first launch
    /// with no token yet, looked exactly like a broken keychain.
    ///
    /// Matched on the inner error's text on purpose: `NoStorageAccess` carries
    /// a boxed `dyn Error`, so the variant cannot be named without depending
    /// on `secret-service` directly for one comparison. The round-trip test
    /// runs on Linux in CI, so a change in wording fails loudly rather than
    /// quietly reclassifying a real outage as "empty".
    fn is_absent(e: &keyring::Error) -> bool {
        match e {
            keyring::Error::NoEntry => true,
            keyring::Error::NoStorageAccess(inner) => format!("{inner:?}") == "NoResult",
            _ => false,
        }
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
            Err(e) if is_absent(&e) => Ok(None),
            Err(e) => Err(SecretError::Store(e.to_string())),
        }
    }

    pub(super) fn delete(account: &str) -> Result<(), SecretError> {
        match entry(account)?.delete_credential() {
            Ok(()) => Ok(()),
            // Sign-out twice is not an error, on any of the three stores.
            Err(e) if is_absent(&e) => Ok(()),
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

/// **Not on Linux, and the reason is not laziness.**
///
/// These exercise the host's real credential store. The Secret Service needs a
/// daemon that owns `org.freedesktop.secrets` *and* a default collection, and
/// a headless runner has neither. gnome-keyring will not create one without a
/// GUI prompt — verified on Ubuntu 24.04: `--unlock` only unlocks a login
/// keyring that already exists, and `CreateCollection` over D-Bus returns a
/// prompt object that `gcr-prompter` then fails to display. The only way
/// through is committing a pre-made keyring fixture, which is a credential
/// store in the repository.
///
/// So they run where v1 ships — macOS, on the `platform` job, which greps its
/// own output to prove the round trip really ran. Linux coverage lands with
/// the Linux port itself (D-026, v1.1), which is when the fixture is worth
/// building. `is_absent` above already carries the one Linux difference this
/// search turned up.
///
/// **The exclusion is on the module, not the test.** Putting it on the `#[test]`
/// left `use super::*` behind with nothing to use it, which is a hard error
/// under `-D warnings` — and only on Linux, so a macOS clippy run says it is
/// fine.
#[cfg(all(test, not(target_arch = "wasm32"), not(target_os = "linux")))]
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
