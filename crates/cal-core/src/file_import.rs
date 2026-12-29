//! What a file import reads out of a file (DESIGN-file-import.md).
//!
//! An adapter registers the formats it can read in its manifest
//! (`file_imports`) and answers `aperio_plugin_import_file` with a
//! [`FileImport`]: no account, no network, only the file. The host never
//! parses a format itself; it hands the file to the plugin whose format
//! carries the file's extension and passes the answer on to the surface,
//! which fills the event editor from it or lists it.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::failure_words::{failure_words, read_refused, Failure};
use crate::message::{key, Message, Sentence, Slot};
use crate::{AttendeeStatus, Error, EventRecurrence, Reminder};

/// Everything a file held, as far as the adapter could read it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct FileImport {
    /// The appointments, in the order the file holds them.
    #[serde(default)]
    pub events: Vec<ImportedEvent>,
    /// What the file held that is not imported, each named: the surfaces say
    /// what was left out instead of counting it.
    #[serde(default)]
    pub skipped: Vec<SkippedPart>,
    /// The answers a guest gave to an invitation the file answers
    /// (`METHOD:REPLY`): they add no appointment, they change one the
    /// organizer already has (DESIGN-invitation-file.md, stage 6).
    #[serde(default)]
    pub replies: Vec<InvitationReply>,
}

/// One guest's answer to an invitation, read from a reply file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct InvitationReply {
    /// The invitation's identity (iCalendar `UID`): what finds the meeting.
    pub uid: String,
    /// The occurrence the answer is for (`RECURRENCE-ID`), as the slot the
    /// series' rule gave it; absent for an answer to the whole meeting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub occurrence: Option<DateTime<Utc>>,
    /// The guest's address, as the file gives it.
    pub address: String,
    /// The guest's name, when the file gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub name: Option<String>,
    /// The answer: accepted, declined or tentative, never "no answer yet".
    pub status: AttendeeStatus,
    /// The meeting's title as the reply repeats it, when it does: for the
    /// sentence that names a reply no meeting was found for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title: Option<String>,
    /// The version of the invitation it answers (`SEQUENCE`, 0 where the file
    /// gives none). An answer to a newer version counts over one to an older,
    /// in whatever order the files are opened (RFC 5546 §2.1.5).
    #[serde(default)]
    pub sequence: u32,
    /// When the guest's calendar wrote it (`DTSTAMP`): of two answers to the
    /// same version, the later counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub stamp: Option<DateTime<Utc>>,
}

/// One appointment read from a file: what the event editor is filled with.
///
/// Not a [`crate::Event`]: it belongs to no calendar yet, and has no id a
/// provider gave it. A changed occurrence of a series arrives as an event of
/// its own; its series carries the occurrence's slot among its exceptions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ImportedEvent {
    /// The file's own identity of the appointment (iCalendar `UID`), when it
    /// had one: what tells an appointment already in a calendar apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub uid: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub location: Option<String>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub recurrence: Option<EventRecurrence>,
    /// The zone of the start, as on [`crate::Event::tzid`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub tzid: Option<String>,
    /// The zone of the end, as on [`crate::Event::end_tzid`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub end_tzid: Option<String>,
    #[serde(default)]
    pub reminders: Vec<Reminder>,
    /// The invitees, never the organizer (as on [`crate::Event`]).
    #[serde(default)]
    pub attendees: Vec<String>,
    /// Who organizes it, when the file names someone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub organizer: Option<String>,
}

/// A part of a file that is not imported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SkippedPart {
    pub kind: SkippedKind,
    /// Its title, when it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub title: Option<String>,
}

/// What kind of part was left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum SkippedKind {
    /// A task (iCalendar `VTODO`): tasks are not imported yet.
    Task,
    /// A note (`VJOURNAL`).
    Journal,
    /// Busy times (`VFREEBUSY`).
    FreeBusy,
    /// An appointment the file cancels (`STATUS:CANCELLED`, or a cancellation
    /// such as `METHOD:CANCEL`): nothing to add.
    Cancelled,
    /// An answer to an invitation that is not read as one: a counter
    /// proposal (`COUNTER`), the organizer's refusal of one
    /// (`DECLINECOUNTER`), a request for the invitation again (`REFRESH`),
    /// or a reply (`REPLY`) that names no answer. It adds no appointment.
    Reply,
    /// A part that could not be read.
    Unreadable,
}

impl SkippedPart {
    fn said(&self) -> Sentence {
        let kind = match self.kind {
            SkippedKind::Task => "task",
            SkippedKind::Journal => "journal",
            SkippedKind::FreeBusy => "free_busy",
            SkippedKind::Cancelled => "cancelled",
            SkippedKind::Reply => "reply",
            SkippedKind::Unreadable => "unreadable",
        };
        let said = |word| key(format!("fileImport.skipped.{kind}.{word}"));
        match self.title.as_deref().map(str::trim) {
            None | Some("") => said("untitled"),
            Some(title) => said("titled").with("title", title),
        }
    }
}

/// What a file holds that is not imported: each part by its kind and title, never a count.
pub fn skipped_words(skipped: &[SkippedPart]) -> Option<Sentence> {
    if skipped.is_empty() {
        return None;
    }
    let parts: Vec<Slot> = skipped.iter().map(|part| part.said().into()).collect();
    Some(key("fileImport.skipped.sentence").with("parts", parts))
}

