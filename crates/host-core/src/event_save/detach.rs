//! One occurrence of a series becomes an event of its own: changed in the editor or
//! dragged where its series cannot hold that, or moved to another calendar.

use cal_core::{event_change, Error, Event, Reminder};
use chrono::{DateTime, Utc};

use super::{create_in_place_of, settle_event, unread, EventCreate, EventWriteHost, Of};
use crate::moves::original_left;
use crate::operations::Replaces;
use crate::registry::LOCAL_ID;

/// An occurrence that leaves its series.
#[derive(Debug)]
pub struct Detach {
    /// The calendar of the series.
    pub calendar_id: String,
    pub series: String,
    /// The slot it leaves.
    pub occurrence: DateTime<Utc>,
    /// What it becomes, in the same calendar or in another one.
    pub event: EventCreate,
    /// The reminders only Aperio has for it; `None`: those the series has.
    pub private_reminders: Option<Vec<Reminder>>,
}

/// Create the event the occurrence becomes, then take its slot out of the series.
///
/// An error leaves the series whole. Once the event stands there is none: asked again, it
/// would be created twice. [`Event::original_left_in`] says where the slot is still there
/// and whether Aperio tries again. Guests the event invites hear that the slot is off, as
/// they would have both otherwise; those invited by file by the file that is offered then.
/// Nobody is mailed else.
///
/// Where the event cannot be created now it waits, and so does the slot: the occurrence is
/// not shown any more, and goes once the event stands ([`Replaces`]).
///
/// The private reminders and the colour only this device has are the event's as well, and so
/// is a meeting of the occurrence's own. Its group and its meeting stay the series'.
pub async fn detach_occurrence(
    host: &EventWriteHost<'_>,
    detach: Detach,
) -> cal_core::Result<Event> {
    let Detach {
        calendar_id: calendar,
        series,
        occurrence,
        event: mut create,
        private_reminders,
    } = detach;
    settle_event(host, &series, &calendar, None).await?;
    let account = host.account_of(&calendar);
    // A move of the series that is on its way takes this occurrence along.
    let it = (calendar.as_str(), series.as_str());
    let (named, turn) = host.turn_of_what_stays(&account, it).await?;
    drop(turn);
    host.still_here(&account, (&calendar, &named))?;
    let left = as_it_stands(host, (&account, &calendar), &named, occurrence)?;
    let by_file = left.as_ref().is_some_and(|left| left.invites_by_file);
    let tells = create.event.send_invitations && !by_file;
    // Without its occurrence nothing would take the slot out once the event stands, and
    // where that could not wait by itself, neither can the event: guests invited by file
    // are told of the gap once it is there.
    let slot_waits = |left: &Event| event_change::can_wait(left, None, false);
    create.may_wait &= left.as_ref().is_some_and(slot_waits);
    let replaces = left.as_ref().map(|item| Replaces {
        account: &account,
        list: &calendar,
        item,
        apart: &[],
        yours: &[],
        unread: false,
    });
    // Not in the turn of the series: what is sent before the event may need that.
    let of = replaces.map_or(Of::Nothing, Of::Original);
    let creates = Box::pin(create_in_place_of(host, create, of));
    let (mut created, deletion) = creates.await?;

    let of_series = || host.private_of(&calendar, [&named, &series]);
    let reminders = private_reminders.unwrap_or_else(of_series);
    host.keep_beside(&created, &reminders);
    let slot = cal_core::override_id(&named, occurrence);
    host.meeting_moved((&calendar, &slot), &created);

    if created.pending.is_some() {
        host.kept(&calendar);
        return Ok(created);
    }
    let (named, turn) = host.turn_now(&account, (&calendar, &series)).await;
    created.original_left_in = if account == LOCAL_ID {
        let skipped = host.skip_locally(&named, occurrence);
        let failed = skipped
            .err()
            .filter(|err| !matches!(err, Error::NotFound(_)));
        failed.map(|err| {
            tracing::warn!(%err, "the slot of a detached occurrence may still be there");
            original_left(&calendar, &err)
        })
    } else {
        let slot = cal_core::override_id(&named, occurrence);
        let place = (account.as_str(), calendar.as_str());
        match deletion {
            Some(sent) => host.send_deletion(place, &slot, &sent).await,
            None => host.delete_original(place, &slot, tells).await,
        }
    };
    drop(turn);
    host.notice.changed();
    // The meeting of the series leaves the date out, and that of the new event follows it.
    if account == LOCAL_ID {
        host.meeting_of_local(&named).await;
    } else if created.original_left_in.is_none() {
        let slot = cal_core::override_id(&named, occurrence);
        host.operations.meeting_skips(&calendar, &slot).await;
    }
    host.operations.meeting_moves(&created).await;
    Ok(created)
}

/// The `occurrence` of `series` as its provider has it, for a new event to wait in its
/// place. `None` where nothing waits: a series on this device, or in its own calendars.
///
/// An error for one that is not shown any more: another event takes its place already.
fn as_it_stands(
    host: &EventWriteHost<'_>,
    (account, calendar): (&str, &str),
    series: &str,
    occurrence: DateTime<Utc>,
) -> cal_core::Result<Option<Event>> {
    if account == LOCAL_ID || host.operations.is_device_account(account) {
        return Ok(None);
    }
    let slot = cal_core::override_id(series, occurrence);
    let left_out = host.cache.leaves_out(account, calendar, &slot);
    if left_out.map_err(unread)? {
        return Err(Error::NotFound(format!("the event '{slot}' is gone")));
    }
    let found = host.cache.held_and_shown(account, calendar, &slot);
    Ok(found.map_err(unread)?.map(|(held, _)| held))
}
