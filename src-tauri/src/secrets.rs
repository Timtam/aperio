//! Secret storage backed by the platform's native credential store
//! (DESIGN.md §6.6). Aperio never persists access tokens, OAuth refresh
//! tokens, or basic-auth passwords in the SQLite database; they all
//! go through this module and end up in:
//!
//!   - **Windows** — Windows Credential Manager
//!   - **macOS** — Keychain Services
//!   - **Linux** — Secret Service via libsecret / GNOME Keyring
//!
//! The `keyring` crate handles the per-platform plumbing; this module
//! is the thin wall in front of it so the rest of the backend has one
//! type to talk to and one place to instrument logging or future
//! crypto-at-rest behaviour against.
//!
//! ## Naming convention
//!
//! Each credential is addressed by an opaque `account_id` (typically a
//! UUID from the `accounts` table) plus a `slot` name. The slot lets a
//! single account own several distinct secrets — e.g. OAuth accounts
//! carry `access_token`, `refresh_token`, and sometimes `id_token` —
//! without smashing them into one JSON blob. The on-disk service name
//! follows `Aperio:<slot>` so a user inspecting the credential store
//! sees one logical entry per slot per account.

use keyring::Entry;
use tracing::warn;

/// `SecretSlot` (the per-account credential slots) and `SecretError` are
/// defined in the `sync-engine` crate so the platform-agnostic snapshot
/// builder / applier can name them; they're re-exported here because this
/// module is the desktop keychain implementation that produces and
/// consumes them, and the rest of the backend reaches them through
/// `crate::secrets`.
pub use sync_engine::{SecretError, SecretSlot};

/// Service prefix used in the platform credential store. Keeping the
/// "Aperio:" prefix lets a user (or a sysadmin) spot Aperio's entries
/// at a glance and clean them up by hand if needed.
const SERVICE_PREFIX: &str = "Aperio";

/// Map a `keyring` backend error into our [`SecretError`]: a missing
/// entry becomes [`SecretError::NotFound`], everything else a
/// stringified backend failure. A blanket `From<keyring::Error>` impl
/// can't live here now that `SecretError` is a foreign type (orphan
/// rule), so the free functions map explicitly through this helper.
fn from_keyring(err: keyring::Error) -> SecretError {
    match err {
        keyring::Error::NoEntry => SecretError::NotFound,
        other => SecretError::Backend(other.to_string()),
    }
}

/// Persist `value` for `(account_id, slot)`. Overwrites any previous
/// value in that slot; the platform credential store does not stack
/// multiple entries for the same (service, user) pair.
pub fn store(account_id: &str, slot: SecretSlot, value: &str) -> Result<(), SecretError> {
    let entry = entry_for(account_id, slot)?;
    entry.set_password(value).map_err(from_keyring)
}

/// Read the previously stored value for `(account_id, slot)`. Returns
/// `SecretError::NotFound` when no entry exists — callers translate
/// that into "user needs to re-authenticate".
pub fn retrieve(account_id: &str, slot: SecretSlot) -> Result<String, SecretError> {
    let entry = entry_for(account_id, slot)?;
    entry.get_password().map_err(from_keyring)
}

/// Best-effort secret removal. A missing entry is treated as success
/// — calling code shouldn't need to know whether a slot was ever
/// populated before account deletion.
pub fn delete(account_id: &str, slot: SecretSlot) -> Result<(), SecretError> {
    let entry = entry_for(account_id, slot)?;
    match entry.delete_password() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(from_keyring(err)),
    }
}

/// Clear every slot tied to `account_id`. Called when an account is
/// removed from Aperio so the credential store doesn't accumulate
/// stale tokens. Returns `Ok(())` even when some slots were absent;
/// the goal is "after this call, no Aperio secret exists for that
/// account", regardless of starting state.
pub fn delete_all(account_id: &str) -> Result<(), SecretError> {
    // Every slot, from the enum itself. The hand-written list this replaced had
    // fallen two behind — an account's OAuth client secret and, later, an SSH
    // key passphrase would have outlived the account that owned them, on a path
    // whose whole promise is that they do not.
    let mut first_err: Option<SecretError> = None;
    for slot in SecretSlot::ALL.iter().copied() {
        if let Err(err) = delete(account_id, slot) {
            warn!(?err, slot = ?slot, "failed to delete secret slot");
            if first_err.is_none() {
                first_err = Some(err);
            }
        }
    }
    match first_err {
        None => Ok(()),
        Some(err) => Err(err),
    }
}

fn entry_for(account_id: &str, slot: SecretSlot) -> Result<Entry, SecretError> {
    let service = format!("{SERVICE_PREFIX}:{}", slot.wire_name());
    Entry::new(&service, account_id).map_err(from_keyring)
}

/// Desktop implementation of `sync_engine::SecretStore` — the platform
/// keychain via this module's free functions. Handed to the
/// `SnapshotBuilder` (and, later, the applier) so the engine can read and
/// write account secrets without knowing about the `keyring` crate.
#[derive(Debug, Default, Clone, Copy)]
pub struct KeyringSecretStore;

impl sync_engine::SecretStore for KeyringSecretStore {
    fn store(&self, account_id: &str, slot: SecretSlot, value: &str) -> Result<(), SecretError> {
        store(account_id, slot, value)
    }

    fn retrieve(&self, account_id: &str, slot: SecretSlot) -> Result<String, SecretError> {
        retrieve(account_id, slot)
    }

