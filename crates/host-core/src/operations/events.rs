//! The changes of events that wait. What is the same for every item is
//! [`super::items`]' and the runner's.
//!
//! An event that waits has nobody else in it ([`event_change::can_wait`]). Before it
//! goes out only it is read, not its calendar, so "not in the store" says nothing
//! before that: the store may hold no more than some months of a calendar.

use cal_core::event_change::{self, EventChange, EventPart};
use cal_core::operation::PendingMark;
use cal_core::{Error, Event, ItemRef};
use rusqlite::Connection;

use super::journal::Operation;
use super::runner::{deleted, Adapters, Sending};
use super::{Operations, PendingEdit, PendingWhat, Waits};
use crate::cache::{
    drop_event, event_key, event_row, has_occurrences_apart, put_event, CacheStore, SyncScope,
};
use crate::calendar_facts;
use crate::db::DbResult;
use crate::event_links::EventLinks;
use crate::event_write;

impl Waits for Event {
    fn row(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<Option<Self>> {
        event_row(c, account, list, id)
    }

    /// A changed occurrence that became an event of its own answers as that.
    fn put_row(&self, c: &Connection, account: &str, list: &str, id: &str) -> DbResult<()> {
        if event_key(id) != event_key(&self.id) {
            drop_event(c, account, list, id)?;
        }
        put_event(c, account, list, self)
    }

    fn drop_row(c: &Connection, account: &str, list: &str, id: &str) -> DbResult<()> {
        drop_event(c, account, list, id)
    }

    fn can_wait(
        c: &Connection,
        (account, list): (&str, &str),
        row: &Self,
        edit: Option<(&Self, &[EventPart])>,
    ) -> DbResult<bool> {
        let apart = has_occurrences_apart(c, account, list, &row.id)?;
        Ok(event_change::can_wait(row, edit, apart))
    }

    async fn reread(
        cache: &CacheStore,
        adapters: &Adapters,
        op: &Operation<EventChange>,
    ) -> cal_core::Result<DbResult<Option<bool>>> {
        let ext = adapters.events()?;
        // One this build cannot read waits for you.
        let Some(change) = &op.change else {
            return Ok(Ok(Some(false)));
        };
        let (account, calendar) = (op.account.as_str(), op.list.as_str());
        let generation = cache.refresh_generation(account, SyncScope::Events, calendar);
        let rows = match ext.get_series_rows(&change.base).await {
            Ok(rows) => rows,
            Err(Error::NotFound(_)) => Vec::new(),
            Err(err) => return Err(err),
        };
        let id = &change.base.id;
        Ok(cache.keep_event_if_current(account, calendar, id, &rows, generation))
    }

    async fn send(
        cache: &CacheStore,
        adapters: &Adapters,
        account: &str,
        sending: Sending<Self>,
    ) -> cal_core::Result<Option<Self>> {
        let ext = adapters.events()?;
        let Sending {
            kind,
            item: mut event,
            over,
        } = sending;
        if kind.is_deletion() {
            let item = ItemRef::new(&event.calendar_id, &event.id).seen_as(event.etag);
            return deleted(kind, ext.delete_event(&item, false).await);
        }
        // Held over the request, as for a save by hand.
        let calendar = event.calendar_id.clone();
        let _write = event_write::guard_update(cache, account, &calendar, &mut event);
        event_write::tell_what_changed(&mut event, over.as_ref(), true);
        let saved = ext.update_event(event).await?;
        cache.note_own_save(account, over.clone(), over.as_ref(), &saved);
        Ok(Some(saved))
    }

    /// A series that has changed or deleted occurrences by now is not moved: nobody
    /// asked you what becomes of those.
    fn speaks_against(
        c: &Connection,
        op: &Operation<EventChange>,
        row: &Self,
    ) -> DbResult<Option<Error>> {
        let Some((change, target)) = op.change.as_ref().and_then(|change| {
            let target = change.target.as_ref()?;
            Some((change, target))
        }) else {
            return Ok(None);
        };
        let mut left = change.fields.clone();
        left.retain(|part| !part.same(row, target));
        let apart = has_occurrences_apart(c, &op.account, &op.list, &row.id)?;
        let moves = event_change::moves_kept_occurrences(row, &left, apart);
        let why = "the series has changed or deleted occurrences by now";
        Ok(moves.then(|| Error::Conflict(why.into())))
    }

    fn is_over(operations: &Operations, list: &str, id: &str, row: Option<&Self>) {
        let links = EventLinks::new(&operations.db, &operations.event_log);
        let Some(saved) = row else {
            links.forget(list, id);
            return;
        };
        links.saved(list, id, None, saved);
        if calendar_facts::stores_colours(&operations.registry, &operations.cache, list) {
            calendar_facts::forget_colour(&operations.db.shared(), &saved.id);
        }
    }

    fn marked(self, pending: Option<PendingMark>) -> Self {
        Self { pending, ..self }
    }

    fn what(edit: PendingEdit<Self, EventPart>) -> PendingWhat {
        PendingWhat::Event(Box::new(edit))
    }

    /// As a save by hand goes out ([`crate::event_versions`]).
    fn unversioned(self) -> Option<Self> {
        Some(Self { etag: None, ..self })
    }
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
