//! What to say of a failure of the sync, by its stable code: that of a round
//! (`sync_core::SyncError::code`), or of a refused target (`host_core::sync_target::Refusal`).

use crate::message::{key, words, Message};

/// The code of a round that went on though not every change of this device went up.
pub const NOT_SENT: &str = "not_sent";

/// The failure in words. One nobody can do anything about keeps the words of the engine: a
/// general sentence would be shorter and cost the one detail that makes a report useful.
pub fn sync_failure(code: Option<&str>, message: &str) -> Message {
    if code == Some(NOT_SENT) {
        return key("dialogs.settings.sync.errorNotSent")
            .with("message", message)
            .into();
    }
    let known = code.and_then(known_sync_failure);
    known.unwrap_or_else(|| words(message).into())
}

/// The sentence of a failure somebody can do something about.
pub fn known_sync_failure(code: &str) -> Option<Message> {
    let known = match code {
        "auth" => "errorAuth",
        "host_key_changed" => "adapterSftpHostKeyMismatch",
        "host_key_not_trusted" => "targetHostKeyUntrusted",
        "io" => "errorIo",
        "network" => "errorNetwork",
        "not_configured" => "targetStatusNone",
        "not_found" => "errorNotFound",
        "plugin_missing" => "targetPluginMissing",
        "encryption_required" => "errorEncryption",
        "encryption_key_mismatch" => "errorKeyMismatch",
        "decryption_failed" => "errorDecryption",
        "schema_too_old" => "errorSchemaTooOld",
        "already_running" => "errorAlreadyRunning",
        "forbidden" => "errorForbidden",
        "busy" => "errorBusy",
        "stale_device" => "errorStaleDevice",
        "other_dataset" => "errorOtherDataset",
        "encryption_off" => "errorEncryptionOff",
        _ => return None,
    };
    Some(key(format!("dialogs.settings.sync.{known}")).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;

    /// Every code somebody can act on has a sentence, in both languages.
    #[test]
    fn what_you_can_act_on_has_a_sentence() {
        for code in [
            "auth",
            "host_key_changed",
            "host_key_not_trusted",
            "io",
            "network",
            "not_configured",
            "not_found",
            "plugin_missing",
            "encryption_required",
            "encryption_key_mismatch",
            "decryption_failed",
            "schema_too_old",
            "already_running",
            "forbidden",
            "busy",
            "stale_device",
            "other_dataset",
            "encryption_off",
        ] {
            let said = sync_failure(Some(code), "as the engine says");
            for language in ["de", "en"] {
                let said = say(language, &said);
                assert!(said.ends_with(['.', '!']), "{language} {code}: {said}");
                assert_ne!(said, "as the engine says", "{language} {code}");
            }
        }
        assert_eq!(
            say("de", &sync_failure(Some("network"), "reset")),
            "Netzwerkfehler."
        );
    }

    #[test]
    fn what_did_not_go_up_stays_here_and_says_why() {
        let said = sync_failure(Some(NOT_SENT), "disk full");
        assert_eq!(
            say("de", &said),
            "Nicht alle Änderungen dieses Geräts ließen sich hochladen. Was fehlt, bleibt auf \
             ihm und wird übertragen, sobald das Hochladen wieder gelingt. Ursache: disk full"
        );
        assert!(say("en", &said).ends_with("Cause: disk full"));
    }

    #[test]
    fn anything_else_keeps_the_words_of_the_engine() {
        for code in [Some("protocol"), Some("internal"), None] {
            assert_eq!(
                say("de", &sync_failure(code, "json: line 3")),
                "json: line 3"
            );
        }
    }
}
