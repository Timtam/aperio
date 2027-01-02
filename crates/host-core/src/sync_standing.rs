//! How the sync stands, as every frontend shows and says it.

use cal_core::message::{key, Message, Slot};
use cal_core::sync_failure::{sync_failure, NOT_SENT};
use serde::{Deserialize, Serialize};
use sync_engine::SyncStatus;

/// What matters most of it. What needs somebody comes before what goes on by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncTone {
    /// Another device runs a newer Aperio: nothing is synced until this one is updated.
    SchemaTooOld,
    /// Two devices changed the same thing, and somebody has to decide.
    Conflict,
    /// The last round failed, or could not send everything.
    Error,
    /// A round runs.
    Uploading,
    Synced,
    /// This device syncs nowhere.
    Off,
}

impl SyncTone {
    /// Whether somebody has to do something, or at least to know.
    pub fn needs_you(self) -> bool {
        matches!(self, Self::SchemaTooOld | Self::Conflict | Self::Error)
    }
}

/// What the sync waits for somebody to say. Until then nothing of this device goes up, and
/// nothing comes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SyncWaitsFor {
    /// This device was away for so long that it has to begin with the snapshot.
    Snapshot,
    /// The dataset is encrypted, and this device cannot open it.
    Passphrase,
    /// Another device switched the encryption off.
    PlainText,
    /// Another dataset lies where this device syncs.
    Joining,
}

/// What is asked there, with the one way on.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncQuestion {
    pub about: SyncWaitsFor,
    pub title: Message,
    pub text: Message,
    /// The name of the field for the passphrase, where one is needed.
    pub passphrase: Option<Message>,
    pub yes: Message,
    /// On the button while it is done.
    pub busy_label: Message,
}

