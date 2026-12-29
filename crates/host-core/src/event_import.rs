//! Events from a file into a calendar (DESIGN-core-frontends.md §3.33): what the calendar has
//! of them already, the question before, the writes, and what is said after. What each becomes
//! there is decided by [`cal_core::import_into`].

use cal_core::failure_words::Failure;
use cal_core::file_import::{named, ImportedEvent};
use cal_core::import_into::{
    arrived_words, ask_import, look_into, none_chosen_words, organizer_of, time_of, uid_of,
    Arrived, FileIntoCalendar, FromFile, Holds, IntoWhich,
};
use cal_core::message::key;
use cal_core::operation::Asked;
use cal_core::outcome::{Outcome, Stands};
use cal_core::question::{Ahead, Halt, Said, Step};
use cal_core::{DateRange, Error, ErrorClass, Event, Landed, WriteRefusal};
use serde::{Deserialize, Serialize};

use crate::cache::Lookup;
use crate::event_actions::refused;
use crate::event_anew::{target_of, told, EventMoves};
use crate::event_save::{create_event, EventCreate};
use crate::registry::calendar_not_routable;
use crate::wire::CalendarRow;

/// The events of a file that were chosen for a calendar.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventsToImport {
    pub calendar_id: String,
    pub events: Vec<FromFile>,
    /// The language calendars are named in.
    pub language: String,
}

/// What became of them.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventsImported {
    /// `whole`: nothing is left to do with them.
    #[serde(flatten)]
    pub outcome: Outcome,
    /// What became of each.
    pub came: Vec<CameIn>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum CameIn {
    Whole,
    /// It may stand there, but not as it should: once more might make it twice (277).
    InPart,
    Not,
}

