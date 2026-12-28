//! Project plugin-side errors onto the error object the host reads.
//!
//! When a trait method returns `cal_core::Error`,
//! `sync_core::SyncError` or `vc_core::VcError`, the FFI fn turns it into
//! a [`PluginCallResult`] carrying one error object
//! (`cal_core::WriteError`, plugin ABI 6) under the status of its kind.
//! The host's shim wrappers ([`plugin_core::shim`]) read it back so the
//! rest of the host code sees its native error variant for every variant
//! the plugin emitted.
//!
//! Keeping this in one place (rather than per-trait-method) means there's
//! exactly one mapping table per error type; the status of a kind lives in
//! `plugin_core::ffi::status_of` and nowhere else.

use cal_core::error::Error as CalError;
use cal_core::{ErrorClass, WriteError};
use plugin_core::PluginCallResult;
use sync_core::error::SyncError;
use vc_core::VcError;

use crate::response::write_error_response;

/// Map a `cal_core::Error` into a [`PluginCallResult`]: its object
/// ([`CalError::to_write_error`]) under the status of its kind. No plugin
/// holds an OS permission today; if one ever does, it
/// crosses as the refusal it is, a fact of its object, so the plugin ABI
/// needs no new kind. Used by every CalendarFeature /
/// TasksFeature / ContactsFeature FFI fn the SDK generates.
pub fn cal_error_to_response(err: CalError) -> PluginCallResult {
    write_error_response(&err.to_write_error())
}

/// A plugin's interactive-auth error, from the core error its adapter maps
/// to. One that says more than its kind stays as it is, so the host and the
/// shells read its facts: a busy token endpoint says the provider is busy,
/// not "sign in again" (decision 270). Anything else is a refused sign-in
/// that reads `prefix: error`, a token endpoint never reached too: nothing
/// waits for a sign-in, which says it as `prefix: network error: …`.
pub fn auth_error(prefix: &str, err: CalError) -> CalError {
    if err.has_facts() && err.class() != ErrorClass::Unreached {
        err
    } else {
        CalError::Authentication(format!("{prefix}: {err}"))
    }
}

/// Map a `sync_core::SyncError` into a [`PluginCallResult`].
/// `EncryptionRequired`, `SchemaTooOld` and `StaleDevice` are
/// surfaced as Protocol with the formatted message — they're
/// orchestrator-side concerns the plugin can't trigger on its
/// own (the encrypting wrapper lives above the SyncAdapter
/// trait), but mapping them here means a forwarded error from
/// any unusual code path still survives the round-trip.
pub fn sync_error_to_response(err: SyncError) -> PluginCallResult {
    let (class, detail) = match err {
        SyncError::Auth(m) => (ErrorClass::Auth, m),
        SyncError::Network(m) => (ErrorClass::Network, m),
        SyncError::NotFound(m) => (ErrorClass::NotFound, m),
        SyncError::Protocol(m) => (ErrorClass::Protocol, m),
        SyncError::Io(m) => (ErrorClass::Io, m),
        SyncError::Internal(m) => (ErrorClass::Internal, m),
        SyncError::AlreadyRunning => (ErrorClass::Internal, err.to_string()),
        SyncError::EncryptionRequired => (
            ErrorClass::Protocol,
            "encryption required but no key is configured".to_string(),
        ),
        // Not AUTH, which is what the transport uses for rejected credentials.
        // By the time decryption runs the backend has already accepted us; the
        // bytes are here and the passphrase does not open them.
        SyncError::DecryptionFailed(m) => (ErrorClass::Protocol, format!("decryption failed: {m}")),
        SyncError::SchemaTooOld { required, running } => (
            ErrorClass::Protocol,
            format!("schema too old: dataset needs {required}; running {running}"),
        ),
        SyncError::StaleDevice { snapshot_at } => (
            ErrorClass::Protocol,
            format!("stale device; snapshot at {snapshot_at}"),
        ),
    };
    write_error_response(&WriteError::new(class, detail))
}

