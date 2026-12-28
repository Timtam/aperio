//! `SyncError` — the crate's unified error type.
//!
//! Adapters translate their internal flavours (reqwest HTTP, SSH
//! handshake, IO mismatch, JSON parse) into one of these variants
//! so the command layer can pattern-match on `code` and surface a
//! coherent UI message. Mirrors the shape of `cal_core::Error` and
//! `caldav::CaldavError`.

use thiserror::Error;

/// Convenience alias used throughout the crate.
pub type SyncResult<T, E = SyncError> = std::result::Result<T, E>;

/// Unified error type for sync operations.
///
/// The variants split along "can the user do something about it?"
/// lines: `Auth` and `EncryptionRequired` ask for a re-input;
/// `Network` and `Io` are usually transient; `Protocol` and
/// `SchemaTooOld` need an app update; `Internal` is the catch-all
/// for invariants we expect to hold.
#[derive(Debug, Error)]
pub enum SyncError {
    /// Local filesystem error — couldn't read the staging directory,
    /// write a log file, etc. Wraps `std::io::Error`-style messages.
    #[error("I/O error: {0}")]
    Io(String),

    /// Remote storage backend rejected the request at the transport
    /// layer — TCP reset, TLS handshake fail, DNS lookup miss.
    #[error("network error: {0}")]
    Network(String),

    /// Storage backend authentication failed (wrong WebDAV password,
    /// expired OAuth token, missing SSH key).
    #[error("authentication failed: {0}")]
    Auth(String),

    /// The wire format coming back from the backend doesn't match
    /// what the spec promises — malformed JSON, truncated bytes,
    /// missing required field.
    #[error("protocol error: {0}")]
    Protocol(String),

    /// `meta.json` declares an `e2e_enabled: true` but no decryption
    /// key is configured locally. The user has to enter the password
    /// for the configured sync adapter before any read/write can
    /// proceed.
    #[error("e2e encryption is enabled but no key is configured")]
    EncryptionRequired,

    /// A key IS configured and it does not open the data.
    ///
    /// Kept apart from [`Self::Auth`], which it used to be reported as. The
    /// storage backend had accepted the credentials by the time this happens —
    /// the bytes came back fine and the passphrase failed to unwrap them — so
    /// calling it an authentication failure sends the user to re-check a
    /// password that already works. That is not hypothetical: it is how this
    /// variant came to exist.
    ///
    /// Distinct from `EncryptionRequired`, too. There the answer is "supply a
    /// passphrase"; here one was supplied and is wrong, which is a different
    /// sentence and a different next step.
    #[error("decryption failed: {0}")]
    DecryptionFailed(String),

    /// Resource the caller asked for doesn't exist at the remote.
    /// Used by the onboarding flow (§19.11) when the user picks
    /// "Datensatz übernehmen" but no `meta.json` lives at the path
    /// — the frontend pattern-matches this variant to fall back to
    /// the "Neu beginnen" prompt.
    #[error("not found: {0}")]
    NotFound(String),

    /// `meta.json.min_app_version` is newer than the current app's
    /// version — the sync dataset was created by a newer Aperio and
    /// can't be read until the local install is updated.
    #[error("dataset requires app version {required}; running {running}")]
    SchemaTooOld { required: String, running: String },

    /// This device's `last_seen_log` is older than the remote's
    /// `snapshot_timestamp` — the compactor has GCed log files we
    /// would have needed to catch up incrementally. Resuming sync
    /// requires re-fetching the current snapshot (§19.10's "Umgang
    /// mit veralteten Geräten"). The carried timestamp is the
    /// remote's `snapshot_timestamp` so the dialog can show "the
    /// current data state (snapshot from …)".
    #[error("device is stale; snapshot from {snapshot_at} must be re-fetched")]
    StaleDevice { snapshot_at: String },

    /// A round is running already, so this one did nothing. No failure: the
    /// running one says how it went.
    #[error("a sync round is already running")]
    AlreadyRunning,

    /// Catch-all for invariant violations / unexpected state — every
    /// use site carries a sentence of context for the log.
    #[error("internal error: {0}")]
    Internal(String),
}

/// How the words of [`SyncError::host_key_changed`] begin; the server follows.
const HOST_KEY_CHANGED: &str = "host key mismatch for ";

impl SyncError {
    pub fn io(msg: impl Into<String>) -> Self {
        Self::Io(msg.into())
    }

    pub fn network(msg: impl Into<String>) -> Self {
        Self::Network(msg.into())
    }

    pub fn decryption_failed(msg: impl Into<String>) -> Self {
        Self::DecryptionFailed(msg.into())
    }

    pub fn auth(msg: impl Into<String>) -> Self {
        Self::Auth(msg.into())
    }

    pub fn protocol(msg: impl Into<String>) -> Self {
        Self::Protocol(msg.into())
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self::Internal(msg.into())
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::NotFound(msg.into())
    }

    /// The server shows another host key than the one the user confirmed
    /// (§19.5). An [`Self::Auth`] by its class, and told apart by its words
    /// ([`Self::code`]): they are all of a sync failure that crosses the plugin
    /// border.
    pub fn host_key_changed(host_port: &str, stored: &str, presented: &str) -> Self {
        Self::Auth(format!(
            "{HOST_KEY_CHANGED}{host_port} — stored {stored}, server presented {presented}; \
             verify the server out-of-band before re-connecting",
        ))
    }

    /// Stable identifier for the variant, matching the strings the
    /// frontend's `CommandError.code` discriminator uses. Lets
    /// non-command paths (scheduler emits, status surfaces) carry
    /// the same machine-readable kind alongside the human message
    /// without each caller re-deriving the mapping.
    ///
    /// The strings here MUST stay in lockstep with the
    /// `CommandError.code` union in `src/api/types.ts`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "io",
            Self::Network(_) => "network",
            // No wrong password: the answer to it is the fingerprint question.
            Self::Auth(words) if words.starts_with(HOST_KEY_CHANGED) => "host_key_changed",
            Self::Auth(_) => "auth",
            Self::Protocol(_) => "protocol",
            Self::EncryptionRequired => "encryption_required",
            Self::DecryptionFailed(_) => "decryption_failed",
            Self::NotFound(_) => "not_found",
            Self::SchemaTooOld { .. } => "schema_too_old",
            Self::StaleDevice { .. } => "stale_device",
            Self::AlreadyRunning => "already_running",
            Self::Internal(_) => "internal",
        }
    }
}

impl From<std::io::Error> for SyncError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl From<serde_json::Error> for SyncError {
    // serde_json errors hit on both the wire-decode and encode paths.
    // We treat them as Protocol because they signal "bytes don't
    // match what we expected" — same diagnostic budget the cal-core
    // adapters give them.
    fn from(err: serde_json::Error) -> Self {
        Self::Protocol(format!("json: {err}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A changed host key is no wrong password, though both are refused sign-ins. The
    /// surfaces take the server out of the words (`serverToConfirm`).
    #[test]
    fn a_changed_host_key_has_its_own_code() {
        let changed = SyncError::host_key_changed("nas:22", "SHA256:a", "SHA256:b");
        assert_eq!(changed.code(), "host_key_changed");
        assert!(changed
            .to_string()
            .contains("host key mismatch for nas:22 "));
        assert_eq!(SyncError::auth("wrong password").code(), "auth");
    }
}
