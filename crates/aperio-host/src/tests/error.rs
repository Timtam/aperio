//! One failure, one code, whichever area it comes from.

use cal_core::Error;
use host_core::account_host::AccountError;
use host_core::account_setup::AccountSetupError;
use host_core::event_groups::EventGroupsError;
use host_core::invitation_mail::InvitationError;
use host_core::registry::RegistryError;
use plugin_core::{DiscoverError, InteractiveAuthError};

use super::*;
use crate::HostError;

/// A core error arrives whole: its code, and its object as the message, which
/// the frontends read what went wrong from.
#[test]
fn a_core_error_arrives_whole() {
    for (err, code, text) in [
        (Error::Authentication("a".into()), "auth", "a"),
        (Error::Forbidden("b".into()), "forbidden", "b"),
        (Error::NotFound("c".into()), "not_found", "c"),
        (Error::Conflict("d".into()), "conflict", "d"),
        (Error::Network("e".into()), "network", "e"),
        (Error::unreached("e"), "network", "e"),
        (Error::Protocol("f".into()), "protocol", "f"),
        (Error::InvalidInput("g".into()), "invalid_input", "g"),
        (Error::Unsupported("h".into()), "unsupported", "h"),
        (Error::Internal("i".into()), "internal", "i"),
        // A provider that answered with nothing to say.
        (Error::NotFound(String::new()), "not_found", ""),
        (
            Error::AccessNotGranted("calendar".into()),
            "forbidden",
            "access-not-granted: calendar",
        ),
        (busy(), "forbidden", "provider-busy: http-429"),
    ] {
        let whole = err.to_write_error();
        let got = HostError::from(err);
        let object: cal_core::WriteError = serde_json::from_str(&got.message).unwrap();
        assert_eq!((got.code, object.text().as_str()), (code, text));
        assert_eq!(object, whole);
    }
}

/// So does one that a sign-in, a probe or an account's action met on its way.
#[test]
fn a_refusal_keeps_its_facts_on_every_way() {
    let direct = HostError::from(busy());
    for got in [
        HostError::from(InteractiveAuthError::Provider(busy())),
        HostError::from(AccountError::Action(DiscoverError::Provider(busy()))),
        HostError::from(AccountError::Probe(RegistryError::Probe(busy()))),
    ] {
        assert_eq!((got.code, &got.message), (direct.code, &direct.message));
    }
}

/// One that says no more than its kind keeps the words of whoever failed.
#[test]
fn a_failure_without_facts_keeps_its_words() {
    let refused = HostError::from(InteractiveAuthError::Plugin("invalid_grant".into()));
    assert_eq!((refused.code, &*refused.message), ("auth", "invalid_grant"));
    let nowhere = DiscoverError::Plugin("no endpoint".into());
    let nowhere = HostError::from(AccountError::Action(nowhere));
    assert_eq!(
        (nowhere.code, &*nowhere.message),
        ("not_found", "no endpoint")
    );
    let missing = HostError::from(AccountError::Probe(RegistryError::Secret("x".into())));
    assert_eq!(missing.code, "probe_failed");
}

/// Codes that say more than their kind. A screen that asks for a secret or says
/// what to do compares them as text, and nothing else notices one that changes.
#[test]
fn the_refusals_a_screen_answers_keep_their_codes() {
    let secret = || AccountSetupError::ClientSecretRequired("Google".into());
    for (got, code) in [
        (HostError::from(secret()), "client_secret_required"),
        (
            AccountError::from(secret()).into(),
            "client_secret_required",
        ),
        (AccountError::SyncTarget.into(), "active_sync_conflict"),
        (
            EventGroupsError::ConflictingGroups.into(),
            "event_group_conflict",
        ),
        (
            EventGroupsError::TooFewMembers.into(),
            "event_group_too_few",
        ),
        (InvitationError::NoUid.into(), "invitation_no_uid"),
        (
            InvitationError::NoAttendees.into(),
            "invitation_no_attendees",
        ),
        (
            InvitationError::NoOrganizer.into(),
            "invitation_no_reply_address",
        ),
    ] {
        assert_eq!(got.code, code);
    }
}
