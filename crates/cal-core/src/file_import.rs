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

use crate::{AttendeeStatus, EventRecurrence, Reminder};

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

#[cfg(test)]
mod tests {
    use super::*;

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
