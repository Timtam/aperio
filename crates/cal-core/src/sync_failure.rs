//! What to say of a failure of the sync, by its stable code: that of a round
//! (`sync_core::SyncError::code`), or of a refused target (`host_core::sync_target::Refusal`).

use crate::message::{key, words, Message};

/// The failure in words. One nobody can do anything about keeps the words of the engine: a
/// general sentence would be shorter and cost the one detail that makes a report useful.
pub fn sync_failure(code: Option<&str>, message: &str) -> Message {
    let known = match code {
        Some("auth") => "errorAuth",
        Some("host_key_changed") => "adapterSftpHostKeyMismatch",
        Some("host_key_not_trusted") => "targetHostKeyUntrusted",
        Some("io") => "errorIo",
        Some("network") => "errorNetwork",
        Some("not_found") => "errorNotFound",
        Some("plugin_missing") => "targetPluginMissing",
        Some("encryption_required") => "errorEncryption",
        Some("encryption_key_mismatch") => "errorKeyMismatch",
        Some("decryption_failed") => "errorDecryption",
        Some("schema_too_old") => "errorSchemaTooOld",
        Some("already_running") => "errorAlreadyRunning",
        _ => return words(message).into(),
    };
    key(format!("dialogs.settings.sync.{known}")).into()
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
            "not_found",
            "plugin_missing",
            "encryption_required",
            "encryption_key_mismatch",
            "decryption_failed",
            "schema_too_old",
            "already_running",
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
    fn anything_else_keeps_the_words_of_the_engine() {
        for code in [Some("protocol"), Some("internal"), None] {
            assert_eq!(
                say("de", &sync_failure(code, "json: line 3")),
                "json: line 3"
            );
        }
    }
}
