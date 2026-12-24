//! Changing and deleting an event that exists: the one write path of both
//! hosts.
//!
//! A local event is written in the local store and told to the user's other
//! devices through the sync log. An external one goes to its provider, which
//! brings it to the other devices itself; what the cache holds of its calendar
//! counts as old from then on, whether the write succeeded or not, because one
//! that failed may have landed in part (decision 277).

use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::event_diff::laid_over_in_store;
use cal_core::{CalendarFeature, Error, Event, ItemRef};
use chrono::{DateTime, Utc};
use plugin_core::PluginManager;
use sync_core::{EventPayload, IdPayload, SyncEvent};

use crate::builtin_adapters::takes_changed_occurrences;
use crate::cache::{CacheStore, SyncScope};
use crate::calendar_facts;
use crate::db::DbHandle;
use crate::event_links::EventLinks;
use crate::event_log::EventLogWriter;
use crate::event_versions;
use crate::event_write::{self, EventWriteTicket};
use crate::invitation_mail::provider_may_cancel;
use crate::registry::{calendar_not_routable, AdapterRegistry, LOCAL_ID};
use crate::write_notice::WriteNotice;

/// What an event's write needs from its host.
pub struct EventWriteHost<'a> {
    pub local: &'a LocalAdapter,
    pub registry: &'a AdapterRegistry,
    pub cache: &'a CacheStore,
    pub db: &'a DbHandle,
    pub plugins: &'a PluginManager,
    pub event_log: &'a EventLogWriter,
    pub notice: &'a dyn WriteNotice,
}

impl<'a> EventWriteHost<'a> {
    /// The account a calendar belongs to; an unknown calendar is a local one.
    fn account_of(&self, calendar_id: &str) -> String {
        self.registry
            .account_for_calendar(calendar_id)
            .unwrap_or_else(|| LOCAL_ID.to_string())
    }

    /// The adapter of an external account, or the error for a calendar no live
    /// adapter serves (an account removed while the editor was open), in words
    /// both shells hand on.
    fn external(
        &self,
        account: &str,
        calendar_id: &str,
    ) -> cal_core::Result<Arc<dyn CalendarFeature>> {
        self.registry
            .calendar_adapter(account)
            .ok_or_else(|| calendar_not_routable(calendar_id))
    }

    fn links(&self) -> EventLinks<'a> {
        EventLinks::new(self.db, self.event_log)
    }

    fn log_updated(&self, event: &Event) {
        if let Ok(fields) = serde_json::to_value(event) {
            self.event_log.append(SyncEvent::EventUpdated(EventPayload {
                id: event.id.clone(),
                fields,
            }));
        }
    }

    fn log_deleted(&self, id: &str) {
        self.event_log
            .append(SyncEvent::EventDeleted(IdPayload { id: id.to_string() }));
    }

    /// A calendar was written, or may have been: the next read and the next
    /// reminder scan ask its provider what it holds. Nothing for a local one.
    fn read_again(&self, account: &str, calendar_id: &str) {
        if account != LOCAL_ID {
            let _ = self
                .cache
                .invalidate(account, SyncScope::Events, calendar_id);
            self.notice.external_calendar_written(calendar_id);
        }
    }
}

/// An edited event to save.
pub struct EventSave {
    pub event: Event,
    /// The calendar the event was read from: where it differs from the event's
    /// calendar, the save is a move to that calendar (the editor's calendar
    /// picker doubles as "move to another calendar").
    pub previous_calendar_id: Option<String>,
    /// The event as the user opened it, from a surface that held it a while: a
    /// change of somebody else's may have been read since, and then the cache no
    /// longer has the copy the edit was made from ([`crate::event_versions`]).
    pub before: Option<Event>,
    /// The changed occurrences of a series this save moves into a calendar that
    /// takes them with it, for its create there; where the provider moves the
    /// series itself they go along with it. Empty for every other save.
    pub changed_occurrences: Vec<Event>,
}

/// A save under way, past the guards every one of them asks.
struct Guarded {
    event: Event,
    before: Option<Event>,
    /// Held until the save returns, however it returns: while it is, and after,
    /// no cached row of the calendar the event was read from counts as an opened
    /// copy until a refresh has read it again (decision 106).
    write: EventWriteTicket,
    /// Whether the event's calendar stores its colour itself.
    stores_colour: bool,
}