impl SyncQuestion {
    fn of(status: &SyncStatus) -> Option<Self> {
        if !status.configured || status.schema_too_old {
            return None;
        }
        let (about, words) = match status.refused.map(|refused| refused.code) {
            Some("encryption_required") => (SyncWaitsFor::Passphrase, "passphrase"),
            Some("encryption_key_mismatch") => (SyncWaitsFor::Passphrase, "otherKey"),
            Some("encryption_off") => (SyncWaitsFor::PlainText, "plainText"),
            Some("other_dataset") => (SyncWaitsFor::Joining, "joining"),
            _ if status.stale_device_since.is_some() => (SyncWaitsFor::Snapshot, "snapshot"),
            // Of a dataset that does not say itself which key is its own.
            _ if status.last_error_code.as_deref() == Some("decryption_failed") => {
                (SyncWaitsFor::Passphrase, "otherKey")
            }
            _ => return None,
        };
        // The other dataset may open with the key this device holds, and may not.
        let is_locked = status.refused.is_some_and(|refused| refused.is_encrypted);
        let opens = match about {
            SyncWaitsFor::Passphrase => true,
            SyncWaitsFor::Joining => is_locked,
            SyncWaitsFor::Snapshot | SyncWaitsFor::PlainText => false,
        };
        let of = |word: &str| key(format!("syncQuestion.{words}.{word}")).into();
        Some(Self {
            about,
            title: of("title"),
            text: of("text"),
            passphrase: opens
                .then(|| key("dialogs.settings.sync.adoptRemoteE2ePassphraseLabel").into()),
            yes: of("yes"),
            busy_label: of("busy"),
        })
    }
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SyncStanding {
    #[serde(flatten)]
    pub status: SyncStatus,
    /// How many changes two devices made at once are to be decided.
    pub conflicts: u32,
    pub tone: SyncTone,
    /// Whether somebody has to do something, or at least to know.
    pub needs_you: bool,
    /// The tone in a word or two.
    pub label: Message,
    /// What the last round could not do, and why; nothing where it did everything.
    pub failure: Message,
    /// What to do where a newer Aperio wrote the dataset.
    pub outdated: Option<Message>,
    /// What the sync waits for an answer to.
    pub question: Option<SyncQuestion>,
}

impl SyncStanding {
    /// `failure` is what the last round said of what it could not do.
    pub fn new(status: SyncStatus, conflicts: u32, failure: Option<&str>) -> Self {
        let code = status.last_error_code.as_deref();
        let question = SyncQuestion::of(&status);
        let tone = match () {
            () if status.schema_too_old => SyncTone::SchemaTooOld,
            () if conflicts > 0 => SyncTone::Conflict,
            () if code.is_some() || question.is_some() => SyncTone::Error,
            () if !status.configured => SyncTone::Off,
            () if status.in_flight => SyncTone::Uploading,
            () => SyncTone::Synced,
        };
        let label = match (tone, code) {
            (SyncTone::SchemaTooOld, _) => key("syncStatus.schemaTooOld"),
            (SyncTone::Conflict, _) => key("syncStatus.conflict").with("count", conflicts),
            (SyncTone::Error, Some("auth")) => key("syncStatus.authFailed"),
            (SyncTone::Error, _) if question.is_some() => key("syncStatus.waitsForYou"),
            (SyncTone::Error, Some("host_key_changed")) => key("syncStatus.hostKeyChanged"),
            (SyncTone::Error, Some(NOT_SENT)) => key("syncStatus.notSent"),
            (SyncTone::Error, _) if status.sustained_failure => key("syncStatus.sustainedFailure"),
            (SyncTone::Error, Some("network")) => key("syncStatus.noConnection"),
            (SyncTone::Error, _) => key("syncStatus.failed"),
            (SyncTone::Uploading, _) => key("syncStatus.uploading"),
            (SyncTone::Synced, _) => key("syncStatus.synced"),
            (SyncTone::Off, _) => key("syncStatus.off"),
        };
        let failure = match code {
            Some(code) => sync_failure(Some(code), failure.unwrap_or(code)),
            None => Message::default(),
        };
        // Each app counts versions of its own; the dataset goes by the core's.
        let outdated = status.min_app_version_required.as_deref().map(|required| {
            key("syncStatus.outdated")
                .with("required", required)
                .with("running", cal_core::VERSION)
                .into()
        });
        Self {
            outdated,
            question,
            conflicts,
            tone,
            needs_you: tone.needs_you(),
            label: label.into(),
            failure,
            status,
        }
    }

    /// What is said once it stands so.
    pub fn announcement(&self) -> Message {
        if self.question.is_some() {
            // It comes before a conflict: until then nothing goes on.
            return self.failure_said();
        }
        let said = match self.tone {
            SyncTone::SchemaTooOld => key("syncStatus.announceSchemaTooOld"),
            SyncTone::Conflict => key("syncStatus.announceConflict").with("count", self.conflicts),
            SyncTone::Error => return self.failure_said(),
            SyncTone::Uploading => key("syncStatus.announceUploading"),
            SyncTone::Synced => key("syncStatus.announceSynced"),
            SyncTone::Off => return Message::default(),
        };
        said.into()
    }

