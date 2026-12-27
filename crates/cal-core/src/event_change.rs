//! What of an event a change touches, as it waits for its provider
//! ([`crate::operation`]), and which saves of an event can wait at all.
//!
//! [`crate::event_diff`] tells a save's fields apart as an adapter writes them. Here
//! they count as the user sees them: when an event takes place is one thing, whether
//! its start or its zone was touched.

use chrono::{DateTime, Utc};
use serde::Serialize;

use crate::attendee::same_address;
use crate::change::{changed, is_own_name, Change, Item};
use crate::event_diff::{
    changed_fields, is_as_seen, makes_another, no_other_repeat, still_the_one_to_delete,
    takes_place_alike, EventField,
};
use crate::operation::OperationKind;
use crate::series_cut::{end_for, has_been_cut, only_ends, LastSlot};
use crate::{AttendeeResponse, AttendeeStatus, Event, EventRecurrence};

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
    /// What you answered to its invitation. No save of the event changes it: the
    /// provider is told in another way ([`answer`]).
    Answer,
}

impl EventPart {
    /// Every part a save of the event can change.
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
            Self::Answer => "answer",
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
        if self == Self::Answer {
            return same_answers(a, b);
        }
        !changed_fields(a, b)
            .into_iter()
            .any(|field| Self::of(field) == self)
    }

    /// Whether the event says nothing here.
    fn is_blank(self, event: &Event) -> bool {
        let empty = |text: &Option<String>| text.as_deref().is_none_or(|t| t.trim().is_empty());
        match self {
            Self::Title => event.title.trim().is_empty(),
            Self::Time => false,
            Self::Repeat => event.recurrence.is_none(),
            Self::Location => empty(&event.location),
            Self::Description => empty(&event.description),
            Self::Reminders => event.reminders.is_empty(),
            Self::Attendees => !has_others(event),
            Self::Color => empty(&event.color_hex),
            Self::Answer => event.attendee_responses.is_empty(),
        }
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
            Self::Repeat => {
                let is_cut = from.truncate_tail_overrides;
                let ends_earlier = has_been_cut(to, from);
                // Its own end is no cut, and a provider is not to read it as one.
                to.truncate_tail_overrides = is_cut && !ends_earlier;
                match (&mut to.recurrence, &from.recurrence) {
                    _ if ends_earlier => {}
                    // A cut says nothing of the occurrences before it: one deleted
                    // meanwhile stays deleted.
                    (Some(to), Some(from)) if is_cut => to.rrule.clone_from(&from.rrule),
                    (to, from) => to.clone_from(from),
                }
            }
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
            Self::Answer => {
                for answer in &mut to.attendee_responses {
                    if let Some(given) = answer_of(from, &answer.email) {
                        answer.status = given;
                    }
                }
            }
        }
    }
}

/// A change of an event, as it waits.
pub type EventChange = Change<Event>;

impl Item for Event {
    type Field = EventPart;

    const FIELDS: &'static [EventPart] = &EventPart::ALL;
    const TITLE: EventPart = EventPart::Title;
    /// A calendar has reminders of its own for an event that comes with none.
    const FILED: &'static [EventPart] = &[EventPart::Reminders];