/// Save an edited event.
///
/// Before anything reaches a store: the organizer is never an invitee, only an
/// event the account organizes may notify, and a list the edit did not change
/// stays as the provider has it (decisions 67a, 70a, 71a) — compared with the
/// event as read, in the calendar it was read from.
///
/// A local event another device changed meanwhile is saved over that
/// ([`over_the_stored`]).
///
/// - In place, the save goes to the store, or to the provider, laid over what
///   somebody else changed there meanwhile ([`update_in_place`]).
/// - A move between two local calendars is one `UPDATE` ([`move_locally`]).
/// - Within one account a meeting invited by file moves as the provider moves
///   it ([`move_at_provider`]).
/// - Any other move creates the event at the target and then deletes the
///   original ([`copy_and_delete`]). Saved in place instead, it would ask the
///   target for a resource it does not have, under the version of the old one:
///   iCloud answers 412, which reads as a conflict, and the move silently fails.
pub async fn update_event(host: &EventWriteHost<'_>, save: EventSave) -> cal_core::Result<Event> {
    let EventSave {
        mut event,
        previous_calendar_id,
        before,
        changed_occurrences: changed,
    } = save;
    let target = host.account_of(&event.calendar_id);
    event_write::guard_changed_occurrences(event.recurrence.as_ref(), &changed, || {
        takes_changed_occurrences(host.plugins, &host.db.shared(), &target)
    })?;
    let previous = previous_calendar_id.filter(|previous| *previous != event.calendar_id);
    let read_from = previous
        .clone()
        .unwrap_or_else(|| event.calendar_id.clone());
    let source = host.account_of(&read_from);
    if source == LOCAL_ID {
        event = over_the_stored(host, event, before.as_ref())?;
    }
    let write = event_write::guard_update(host.cache, &source, &read_from, &mut event);
    let stores_colour = calendar_facts::send_colour(
        host.local,
        host.registry,
        host.cache,
        &event.calendar_id,
        event.color_label.as_ref(),
        &mut event.color_hex,
    )?;
    let save = Guarded {
        event,
        before,
        write,
        stores_colour,
    };
    let Some(previous) = previous else {
        return update_in_place(host, save, &target).await;
    };
    if source == LOCAL_ID && target == LOCAL_ID {
        return move_locally(host, save.event, &previous).await;
    }
    if source == target {
        if let Some(moved) = move_at_provider(host, &save, &previous, &source).await? {
            return Ok(moved);
        }
    }
    copy_and_delete(host, save, changed, (&previous, &source), &target).await
}

/// `edit` of a local event, made from the copy `opened`, over the event as the store
/// has it now: a sync may have brought another device's change since.
fn over_the_stored(
    host: &EventWriteHost<'_>,
    edit: Event,
    opened: Option<&Event>,
) -> cal_core::Result<Event> {
    let Some(opened) = opened else {
        return Ok(edit);
    };
    let stored = host.local.get_event_by_id(&edit.id)?;
    let Some(now) = stored.filter(|now| now.updated_at != opened.updated_at) else {
        return Ok(edit);
    };
    laid_over_in_store(&edit, opened, &now)
        .ok_or_else(|| Error::Conflict("another device changed the event meanwhile".into()))
}

/// A save that leaves the event in its calendar.
async fn update_in_place(
    host: &EventWriteHost<'_>,
    save: Guarded,
    account: &str,
) -> cal_core::Result<Event> {
    let Guarded {
        event,
        before,
        write,
        stores_colour,
    } = save;
    // The id as sent: a provider may hand the event back under a new one
    // (Exchange folds its ChangeKey into the id), and the grouping follows.
    // Left on the old one until a view healed it, a group dialog left open
    // would offer a copy that cannot be found.
    let sent = event.id.clone();
    if account == LOCAL_ID {
        let updated = host.local.update_event(event).await?;
        let calendar = &updated.calendar_id;
        host.links()
            .saved(calendar, &sent, write.held_id(), &updated);
        host.log_updated(&updated);
        host.notice.changed();
        return Ok(updated);
    }
    let ext = host.external(account, &event.calendar_id)?;
    let calendar = event.calendar_id.clone();
    let copies = before.into_iter().chain(write.held().cloned());
    let saved = event_versions::save(ext.as_ref(), host.cache, account, event, copies).await;
    let updated = match saved {
        Ok(updated) => updated,
        Err(err) => {
            // An occurrence detached into a single whose old exception stayed,
            // say (decision 277).
            host.read_again(account, &calendar);
            host.notice.changed();
            return Err(err);
        }
    };
    if stores_colour {
        calendar_facts::forget_colour(&host.db.shared(), &updated.id);
    }
    let calendar = &updated.calendar_id;
    host.links()
        .saved(calendar, &sent, write.held_id(), &updated);
    // The snapshot holds the series under the id the save was sent with; served
    // as it is, the next read would show the event under an id that no longer
    // exists and heal the member back onto it.
    let through = host.cache.write_through_renamed_series(
        account,
        calendar,
        &sent,
        write.held_id(),
        &updated,
    );
    if let Err(err) = through {
        tracing::warn!(?err, "could not write the saved event through to the cache");
    }
    host.read_again(account, calendar);
    host.notice.changed();
    Ok(updated)
}

