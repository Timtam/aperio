//! Grouping the meeting of a videoconference account with the appointment it
//! belongs to, as soon as a view shows both (DESIGN-event-groups.md, stage 4).
//!
//! It rests on the link both carry, an identity the provider gave out, so it
//! may happen without being asked. A likeness of name and time only makes an
//! offer.
//!
//! Which two belong together is the core's rule
//! ([`cal_core::find_meeting_link_pairs`]). It wants to know every group and
//! every pair you kept apart: a read of either that fails groups nothing,
//! since it would bring back what you took apart on another device.

use cal_core::{series_master_id, Event, EventGroup, EventsInView};

use crate::db::DbHandle;
use crate::event_groups::{EventGroupsError, EventGroupsRepo, NewMember};
use crate::event_links::EventLinks;
use crate::event_log::EventLogWriter;

/// The groups the events in view belong to, those made here included. None,
/// with a line in the log, where they cannot be read: the copies of an
/// appointment then have a row each.
pub fn groups_in_view(
    db: &DbHandle,
    event_log: &EventLogWriter,
    view: &EventsInView,
) -> Vec<EventGroup> {
    with_meetings(db, event_log, view).unwrap_or_else(|err| {
        tracing::warn!(
            ?err,
            "the event groups cannot be read; copies are not folded"
        );
        Vec::new()
    })
}

fn with_meetings(
    db: &DbHandle,
    event_log: &EventLogWriter,
    view: &EventsInView,
) -> Result<Vec<EventGroup>, EventGroupsError> {
    let shared = db.shared();
    let repo = EventGroupsRepo::new(&shared);
    let members = view.members();
    let groups = repo.groups_for_events(&members)?;
    // Without what you kept apart first: that can only find more.
    if view.meetings_to_group(&groups, &[]).is_empty() {
        return Ok(groups);
    }
    let declines = match repo.declined_suggestions() {
        Ok(declines) => declines,
        Err(err) => {
            tracing::warn!(
                ?err,
                "what is kept apart cannot be read; no meeting is grouped"
            );
            return Ok(groups);
        }
    };
    let links = EventLinks::new(db, event_log);
    let mut made = false;
    for (meeting, event) in view.meetings_to_group(&groups, &declines) {
        match links.group(&[member(meeting), member(event)]) {
            Ok(_) => made = true,
            Err(err) => tracing::warn!(
                calendar_id = %event.calendar_id,
                ?err,
                "a meeting could not be grouped with its appointment",
            ),
        }
    }
    if made {
        repo.groups_for_events(&members)
    } else {
        Ok(groups)
    }
}

fn member(event: &Event) -> NewMember {
    NewMember {
        calendar_id: event.calendar_id.clone(),
        event_id: series_master_id(&event.id).to_owned(),
        title: event.title.clone(),
        starts_at: event.start.to_rfc3339(),
    }
}
