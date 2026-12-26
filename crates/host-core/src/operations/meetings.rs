//! The meeting of an event that is gone goes too, where that was asked for as the event was
//! deleted ([`crate::meetings::MeetingsRepo::goes_along`]). Only then, so a deletion that is
//! turned away leaves the event with its meeting. What cannot arrive at once waits like any
//! other change: a meeting nobody takes down stands in the calendars of its guests.

use std::sync::Arc;

use cal_core::attendee::MailTo;
use cal_core::booked_meeting::{BookedMeeting, MeetingField};
use cal_core::operation::{Change, OperationKind, OperationState, PendingMark, Subject};
use rusqlite::Connection;
use vc_core::MeetingRemoval;

use super::journal::{self, Operation};
use super::list::{PendingEdit, PendingWhat};
use super::runner::{Adapters, Sending};
use super::{links, Note, Operations, Run, Waits};
use crate::account_gate::now_ms;
use crate::cache::{CacheStore, SyncScope};
use crate::db::DbResult;
use crate::event_meetings::take_down;
use crate::meetings::{booked, takes_along, unbooked};
use crate::vc_calendar;

impl Waits for BookedMeeting {
    fn row(c: &Connection, account: &str, _list: &str, id: &str) -> DbResult<Option<Self>> {
        booked(c, account, id)
    }

    /// None is created here.
    fn rows_like(_c: &Connection, _place: (&str, &str), _item: &Self) -> DbResult<Vec<Self>> {
        Ok(Vec::new())
    }

    fn created(
        _c: &Connection,
        _account: &str,
        _list: &str,
        _created: &str,
    ) -> DbResult<Option<Self>> {
        Ok(None)
    }

    /// It is written down until it is gone.
    fn put_row(&self, _c: &Connection, _account: &str, _list: &str, _id: &str) -> DbResult<()> {
        Ok(())
    }

    fn drop_row(c: &Connection, account: &str, _list: &str, id: &str) -> DbResult<()> {
        unbooked(c, account, id)
    }

    /// Nothing of it is compared: it goes whatever it has become.
    async fn reread(
        _cache: &CacheStore,
        _adapters: &Adapters,
        _op: &Operation<Change<Self>>,
    ) -> cal_core::Result<DbResult<Option<bool>>> {
        Ok(Ok(Some(false)))
    }

    async fn send(
        _cache: &CacheStore,
        adapters: &Adapters,
        _account: &str,
        sending: Sending<Self>,
    ) -> cal_core::Result<Option<Self>> {
        let removal = MeetingRemoval::new(sending.item.id, sending.tells);
        take_down(adapters.meetings()?, removal).await?;
        Ok(None)
    }

    /// Its service mails the guests where nobody else tells them.
    fn mailed(
        _c: &Connection,
        _op: &Operation<Change<Self>>,
        _row: &Self,
        _edit: Option<&Self>,
        tells: bool,
    ) -> DbResult<Option<MailTo>> {
        Ok(tells.then_some(MailTo::Guests))
    }

    /// The calendar that lists the account's meetings showed it.
    fn is_over(
        operations: &Operations,
        _kind: OperationKind,
        (account, list): (&str, &str),
        _id: &str,
        _row: Option<&Self>,
    ) {
        let _ = operations
            .cache
            .invalidate(account, SyncScope::Events, list);
    }

    fn marked(self, _pending: Option<PendingMark>) -> Self {
        self
    }

    fn that_was(self, _name: &str) -> Self {
        self
    }

    fn what(edit: PendingEdit<Self, MeetingField>) -> PendingWhat {
        PendingWhat::Meeting(Box::new(edit))
    }
}

/// The deletion of a meeting, as it was put into the queue.
struct Kept {
    account: String,
    op: String,
}

impl Operations {
    /// The event `id` of `calendar` was deleted at once, as you asked. Its meeting goes at
    /// once too, where nothing holds its account; the event is gone either way.
    pub(crate) async fn meeting_goes(self: &Arc<Self>, calendar: &str, id: &str) {
        let Some(kept) = self.keep_meeting(calendar, id) else {
            return;
        };
        if self.goes_at_once(&kept.account) {
            // With the deletion you agreed to the mail, and it is said here what became of it.
            let _asked = Note::take(&self.asked, vec![kept.op.clone()]);
            let _agreed = Note::take(&self.agreed, vec![kept.op.clone()]);
            self.run(Run::Operation(kept.op.clone())).await;
            self.meeting_went(&kept.op);
        }
        self.list_changed();
        self.wake.notify_one();
    }

    /// The deletion of the event `id` of `calendar` waited, and arrived now.
    pub(super) fn meeting_follows(&self, calendar: &str, id: &str) {
        if self.keep_meeting(calendar, id).is_some() {
            self.list_changed();
            self.wake.notify_one();
        }
    }

    /// New events you deleted are not to come any more, though something of them had gone out
    /// already. So their meetings go now.
    pub(super) fn meetings_follow(&self) {
        let gone = self.db.with_read_conn(links::gone_with_their_meeting);
        let gone = gone.unwrap_or_else(|err| {
            tracing::warn!(%err, "whether a meeting goes with its event is unknown");
            Vec::new()
        });
        for (calendar, name) in gone {
            if self.keep_meeting(&calendar, &name).is_some() {
                self.wake.notify_one();
            }
        }
    }

    /// Put the deletion of the meeting the event `id` of `calendar` had into the queue,
    /// where it goes with the event.
    fn keep_meeting(&self, calendar: &str, id: &str) -> Option<Kept> {
        let now = now_ms();
        let kept = self.db.with_immediate_tx(|tx| {
            let Some((account, meeting, tells)) = takes_along(tx, (calendar, id))? else {
                return Ok(None);
            };
            let list = vc_calendar::calendar_id_for(&account);
            let key = BookedMeeting::key(tx, (&account, &list), &meeting.id)?;
            let waiting = journal::of_item::<Change<BookedMeeting>>(tx, &account, &list, &key)?;
            if waiting.iter().any(|op| op.state.is_open()) {
                return Ok(None);
            }
            let mut op = Operation::new(&account, &list, &key, Change::deletion(meeting), now);
            op.made_for = self.account_state(tx, &account)?;
            op.tells = tells;
            journal::put(tx, &op)?;
            Ok(Some(Kept { account, op: op.id }))
        });
        kept.unwrap_or_else(|err| {
            tracing::warn!(%err, "the meeting of a deleted event could not be put into the queue");
            None
        })
    }

    /// Whether nothing holds what is made to the meetings of `account`.
    fn goes_at_once(&self, account: &str) -> bool {
        let now = now_ms();
        let lane = self.db.with_read_conn(|c| journal::lane(c, account));
        self.told_to_wait(account, Subject::Meeting, now).is_none()
            && lane.is_ok_and(|lane| !lane.keeps_saves(now))
    }

    /// The deletion `op` went out with that of its event: nobody saw it wait, so it is
    /// no news that it arrived.
    fn meeting_went(&self, op: &str) {
        let done = self.db.with_immediate_tx(|tx| {
            let now = journal::get::<Change<BookedMeeting>>(tx, op)?;
            if now.is_some_and(|now| now.state == OperationState::Landed) {
                journal::remove(tx, op)?;
            }
            Ok(())
        });
        if let Err(err) = done {
            tracing::warn!(%err, "the deletion of a meeting stays in the list");
        }
    }
}
