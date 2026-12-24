//! What of an event a change touches, as it waits for its provider
//! ([`crate::operation`]), and which saves of an event can wait at all.
//!
//! [`crate::event_diff`] tells a save's fields apart as an adapter writes them. Here
//! they count as the user sees them: when an event takes place is one thing, whether
//! its start or its zone was touched.

use serde::Serialize;

use crate::change::{changed, Change, Item};
use crate::event_diff::{
    changed_fields, is_as_seen, no_other_repeat, still_the_one_to_delete, takes_place_alike,
    EventField,
};
use crate::operation::OperationKind;
use crate::{Event, EventRecurrence};

/// What of an event changes as one thing. It is written as its
/// [`token`](Self::token).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum EventPart {
    Title,
    /// Its start and its end with their zones, and whether it lasts whole days.
    Time,
    Repeat,
    Location,
    Description,
    Reminders,
    /// Who else is in it, and what the provider says of them.
    Attendees,
    Color,
}

impl EventPart {
    /// Every part.
    pub const ALL: [Self; 8] = [
        Self::Title,
        Self::Time,
        Self::Repeat,
        Self::Location,
        Self::Description,
        Self::Reminders,
        Self::Attendees,
        Self::Color,
    ];

    /// The word a stored change names it by.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Time => "time",
            Self::Repeat => "repeat",
            Self::Location => "location",
            Self::Description => "description",
            Self::Reminders => "reminders",
            Self::Attendees => "attendees",
            Self::Color => "color",
        }
    }

    /// Whether it says when the event takes place: for a series, where its occurrences
    /// are.
    pub const fn is_slot(self) -> bool {
        matches!(self, Self::Time | Self::Repeat)
    }

    /// The part a field belongs to.
    const fn of(field: EventField) -> Self {
        match field {
            EventField::Title => Self::Title,
            EventField::Description => Self::Description,
            EventField::Location => Self::Location,
            EventField::Start
            | EventField::End
            | EventField::AllDay
            | EventField::Zone
            | EventField::EndZone => Self::Time,
            EventField::Recurrence => Self::Repeat,
            EventField::Reminders => Self::Reminders,
            EventField::Attendees => Self::Attendees,
            EventField::ColorHex => Self::Color,
        }
    }

    /// Whether two copies of an event say the same here.
    pub fn same(self, a: &Event, b: &Event) -> bool {
        !changed_fields(a, b)
            .into_iter()
            .any(|field| Self::of(field) == self)
    }

    /// Take what `from` says here over into `to`.
    fn take(self, from: &Event, to: &mut Event) {
        match self {
            Self::Title => to.title.clone_from(&from.title),
            Self::Time => {
                to.start = from.start;
                to.end = from.end;
                to.all_day = from.all_day;
                to.tzid.clone_from(&from.tzid);
                to.end_tzid.clone_from(&from.end_tzid);
            }
            Self::Repeat => to.recurrence.clone_from(&from.recurrence),
            Self::Location => to.location.clone_from(&from.location),
            Self::Description => to.description.clone_from(&from.description),
            Self::Reminders => to.reminders.clone_from(&from.reminders),
            Self::Attendees => {
                to.attendees.clone_from(&from.attendees);
                to.attendee_responses.clone_from(&from.attendee_responses);
                to.organizer.clone_from(&from.organizer);
                to.organized_elsewhere = from.organized_elsewhere;
                to.invites_by_file = from.invites_by_file;
            }
            Self::Color => to.color_hex.clone_from(&from.color_hex),
        }
    }
}

/// A change of an event, as it waits.
pub type EventChange = Change<Event>;

impl Item for Event {
    type Field = EventPart;

    const FIELDS: &'static [EventPart] = &EventPart::ALL;

    fn token(part: EventPart) -> &'static str {
        part.token()
    }

    fn same(part: EventPart, a: &Self, b: &Self) -> bool {
        part.same(a, b)
    }

    /// An occurrence that is among the exceptions of `seen` and not of `now` is no
    /// change: a host may have read it from a row of its own.
    fn untouched(part: EventPart, now: &Self, seen: &Self) -> bool {
        match part {
            EventPart::Repeat => no_other_repeat(now, seen),
            _ => part.same(now, seen),
        }
    }

    fn with(row: &Self, from: &Self, parts: &[EventPart]) -> Self {
        let mut out = row.clone();
        for part in parts {
            part.take(from, &mut out);
        }
        out
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn version(&self) -> Option<&str> {
        self.etag.as_deref()
    }

    fn title(&self) -> &str {
        &self.title
    }

    fn kind(change: &EventChange) -> OperationKind {
        match change.target {
            None => OperationKind::DeleteEvent,
            Some(_) => OperationKind::EditEvent,
        }
    }

    /// As [`still_the_one_to_delete`] says, and where somebody was invited since.
    fn against_deletion(now: &Self, seen: &Self) -> Vec<EventPart> {
        if still_the_one_to_delete(now, seen) && !became_a_meeting(now, seen) {
            return Vec::new();
        }
        let mut against = changed(now, seen);
        against.retain(|part| !matches!(part, EventPart::Reminders | EventPart::Color));
        if against.is_empty() {
            // Called off when you deleted it, it takes place after all.
            against.push(match became_a_meeting(now, seen) {
                true => EventPart::Attendees,
                false => EventPart::Time,
            });
        }
        against
    }

    /// When it takes place and how it repeats is one thing: a start somebody else
    /// moved does not fit the repeat you chose.
    fn torn(a: &Self, b: &Self, merged: &Self) -> Vec<EventPart> {
        let slot: Vec<_> = EventPart::ALL.into_iter().filter(|p| p.is_slot()).collect();
        let as_in = |side: &Self| slot.iter().all(|part| part.same(side, merged));
        match as_in(a) || as_in(b) {
            true => Vec::new(),
            false => slot,
        }
    }

    /// Somebody is invited by now, who may be mailed: you were not asked about that.
    fn is_doubtful(change: &EventChange, row: &Self, _merged: &Self) -> bool {
        became_a_meeting(row, &change.base)
    }
}