/// Map a `vc_core::VcError` into a [`PluginCallResult`]. One-to-
/// one mapping — the VC trait error enum was modelled on the
/// same variant set, so each maps cleanly to a kind; a provider's error
/// that says more crosses as the core error it carries, facts and all.
pub fn vc_error_to_response(err: VcError) -> PluginCallResult {
    let (class, detail) = match err {
        VcError::Provider(core) => return write_error_response(&core.to_write_error()),
        VcError::Authentication(m) => (ErrorClass::Auth, m),
        VcError::Forbidden(m) => (ErrorClass::Forbidden, m),
        VcError::NotFound(m) => (ErrorClass::NotFound, m),
        VcError::Network(m) => (ErrorClass::Network, m),
        VcError::Protocol(m) => (ErrorClass::Protocol, m),
        VcError::InvalidInput(m) => (ErrorClass::InvalidInput, m),
        VcError::Unsupported(m) => (ErrorClass::Unsupported, m),
        VcError::Internal(m) => (ErrorClass::Internal, m),
    };
    write_error_response(&WriteError::new(class, detail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugin_core::ffi::{
        PLUGIN_CALL_ERR_AUTH, PLUGIN_CALL_ERR_CONFLICT, PLUGIN_CALL_ERR_FORBIDDEN,
        PLUGIN_CALL_ERR_INTERNAL, PLUGIN_CALL_ERR_INVALID, PLUGIN_CALL_ERR_IO,
        PLUGIN_CALL_ERR_NETWORK, PLUGIN_CALL_ERR_NOT_FOUND, PLUGIN_CALL_ERR_PROTOCOL,
        PLUGIN_CALL_ERR_UNSUPPORTED,
    };

    /// The status a response carries and the error object its payload
    /// holds, read strictly: a payload that is no object fails the test.
    fn read(r: PluginCallResult) -> (i32, WriteError) {
        let slice = unsafe { r.payload.as_slice() };
        let err: WriteError = serde_json::from_slice(slice).expect("an error object");
        let status = r.status;
        let mut p = r.payload;
        unsafe { p.free_in_place() };
        (status, err)
    }

    /// Every core error crosses as its object under the status of its kind,
    /// and reads on the host as the same text byte for byte: an OS refusal
    /// and a busy provider as forbidden with their facts, a save partly made
    /// with its token.
    #[test]
    fn every_core_error_crosses_with_its_status_and_text() {
        for (err, status, class, message) in [
            (
                CalError::Authentication("a".into()),
                PLUGIN_CALL_ERR_AUTH,
                ErrorClass::Auth,
                "a",
            ),
            (
                CalError::Forbidden("b".into()),
                PLUGIN_CALL_ERR_FORBIDDEN,
                ErrorClass::Forbidden,
                "b",
            ),
            (
                CalError::NotFound("c".into()),
                PLUGIN_CALL_ERR_NOT_FOUND,
                ErrorClass::NotFound,
                "c",
            ),
            (
                CalError::Conflict("d".into()),
                PLUGIN_CALL_ERR_CONFLICT,
                ErrorClass::Conflict,
                "d",
            ),
            (
                CalError::Network("e".into()),
                PLUGIN_CALL_ERR_NETWORK,
                ErrorClass::Network,
                "e",
            ),
            (
                CalError::unreached("never sent"),
                PLUGIN_CALL_ERR_NETWORK,
                ErrorClass::Unreached,
                "never sent",
            ),
            (
                CalError::Protocol("f".into()),
                PLUGIN_CALL_ERR_PROTOCOL,
                ErrorClass::Protocol,
                "f",
            ),
            (
                CalError::InvalidInput("g".into()),
                PLUGIN_CALL_ERR_INVALID,
                ErrorClass::InvalidInput,
                "g",
            ),
            (
                CalError::Unsupported("h".into()),
                PLUGIN_CALL_ERR_UNSUPPORTED,
                ErrorClass::Unsupported,
                "h",
            ),
            (
                CalError::Internal("i".into()),
                PLUGIN_CALL_ERR_INTERNAL,
                ErrorClass::Internal,
                "i",
            ),
            (
                CalError::AccessNotGranted("calendar".into()),
                PLUGIN_CALL_ERR_FORBIDDEN,
                ErrorClass::Forbidden,
                "access-not-granted: calendar",
            ),
            (
                CalError::provider_busy(
                    cal_core::BusyDetail::TooManyRequests,
                    cal_core::BusyReach::Account,
                ),
                PLUGIN_CALL_ERR_FORBIDDEN,
                ErrorClass::Forbidden,
                "provider-busy: http-429",
            ),
            (
                CalError::provider_busy(
                    cal_core::BusyDetail::TooManyRequests,
                    cal_core::BusyReach::Account,
                )
                .after_landed("members"),
                PLUGIN_CALL_ERR_NETWORK,
                ErrorClass::Network,
                "partly-saved: members",
            ),
            (
                CalError::deletions_not_kept("after-control", true, None),
                PLUGIN_CALL_ERR_FORBIDDEN,
                ErrorClass::Forbidden,
                "deletions-not-kept: invited after-control",
            ),
            (
                CalError::created_may_stand("create-answer-lost", false, None),
                PLUGIN_CALL_ERR_NETWORK,
                ErrorClass::Network,
                "created-may-stand: create-answer-lost",
            ),
        ] {
            let facts = err.has_facts();
            let (read_status, object) = read(cal_error_to_response(err));
            assert_eq!((read_status, object.class), (status, class), "{message}");
            assert_eq!(object.has_facts(), facts, "{message}");
            assert_eq!(object.text(), message);
        }
    }

    /// A run of steps that names a wait sends the busy answer behind it,
    /// and the host reads it back; it stays out of the text.
    #[test]
    fn the_answer_behind_a_wait_crosses_with_it() {
        let mailbox = cal_core::Busy {
            detail: cal_core::BusyDetail::ServerBusy,
            reach: cal_core::BusyReach::Account,
        };
        let wait = Some(std::time::Duration::from_secs(90));
        for err in [
            CalError::created_may_stand("busy", false, wait),
            CalError::deletions_not_kept("busy", true, wait),
        ] {
            let (_, object) = read(cal_error_to_response(err.with_wait_busy(Some(mailbox))));
            assert_eq!(object.wait_ms, Some(90_000));
            assert_eq!(object.wait_busy, Some(mailbox));
            assert!(!object.text().contains("server-busy"), "{}", object.text());
        }
    }

    /// An interactive-auth error that says more than its kind stays as it
    /// is; anything else is a refused sign-in named by its phase, a token in
    /// its text too.
    #[test]
    fn auth_error_keeps_what_an_error_says() {
        let busy = CalError::provider_busy(
            cal_core::BusyDetail::RateLimit,
            cal_core::BusyReach::Account,
        );
        let said = auth_error("Google exchange", busy);
        assert!(said.is_provider_busy(), "{said:?}");
        assert_eq!(said.message(), "provider-busy: rate-limit");
        let text = CalError::Forbidden("provider-busy: rate-limit".into());
        let said = auth_error("Google exchange", text);
        assert!(matches!(
            &said,
            CalError::Authentication(m)
                if m == "Google exchange: access denied: provider-busy: rate-limit"
        ));
        let refused = CalError::Authentication("invalid_grant".into());
        let said = auth_error("Google exchange", refused);
        assert!(matches!(
            &said,
            CalError::Authentication(m)
                if m == "Google exchange: authentication failed: invalid_grant"
        ));
        // A token endpoint never reached is a refused sign-in too.
        let never_sent = CalError::unreached("connection refused");
        let said = auth_error("Google exchange", never_sent);
        assert!(matches!(
            &said,
            CalError::Authentication(m)
                if m == "Google exchange: network error: connection refused"
        ));
    }

    /// Every sync error crosses as the object of its kind, folded into a
    /// protocol error with its words where the kind list has no place.
    #[test]
    fn every_sync_error_crosses_as_the_object_of_its_kind() {
        for (err, status, class, message) in [
            (
                SyncError::Auth("nope".into()),
                PLUGIN_CALL_ERR_AUTH,
                ErrorClass::Auth,
                "nope",
            ),
            (
                SyncError::Io("disk".into()),
                PLUGIN_CALL_ERR_IO,
                ErrorClass::Io,
                "disk",
            ),
            (
                SyncError::SchemaTooOld {
                    required: "2.0.0".into(),
                    running: "1.0.0".into(),
                },
                PLUGIN_CALL_ERR_PROTOCOL,
                ErrorClass::Protocol,
                "schema too old: dataset needs 2.0.0; running 1.0.0",
            ),
        ] {
            assert_eq!(
                read(sync_error_to_response(err)),
                (status, WriteError::new(class, message)),
                "{message}"
            );
        }
    }

    /// Every meeting error crosses as the object of its kind.
    #[test]
    fn every_meeting_error_crosses_as_the_object_of_its_kind() {
        for (err, status, class, message) in [
            (
                VcError::Authentication("expired token".into()),
                PLUGIN_CALL_ERR_AUTH,
                ErrorClass::Auth,
                "expired token",
            ),
            (
                VcError::Unsupported("no recording on free tier".into()),
                PLUGIN_CALL_ERR_UNSUPPORTED,
                ErrorClass::Unsupported,
                "no recording on free tier",
            ),
            (
                VcError::Forbidden("room locked".into()),
                PLUGIN_CALL_ERR_FORBIDDEN,
                ErrorClass::Forbidden,
                "room locked",
            ),
        ] {
            assert_eq!(
                read(vc_error_to_response(err)),
                (status, WriteError::new(class, message)),
                "{message}"
            );
        }
    }
}
