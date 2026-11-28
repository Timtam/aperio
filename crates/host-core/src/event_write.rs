//! The host's guard in front of every event write (decisions 67a, 70a, 71a,
//! 72a and 106).
//!
//! The rules live in `cal_core::attendee` and `cal_core::event_diff`; this
//! module only feeds them what a host has and a frontend does not: the event as
//! the cache last read it, and whether the cache has been read from the
//! provider since this app last wrote there — which the ticket it hands out
//! keeps true while the write is in flight. Both hosts, the desktop commands
//! and the mobile `Host`, call it before any adapter or the local store sees an
//! event, so neither can forget a path the other covers.

use cal_core::{Calendar, Event, NewEvent};

use crate::cache::CacheStore;

/// An event write in progress, from the guard until the host drops it
/// (decision 106). While it is held, and after it ends however it ends, no
/// cached row of that calendar counts as the copy an editor opened until a
/// refresh has read the calendar again ([`CacheStore::events_proven`]). Hold
/// it across the adapter call: `let _write = guard_update(..)`. `let _ = ..`
/// would drop it at once.
#[must_use = "the write is fenced only while the ticket is held"]
pub struct EventWriteTicket {
    cache: CacheStore,
    account: String,
    calendar: String,
    held_id: Option<String>,
}

impl EventWriteTicket {
    /// The id of the cached row the guard compared the write with, where the
    /// cache held one. It can differ from the id the write was sent under:
    /// an editor opened before a refresh re-minted the id (Exchange folds a
    /// ChangeKey into it) still sends the old one, and the cache finds the row
    /// by its item (`CacheStore::read_event`). Whoever follows the saved
    /// event to a new id follows this one too.
    pub fn held_id(&self) -> Option<&str> {
        self.held_id.as_deref()
    }
}

impl Drop for EventWriteTicket {
    fn drop(&mut self) {
        self.cache.end_event_write(&self.account, &self.calendar);
    }
}

/// Before an update. The organizer leaves the invitees, a send intent survives
/// only for an event the account organizes with someone else invited, and the
/// adapter is told to leave the provider's attendee list alone when the edit
/// did not change who is invited.
///
/// `read_calendar` is the calendar the event was read from: on a move to
/// another calendar, the one it leaves. The cache does not hold local events,
/// so for those there is nothing to compare with and the list is written as
/// always.
///
/// And the fields the edit left exactly as that copy has them are marked kept
/// (decision 106), so an adapter that writes field by field leaves them as the
/// provider has them — only while every cached row of the calendar was read
/// from the provider after this app's last write there
/// ([`CacheStore::events_proven`]). A write only marks the cache stale and
/// leaves the rows, so until the next refresh a row is the one from BEFORE that
/// write, and an edit rebuilt from it — a split's restore, a revert, a meeting
/// link removed right after it was added — would look untouched field by field
/// and never be written. The proof is asked before the row is read, so a
/// refresh landing in between can only make the row newer, never older.
///
/// A series whose repeat the edit removed is marked so
/// ([`Event::clear_recurrence`], decision 280) when that copy had one and is
/// the version the edit was made from: an adapter that leaves out a missing
/// rule then sends its delete value, and only then.
///
/// Returns the write's ticket: the host holds it across the adapter call.
pub fn guard_update(
    cache: &CacheStore,
    account: &str,
    read_calendar: &str,
    event: &mut Event,
) -> EventWriteTicket {
    let proven = cache.events_proven(account, read_calendar);
    let read = match cache.read_event(account, read_calendar, &event.id) {
        Ok(read) => read,
        Err(err) => {
            tracing::warn!(?err, event_id = %event.id, "reading the cached event for the write guard failed");
            None
        }
    };
    cal_core::attendee::guard_update(event, read.as_ref());
    // Always assigned, never merged: an event that comes back from a save and
    // is sent again must not carry an old list in.
    event.keep_fields = cal_core::event_diff::kept_fields(event, read.as_ref(), proven);
    // Assigned the same way: the repeat is removed only from the version the
    // edit was made from (decision 280).
    event.clear_recurrence = cal_core::event_diff::clears_recurrence(event, read.as_ref());
    // Begun only now, so this write's own ticket never disproves the copy it
    // was just compared with.
    cache.begin_event_write(account, read_calendar);
    EventWriteTicket {
        cache: cache.clone(),
        account: account.to_string(),
        calendar: read_calendar.to_string(),
        held_id: read.map(|read| read.id),
    }
}

/// Before a create: see `cal_core::attendee::guard_create`.
pub fn guard_create(event: &mut NewEvent) {
    cal_core::attendee::guard_create(event);
}

/// Before the create of a meeting whose invitations the user sends as a
/// file (DESIGN-invitation-file.md). Only where the calendar offers it: a
/// calendar that is not in `calendars`, or does not offer it, keeps the
/// provider's way, so a provider that cannot keep quiet is never told it
/// should. Where it does, the meeting gets its iCalendar UID now, which the
/// file carries from the first invitation on: one Aperio mints where the
/// calendar keeps the UID a create gives it (`Calendar::keeps_uid`:
/// Exchange, CalDAV, local), as Exchange and a local calendar would have none
/// to hand back. Google answers with its own.
pub fn guard_invites_by_file(event: &mut NewEvent, calendars: &[Calendar], calendar_id: &str) {
    if !event.invites_by_file {
        return;
    }
    let Some(calendar) = calendars
        .iter()
        .find(|c| c.id == calendar_id && c.invites_by_file)
    else {
        event.invites_by_file = false;
        return;
    };
    let has_uid = event
        .uid_to_keep
        .as_deref()
        .is_some_and(|uid| !uid.trim().is_empty());
    if calendar.keeps_uid && !has_uid {
        event.uid_to_keep = Some(format!("{}@aperio", uuid::Uuid::new_v4()));
    }
}

/// Before the create of an imported invitation: see
/// `cal_core::attendee::guard_invitation_import`. `calendars` is the listing
/// the target calendar is in; one that is not there keeps nothing, the way in
/// which nobody is told anything.
pub fn guard_invitation_import(event: &mut NewEvent, calendars: &[Calendar], calendar_id: &str) {
    let import = calendars
        .iter()
        .find(|c| c.id == calendar_id)
        .map(|c| c.invitation_import)
        .unwrap_or_default();
    cal_core::attendee::guard_invitation_import(event, import);
}
