//! Why no adapter could be built, and the encryption half of building one.
//!
//! [`super::build_selected`] opens the account this device points at and wraps
//! it for encryption where this device encrypts. What it can refuse with, and
//! the device-local key and flag it reads, live here.

use sync_engine::{SecretSlot, SecretStore};

use super::SECRET_ACCOUNT_E2E;
use crate::event_log::before_join::OwnSecrets;
use crate::user_prefs::UserPrefsRepo;

/// Why no adapter could be built.
///
/// The start-up restore turns this into a log line; choosing an account turns
/// it into the host's own wire error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unbuildable {
    /// No target chosen on this device.
    NotConfigured,
    /// This device points at an account row that is not there any more.
    ///
    /// Kept apart from [`Self::NotConfigured`] so the start-up log can say
    /// that the user's choice was deleted, rather than that nobody chose.
    AccountMissing { account_id: String },
    /// A value the adapter cannot work without is missing or empty.
    Incomplete { field: &'static str },
    /// The credential is not in this device's keychain.
    MissingCredential { field: &'static str },
    /// A protocol that pins host keys, with no key trusted on this device for
    /// the host. Refused rather than trusting the first key that answers.
    HostKeyNotTrusted { host_port: String },
    /// The plugin is missing, disabled, or rejected the config.
    PluginRefused { message: String },
    /// Whether this device encrypts could not be read. Taken for a no, its next
    /// round would send readable what was asked to be encrypted.
    FlagUnread { message: String },
}

impl std::fmt::Display for Unbuildable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotConfigured => write!(f, "no sync target configured"),
            Self::AccountMissing { account_id } => write!(
                f,
                "the account this device syncs through ({account_id}) no longer exists",
            ),
            Self::Incomplete { field } => write!(f, "sync target is missing {field}"),
            Self::MissingCredential { field } => {
                write!(f, "no {field} stored for the sync target")
            }
            Self::HostKeyNotTrusted { host_port } => write!(
                f,
                "the host key for {host_port} has not been trusted on this device",
            ),
            Self::PluginRefused { message } => write!(f, "sync plugin refused: {message}"),
            Self::FlagUnread { message } => {
                write!(
                    f,
                    "whether this device encrypts could not be read: {message}"
                )
            }
        }
    }
}

/// The device-local data key, base64 in the keychain.
pub(super) fn e2e_key(secrets: &dyn SecretStore) -> Option<[u8; sync_core::crypto::KEY_LEN]> {
    use base64::Engine as _;
    let raw = secrets
        .retrieve(SECRET_ACCOUNT_E2E, SecretSlot::SyncEncryptionKey)
        .ok()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw.trim())
        .ok()?;
    let out: [u8; sync_core::crypto::KEY_LEN] = bytes.try_into().ok()?;
    Some(out)
}

/// Lets go of the data key: nothing is left that it opens.
pub(super) fn forget_e2e_key(secrets: &dyn SecretStore) {
    let gone = OwnSecrets(secrets).delete(SECRET_ACCOUNT_E2E, SecretSlot::SyncEncryptionKey);
    if let Err(err) = gone {
        tracing::warn!(?err, "the key of a dataset that is readable now stays");
    }
}

/// Whether this device encrypts what it uploads.
pub(super) fn e2e_enabled(prefs: &UserPrefsRepo<'_>) -> Result<bool, Unbuildable> {
    let flag = prefs.get(sync_engine::whitelist::PREF_E2E_ENABLED);
    let flag = flag.map_err(|err| Unbuildable::FlagUnread {
        message: err.to_string(),
    })?;
    Ok(flag.as_deref() == Some("true"))
}