    /// What is said of what the last round could not do, whatever else there is.
    pub fn failure_said(&self) -> Message {
        if let Some(question) = &self.question {
            return key("syncStatus.announceQuestion")
                .with("question", Slot::Message(question.title.clone()))
                .into();
        }
        match self.status.last_error_code.as_deref() {
            None => Message::default(),
            Some("auth") => key("syncStatus.announceAuthFailed").into(),
            // The round did the rest.
            Some(NOT_SENT) => self.failure.clone(),
            Some(_) => key("syncStatus.announceFailure")
                .with("message", Slot::Message(self.failure.clone()))
                .into(),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use cal_core::message::spoken::say;

    pub(crate) fn status() -> SyncStatus {
        SyncStatus {
            configured: true,
            in_flight: false,
            last_synced_at: None,
            e2e_enabled: false,
            schema_too_old: false,
            min_app_version_required: None,
            sustained_failure: false,
            stale_device_since: None,
            last_error_code: None,
            refused: None,
        }
    }

    fn failed(code: &str) -> SyncStatus {
        SyncStatus {
            last_error_code: Some(code.into()),
            ..status()
        }
    }

    fn refused(code: &'static str, is_encrypted: bool) -> SyncStatus {
        SyncStatus {
            refused: Some(sync_engine::Refused { code, is_encrypted }),
            ..status()
        }
    }

    /// Label, whether it needs somebody, and what is said.
    fn told(status: SyncStatus, conflicts: u32) -> (String, bool, String) {
        let standing = SyncStanding::new(status, conflicts, Some("as the engine says"));
        let said = say("de", &standing.announcement());
        (say("de", &standing.label), standing.needs_you, said)
    }

    #[test]
    fn what_needs_somebody_comes_first() {
        let runs = SyncStatus {
            in_flight: true,
            ..failed("network")
        };
        let too_old = SyncStatus {
            schema_too_old: true,
            ..runs.clone()
        };
        let tone = |status: &SyncStatus, conflicts| {
            SyncStanding::new(status.clone(), conflicts, None).tone
        };
        assert_eq!(tone(&too_old, 1), SyncTone::SchemaTooOld);
        assert_eq!(tone(&runs, 1), SyncTone::Conflict);
        assert_eq!(tone(&runs, 0), SyncTone::Error);
        let runs = SyncStatus {
            last_error_code: None,
            ..runs
        };
        assert_eq!(tone(&runs, 0), SyncTone::Uploading);
        assert_eq!(tone(&status(), 0), SyncTone::Synced);
        // Held while a place is chosen: nothing is synced yet.
        let nowhere = SyncStatus {
            configured: false,
            ..runs
        };
        assert_eq!(tone(&nowhere, 0), SyncTone::Off);
    }

    /// The apps count versions of their own, so the core's is named as what it is.
    #[test]
    fn an_outdated_device_says_what_to_do() {
        let needs = SyncStatus {
            schema_too_old: true,
            min_app_version_required: Some("9.0.0".into()),
            ..status()
        };
        let outdated = SyncStanding::new(needs, 0, None).outdated.unwrap();
        let said = say("de", &outdated);
        assert!(
            said.starts_with("Aktualisiere Aperio auf diesem Gerät"),
            "{said}"
        );
        let versions = format!(
            "braucht den Kern von Aperio in Version 9.0.0 oder neuer, hier läuft Version {}.",
            cal_core::VERSION
        );
        assert!(said.contains(&versions), "{said}");
        assert_eq!(SyncStanding::new(status(), 0, None).outdated, None);
    }

    /// What waits for an answer says so, and comes with everything to ask it with.
    #[test]
    fn what_waits_for_an_answer_is_asked() {
        let stale = SyncStatus {
            stale_device_since: Some("2027-01-02T10:00:00+00:00".into()),
            ..failed("stale_device")
        };
        let locked = refused("other_dataset", true);
        // Away for long, and the encryption was taken off: that is asked first, or nothing is
        // read there.
        let both = SyncStatus {
            stale_device_since: stale.stale_device_since.clone(),
            ..refused("encryption_off", false)
        };
        // The storage is out of reach by now. That answers nothing.
        let unreachable = SyncStatus {
            last_error_code: Some("network".into()),
            ..refused("encryption_required", true)
        };
        for (status, about, opens) in [
            (stale, SyncWaitsFor::Snapshot, false),
            (unreachable, SyncWaitsFor::Passphrase, true),
            (
                refused("encryption_key_mismatch", true),
                SyncWaitsFor::Passphrase,
                true,
            ),
            (failed("decryption_failed"), SyncWaitsFor::Passphrase, true),
            (
                refused("encryption_off", false),
                SyncWaitsFor::PlainText,
                false,
            ),
            (both, SyncWaitsFor::PlainText, false),
            (
                refused("other_dataset", false),
                SyncWaitsFor::Joining,
                false,
            ),
            (locked, SyncWaitsFor::Joining, true),
        ] {
            // A conflict does not hide it: until it is answered nothing goes on.
            let standing = SyncStanding::new(status.clone(), 1, None);
            let question = standing.question.clone().expect("a question");
            assert_eq!(question.about, about);
            assert_eq!(question.passphrase.is_some(), opens);
            assert_eq!(
                SyncStanding::new(status.clone(), 0, None).tone,
                SyncTone::Error
            );
            for language in ["de", "en"] {
                let (title, text) = (
                    say(language, &question.title),
                    say(language, &question.text),
                );
                assert!(
                    text.ends_with('.') && !title.contains("syncQuestion"),
                    "{title}"
                );
                let buttons = [&question.yes, &question.busy_label].map(|it| say(language, it));
                assert!(buttons.iter().all(|it| !it.contains("syncQuestion")));
                let said = say(language, &standing.announcement());
                assert!(said.contains(&title), "{said}");
            }
            // Updating Aperio comes first, and where nothing is opened nothing is asked.
            let outdated = SyncStatus {
                schema_too_old: true,
                ..status.clone()
            };
            let closed = SyncStatus {
                configured: false,
                ..status
            };
            for status in [outdated, closed] {
                assert!(SyncStanding::new(status, 0, None).question.is_none());
            }
        }
        assert!(SyncStanding::new(failed("network"), 0, None)
            .question
            .is_none());
    }

    #[test]
    fn it_is_named_and_said() {
        for (status, conflicts, label, needs_you, said) in [
            (status(), 0, "Synchronisiert", false, "Synchronisation abgeschlossen."),
            (
                status(),
                1,
                "1 Konflikt",
                true,
                "Ein neuer Sync-Konflikt benötigt deine Entscheidung.",
            ),
            (
                status(),
                2,
                "2 Konflikte",
                true,
                "2 Sync-Konflikte benötigen deine Entscheidung.",
            ),
            (
                failed("network"),
                0,
                "Keine Verbindung",
                true,
                "Sync fehlgeschlagen: Netzwerkfehler.",
            ),
            (
                failed("internal"),
                0,
                "Fehlgeschlagen",
                true,
                "Sync fehlgeschlagen: as the engine says",
            ),
            (
                failed("auth"),
                0,
                "Anmeldung fehlgeschlagen",
                true,
                "Sync-Anmeldung fehlgeschlagen. Bitte prüfe die Zugangsdaten in den Sync-Einstellungen.",
            ),
            (
                failed(NOT_SENT),
                0,
                "Nicht alles hochgeladen",
                true,
                "Nicht alle Änderungen dieses Geräts ließen sich hochladen. Was fehlt, bleibt auf \
                 ihm und wird übertragen, sobald das Hochladen wieder gelingt. Ursache: as the \
                 engine says",
            ),
        ] {
            assert_eq!(
                told(status, conflicts),
                (label.into(), needs_you, said.into())
            );
        }
        let lasting = |code| {
            let status = SyncStatus {
                sustained_failure: true,
                ..failed(code)
            };
            told(status, 0).0
        };
        assert_eq!(lasting("network"), "Dauerhaft fehlgeschlagen");
        // What to do about it says more.
        assert_eq!(lasting("host_key_changed"), "Server-Schlüssel geändert");
        let asks = SyncStatus {
            sustained_failure: true,
            ..refused("encryption_required", true)
        };
        assert_eq!(told(asks, 0).0, "Wartet auf deine Antwort");
    }

    #[test]
    fn a_device_that_syncs_nowhere_says_nothing() {
        let nowhere = SyncStatus {
            configured: false,
            ..status()
        };
        let label = "Sync deaktiviert".to_owned();
        assert_eq!(told(nowhere, 0), (label, false, String::new()));
    }
}