    fn token(part: EventPart) -> &'static str {
        part.token()
    }

    fn field_of(token: &str) -> Option<EventPart> {
        let mut parts = EventPart::ALL.into_iter().chain([EventPart::Answer]);
        parts.find(|part| part.token() == token)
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

    /// A series that ends no later than where it is to be cut needs no cut.
    fn alike(part: EventPart, now: &Self, target: &Self) -> bool {
        part.same(now, target) || (part == EventPart::Repeat && has_been_cut(now, target))
    }

    /// An occurrence somebody deleted is nothing a cut overrides.
    fn is_theirs(part: EventPart, now: &Self, target: &Self, seen: &Self) -> bool {
        let untouched = match part == EventPart::Repeat && target.truncate_tail_overrides {
            true => !makes_another(EventField::Recurrence, now, seen),
            false => Self::untouched(part, now, seen),
        };
        !Self::alike(part, now, target) && !untouched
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

    /// That it was called off, or that dates of a series were deleted which yours only ends, is
    /// somebody else's word, though the row that comes back says it.
    fn once_landed(change: EventChange, landed: &EventChange, row: &Self) -> EventChange {
        let mut row = Event {
            cancelled: change.base.cancelled,
            ..row.clone()
        };
        if let (Some(cut), Some(now), Some(seen)) =
            (cut_of(landed), &mut row.recurrence, &change.base.recurrence)
        {
            // Those behind that end belong to nobody's series any more.
            let last = LastSlot::of(cut);
            now.exceptions
                .retain(|slot| last.is_some_and(|last| last.is_before(*slot)));
            now.exceptions.extend(&seen.exceptions);
        }
        change.starts_from(&row, |part| landed.fields.contains(&part))
    }

    fn kind(change: &EventChange) -> OperationKind {
        match change.target {
            None => OperationKind::DeleteEvent,
            // An edit behind a creation on its way is an edit, whatever the event is called.
            Some(_) if change.fields.is_empty() && is_own_name(&change.base.id) => {
                OperationKind::CreateEvent
            }
            Some(_) if change.fields == [EventPart::Answer] => OperationKind::AnswerEvent,
            Some(_) => OperationKind::EditEvent,
        }
    }

    fn is_blank(part: EventPart, event: &Self) -> bool {
        part.is_blank(event)
    }

    /// One at another time is another event, whatever it is called.
    fn may_be(row: &Self, created: &Self) -> bool {
        let says_nothing_else = |part: EventPart| {
            let kept_none = !part.is_slot() && part.is_blank(row);
            Self::FILED.contains(&part) || part.same(row, created) || kept_none
        };
        EventPart::ALL.into_iter().all(says_nothing_else)
    }

    /// As [`still_the_one_to_delete`] says, and where somebody was invited since.
    fn against_deletion(now: &Self, seen: &Self) -> Vec<EventPart> {
        if still_the_one_to_delete(now, seen) && !became_a_meeting(now, seen) {
            return Vec::new();
        }
        let mut against = changed(now, seen);
        against.retain(|part| !says_nothing_against(*part));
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
    /// moved does not fit the repeat you chose. An earlier end does, whenever it takes
    /// place.
    fn torn(a: &Self, b: &Self, merged: &Self) -> Vec<EventPart> {
        let slot: Vec<_> = EventPart::ALL.into_iter().filter(|p| p.is_slot()).collect();
        let as_in = |side: &Self| slot.iter().all(|part| Self::alike(*part, merged, side));
        match only_ends(a, b) || as_in(a) || as_in(b) {
            true => Vec::new(),
            false => slot,
        }
    }

    /// Somebody is invited by now, who may be mailed: you were not asked about that. Or
    /// what you answered for takes place at another time, or not at all. Or a series is to
    /// be cut that is not the one you saw: its occurrences from there on are deleted.
    fn is_doubtful(change: &EventChange, row: &Self, _merged: &Self) -> bool {
        if change.kind() == OperationKind::AnswerEvent {
            return is_another_to_answer(row, &change.base);
        }
        match cut_of(change).is_some_and(|cut| !has_been_cut(row, cut)) {
            true => !Self::against_deletion(row, &change.base).is_empty(),
            false => became_a_meeting(row, &change.base),
        }
    }

    /// A cut stays one of the series you saw when you made it, whatever else you change
    /// later: only the answer to the question says that it is meant for another one.
    fn joined(first: &EventChange, row: &Self, base: Self, target: Self) -> Option<EventChange> {
        // What you set back to what it was before somebody else changed it is your edit of
        // theirs, though it is as in the copy the cut was made from.
        let is_set_back = |part: &EventPart| {
            let yours = first.target.as_ref();
            *part != EventPart::Repeat && yours.is_some_and(|yours| part.same(&first.base, yours))
        };
        let back: Vec<_> = first.fields.iter().copied().filter(is_set_back).collect();
        let mut joined = Change::edit(Self::with(&base, row, &back), target)?;
        let both = cut_of(first).zip(cut_of(&joined));
        // The deleted occurrences are the row's in an edit made of what is shown.
        let is_same = |(a, b): &(&Event, &Event)| !makes_another(EventField::Recurrence, a, b);
        let Some((before, now)) = both.filter(is_same) else {
            return Some(joined);
        };
        // What you change now is compared with what you cut, too: somebody else's value of
        // it, which you only replaced, does not vanish from the question.
        let mut asked = EventPart::ALL.to_vec();
        asked.retain(|part| !says_nothing_against(*part));
        let base = Self::with(&joined.base, &first.base, &asked);
        let mut rest = EventPart::ALL.to_vec();
        rest.retain(|part| !first.fields.contains(part) && !joined.fields.contains(part));
        let target = Self::with(now, before, &rest);
        joined.base = base;
        joined.target = Some(target);
        Some(joined)
    }

    /// A series somebody moved keeps its new time, and is cut on the day you chose.
    fn fitted(change: EventChange) -> EventChange {
        // Where theirs does not fit your repeat, the time is yours as well.
        let is_moved = |cut: &&Event| {
            !change.fields.contains(&EventPart::Time) && !EventPart::Time.same(cut, &change.base)
        };
        let Some(cut) = cut_of(&change).filter(is_moved) else {
            return change;
        };
        let end = end_for(cut, &change.base);
        let mut target = Self::with(cut, &change.base, &[EventPart::Time]);
        if let Some((repeat, end)) = target.recurrence.as_mut().zip(end) {
            repeat.rrule = end;
        }
        Change {
            target: Some(target),
            ..change
        }
    }

    /// Of the answers it holds yours alone, which is how it is known.
    fn as_base(change: &EventChange, mut row: Self) -> Self {
        if let Some(target) = target_of_an_answer(change) {
            let is_yours = |one: &AttendeeResponse| answer_of(target, &one.email).is_some();
            row.attendee_responses.retain(is_yours);
        }
        row
    }

    fn changed_since(change: &EventChange, now: &Self) -> Vec<EventPart> {
        let mut parts = changed(now, &change.base);
        let answers = target_of_an_answer(change).is_some();
        if answers && !EventPart::Answer.same(now, &change.base) {
            parts.push(EventPart::Answer);
        }
        parts
    }
}

/// Whether somebody else's value of `part` makes no other event of one you delete.
fn says_nothing_against(part: EventPart) -> bool {
    matches!(part, EventPart::Reminders | EventPart::Color)
}

/// Your answer `status` to the invitation `shown`, which went to `me`. `None` where `me`
/// is not among those who are invited.
pub fn answer(shown: &Event, me: &str, status: AttendeeStatus) -> Option<EventChange> {
    let mut answers = shown.attendee_responses.iter();
    let yours = answers.find(|one| same_address(&one.email, me))?;
    let target = Event {
        attendee_responses: vec![AttendeeResponse {
            status,
            ..yours.clone()
        }],
        ..shown.clone()
    };
    let change = EventChange {
        base: shown.clone(),
        target: Some(target),
        fields: vec![EventPart::Answer],
    };
    Some(change.made_from(shown.clone()))
}

/// Whether the invitation `now` is not what you answer any more, as you saw it: it takes
/// place at another time, or was called off. An occurrence is seen with the repeat and the
/// zones of its series, so of that only when it takes place counts.
pub fn is_another_to_answer(now: &Event, seen: &Event) -> bool {
    let is_occurrence = seen.id.contains(crate::OVERRIDE_ID_MARKER);
    let alike = match is_occurrence {
        true => at_the_same_time(now, seen),
        false => takes_place_alike(now, seen),
    };
    (now.cancelled && !seen.cancelled) || !alike
}

/// Whether both take place at the same time; one of whole days on the same days, whichever
/// instants these are written as.
fn at_the_same_time(one: &Event, other: &Event) -> bool {
    let half_a_day = chrono::Duration::hours(12);
    let same = |a: DateTime<Utc>, b: DateTime<Utc>| match one.all_day {
        true => (a - b).abs() < half_a_day,
        false => a == b,
    };
    one.all_day == other.all_day && same(one.start, other.start) && same(one.end, other.end)
}

/// The answer `change` to an occurrence whose provider has `row`, where that holds what
/// you answered to its `series`: an answer to the series is one to each of its
/// occurrences, so nobody else gave it. `None` where there is nothing of that.
pub fn after_its_series(change: &EventChange, row: &Event, series: &Event) -> Option<EventChange> {
    let yours = target_of_an_answer(change)?.attendee_responses.first()?;
    let now = answer_of(row, &yours.email)?;
    if answer_of(series, &yours.email) != Some(now) {
        return None;
    }
    let mut after = change.clone();
    let mut answers = after.base.attendee_responses.iter_mut();
    let before = answers.find(|one| same_address(&one.email, &yours.email))?;
    before.status = now;
    Some(after)
}

/// Whether `change` answers an invitation that `row` holds none to you of any more.
pub fn answers_nothing(change: &EventChange, row: &Event) -> bool {
    let yours = target_of_an_answer(change).and_then(|to| to.attendee_responses.first());
    yours.is_some_and(|yours| answer_of(row, &yours.email).is_none())
}

/// What `change` answers to an invitation; `None` where it does something else.
pub fn given_answer(change: &EventChange) -> Option<AttendeeStatus> {
    let mut answers = target_of_an_answer(change)?.attendee_responses.iter();
    answers.next().map(|yours| yours.status)
}

/// The answer that makes `answered` of the event `row`.
pub fn answer_between(row: &Event, answered: &Event) -> Option<AttendeeStatus> {
    let mut answers = answered.attendee_responses.iter();
    let yours = answers.find(|one| answer_of(row, &one.email) != Some(one.status))?;
    Some(yours.status)
}

/// The series as `change` cuts it ([`Event::truncate_tail_overrides`]); `None` where it does
/// something else. A change made over a series whose cut waits holds that word as well, and
/// cuts nothing itself.
pub fn cut_of(change: &EventChange) -> Option<&Event> {
    let target = change.target.as_ref();
    target.filter(|target| cuts((target, &change.fields)))
}

/// Whether an `edit` of these `parts` cuts the series.
pub fn cuts((edit, parts): (&Event, &[EventPart])) -> bool {
    edit.truncate_tail_overrides && parts.contains(&EventPart::Repeat)
}

/// Whether an edit gives an event another time or repeat, and does not only cut it.
fn moves((edit, parts): (&Event, &[EventPart])) -> bool {
    let is_moved = |part: &EventPart| match part {
        EventPart::Repeat => !edit.truncate_tail_overrides,
        _ => part.is_slot(),
    };
    parts.iter().any(is_moved)
}

/// Whether an `edit` of these parts can wait as one with the change `waiting`, or behind
/// it. A cut and another time or repeat of the series cannot: what goes with the cut is
/// said by when the series takes place, so one of them has to arrive first.
pub fn waits_with(waiting: &EventChange, edit: (&Event, &[EventPart])) -> bool {
    let Some(target) = &waiting.target else {
        return true;
    };
    let waiting = (target, &waiting.fields[..]);
    !(cuts(waiting) && moves(edit) || moves(waiting) && cuts(edit))
}

fn target_of_an_answer(change: &EventChange) -> Option<&Event> {
    let target = change.target.as_ref();
    target.filter(|_| change.kind() == OperationKind::AnswerEvent)
}

/// What `email` answered to the event.
fn answer_of(event: &Event, email: &str) -> Option<AttendeeStatus> {
    let mut answers = event.attendee_responses.iter();
    let found = answers.find(|one| same_address(&one.email, email));
    found.map(|one| one.status)
}

/// Whether two copies of an event hold the same answers, of those that both can have: a
/// change of yours holds no other.
fn same_answers(a: &Event, b: &Event) -> bool {
    let is_shorter = a.attendee_responses.len() <= b.attendee_responses.len();
    let (few, many) = if is_shorter { (a, b) } else { (b, a) };
    let same = |one: &AttendeeResponse| answer_of(many, &one.email) == Some(one.status);
    few.attendee_responses.is_empty() == many.attendee_responses.is_empty()
        && few.attendee_responses.iter().all(same)
}

/// Whether a save of an event can wait for its provider: a whole event, a whole series
/// or a single occurrence of one. `row` is the provider's copy, for an occurrence it has
/// no row of the one its series gives, `edit` what is saved with the parts that changes
/// (`None`: it is deleted), and `apart` says whether the series has occurrences of their
/// own, or is to have once they arrived. Where mail would go out with it you are asked
/// first ([`crate::operation::MailConsent`]).
///
/// - A meeting invited by file does not: Aperio offers the file once it is saved.
/// - Nor does what counts for one write only: a loss of changed occurrences you agreed
///   to.
/// - Nor does another time or repeat of a series with changed or deleted occurrences,
///   nor how far those go along: what becomes of them only its provider knows, so
///   Aperio could not show it. A cut can: those behind it go, and all others stay.
/// - Nor a cut that gives the series another time as well ([`waits_with`]).
/// - Nor an occurrence that is to repeat, which none can.
pub fn can_wait(row: &Event, edit: Option<(&Event, &[EventPart])>, apart: bool) -> bool {
    let Ok(occurrence) = crate::split_override_id(&row.id) else {
        return false;
    };
    if row.invites_by_file {
        return false;
    }
    let Some((edit, parts)) = edit else {
        return true;
    };
    let once = edit.accepts_exception_loss
        || (edit.occurrence_shift_minutes.is_some() && keeps_occurrences(row, apart));
    let repeats = occurrence.is_some() && edit.recurrence.is_some();
    let by_file = edit.invites_by_file;
    let does_both = cuts((edit, parts)) && moves((edit, parts));
    let moves_kept = moves_kept_occurrences(row, (edit, parts), apart);
    !once && !repeats && !by_file && !does_both && !moves_kept
}

/// Whether an `edit` of these `parts` moves the series `row` away from under its
/// changed or deleted occurrences. One that only ends it earlier
/// ([`only_ends`]) moves none. `apart` as for [`can_wait`].
pub fn moves_kept_occurrences(
    row: &Event,
    (edit, parts): (&Event, &[EventPart]),
    apart: bool,
) -> bool {
    let moves = |part: &EventPart| match part {
        EventPart::Repeat => !only_ends(edit, row),
        _ => part.is_slot(),
    };
    keeps_occurrences(row, apart) && parts.iter().any(moves)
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