/// Why `file` was not read. What its plugin says of it is no language of yours, and goes to
/// the log.
pub fn not_read_words(file: &str, err: &Error) -> Message {
    let failure = Failure::from(err);
    let because = |word: &str| key(format!("fileImport.reason.{word}")).into();
    let reason: Message = read_refused(&failure).unwrap_or_else(|| match err {
        Error::Unsupported(_) => because("unsupported"),
        Error::InvalidInput(_) => because("unreadable"),
        Error::Internal(_) => because("notOpened"),
        _ => failure_words(&failure),
    });
    let said = key("fileImport.failed").with("file", file);
    said.with("reason", reason).into()
}

/// An event of a file as a list names it: its title, when it is, and whether it repeats.
pub fn label(event: &ImportedEvent) -> Message {
    let of = |word: &str| key(format!("fileImport.list.{word}"));
    let day = Slot::Days {
        days: vec![event.start],
    };
    let mut when = match event.all_day {
        true => of("allDay").with("date", day),
        false => of("timed")
            .with("date", day)
            .with("start", Slot::Time { time: event.start })
            .with("end", Slot::Time { time: event.end }),
    };
    if event.recurrence.is_some() {
        when = of("series").with("when", when);
    }
    match event.title.trim() {
        "" => when.into(),
        title => of("row").with("title", title).with("when", when).into(),
    }
}

/// What a sentence calls it: its title, or when it is where it has none.
pub fn named(event: &ImportedEvent) -> Slot {
    match event.title.trim() {
        "" => label(event).into(),
        title => title.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;

    fn event(title: &str) -> ImportedEvent {
        let event = serde_json::json!({
            "title": title,
            "start": "2026-11-18T13:00:00Z",
            "end": "2026-11-18T14:30:00Z",
            "all_day": false,
        });
        serde_json::from_value(event).unwrap()
    }

    #[test]
    fn an_event_is_named_with_its_time_and_that_it_repeats() {
        let mut event = event("Jour fixe");
        assert_eq!(
            say("de", &label(&event)),
            "Jour fixe, 18. November 2026, 13:00–14:30"
        );
        let untitled = ImportedEvent {
            title: " ".into(),
            ..event.clone()
        };
        assert_eq!(
            say("de", &label(&untitled)),
            "18. November 2026, 13:00–14:30"
        );
        event.recurrence = Some(EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: Vec::new(),
        });
        event.all_day = true;
        event.start = "2026-11-18T00:00:00Z".parse().unwrap();
        assert_eq!(
            say("de", &label(&event)),
            "Jour fixe, 18. November 2026, ganztägig, Serie"
        );
    }

    #[test]
    fn what_is_left_out_is_named() {
        let part = |kind, title: Option<&str>| SkippedPart {
            kind,
            title: title.map(str::to_owned),
        };
        assert_eq!(skipped_words(&[]), None);
        let skipped = [
            part(SkippedKind::Task, Some("Geschenke besorgen")),
            part(SkippedKind::FreeBusy, None),
            part(SkippedKind::Unreadable, Some(" ")),
        ];
        let said: Message = skipped_words(&skipped).unwrap().into();
        assert_eq!(
            say("de", &said),
            "Nicht übernommen: die Aufgabe „Geschenke besorgen“, Frei/Belegt-Zeiten und ein \
             unlesbarer Teil."
        );
        for language in ["de", "en"] {
            for kind in [
                SkippedKind::Journal,
                SkippedKind::Cancelled,
                SkippedKind::Reply,
            ] {
                let both = [part(kind, Some("A")), part(kind, None)];
                say(language, &skipped_words(&both).unwrap().into());
            }
        }
    }

    #[test]
    fn why_a_file_was_not_read_is_never_said_in_its_plugins_words() {
        let said = |err| say("de", &not_read_words("Termin.ics", &err));
        let frame = |reason: &str| format!("„Termin.ics“ ließ sich nicht importieren: {reason}");
        let unsupported = Error::Unsupported("no import format reads it".into());
        assert_eq!(
            said(unsupported),
            frame("Aperio kann Dateien dieser Art nicht importieren.")
        );
        let broken = said(Error::InvalidInput("not a calendar file".into()));
        assert!(broken.contains("beschädigt"), "{broken}");
        let gone = said(Error::Internal("could not open it".into()));
        assert!(gone.contains("nicht öffnen"), "{gone}");
        let large = said(Error::read_refused(
            crate::ErrorClass::InvalidInput,
            crate::ReadRefusal::ImportTooLarge,
            "Termin.ics is 26 MB",
        ));
        assert_eq!(large, frame("Die Datei ist größer als 25 MB."));
    }

    /// The wire shape the surfaces read: the optional fields are left out
    /// when absent, and an older answer without `skipped` still reads.
    #[test]
    fn reads_and_writes_the_wire_shape() {
        let import: FileImport = serde_json::from_str(
            r#"{"events":[{"title":"Probe","start":"2026-11-16T09:00:00Z","end":"2026-11-16T10:00:00Z","all_day":false}]}"#,
        )
        .unwrap();
        assert_eq!(import.events.len(), 1);
        assert!(import.skipped.is_empty());
        assert!(import.replies.is_empty());
        assert!(import.events[0].attendees.is_empty());
        let written = serde_json::to_string(&import.events[0]).unwrap();
        assert!(!written.contains("uid"), "{written}");
        let skipped = SkippedPart {
            kind: SkippedKind::FreeBusy,
            title: None,
        };
        assert_eq!(
            serde_json::to_string(&skipped).unwrap(),
            r#"{"kind":"free_busy"}"#
        );
    }
}