/// A move between two local calendars: one `UPDATE`, and so one `EventUpdated`
/// with the full row.
async fn move_locally(
    host: &EventWriteHost<'_>,
    event: Event,
    previous: &str,
) -> cal_core::Result<Event> {
    let updated = host.local.update_event(event).await?;
    let to = (updated.calendar_id.as_str(), updated.id.as_str());
    host.links().moved(previous, &updated.id, None, to);
    host.log_updated(&updated);
    host.notice.changed();
    Ok(updated)
}

/// A move within one account as its provider makes it, where a re-create would
/// lose what matters: a meeting invited by file, as the save asks or as it is
/// stored, keeps the UID its guests know it by (DESIGN-invitation-file.md).
/// `None`: not such a move, or the provider cannot, and nothing was written.
async fn move_at_provider(
    host: &EventWriteHost<'_>,
    save: &Guarded,
    previous: &str,
    account: &str,
) -> cal_core::Result<Option<Event>> {
    let event = &save.event;
    let Some(ext) = host.registry.calendar_adapter(account) else {
        return Ok(None);
    };
    // Both ends, whatever came of it: a move may have landed in part.
    let written = || {
        host.read_again(account, previous);
        host.read_again(account, &event.calendar_id);
        host.notice.changed();
    };
    let by_file = save.write.stored_by_file();
    let landed = match event_write::move_by_provider(ext.as_ref(), event, previous, by_file).await {
        Ok(Some(landed)) => landed,
        Ok(None) => return Ok(None),
        Err(err) => {
            written();
            return Err(err);
        }
    };
    // What is keyed by the old id follows at once, to where the event now lies,
    // whether or not it could be read back there: the move stands whatever
    // comes next.
    let at = (landed.calendar_id.as_str(), landed.id.as_str());
    host.links()
        .moved(previous, &event.id, save.write.held_id(), at);
    let saved = match landed.event {
        Some(read) => event_write::write_edit_after_move(ext.as_ref(), event, read).await,
        None => {
            tracing::warn!(
                error = landed.read_error.as_ref().map(tracing::field::display),
                "the moved event could not be read back"
            );
            // The read's own error: busy as busy, any other in words.
            Err(Error::read_back_failed(landed.read_error.as_ref()))
        }
    };
    written();
    let saved = saved?;
    if saved.id != landed.id {
        host.links().saved_after_move(at, &saved);
    }
    if save.stores_colour {
        calendar_facts::forget_colour(&host.db.shared(), &saved.id);
    }
    Ok(Some(saved))
}

