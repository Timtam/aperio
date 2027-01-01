//! How the sync stands, as every frontend shows and says it.

use cal_core::message::{key, Message, Slot};
use cal_core::sync_failure::{sync_failure, NOT_SENT};
use serde::Serialize;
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
}

impl SyncStanding {
    /// `failure` is what the last round said of what it could not do.
    pub fn new(status: SyncStatus, conflicts: u32, failure: Option<&str>) -> Self {
        let code = status.last_error_code.as_deref();
        let tone = match () {
            () if status.schema_too_old => SyncTone::SchemaTooOld,
            () if conflicts > 0 => SyncTone::Conflict,
            () if code.is_some() => SyncTone::Error,
            () if !status.configured => SyncTone::Off,
            () if status.in_flight => SyncTone::Uploading,
            () => SyncTone::Synced,
        };
        let label = match (tone, code) {
            (SyncTone::SchemaTooOld, _) => key("syncStatus.schemaTooOld"),
            (SyncTone::Conflict, _) => key("syncStatus.conflict").with("count", conflicts),
            (SyncTone::Error, Some("auth")) => key("syncStatus.authFailed"),
            (SyncTone::Error, Some("encryption_required")) => {
                key("syncStatus.adoptEncryptionRequired")
            }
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
        }
    }

    fn failed(code: &str) -> SyncStatus {
        SyncStatus {
            last_error_code: Some(code.into()),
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
        assert_eq!(
            lasting("encryption_required"),
            "Verschlüsselung aktiviert — Passwort eingeben"
        );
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
