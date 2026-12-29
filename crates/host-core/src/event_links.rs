//! What Aperio itself ties to an event under its calendar and id: the group it
//! belongs to ([`crate::event_groups`]) and its private reminders
//! ([`crate::event_reminders`]).
//!
//! No provider knows of either. So every change is told to the user's other
//! devices. What only this device knows of an event, its colour and its meeting,
//! moves along untold. This is the one place that writes and tells: what the user
//! says about a group or a reminder, and what follows from an event that was
//! moved, saved or deleted. Ids are the SERIES MASTER's; handing on the id of
//! an occurrence finds no row and rightly changes nothing.
//!
//! An event that is not created yet has a name of Aperio's own instead of an id
//! ([`crate::operations::links`]). What is tied to it is written down under that and
//! told once it has its id. A caller may still use the name after that.
//!
//! What follows from an event's write is best effort: the write has happened by
//! then, and failing it over the bookkeeping beside it would report a write
//! that landed as a failure.

use std::borrow::Cow;

use cal_core::operation::is_own_name;
use cal_core::{Event, EventGroup, EventLocalReminders, Reminder, SuggestionDecline};
use sync_core::{EventPayload, IdPayload, SyncEvent};

use crate::calendar_facts::forget_colour;
use crate::db::{DbError, DbHandle};
use crate::event_groups::{
    goes_to, EventGroupsError, EventGroupsRepo, NewMember, Removal, Ungrouped,
};
use crate::event_log::EventLogWriter;
use crate::event_reminders::{EventRemindersError, EventRemindersRepo};
use crate::meeting_successors::{gone, gone_with, moved, takes_over_none};
use crate::meetings::MeetingsRepo;
use crate::operations::links::event_by_now;
use crate::overrides::OverridesRepo;

pub struct EventLinks<'a> {
    db: &'a DbHandle,
    event_log: &'a EventLogWriter,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

impl<'a> EventLinks<'a> {
    pub fn new(db: &'a DbHandle, event_log: &'a EventLogWriter) -> Self {
        Self { db, event_log }
    }

