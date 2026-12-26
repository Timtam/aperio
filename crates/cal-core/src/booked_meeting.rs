//! A meeting Aperio booked at a videoconference service, as its deletion waits
//! ([`crate::operation`]). The event it was for may be gone by then, and with it all that
//! named the meeting: so it says itself what it was called and when it was.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::change::{Change, Item};
use crate::operation::OperationKind;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct BookedMeeting {
    /// Its id at the service.
    pub id: String,
    /// What its event was called; empty where that is not known.
    pub title: String,
    /// When its event began, where that is known.
    pub start: Option<DateTime<Utc>>,
}

/// What of a meeting changes as one thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum MeetingField {
    Title,
    Start,
}

impl Item for BookedMeeting {
    type Field = MeetingField;

    const FIELDS: &'static [MeetingField] = &[MeetingField::Title, MeetingField::Start];
    const TITLE: MeetingField = MeetingField::Title;

    fn token(field: MeetingField) -> &'static str {
        match field {
            MeetingField::Title => "title",
            MeetingField::Start => "start",
        }
    }

    fn same(field: MeetingField, a: &Self, b: &Self) -> bool {
        match field {
            MeetingField::Title => a.title == b.title,
            MeetingField::Start => a.start == b.start,
        }
    }

    fn with(row: &Self, from: &Self, fields: &[MeetingField]) -> Self {
        let mut with = row.clone();
        for field in fields {
            match field {
                MeetingField::Title => with.title.clone_from(&from.title),
                MeetingField::Start => with.start = from.start,
            }
        }
        with
    }

    fn id(&self) -> &str {
        &self.id
    }

    /// The service names none.
    fn version(&self) -> Option<&str> {
        None
    }

    fn title(&self) -> &str {
        &self.title
    }

    /// Only its deletion waits.
    fn kind(_change: &Change<Self>) -> OperationKind {
        OperationKind::DeleteMeeting
    }

    /// It goes with its event, and what somebody else made of it at the service goes too.
    fn against_deletion(_now: &Self, _seen: &Self) -> Vec<MeetingField> {
        Vec::new()
    }
}
