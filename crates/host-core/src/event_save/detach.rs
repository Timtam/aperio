//! One occurrence of a series becomes an event of its own: changed in the editor or
//! dragged where its series cannot hold that, or moved to another calendar.

use cal_core::{Error, Event, Reminder};
use chrono::{DateTime, Utc};
use serde::Deserialize;

use super::{create_event, settle_event, EventCreate, EventWriteHost};
use crate::event_reminders::EventRemindersRepo;
use crate::moves::original_left;
use crate::registry::LOCAL_ID;

/// An occurrence that leaves its series, as both shells hand it in.
#[derive(Debug, Deserialize)]
pub struct Detach {
    /// The calendar of the series.
    pub calendar_id: String,
    pub series: String,
    /// The slot it leaves.
    pub occurrence: DateTime<Utc>,
    /// What it becomes, in the same calendar or in another one.
    pub event: EventCreate,
    /// The reminders only Aperio has for it; `None`: those the series has.
    #[serde(default)]
    pub private_reminders: Option<Vec<Reminder>>,
}

/// Create the event the occurrence becomes, then take its slot out of the series.
///
/// An error leaves the series whole. Once the event stands there is none: asked again, it
/// would be created twice. [`Event::original_left_in`] says where the slot is still there
/// and whether Aperio tries again; that is no cancellation, so nobody is mailed.
///
/// The private reminders and the colour only this device has are the event's as well. Its
/// group and its meeting stay the series'.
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
    let (named, _turn) = host.turn_now(&account, (&calendar, &series)).await;
    // Its slot would be gone and the event nowhere but in this device's list.
    create.may_wait = false;
    let label = create.event.color_label.clone();
    let mut created = create_event(host, create).await?;

    let stands = (created.calendar_id.as_str(), created.id.as_str());
    host.colour_after_move(stands, label.as_ref());
    let reminders =
        private_reminders.unwrap_or_else(|| private_of(host, &calendar, [&named, &series]));
    if !reminders.is_empty() {
        let starts = created.start.to_rfc3339();
        let links = host.links();
        let set = links.set_reminders(stands.0, stands.1, &reminders, &created.title, &starts);
        if let Err(err) = set {
            tracing::warn!(%err, "a detached occurrence is without its private reminders");
        }
    }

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
        host.delete_original((&account, &calendar), &slot).await
    };
    host.notice.changed();
    Ok(created)
}

/// The private reminders of the series, for an occurrence nobody chose others for: under
/// the name it has now, or under the one it was shown by.
fn private_of(host: &EventWriteHost<'_>, calendar: &str, names: [&str; 2]) -> Vec<Reminder> {
    let shared = host.db.shared();
    let kept = |name| {
        let row = EventRemindersRepo::new(&shared).get(calendar, name);
        row.unwrap_or_else(|err| {
            tracing::warn!(%err, "the private reminders of a series could not be read");
            None
        })
    };
    let row = names.into_iter().find_map(kept);
    row.map(|row| row.reminders).unwrap_or_default()
}