    /// The calendar and the id the event goes by now ([`event_by_now`]).
    fn by_now<'e>(&self, calendar: &'e str, event: &'e str) -> (Cow<'e, str>, Cow<'e, str>) {
        match self.db.with_read_conn(|c| event_by_now(c, event)) {
            Some((calendar, event)) => (calendar.into(), event.into()),
            None => (calendar.into(), event.into()),
        }
    }

    /// Declare that these events mean the same appointment.
    pub fn group(&self, members: &[NewMember]) -> Result<EventGroup, EventGroupsError> {
        let members: Vec<NewMember> = members
            .iter()
            .map(|member| {
                let (calendar, event) = self.by_now(&member.calendar_id, &member.event_id);
                NewMember {
                    calendar_id: calendar.into_owned(),
                    event_id: event.into_owned(),
                    ..member.clone()
                }
            })
            .collect();
        let grouped = EventGroupsRepo::new(&self.db.shared()).group(&members)?;
        self.tell_group(&grouped.group);
        // The refusals this took back have to travel too: a clearing that stays
        // on this device is a mark the others still hold — and they would use
        // it to break the very group just made.
        self.tell_declines(&grouped.cleared);
        Ok(grouped.group)
    }

    /// The group that holds this event, and the id it holds it by
    /// ([`EventGroupsRepo::holding`]).
    pub fn holding(
        &self,
        calendar_id: &str,
        event_id: &str,
    ) -> Result<Option<(EventGroup, String)>, EventGroupsError> {
        let (calendar, event) = self.by_now(calendar_id, event_id);
        EventGroupsRepo::new(&self.db.shared()).holding(&calendar, &event)
    }

    /// Take one event out of its group: the group as it stands afterwards, or
    /// `None` where that dissolved it (fewer than two members left) or the
    /// event was in none.
    ///
    /// [`Removal::Bookkeeping`] says this is NOT the user taking something out.
    /// The series carry needs it: when "this and all following" splits a group,
    /// a copy that cannot be split is taken out and put straight back into the
    /// new group, and recording that as "these are not the same appointment"
    /// would be a refusal nobody made — one that syncs, never expires, and
    /// silences the pair for good.
    pub fn ungroup(
        &self,
        calendar_id: &str,
        event_id: &str,
        removal: Removal,
    ) -> Result<Option<EventGroup>, EventGroupsError> {
        let (calendar, event) = self.by_now(calendar_id, event_id);
        let outcome =
            EventGroupsRepo::new(&self.db.shared()).ungroup(&calendar, &event, removal)?;
        Ok(match outcome {
            Some(Ungrouped::Remains { group, declines }) => {
                self.tell_left(&group);
                self.tell_declines(&declines);
                Some(group)
            }
            Some(Ungrouped::Dissolved { group_id, declines }) => {
                self.tell_dissolved(group_id);
                self.tell_declines(&declines);
                None
            }
            // The event was not grouped. Nothing happened, so nothing is told.
            None => None,
        })
    }

    /// Dissolve a whole group. The events themselves are untouched.
    pub fn dissolve(&self, group_id: &str) -> Result<(), EventGroupsError> {
        if let Some(declines) = EventGroupsRepo::new(&self.db.shared()).dissolve(group_id)? {
            self.tell_dissolved(group_id.to_string());
            self.tell_declines(&declines);
        }
        Ok(())
    }

    /// Record that two events, each named by its calendar and id, are NOT the
    /// same appointment, so Aperio stops offering to group them.
    pub fn decline_suggestion(
        &self,
        first: (&str, &str),
        second: (&str, &str),
    ) -> Result<(), EventGroupsError> {
        let (first, second) = (
            self.by_now(first.0, first.1),
            self.by_now(second.0, second.1),
        );
        let decline = EventGroupsRepo::new(&self.db.shared())
            .decline_suggestion((&first.0, &first.1), (&second.0, &second.1))?;
        self.tell_declines(std::slice::from_ref(&decline));
        Ok(())
    }

    /// Write one event's private reminders. `title` and `starts_at` are the
    /// event's CURRENT signature, written down so the row can find its event
    /// again after the provider re-minted the id. An empty list is stored, not
    /// deleted: it is the record of a decision, and the last writer needs
    /// something to win against.
    pub fn set_reminders(
        &self,
        calendar_id: &str,
        event_id: &str,
        reminders: &[Reminder],
        title: &str,
        starts_at: &str,
    ) -> Result<EventLocalReminders, EventRemindersError> {
        let (calendar, event) = self.by_now(calendar_id, event_id);
        let row = EventRemindersRepo::new(&self.db.shared()).set(
            &calendar,
            &event,
            reminders,
            title,
            starts_at,
            &now(),
        )?;
        self.tell_reminders(&row);
        Ok(row)
    }

    /// An event lies in another calendar now, under `to` (calendar and id): a
    /// move is no unlinking, so its group and its private reminders go along.
    /// This cannot be derived from evidence every device has, so it travels:
    /// the moved rows, and the emptied old ones, so a peer still holding them
    /// stops ringing. What only this device knows of it goes along in silence: its
    /// colour here, and the meeting Aperio made for it.
    ///
    /// `sent` is the id the save named, `held` the one the cache held
    /// (`EventWriteTicket::held_id`): an editor opened before a refresh
    /// re-minted the id (Exchange's ChangeKey) still sends the old one, while
    /// the rows were healed onto the newer. Whatever stands under either goes;
    /// where private reminders stand under both, the later list is the user's
    /// last word and stays, as in the healing ([`EventRemindersRepo::heal`]).
    pub fn moved(&self, from: &str, sent: &str, held: Option<&str>, to: (&str, &str)) {
        for id in self.last_reminded_last(from, sent, held) {
            self.group_moved((from, id), to);
            self.reminders_moved((from, id), to);
            self.known_here_moved((from, id), to);
        }
    }

    /// The ids `sent` and `held` of an event in the calendar `from`. The one whose private
    /// reminders were the last to change comes last: what is moved last is what stands.
    fn last_reminded_last<'e>(
        &self,
        from: &str,
        sent: &'e str,
        held: Option<&'e str>,
    ) -> Vec<&'e str> {
        let shared = self.db.shared();
        let reminders = EventRemindersRepo::new(&shared);
        let mut ids: Vec<&str> = std::iter::once(sent).chain(held).collect();
        ids.sort_by_cached_key(|id| {
            let row = reminders.get(from, id).ok().flatten();
            row.map(|row| row.updated_at)
        });
        ids
    }

    /// The event is to lie under `to` once that is created, and is shown there from now on
    /// ([`Self::moved`]). The other devices show it where it was until then, so they are told
    /// nothing, and it keeps there what rings and what it looks like: discarded, or turned
    /// away, it is shown there again. Its group and its meeting are only one's, and go back
    /// then ([`crate::operations::links::go_back`]).
    pub(crate) fn waits_to_move(
        &self,
        from: &str,
        sent: &str,
        held: Option<&str>,
        to: (&str, &str),
    ) {
        let (calendar, id) = self.by_now(to.0, to.1);
        let to = (&*calendar, &*id);
        if !is_own_name(to.1) {
            // It was created meanwhile.
            return self.moved(from, sent, held, to);
        }
        let shared = self.db.shared();
        for id in self.last_reminded_last(from, sent, held) {
            let from = (from, id);
            let group = self.db.with_immediate_tx(|tx| {
                goes_to(tx, from, to).map_err(|err| DbError::Invariant(err.to_string()))
            });
            if let Err(err) = group {
                tracing::warn!(%err, "could not follow the moved event's grouping");
            }
            if let Err(err) = EventRemindersRepo::new(&shared).share(from, to) {
                tracing::warn!(?err, "a moved event does not ring until it is created");
            }
            if let Err(err) = OverridesRepo::new(&shared).event_color_shared(from, to) {
                tracing::warn!(?err, "a moved event has no colour until it is created");
            }
            self.meeting_moved(from, to);
        }
    }

    /// What other devices never hear of an event follows it from `from` to `to`.
    fn known_here_moved(&self, from: (&str, &str), to: (&str, &str)) {
        let shared = self.db.shared();
        if let Err(err) = OverridesRepo::new(&shared).event_color_moved(from, to) {
            tracing::warn!(?err, "an event's colour on this device is lost");
        }
        self.meeting_moved(from, to);
    }

    fn meeting_moved(&self, from: (&str, &str), to: (&str, &str)) {
        let shared = self.db.shared();
        let meetings = MeetingsRepo::new(&shared);
        let kept = meetings.moved(from, to);
        if let Err(err) = kept.and_then(|()| meetings.dates_moved(from, to)) {
            tracing::warn!(?err, "an event's meeting is not known by it any more");
        }
        let next = self.db.with_immediate_tx(|tx| moved(tx, from, to));
        if let Err(err) = next {
            tracing::warn!(
                ?err,
                "a series does not take over the meeting of the other part"
            );
        }
    }

    /// The event Aperio named `name` itself (with its calendar) goes by `to` now: it
    /// stands, or it is to be created in another calendar. All that is tied to it goes
    /// along, what other devices never hear of too.
    pub(crate) fn goes_by(&self, name: (&str, &str), to: (&str, &str)) {
        self.group_moved(name, to);
        let shared = self.db.shared();
        let reminders = EventRemindersRepo::new(&shared);
        let written = |at: (&str, &str)| {
            let row = reminders.get(at.0, at.1).ok().flatten();
            row.map(|row| row.updated_at)
        };
        match written(to) > written(name) {
            // Another device was told of the event before, and was quicker.
            true => self.reminders_dropped(name),
            false => self.reminders_moved(name, to),
        }
        self.known_here_moved(name, to);
    }

    /// The event Aperio named `event_id` itself is not to come any more. What becomes of
    /// its meeting was asked as you deleted it
    /// ([`crate::operations::Operations::meeting_goes`]).
    pub(crate) fn never_came(&self, calendar_id: &str, event_id: &str) {
        if let Err(err) = self.ungroup(calendar_id, event_id, Removal::Bookkeeping) {
            tracing::warn!(
                ?err,
                "could not clear the grouping of an event that never was"
            );
        }
        let shared = self.db.shared();
        let declines = EventGroupsRepo::new(&shared).forget_declines(calendar_id, event_id);
        if let Err(err) = declines {
            tracing::warn!(?err, "could not clear what an event that never was is not");
        }
        self.reminders_dropped((calendar_id, event_id));
        forget_colour(&shared, event_id);
        let left = self
            .db
            .with_immediate_tx(|tx| takes_over_none(tx, (calendar_id, event_id)));
        if let Err(err) = left {
            tracing::warn!(?err, "an event that never was still takes over a meeting");
        }
    }

    fn reminders_dropped(&self, (calendar_id, name): (&str, &str)) {
        let shared = self.db.shared();
        let dropped = EventRemindersRepo::new(&shared).retire(calendar_id, name, &now());
        if let Err(err) = dropped {
            tracing::warn!(?err, "a new event's private reminders could not be dropped");
        }
    }

    /// An event was saved where it lies, and may have come back under a new id
    /// (Exchange folds its ChangeKey into it): its group follows, with its
    /// colour on this device and the meeting Aperio made for it. Local and
    /// silent, like the healing it anticipates
    /// ([`EventGroupsRepo::follow_saved_event`]); the reminder scan heals the
    /// private reminders the same way.
    pub fn saved(&self, calendar_id: &str, sent: &str, held: Option<&str>, saved: &Event) {
        let to = (saved.calendar_id.as_str(), saved.id.as_str());
        // What stands under the newer of the two ids is the later word.
        for id in held.into_iter().chain([sent]) {
            self.known_here_moved((calendar_id, id), to);
        }
        let shared = self.db.shared();
        let followed =
            EventGroupsRepo::new(&shared).follow_saved_event(calendar_id, sent, held, saved);
        if let Err(err) = followed {
            tracing::warn!(?err, "could not follow the saved event's grouping");
        }
    }

    /// The rest of a save was written onto an event that a move had just put at
    /// `landed` (calendar and id), and that gave it yet another id: all follows,
    /// the group with the saved title and start, the reminders told as those of
    /// the move were.
    pub fn saved_after_move(&self, landed: (&str, &str), saved: &Event) {
        self.saved(&saved.calendar_id, landed.1, None, saved);
        let to = (saved.calendar_id.as_str(), saved.id.as_str());
        self.reminders_moved(landed, to);
    }

    /// An event was deleted. It cannot go on meaning the same appointment as
    /// anything: a membership pointing at nothing is worse than none, as the
    /// group still counts it and still names it. That it is a different
    /// appointment from the others nobody has said ([`Removal`]).
    ///
    /// Nor can a private reminder go on naming it, and an orphan is not inert:
    /// the scan's repair would point it at the one event of the calendar that
    /// shares its title and start. So the row is emptied and unsigned on every
    /// device ([`EventRemindersRepo::forget_event`]).
    ///
    /// The meeting of a series that goes on as another one is that one's now ([`gone`]).
    /// Whether any other goes with its event was asked as you deleted that.
    pub fn forget(&self, calendar_id: &str, event_id: &str) {
        let passed = self
            .db
            .with_immediate_tx(|tx| gone(tx, (calendar_id, event_id)));
        if let Err(err) = passed {
            tracing::warn!(?err, "the meeting of a deleted event is nobody's now");
        }
        if let Err(err) = self.ungroup(calendar_id, event_id, Removal::Bookkeeping) {
            tracing::warn!(?err, "could not clear the deleted event's grouping");
        }
        let shared = self.db.shared();
        match EventRemindersRepo::new(&shared).forget_event(calendar_id, event_id, &now()) {
            Ok(Some(row)) => self.tell_reminders(&row),
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(
                    event_id,
                    ?err,
                    "couldn't retire the deleted event's private reminders"
                );
            }
        }
    }

    /// A calendar was deleted, and its events with it. The groups they leave are
    /// told. The private reminders go unannounced: the calendar's deletion is
    /// what travels, and every device that applies it clears its own rows. The
    /// meetings go over as with [`Self::forget`].
    pub fn forget_calendar(&self, calendar_id: &str) {
        let passed = self.db.with_immediate_tx(|tx| gone_with(tx, calendar_id));
        if let Err(err) = passed {
            tracing::warn!(?err, "the meetings of a deleted calendar are nobody's now");
        }
        let shared = self.db.shared();
        match EventGroupsRepo::new(&shared).forget_calendar(calendar_id) {
            Ok(groups) => groups.iter().for_each(|group| self.tell_left(group)),
            Err(err) => tracing::warn!(?err, "could not clear the calendar's groupings"),
        }
        if let Err(err) = EventRemindersRepo::new(&shared).forget_calendar(calendar_id) {
            tracing::warn!(
                calendar_id,
                ?err,
                "couldn't drop the calendar's private reminders"
            );
        }
    }

    fn group_moved(&self, from: (&str, &str), to: (&str, &str)) {
        match EventGroupsRepo::new(&self.db.shared()).relocate(from.0, from.1, to.0, to.1) {
            Ok(moved) => {
                if let Some(group) = &moved.group {
                    self.tell_group(group);
                }
                // The marks moved with the event; they have to travel too.
                self.tell_declines(&moved.carried);
            }
            Err(err) => tracing::warn!(?err, "could not follow the moved event's grouping"),
        }
    }

    fn reminders_moved(&self, from: (&str, &str), to: (&str, &str)) {
        let shared = self.db.shared();
        match EventRemindersRepo::new(&shared).relocate(from.0, from.1, to.0, to.1, &now()) {
            Ok(Some((moved, emptied))) => {
                self.tell_reminders(&moved);
                self.tell_reminders(&emptied);
            }
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(?err, "couldn't carry the private reminders across the move");
            }
        }
    }

    /// A group change travels as the whole membership — see `SyncEvent`'s own
    /// note on why a diff would let two devices interleave into a set neither
    /// meant.
    ///
    /// An event that is not created yet is left out: it is told with the rest once
    /// it has its id.
    fn tell_group(&self, group: &EventGroup) {
        if let Some(group) = group.clone().for_other_devices() {
            self.tell_members(&group);
        }
    }

    /// What is left of a group that lost a member. The other devices hear of it even where
    /// only one of the rest is created yet: they show no group of one, and it is the same
    /// group once another one is.
    fn tell_left(&self, group: &EventGroup) {
        self.tell_members(&group.clone().without_new_events());
    }

    fn tell_members(&self, group: &EventGroup) {
        if let Ok(fields) = serde_json::to_value(group) {
            self.event_log
                .append(SyncEvent::EventGroupUpdated(EventPayload {
                    id: group.id.clone(),
                    fields,
                }));
        }
    }

    fn tell_dissolved(&self, group_id: String) {
        self.event_log
            .append(SyncEvent::EventGroupDissolved(IdPayload { id: group_id }));
    }

    /// Tell the other devices which pairs are not one appointment.
    ///
    /// Taking a group apart writes these as well as removing the membership,
    /// and both halves have to travel: a device that hears only "the group is
    /// gone" would form it again from the same evidence.
    fn tell_declines(&self, declines: &[SuggestionDecline]) {
        for decline in declines
            .iter()
            .filter(|decline| !decline.names_a_new_event())
        {
            if let Ok(fields) = serde_json::to_value(decline) {
                let (a, b) = (
                    (&decline.calendar_a, &decline.event_a),
                    (&decline.calendar_b, &decline.event_b),
                );
                self.event_log
                    .append(SyncEvent::EventGroupSuggestionDeclined(EventPayload {
                        // The pair IS the identity; there is no id of its own.
                        id: format!("{} {} {} {}", a.0, a.1, b.0, b.1),
                        fields,
                    }));
            }
        }
    }

    fn tell_reminders(&self, row: &EventLocalReminders) {
        if is_own_name(&row.event_id) {
            return;
        }
        if let Ok(fields) = serde_json::to_value(row) {
            self.event_log
                .append(SyncEvent::EventLocalRemindersSet(EventPayload {
                    // The event IS the identity; there is no id of its own.
                    id: format!("{} {}", row.calendar_id, row.event_id),
                    fields,
                }));
        }
    }
}

#[cfg(test)]
#[path = "event_links_tests.rs"]
mod tests;