impl EventMoves<'_> {
    /// What `events` of a file become in a calendar. Its provider is asked where nobody knows
    /// yet what it has at that time, and whose the meetings among them are.
    pub async fn look_into(
        &self,
        calendar_id: &str,
        events: &[ImportedEvent],
        language: &str,
    ) -> cal_core::Result<FileIntoCalendar> {
        let calendar = self.import_calendar(calendar_id, language).await?;
        let asks_whose = events.iter().any(|event| organizer_of(event).is_some());
        let whose = async {
            match asks_whose {
                true => self.reads.own_address(calendar_id, Lookup::Asks).await,
                false => None,
            }
        };
        let (own, there) = tokio::join!(whose, self.there_already(&calendar, events));
        let into = IntoWhich {
            target: &target_of(&calendar),
            invitations: calendar.inner.invitation_import,
            own: own.as_deref(),
        };
        let holds = match &there {
            None => Holds::Unknowable,
            Some((rows, Some(err))) => {
                tracing::warn!(%err, "nobody knows all that a calendar has of a file already");
                Holds::AtLeast(rows)
            }
            Some((rows, None)) => Holds::These(rows),
        };
        Ok(look_into(events, &into, holds))
    }

    /// What the calendar has at the time of `events`, and why that may not be all; `None`
    /// where that tells nothing.
    async fn there_already(
        &self,
        calendar: &CalendarRow,
        events: &[ImportedEvent],
    ) -> Option<(Vec<Event>, Option<Error>)> {
        if !events.iter().any(|event| uid_of(event).is_some()) {
            return Some((Vec::new(), None));
        }
        if !calendar.inner.keeps_uid {
            return None;
        }
        let (start, end) = time_of(events)?;
        let range = DateRange { start, end };
        let id = calendar.inner.id.as_str();
        Some(self.reads.events_once_read(id, range).await)
    }

    /// Whether the calendar may take an event of a file as one of yours, and so writes it as
    /// any other. A meeting it took for somebody else's is yours where nobody could say
    /// before who you are there: the adapter looks again.
    pub(crate) fn may_be_yours(&self, file: &FromFile, calendar_id: &str) -> bool {
        !file.is_theirs() || !self.reads.knows_own_address(calendar_id)
    }

    async fn import_calendar(&self, id: &str, language: &str) -> cal_core::Result<CalendarRow> {
        let calendars = self.reads.calendars(self.writes.plugins, language).await?;
        let mut calendars = calendars.into_iter();
        let found = calendars.find(|row| row.inner.id == id);
        found.ok_or_else(|| calendar_not_routable(id))
    }

    /// Create `import` in its calendar, one after the other, once you agreed to what may
    /// surprise you there. Nobody is told of any.
    pub async fn import(&self, import: &EventsToImport, said: &Said) -> Step<EventsImported> {
        Box::pin(self.asked_and_imported(import, said)).await.into()
    }

    async fn asked_and_imported(
        &self,
        import: &EventsToImport,
        said: &Said,
    ) -> Result<EventsImported, Halt> {
        let calendar = self.import_calendar(&import.calendar_id, &import.language);
        let calendar = calendar.await.map_err(refused)?;
        let target = target_of(&calendar);
        let first = import.events.first();
        if let Some(file) = first.filter(|_| calendar.inner.read_only) {
            let refused = key("views.readOnlyCalendar.saveRefused");
            let refused = refused.with("title", named(&file.event));
            return Err(told(refused.with("calendar", target.name.as_str())));
        }
        let events: Vec<_> = import
            .events
            .iter()
            .map(|file| (file, file.as_new(&target)))
            .collect();
        let taken: Vec<&FromFile> = events
            .iter()
            .filter(|(_, event)| event.is_ok())
            .map(|(file, _)| *file)
            .collect();
        if taken.is_empty() {
            let chosen = import.events.iter().map(|file| &file.event);
            return Err(Halt::Refused(none_chosen_words(chosen, &target)));
        }
        let has_apart = |file: &FromFile| {
            let repeats = file.event.recurrence.as_ref();
            repeats.is_some_and(|it| !it.exceptions.is_empty())
        };
        let id = import.calendar_id.as_str();
        let mut yours = taken.iter().filter(|file| self.may_be_yours(file, id));
        let then = Ahead {
            in_steps: target.in_steps && yours.any(|file| has_apart(file)),
        };
        let question = ask_import(&taken, &target, then);
        let is_asked = question.is_some();
        if let Some(question) = question.filter(|it| !it.is_agreed(&said.answers)) {
            return Err(Halt::Ask(question));
        }
        if !said.go && (is_asked || then.in_steps) {
            return Err(Halt::Ready(then));
        }

        let mut came = Vec::with_capacity(events.len());
        // Why the rest is not even tried: its provider does not answer, or has too much to do.
        let mut stopped: Option<Failure> = None;
        for (file, event) in events {
            let arrived = match (event, &stopped) {
                (Err(refusal), _) => Arrived::Refused(refusal),
                (_, Some(failure)) => Arrived::Not(failure.clone()),
                (Ok(event), None) => {
                    let create = EventCreate {
                        calendar_id: import.calendar_id.clone(),
                        use_calendar_defaults: event.reminders.is_empty(),
                        event,
                        // Only its provider knows whether it has that UID.
                        may_wait: false,
                        asked: Asked::default(),
                    };
                    match create_event(&self.writes, create).await {
                        Ok(_) => Arrived::Whole,
                        Err(err) if err.landed() != Landed::Never => {
                            Arrived::InPart(Failure::from(&err))
                        }
                        Err(err) => {
                            let failure = Failure::from(&err);
                            stopped = takes_no_more(&err).then(|| failure.clone());
                            Arrived::Not(failure)
                        }
                    }
                }
            };
            came.push((named(&file.event), arrived));
        }
        let rows: Vec<_> = came.iter().map(|(_, it)| CameIn::from(it)).collect();
        Ok(EventsImported {
            outcome: Outcome {
                said: arrived_words(&target.name, &came),
                stands: stands(&rows),
            },
            came: rows,
        })
    }
}

fn stands(came: &[CameIn]) -> Stands {
    let all = |is: CameIn| came.iter().all(|it| *it == is);
    match (all(CameIn::Whole), all(CameIn::Not)) {
        (true, _) => Stands::Whole,
        (_, true) => Stands::Nothing,
        _ => Stands::Partly,
    }
}

/// Whether the next one would meet the same.
fn takes_no_more(err: &Error) -> bool {
    let is_busy = |facts: &cal_core::WriteError| facts.refusal == Some(WriteRefusal::ProviderBusy);
    err.class() == ErrorClass::Unreached || err.facts().is_some_and(is_busy)
}

impl From<&Arrived> for CameIn {
    fn from(arrived: &Arrived) -> Self {
        match arrived {
            Arrived::Whole => Self::Whole,
            Arrived::InPart(_) => Self::InPart,
            Arrived::Not(_) | Arrived::Refused(_) => Self::Not,
        }
    }
}
