//! Why a sync target could not be set up or changed.

use sync_core::SyncError;

use super::{ConnectError, Unbuildable};

/// A stable code the surfaces act on, and a sentence for everything they do not know. The
/// codes are those of [`SyncError::code`] and a few of the set-up's own, each of which has
/// a repair of its own.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Refusal {
    pub code: &'static str,
    pub message: String,
}

impl Refusal {
    pub(super) fn new(code: &'static str, message: impl Into<String>) -> Self {
        let message = message.into();
        Self { code, message }
    }

    /// Something the caller sent cannot be used.
    pub(super) fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_input", message)
    }

    /// The dataset is one of a newer Aperio.
    pub(crate) fn too_old() -> Self {
        Self::new("schema_too_old", "this dataset needs a newer Aperio")
    }

    /// The database or the keychain of this device failed.
    pub(crate) fn internal(err: impl std::fmt::Display) -> Self {
        Self::new("internal", err.to_string())
    }
}

impl From<SyncError> for Refusal {
    fn from(err: SyncError) -> Self {
        Self::new(err.code(), err.to_string())
    }
}

/// `host_key_not_trusted` has a code of its own because its repair is a GESTURE rather than
/// a message: an unconfirmed host key is fixed by looking at a fingerprint and accepting it.
///
/// The rest carry the error's own text. It names the field or the plugin's own complaint,
/// which is more than a code could. `plugin_missing` is NOT decided here: `PluginRefused` is
/// also what a plugin that is installed says when it dislikes the config, and telling
/// someone to install a plugin they already have is worse than saying nothing.
impl From<Unbuildable> for Refusal {
    fn from(err: Unbuildable) -> Self {
        let code = match &err {
            Unbuildable::HostKeyNotTrusted { .. } => "host_key_not_trusted",
            Unbuildable::MissingCredential { .. } => "auth",
            Unbuildable::AccountMissing { .. } => "not_found",
            Unbuildable::FlagUnread { .. } => "internal",
            Unbuildable::NotConfigured
            | Unbuildable::Incomplete { .. }
            | Unbuildable::PluginRefused { .. } => "invalid_input",
        };
        Self::new(code, err.to_string())
    }
}

/// As for [`Unbuildable`].
impl From<ConnectError> for Refusal {
    fn from(err: ConnectError) -> Self {
        let code = match &err {
            ConnectError::HostKeyNotTrusted { .. } => "host_key_not_trusted",
            ConnectError::NoNewPlace(_)
            | ConnectError::NoPlugin(_)
            | ConnectError::Invalid(_)
            | ConnectError::PluginRefused(_) => "invalid_input",
            ConnectError::Prefs(_) | ConnectError::Accounts(_) | ConnectError::Secret(_) => {
                "internal"
            }
        };
        Self::new(code, err.to_string())
    }
}