/// A move with at least one external side, across providers too. The event is
/// created at the target FIRST, so a move that fails halfway leaves two rather
/// than none. The original's delete is best effort: the event stands at the
/// target by then, and an error would invite moving it again. A busy provider
/// that kept the original is said on the returned row (`original_left_in`,
/// decision 277), never in the sync log.
///
/// `from` is the calendar the event leaves and its account.
async fn copy_and_delete(
    host: &EventWriteHost<'_>,
    save: Guarded,
    changed: Vec<Event>,
    from: (&str, &str),
    target: &str,
) -> cal_core::Result<Event> {
    let Guarded { event, write, .. } = save;
    let (previous, source) = from;
    let calendar = event.calendar_id.as_str();
    let mut copy = event_write::event_at_target(&event, changed, source != target);
    event_write::guard_create(&mut copy);
    calendar_facts::guard_invitations(&mut copy, host.local, host.registry, host.cache, calendar)?;
    // A copy in another calendar of somebody else's meeting invites nobody
    // (81b).
    cal_core::attendee::invitees_of_moved_copy(&mut copy);
    let mut created = if target == LOCAL_ID {
        host.local.create_event(calendar, copy).await?
    } else {
        let ext = host.external(target, calendar)?;
        match ext.create_event(calendar, copy).await {
            Ok(created) => created,
            Err(err) => {
                // It may still have written at the target (decisions 203, 210);
                // the source is untouched.
                let _ = host.cache.invalidate_after_create(target, calendar);
                host.notice.external_calendar_written(calendar);
                host.notice.changed();
                return Err(err);
            }
        }
    };
    // The copy lives under an id of its own. Before the original goes, so that
    // nothing takes the event for a deleted one in between.
    let to = (calendar, created.id.as_str());
    host.links().moved(previous, &event.id, write.held_id(), to);
    // A move is no cancellation: nobody is mailed. Nor does it name a version: the
    // event stands at the target by now, and an original kept for a change made
    // meanwhile would stand beside it.
    let original = ItemRef::new(previous, &event.id);
    let deleted = if source == LOCAL_ID {
        host.local.delete_event(&original, false).await
    } else {
        match host.registry.calendar_adapter(source) {
            Some(ext) => ext.delete_event(&original, false).await,
            // Its account went while the editor was open: there is nothing left
            // to clean up.
            None => Ok(()),
        }
    };
    if let Err(err) = &deleted {
        tracing::warn!(
            event_id = %event.id,
            source = %previous,
            target = %calendar,
            %err,
            "delete from source calendar failed after move; duplicate may exist",
        );
    }
    // Each LOCAL side tells the other devices its own half; a provider brings
    // them the rest.
    if target == LOCAL_ID {
        if let Ok(fields) = serde_json::to_value(&created) {
            host.event_log.append(SyncEvent::EventCreated(EventPayload {
                id: created.id.clone(),
                fields,
            }));
        }
    }
    if source == LOCAL_ID {
        host.log_deleted(&event.id);
    }
    host.read_again(target, calendar);
    host.read_again(source, previous);
    host.notice.changed();
    if crate::moves::original_kept(&deleted) {
        created.original_left_in = Some(previous.to_string());
    }
    Ok(created)
}

/// Delete an event, or one occurrence of a series its provider holds as a row of
/// its own. `calendar_id` says whose it is; without one it is the local store's.
/// `send_cancellations`: the organizer asked the provider to tell the guests,
/// which it never does for a meeting invited by file ([`provider_may_cancel`]).
pub async fn delete_event(
    host: &EventWriteHost<'_>,
    id: &str,
    calendar_id: Option<&str>,
    send_cancellations: bool,
) -> cal_core::Result<()> {
    let account = calendar_id.map_or_else(|| LOCAL_ID.to_string(), |c| host.account_of(c));
    match calendar_id.filter(|_| account != LOCAL_ID) {
        None => {
            let event = ItemRef::new(calendar_id.unwrap_or(LOCAL_ID), id);
            // A local event has nobody to tell.
            host.local.delete_event(&event, false).await?;
            host.log_deleted(id);
        }
        Some(calendar) => {
            let ext = host.external(&account, calendar)?;
            let tell = provider_may_cancel(host.cache, &account, calendar, id, send_cancellations);
            let deleted =
                event_versions::delete(ext.as_ref(), host.cache, &account, calendar, id, tell)
                    .await;
            // Failed or not: its answer may have been lost, or a meeting cancelled
            // before its DELETE failed (decision 277).
            host.read_again(&account, calendar);
            if let Err(err) = deleted {
                host.notice.changed();
                return Err(err);
            }
        }
    }
    if let Some(calendar) = calendar_id {
        host.links().forget(calendar, id);
    }
    host.notice.changed();
    Ok(())
}

/// Take one occurrence out of a series ("only this one"): its slot joins the
/// series' exceptions, the series itself stays as it is. `send_cancellations`
/// as for [`delete_event`]. It names no version: nothing of what somebody else
/// changed goes with it.
pub async fn skip_occurrence(
    host: &EventWriteHost<'_>,
    id: &str,
    occurrence: DateTime<Utc>,
    calendar_id: &str,
    send_cancellations: bool,
) -> cal_core::Result<()> {
    let account = host.account_of(calendar_id);
    if account == LOCAL_ID {
        host.local.add_event_exdate(id, occurrence)?;
        // The exception rewrote the series: the other devices are told the row
        // as it now is.
        if let Ok(Some(series)) = host.local.get_event_by_id(id) {
            host.log_updated(&series);
        }
        host.notice.changed();
        return Ok(());
    }
    let ext = host.external(&account, calendar_id)?;
    let tell = provider_may_cancel(host.cache, &account, calendar_id, id, send_cancellations);
    let series = ItemRef::new(calendar_id, id);
    let skipped = ext.add_event_exdate(&series, occurrence, tell).await;
    // Failed or not: a skip whose answer was lost may have landed (decision
    // 277).
    host.read_again(&account, calendar_id);
    host.notice.changed();
    skipped
}

#[cfg(test)]
#[path = "event_save_tests.rs"]
mod tests;