    fn delete(&self, account_id: &str, slot: SecretSlot) -> Result<(), SecretError> {
        delete(account_id, slot)
    }

    fn delete_all(&self, account_id: &str) -> Result<(), SecretError> {
        delete_all(account_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The keychain backend is unavailable in many CI environments
    /// (no D-Bus on Linux runners, no Keychain on macOS bare runners).
    /// The integration test below only runs when the platform's
    /// keychain is actually reachable; otherwise we'd be testing
    /// the env, not us.
    fn keychain_reachable() -> bool {
        let probe = Entry::new("Aperio:probe", "test");
        let Ok(probe) = probe else { return false };
        // A get on a non-existent entry should error with NoEntry on
        // a reachable backend; if it errors with anything else the
        // backend is up but unhappy, so we still skip.
        matches!(probe.get_password(), Err(keyring::Error::NoEntry) | Ok(_))
    }

    /// The tests that write the platform store take turns.
    static KEYCHAIN: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A test's own account in the platform store. Its slots go when the test
    /// ends, also when it fails half-way: a failed test used to leave them in
    /// the user's credential store for good.
    struct TestAccount(String);

    impl TestAccount {
        fn new() -> Self {
            Self(format!("test-{}", uuid::Uuid::new_v4()))
        }
    }

    impl Drop for TestAccount {
        fn drop(&mut self) {
            let _ = delete_all(&self.0);
        }
    }

    fn not_found(account: &str, slot: SecretSlot) -> bool {
        matches!(retrieve(account, slot), Err(SecretError::NotFound))
    }

    /// Make `write` until `holds` reads its effect. The Windows credential
    /// store loses a write, or brings a deleted entry back, when another
    /// process writes it at the same moment; the running Aperio refreshing a
    /// token is such a process. Measured 2026-11-30: one process alone, 0 of
    /// 80 runs failed; three at once, some runs read the old value or found a
    /// deleted entry again. A write that never takes effect still fails.
    fn until_it_holds(
        what: &str,
        write: impl Fn() -> Result<(), SecretError>,
        holds: impl Fn() -> bool,
    ) {
        let mut last = None;
        for _ in 0..10 {
            match write() {
                Ok(()) => {
                    for _ in 0..10 {
                        if holds() {
                            return;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(20));
                    }
                }
                Err(err) => last = Some(err),
            }
        }
        panic!("{what} never took effect in the credential store (last error: {last:?})");
    }

    #[test]
    fn round_trip_when_keychain_is_reachable() {
        if !keychain_reachable() {
            eprintln!("skipping: platform keychain not reachable");
            return;
        }
        let _turn = KEYCHAIN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let account = TestAccount::new();
        let id = account.0.as_str();
        let slot = SecretSlot::AccessToken;
        let reads = |want: &str| retrieve(id, slot).is_ok_and(|read| read == want);
        until_it_holds(
            "storing",
            || store(id, slot, "hunter2"),
            || reads("hunter2"),
        );

        // Overwrite works.
        until_it_holds(
            "overwriting",
            || store(id, slot, "hunter3"),
            || reads("hunter3"),
        );

        // Delete works and is idempotent: deleting what is gone is no error.
        until_it_holds("deleting", || delete(id, slot), || not_found(id, slot));
        until_it_holds(
            "deleting again",
            || delete(id, slot),
            || not_found(id, slot),
        );
    }

    #[test]
    fn syncable_allowlist_admits_only_durable_slots() {
        // The slots that may travel through cross-device credential sync.
        assert_eq!(
            SecretSlot::syncable_from_wire("password"),
            Some(SecretSlot::Password)
        );
        assert_eq!(
            SecretSlot::syncable_from_wire("refresh_token"),
            Some(SecretSlot::RefreshToken)
        );
        assert_eq!(
            SecretSlot::syncable_from_wire("api_token"),
            Some(SecretSlot::ApiToken)
        );
    }

    #[test]
    fn syncable_allowlist_rejects_access_token_and_e2e_key() {
        // The short-lived access token is re-derived per device, and the
        // E2E key itself must NEVER ride the sync (it would defeat E2E).
        // Both — and any unknown name — are refused so a received
        // credential event can't smuggle them into the keychain.
        assert_eq!(SecretSlot::syncable_from_wire("access_token"), None);
        assert_eq!(SecretSlot::syncable_from_wire("sync_encryption_key"), None);
        assert_eq!(SecretSlot::syncable_from_wire(""), None);
        assert_eq!(SecretSlot::syncable_from_wire("password "), None);
        // The round-trip names line up with `wire_name`.
        assert_eq!(SecretSlot::Password.wire_name(), "password");
        assert_eq!(SecretSlot::RefreshToken.wire_name(), "refresh_token");
    }

    #[test]
    fn delete_all_clears_every_slot() {
        if !keychain_reachable() {
            eprintln!("skipping: platform keychain not reachable");
            return;
        }
        let _turn = KEYCHAIN
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let account = TestAccount::new();
        let id = account.0.as_str();
        let slots = [
            (SecretSlot::AccessToken, "a"),
            (SecretSlot::RefreshToken, "r"),
            (SecretSlot::Password, "p"),
        ];
        for (slot, value) in slots {
            until_it_holds(
                "storing",
                || store(id, slot, value),
                || retrieve(id, slot).is_ok_and(|read| read == value),
            );
        }
        until_it_holds(
            "deleting every slot",
            || delete_all(id),
            || slots.iter().all(|(slot, _)| not_found(id, *slot)),
        );
    }
}