/// Whether a save of an event can wait for its provider: a whole event, a whole series
/// or a single occurrence of one, that has nobody else in it. `row` is the provider's
/// copy, for an occurrence it has no row of the one its series gives, `edit` what is
/// saved with the parts that changes (`None`: it is deleted), and `apart` says whether
/// the series has occurrences of their own, or is to have once they arrived.
///
/// - A meeting does not: its guests may be mailed, by Aperio's wish or by the server
///   on its own, and you are to agree to a mail that goes out later.
/// - Nor does what counts for one write only: the cut of a series, or a loss of changed
///   occurrences you agreed to.
/// - Nor does another time or repeat of a series with changed or deleted occurrences,
///   nor how far those go along: what becomes of them only its provider knows, so
///   Aperio could not show it.
/// - Nor an occurrence that is to repeat, which none can.
pub fn can_wait(row: &Event, edit: Option<(&Event, &[EventPart])>, apart: bool) -> bool {
    let Ok(occurrence) = crate::split_override_id(&row.id) else {
        return false;
    };
    if has_others(row) {
        return false;
    }
    let Some((edit, parts)) = edit else {
        return true;
    };
    let once = edit.send_invitations
        || edit.truncate_tail_overrides
        || edit.accepts_exception_loss
        || (edit.occurrence_shift_minutes.is_some() && keeps_occurrences(row, apart));
    let repeats = occurrence.is_some() && edit.recurrence.is_some();
    !once && !repeats && !has_others(edit) && !moves_kept_occurrences(row, parts, apart)
}

/// Whether a change of these `parts` moves the series `row` away from under its
/// changed or deleted occurrences. `apart` as for [`can_wait`].
pub fn moves_kept_occurrences(row: &Event, parts: &[EventPart], apart: bool) -> bool {
    keeps_occurrences(row, apart) && parts.iter().any(|part| part.is_slot())
}

/// Whether the series `row` has changed or deleted occurrences. `apart` as for
/// [`can_wait`].
pub fn keeps_occurrences(row: &Event, apart: bool) -> bool {
    let deleted = |repeat: &EventRecurrence| !repeat.exceptions.is_empty();
    apart || row.recurrence.as_ref().is_some_and(deleted)
}

/// `edit`, made from the event as `seen`, for the copy its provider has `now`: of
/// what `edit` left alone, that one's counts. For a save made while other changes of
/// the event waited, once those are over: what was shown had them laid over, and they
/// may not have arrived.
///
/// `None` where only you can say how it is meant:
///
/// - What `edit` changes was changed there as well.
/// - It would take place at another time than the one you saved it with, which its
///   guests may be told.
/// - It cuts a series that is not as you saw it: the new part was made from what you
///   saw ([`crate::event_diff::laid_over`]).
pub fn past_the_others(edit: Event, seen: &Event, now: &Event) -> Option<Event> {
    let own = changed(&edit, seen);
    let theirs = |part: &EventPart| !part.same(now, &edit) && !Event::untouched(*part, now, seen);
    let cuts_theirs = edit.truncate_tail_overrides && !is_as_seen(now, seen);
    if own.iter().any(theirs) || cuts_theirs {
        return None;
    }
    let left: Vec<_> = EventPart::ALL
        .into_iter()
        .filter(|part| !own.contains(part))
        .collect();
    let merged = Event::with(&edit, now, &left);
    let switched = edit.invites_by_file != seen.invites_by_file;
    takes_place_alike(&merged, &edit).then(|| Event {
        id: now.id.clone(),
        etag: now.etag.clone(),
        invites_by_file: if switched {
            edit.invites_by_file
        } else {
            merged.invites_by_file
        },
        ..merged
    })
}

/// Whether somebody else is in the event `now`, and nobody was when you `seen` it.
fn became_a_meeting(now: &Event, seen: &Event) -> bool {
    has_others(now) && !has_others(seen)
}

/// Whether somebody else is invited to the event, or invites you.
fn has_others(event: &Event) -> bool {
    event.organized_elsewhere
        || event.invites_by_file
        || !event.attendees.is_empty()
        || !event.attendee_responses.is_empty()
}

#[cfg(test)]
#[path = "event_change_tests.rs"]
mod tests;
