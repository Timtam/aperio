//! "This and all following": a series ends ahead of an occurrence, and a new one goes on
//! from there.

use cal_core::event_change::{can_wait, EventPart};
use cal_core::event_diff::is_as_seen;
use cal_core::operation::{self, Asked, OperationKind, Subject};
use cal_core::{Error, ErrorClass, Event, Reminder, WriteError, WriteRefusal};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{
    a_move_can_wait, as_kept, create_event, create_in_place_of, cut_series, delete_event,
    has_all_it_shows, settle_event, unread, Of,
};
use super::{EventCreate, EventSave, EventWriteHost};
use crate::cache::kept_series_rows;
use crate::operations::{still_to_come, Cut, ItemSent, NewPart};
use crate::overrides::OverridesRepo;
use crate::series_read::{of_series_named, rows_under, KeptSeries};

/// A series to split, as both shells hand it in.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export, optional_fields = nullable))]
pub struct SeriesSplit {
    /// The series as it was opened, with the link of a meeting made there since: what it
    /// stays up to the cut is made of that.
    pub opened: Event,
    /// What it repeats by from now on: as before, and it ends ahead of the cut.
    pub head_rule: String,
    /// The occurrence the new series begins with, as the old one has it.
    pub cut_at: DateTime<Utc>,
    /// Whether its guests are to be told that it ends early.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub tells: bool,
    /// The new series, in the same calendar or in another one.
    pub tail: EventCreate,
    /// The reminders only Aperio has for the new series; `None`: those the old one has.
    #[serde(default)]
    pub private_reminders: Option<Vec<Reminder>>,
    /// The series, where the surface has it as Aperio last read it: it is read again before
    /// the new one is created, so that waits.
    #[serde(default)]
    pub kept: Option<KeptSeries>,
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
/// Both steps are kept before the first of them goes out ([`keep_both`]): were Aperio to end in
/// between, it goes on with the other one. Not where they could not wait either.
///
/// The private reminders and the colour only this device has are the new series' as well.
/// Its group stays the old one's, and so does its meeting while that has dates to come: the
/// new series takes it over then ([`crate::meeting_successors`]). A date with a meeting of
/// its own keeps that.
///
/// Where a provider cannot take it now, before anything was written, both wait: from the start
/// where that is known ([`split_later`]), or as they are kept already ([`both_wait`]). Where
/// that is only so for the cut, that waits.
pub async fn split_series(
    host: &EventWriteHost<'_>,
    split: SeriesSplit,
) -> cal_core::Result<SeriesSplitOutcome> {
    let SeriesSplit {
        opened,
        head_rule,
        cut_at,
        tells,
        tail,
        private_reminders,
        kept,
    } = split;
    let Some(mut repeat) = opened.recurrence.clone() else {
        return Err(Error::InvalidInput("the event does not repeat".into()));
    };
    repeat.rrule = head_rule;
    let head = Event {
        recurrence: Some(repeat),
        send_invitations: tells,
        // Changed occurrences behind the cut go with it, or they would stand beside the
        // new series.
        truncate_tail_overrides: true,
        ..opened.clone()
    };
    let calendar = opened.calendar_id.clone();
    let account = host.account_of(&calendar);
    let later = Later {
        opened: &opened,
        head: &head,
        cut_at,
        tail: &tail,
        private_reminders: private_reminders.as_ref(),
        kept: kept.as_ref(),
    };
    let operations = host.operations;
    operations.is_whole(&account, &calendar, &opened.id)?;
    operations.is_no_new_part(&account, &calendar, &opened.id)?;
    let target = host.account_of(&tail.calendar_id);
    let sends = |account: &String| operations.sends_at_once(Subject::Event, account);
    let sends = [&account, &target].into_iter().all(sends);
    if !sends || kept.is_some() {
        // The new part would go out at once, and the cut wait.
        if let Some(done) = split_later(host, &later).await? {
            return Ok(done);
        }
    }
    if kept.is_some() {
        return Err(Error::unreached(
            "the series cannot be read before it is split",
        ));
    }
    let settled = settle_event(host, &opened.id, &calendar, Some(opened.clone())).await;
    if let Err(err) = settled {
        return match goes_later(&err) {
            true => split_later(host, &later).await?.ok_or(err),
            false => Err(err),
        };
    }
    let named = host.named_now(&account, &calendar, &opened.id);
    let as_named = Event {
        id: named.clone(),
        ..opened.clone()
    };
    let anew = tail.event.recurrence.as_ref();
    has_all_it_shows(host, (&account, &calendar), &as_named, anew)?;

    // Where the split cannot wait, neither does half of it.
    let (invites, may_wait) = (tail.event.send_invitations, tail.may_wait && sends);
    let apart = tail.event.changed_occurrences.clone();
    let made = match keep_both(host, &later, true).await {
        Ok(Some(made)) => Ok(made),
        Ok(None) => {
            let now = EventCreate {
                may_wait: false,
                ..tail.clone()
            };
            create_event(host, now).await.map(|tail| (tail, None))
        }
        Err(err) => Err(err),
    };
    let (tail, begun) = match made {
        Ok((tail, begun)) => (Box::new(tail), begun),
        Err(err) if err.never_landed() => return Err(err),
        Err(err) => {
            let failure = said(&err);
            return Ok(SeriesSplitOutcome::TailUnsure { failure });
        }
    };
    if begun.is_none() {
        // Its creation waits by now, or the cut goes only after something else.
        if operations.is_whole(&account, &calendar, &named).is_err() {
            return both_wait(host, &later, *tail);
        }
        let series = (calendar.as_str(), [named.as_str(), opened.id.as_str()]);
        goes_on_as(host, series, cut_at, &tail, private_reminders);
    }

    let cut = EventSave {
        event: head.clone(),
        previous_calendar_id: None,
        before: Some(opened),
        changed_occurrences: Vec::new(),
        may_wait,
        kept: None,
    };
    let err = match cut_series(host, cut, begun.as_ref()).await {
        Ok(head) if head.pending.is_some() => {
            if begun.is_none() {
                let place = (account.as_str(), calendar.as_str());
                cut_waits(host, place, (&head, cut_at), (&tail, apart, invites));
            }
            let head = Box::new(head);
            return Ok(SeriesSplitOutcome::Done { head, tail });
        }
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

/// The series of `calendar`, by the name it has now and the one it was opened by, goes on as
/// `tail` from `slot` on: with `private_reminders`, or its own where nobody chose others, with
/// the colours its occurrences have on this device, and with its meeting.
fn goes_on_as(
    host: &EventWriteHost<'_>,
    (calendar, names): (&str, [&str; 2]),
    slot: DateTime<Utc>,
    tail: &Event,
    private_reminders: Option<Vec<Reminder>>,
) {
    let reminders = private_reminders.unwrap_or_else(|| host.private_of(calendar, names));
    host.keep_beside(tail, &reminders);
    let shared = host.db.shared();
    let to = (tail.calendar_id.as_str(), tail.id.as_str());
    if let Err(err) = OverridesRepo::new(&shared).event_colors_go_on(names[0], to, slot) {
        tracing::warn!(%err, "the new part of a series is without the colours of its dates");
    }
    host.operations
        .meeting_goes_on_as((calendar, names[0]), tail);
}

/// The new part `tail` stands, and the cut of the series, which is shown as `head`, waits.
/// Turned away, it takes the new part back.
fn cut_waits(
    host: &EventWriteHost<'_>,
    (account, calendar): (&str, &str),
    (head, slot): (&Event, DateTime<Utc>),
    (tail, apart, invites): (&Event, Vec<Event>, bool),
) {
    let held = host.cache.held_and_shown(account, calendar, &head.id);
    let rows = kept_series_rows(host.registry, host.cache, calendar, &head.id);
    let (Ok(Some((held, _))), Ok(kept)) = (held, rows) else {
        tracing::warn!("a series that waits to be cut is not known any more");
        return;
    };
    let new_part = NewPart {
        account: host.account_of(&tail.calendar_id),
        event: Event {
            etag: None,
            ..as_kept(tail.clone())
        },
        made_for: None,
        apart: of_series_named(apart, &tail.id),
        told: invites && !tail.attendees.is_empty(),
        added: Vec::new(),
    };
    let series = (account, calendar, head.id.as_str());
    let as_seen = (&held, kept.rows.as_slice());
    host.operations.cut_waits(series, as_seen, slot, new_part);
}

/// Whether `err`, before anything was written, is one that a split can wait out: its provider
/// cannot be asked now, or an earlier change of the series is still to go.
fn goes_later(err: &Error) -> bool {
    err.refusal() == Some(WriteRefusal::EarlierChangeWaits)
        || operation::can_wait(OperationKind::EditEvent, err)
}

/// A split that may have to wait.
struct Later<'a> {
    opened: &'a Event,
    head: &'a Event,
    cut_at: DateTime<Utc>,
    tail: &'a EventCreate,
    private_reminders: Option<&'a Vec<Reminder>>,
    kept: Option<&'a KeptSeries>,
}

/// Keep both parts of the split `it`, to go out once their providers can take them. The new one
/// goes first, once the series was read again. `None`: [`keep_both`].
async fn split_later(
    host: &EventWriteHost<'_>,
    it: &Later<'_>,
) -> cal_core::Result<Option<SeriesSplitOutcome>> {
    match keep_both(host, it, false).await? {
        Some((tail, _)) => both_wait(host, it, tail).map(Some),
        None => Ok(None),
    }
}

/// Both parts of the split `it` wait, the new one as `tail`: as they are shown.
fn both_wait(
    host: &EventWriteHost<'_>,
    it: &Later<'_>,
    tail: Event,
) -> cal_core::Result<SeriesSplitOutcome> {
    let calendar = it.opened.calendar_id.as_str();
    let account = host.account_of(calendar);
    let named = host.named_now(&account, calendar, &it.opened.id);
    host.kept(calendar);
    let shown = host.cache.held_and_shown(&account, calendar, &named);
    let head = shown.map_err(unread)?.map(|(_, shown)| shown);
    Ok(SeriesSplitOutcome::Done {
        head: Box::new(head.unwrap_or_else(|| Event {
            id: named,
            ..it.head.clone()
        })),
        tail: Box::new(tail),
    })
}

/// Keep both parts of the split `it`. `now`: the series was just read, so the new part is
/// created right away, and what comes back with it is the cut, where that is to be sent next.
/// Otherwise both wait. `None` where one of them cannot wait: in a calendar of this device, or
/// invited by file. An error where something else of the series still waits that both would have
/// to be made of.
async fn keep_both(
    host: &EventWriteHost<'_>,
    it: &Later<'_>,
    now: bool,
) -> cal_core::Result<Option<(Event, Option<ItemSent>)>> {
    let Later {
        opened,
        head,
        cut_at,
        tail,
        private_reminders,
        kept,
    } = *it;
    let calendar = opened.calendar_id.as_str();
    let (account, target) = (
        host.account_of(calendar),
        host.account_of(&tail.calendar_id),
    );
    let named = host.named_now(&account, calendar, &opened.id);
    if host.not_there_yet(&account, (calendar, &named)).is_some() {
        return Err(still_to_come());
    }
    let waits = tail.may_wait && account != crate::registry::LOCAL_ID;
    if !waits || !a_move_can_wait(host.db, &account, &target) || !tail.event.can_wait_to_be_made() {
        return Ok(None);
    }
    let found = host.cache.held_and_shown(&account, calendar, &named);
    let Some((held, shown)) = found.map_err(unread)? else {
        return Ok(None);
    };
    // The series is shown without an occurrence that is to be an event of its own. Turned away,
    // it would be in neither part.
    let place = (account.as_str(), calendar);
    host.operations.no_part_waits::<Event>(place, &named)?;
    host.operations.asks_nothing(place, &named, cut_at)?;
    let as_named = |event: &Event| Event {
        id: named.clone(),
        ..event.clone()
    };
    let (opened, head) = (as_named(opened), as_named(head));
    host.operations.keeps_its_times(place, &named, &head)?;
    if !is_as_seen(&as_kept(shown), &opened) {
        return Err(Error::Conflict(
            "the series was changed since it was opened".into(),
        ));
    }
    let anew = tail.event.recurrence.as_ref();
    has_all_it_shows(host, (&account, calendar), &opened, anew)?;
    let apart = kept_series_rows(host.registry, host.cache, calendar, &named)?.rows;
    let cuts = Some((&head, &[EventPart::Repeat][..]));
    if !can_wait(&held, cuts, !apart.is_empty()) {
        return Ok(None);
    }
    // Measured by what the surface was told, not by what was read since.
    let (held, apart, yours) = match kept.map(|kept| kept.clone().under(&named)) {
        Some(kept) => (kept.series, kept.rows, kept.yours),
        None => {
            let apart = rows_under(&held, apart);
            let yours = host.seen_otherwise(&account, &held, &apart)?;
            (held, apart, yours)
        }
    };
    let create = EventCreate {
        asked: Asked::default(),
        ..tail.clone()
    };
    let cut = Cut {
        account: &account,
        calendar,
        opened: &opened,
        held: &held,
        apart: &apart,
        yours: &yours,
        head: &head,
        slot: cut_at,
        now,
    };
    let names = [named.as_str(), opened.id.as_str()];
    let tie = |tail: &Event| {
        let reminders = private_reminders.cloned();
        goes_on_as(host, (calendar, names), cut_at, tail, reminders);
    };
    create_in_place_of(host, create, Of::Cut(cut, &tie))
        .await
        .map(Some)
}

/// What went wrong, for the surfaces to say.
fn said(err: &Error) -> Box<WriteError> {
    Box::new(err.to_write_error())
}
