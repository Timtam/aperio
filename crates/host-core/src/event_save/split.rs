//! "This and all following": a series ends ahead of an occurrence, and a new one goes on
//! from there.

use cal_core::{Error, ErrorClass, Event, Reminder, WriteError};
use serde::{Deserialize, Serialize};

use super::{create_event, delete_event, has_all_it_shows, settle_event, update_event};
use super::{EventCreate, EventSave, EventWriteHost};

/// A series to split, as both shells hand it in.
#[derive(Debug, Deserialize)]
pub struct SeriesSplit {
    /// The series as it was opened, with the link of a meeting made there since: what it
    /// stays up to the cut is made of that.
    pub opened: Event,
    /// What it repeats by from now on: as before, and it ends ahead of the cut.
    pub head_rule: String,
    /// Whether its guests are to be told that it ends early.
    #[serde(default)]
    pub tells: bool,
    /// The new series, in the same calendar or in another one.
    pub tail: EventCreate,
    /// The reminders only Aperio has for the new series; `None`: those the old one has.
    #[serde(default)]
    pub private_reminders: Option<Vec<Reminder>>,
}

/// What became of a split. An error instead of it is one before anything was written: the
/// calendar is as it was.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "cut", rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum SeriesSplitOutcome {
    /// Both are as they are to be. The old series says itself what of it the provider
    /// brought back ([`Event::deletions_not_restored`]).
    Done { head: Box<Event>, tail: Box<Event> },
    /// The new series stands, and the old one may go on beside it (decisions 144, 145).
    Unsure {
        tail: Box<Event>,
        failure: Box<WriteError>,
    },
    /// The old series is whole, and the new one may stand beside it: its provider could
    /// neither complete it nor take it back (decisions 203, 210), or gave no answer.
    TailUnsure { failure: Box<WriteError> },
    /// The old series could not be cut, nor the new one be deleted again.
    Twice { failure: Box<WriteError> },
    /// The old series could not be cut, and the new one is deleted again. The guests it
    /// invited heard of both (decision 212).
    TakenBack { failure: Box<WriteError> },
}

/// Create the new series, then end the old one ahead of it.
///
/// In this order, as a failure between the two then leaves too much rather than too little.
/// The old series is as it was opened, or nothing is written: both are made of that, and
/// refused at the cut, the new one would have to go again, of which its guests hear.
///
/// Where the cut is refused, the new series is deleted again. Where the cut may have
/// arrived it stays: without it, everything from the cut on could be gone. It stays as well
/// where neither the cut nor that deletion had a connection.
///
/// The private reminders and the colour only this device has are the new series' as well.
/// Its group stays the old one's, and so does its meeting while that has dates to come: the
/// new series takes it over then ([`crate::meeting_successors`]). A date with a meeting of
/// its own keeps that.
pub async fn split_series(
    host: &EventWriteHost<'_>,
    split: SeriesSplit,
) -> cal_core::Result<SeriesSplitOutcome> {
    let SeriesSplit {
        opened,
        head_rule,
        tells,
        mut tail,
        private_reminders,
    } = split;
    let Some(mut repeat) = opened.recurrence.clone() else {
        return Err(Error::InvalidInput("the event does not repeat".into()));
    };
    repeat.rrule = head_rule;
    let calendar = opened.calendar_id.clone();
    let account = host.account_of(&calendar);
    settle_event(host, &opened.id, &calendar, Some(opened.clone())).await?;
    let named = host.named_now(&account, &calendar, &opened.id);
    let as_named = Event {
        id: named.clone(),
        ..opened.clone()
    };
    let anew = tail.event.recurrence.as_ref();
    has_all_it_shows(host, (&account, &calendar), &as_named, anew)?;

    // The cut is made right after it.
    tail.may_wait = false;
    let invites = tail.event.send_invitations;
    let tail = match create_event(host, tail).await {
        Ok(tail) => Box::new(tail),
        Err(err) if err.never_landed() => return Err(err),
        Err(err) => {
            let failure = said(&err);
            return Ok(SeriesSplitOutcome::TailUnsure { failure });
        }
    };
    let of_series = || host.private_of(&calendar, [&named, &opened.id]);
    let reminders = private_reminders.unwrap_or_else(of_series);
    host.keep_beside(&tail, &reminders);
    let operations = host.operations;
    operations.meeting_goes_on_as((&calendar, &named), &tail);

    let head = Event {
        recurrence: Some(repeat),
        send_invitations: tells,
        // Changed occurrences behind the cut go with it, or they would stand beside the
        // new series.
        truncate_tail_overrides: true,
        ..opened.clone()
    };
    let cut = EventSave {
        event: head,
        previous_calendar_id: None,
        before: Some(opened),
        changed_occurrences: Vec::new(),
        may_wait: false,
        as_kept: false,
    };
    let err = match update_event(host, cut).await {
        Ok(head) => {
            operations.dates_go_on(&head, &tail);
            operations.meeting_passes(&head, &tail).await;
            let head = Box::new(head);
            return Ok(SeriesSplitOutcome::Done { head, tail });
        }
        Err(err) => err,
    };
    let failure = said(&err);
    if !err.never_landed() {
        return Ok(SeriesSplitOutcome::Unsure { tail, failure });
    }
    let place = Some(tail.calendar_id.as_str());
    match delete_event(host, &tail.id, place, invites, false, None).await {
        Ok(_) => {
            host.forget_colour(&tail.id);
            Ok(SeriesSplitOutcome::TakenBack { failure })
        }
        Err(undo) if [&err, &undo].map(Error::class) == [ErrorClass::Unreached; 2] => {
            Ok(SeriesSplitOutcome::Unsure { tail, failure })
        }
        Err(undo) => {
            tracing::warn!(%undo, "the new part of a series could not be deleted again");
            Ok(SeriesSplitOutcome::Twice { failure })
        }
    }
}

/// What went wrong, for the surfaces to say.
fn said(err: &Error) -> Box<WriteError> {
    Box::new(err.to_write_error())
}
