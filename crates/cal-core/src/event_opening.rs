//! What an editor opens for a row of a calendar: the event, an occurrence, or the series it is
//! of. A view, a search and a reminder all ask this.

use chrono::{DateTime, Utc};

use crate::attendee_notice::{invitation_locked, NoticeCalendar, NoticeEvent};
use crate::event_form::EventFormOn;
use crate::event_zone_form::EditScope;
use crate::expansion::{occurrence_named, Series};
use crate::message::{key, Sentence};
use crate::question::{Ahead, Choices, Question};
use crate::{series_master_id, split_override_id, Calendar, Event, Zone};

impl Choices for EditScope {
    const QUESTION: &'static str = "scope";
    const ALL: &'static [Self] = &[Self::Occurrence, Self::ThisAndFuture, Self::Series];

    fn id(self) -> &'static str {
        match self {
            Self::Occurrence => "occurrence",
            Self::ThisAndFuture => "this_and_future",
            Self::Series => "series",
        }
    }
}

/// How much of the series is meant, before anything of it is shown.
pub fn ask_scope(title: &str) -> Question {
    let text = |name: &str| key(format!("dialogs.editScope.{name}"));
    let question = EditScope::ask(text("title"), text("message").with("title", title))
        .or(EditScope::Occurrence.choice(text("occurrence")))
        .or(EditScope::ThisAndFuture.choice(text("thisAndFuture")))
        .or(EditScope::Series.choice(text("series")));
    Question {
        then: Some(Ahead::default()),
        ..question
    }
}

/// `series` at the time of its occurrence `slot`, everything else as it has it.
fn shown_at(series: &Event, slot: DateTime<Utc>) -> Event {
    Event {
        start: slot,
        end: slot + (series.end - series.start).max(chrono::Duration::zero()),
        ..series.clone()
    }
}

/// A row as it is stored: an event, a series, or an occurrence that was changed on its own.
#[derive(Clone, Copy, Debug)]
pub struct RowToOpen<'a> {
    pub event: &'a Event,
    /// The occurrence that is meant, where the row is the series of it.
    pub at: Option<DateTime<Utc>>,
    /// The calendar it is in.
    pub calendar: Option<&'a Calendar>,
    pub device: Zone,
}

/// What there is to know before a row opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowOpens {
    /// The row itself: nothing else is meant by it.
    AsItIs,
    /// It is only read, so nothing is chosen: a changed occurrence by itself, the others as
    /// what their series says of them.
    Read { slot: DateTime<Utc> },
    /// How much of its series is meant is yours to say.
    Scoped { slot: DateTime<Utc> },
    /// The series does not take place there any more. An editor on such a date would bring it
    /// back when it is saved.
    Gone,
}

impl RowToOpen<'_> {
    pub fn opens(&self) -> RowOpens {
        let Some(slot) = self.slot() else {
            let is_meant = self.at.is_some() && Series::of(self.event).is_some();
            return match is_meant {
                true => RowOpens::Gone,
                false => RowOpens::AsItIs,
            };
        };
        let calendar = self.calendar.map(NoticeCalendar::from);
        let is_read = self.calendar.is_some_and(|calendar| calendar.read_only)
            || invitation_locked(calendar.as_ref(), &NoticeEvent::from(self.event));
        match is_read {
            true => RowOpens::Read { slot },
            false => RowOpens::Scoped { slot },
        }
    }

    /// An occurrence with a row of its own.
    pub fn is_changed(&self) -> bool {
        self.changed_slot().is_some()
    }

    /// What is meant by one that is only read.
    pub fn read_scope(&self) -> EditScope {
        match self.is_changed() {
            true => EditScope::Occurrence,
            false => EditScope::Series,
        }
    }

    /// The place a changed occurrence stands in for its series names.
    fn changed_slot(&self) -> Option<DateTime<Utc>> {
        let of = split_override_id(&self.event.id).ok().flatten();
        of.map(|(_, slot)| slot)
    }

    fn slot(&self) -> Option<DateTime<Utc>> {
        self.changed_slot().or_else(|| {
            let series = Series::of(self.event)?;
            occurrence_named(&series, self.device, self.at?)
        })
    }

    /// The id of the series, where that has to be read as well for `scope`.
    pub fn series_to_read(&self, scope: EditScope) -> Option<&str> {
        let is_needed = self.is_changed() && scope != EditScope::Occurrence;
        is_needed.then(|| series_master_id(&self.event.id))
    }

    /// What the editor is opened on for `scope` at `slot`, with the `series` of a changed
    /// occurrence where that was to be read.
    pub fn opened(
        &self,
        scope: EditScope,
        slot: DateTime<Utc>,
        series: Option<&Event>,
        is_scope_asked: bool,
    ) -> EventFormOn {
        let stored = |shown, slot, series| EventFormOn::Stored {
            shown,
            slot,
            series,
            is_scope_asked,
            knows_private: true,
        };
        if scope == EditScope::Occurrence && self.is_changed() {
            return stored(self.event.clone(), Some(slot), None);
        }
        let series = series.unwrap_or(self.event);
        // Its own first times, its rule and what is deleted of it. The fields of an occurrence
        // do not describe a series: saved as that, they moved its start there, and what came
        // before was gone.
        if scope == EditScope::Series && !self.is_only_read() {
            return stored(series.clone(), None, None);
        }
        let shown = shown_at(series, self.named_in(series, slot));
        stored(shown, Some(slot), Some(series.clone()))
    }

    fn is_only_read(&self) -> bool {
        matches!(self.opens(), RowOpens::Read { .. })
    }

    /// Another writer may name a day of a series of days hours off the midnight here (95): it
    /// opens where the series has that day. One that is that far off nothing stays.
    fn named_in(&self, series: &Event, slot: DateTime<Utc>) -> DateTime<Utc> {
        let rule = Series::of(series).filter(|series| series.all_day);
        let named = rule.and_then(|series| {
            let whole = Series {
                exceptions: &[],
                ..series
            };
            occurrence_named(&whole, self.device, slot)
        });
        named.unwrap_or(slot)
    }
}

#[cfg(test)]
#[path = "event_opening_tests.rs"]
mod tests;
