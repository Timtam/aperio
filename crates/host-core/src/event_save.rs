//! Creating, changing and deleting an event: the one write path of both hosts.
//!
//! A local event is written in the local store and told to the user's other
//! devices through the sync log. An external one goes to its provider, which
//! brings it to the other devices itself; what the cache holds of its calendar
//! counts as old from then on, whether the write succeeded or not, because one
//! that failed may have landed in part (decision 277).
//!
//! What its provider cannot take now waits ([`Operations`]), and where guests would get
//! mail you are asked before it goes out. A change that cannot wait
//! ([`cal_core::event_change::can_wait`]) was made over those that do, so they go out
//! first: no guest hears of a time that is about to change.
//!
//! Your answer to an invitation goes the same way ([`answer_event`]).

use std::sync::Arc;

use adapter_local::LocalAdapter;
use cal_core::event_change::{answer, can_wait, is_another_to_answer, past_the_others, EventPart};
use cal_core::event_diff::{is_as_seen, laid_over_in_store};
use cal_core::operation::{is_leaving, is_own_name, Asked, Next, PendingMark, SavedBy, Subject};
use cal_core::{
    same_slot, AttendeeStatus, CalendarFeature, ColorLabelId, Error, Event, EventLocalReminders,
    EventRecurrence, ItemRef, Landed, NewEvent, OriginalDeletion, OriginalLeft, Reminder,
};
use chrono::{DateTime, Utc};
use plugin_core::PluginManager;
use serde::Deserialize;
use sync_core::{EventPayload, IdPayload, SyncEvent};
use sync_engine::{change_of, ConflictKind};

use crate::builtin_adapters::takes_changed_occurrences;
use crate::cache::{kept_series_rows, series_of, CacheStore, SyncScope};
use crate::calendar_facts::{self, Colour};
use crate::db::DbHandle;
use crate::event_links::EventLinks;
use crate::event_log::EventLogWriter;
use crate::event_reminders::EventRemindersRepo;
use crate::event_versions;
use crate::event_write::{self, EventWriteTicket};
use crate::invitation_mail::provider_may_cancel;
use crate::meetings::{bound_to, MeetingsRepo};
use crate::moves::original_left;
use crate::operations::{
    is_device_account, key_of_new, links, still_in, still_to_come, Along, Cut, ItemBegun, ItemSent,
    Meant, Operations, Replaces, Shown, Turn,
};
use crate::registry::{calendar_not_routable, AdapterRegistry, LOCAL_ID};
use crate::reminders::{apply_default_reminder_policy, date_of};
use crate::rsvp;
use crate::series_read::{of_series_named, rows_under, seen_otherwise, KeptSeries};
use crate::write_notice::WriteNotice;

mod detach;
mod split;

pub use detach::{detach_occurrence, Detach};
pub use split::{split_series, SeriesSplit, SeriesSplitOutcome};

/// What an event's write needs from its host.
pub struct EventWriteHost<'a> {
    pub local: &'a LocalAdapter,
    pub registry: &'a AdapterRegistry,
    pub cache: &'a CacheStore,
    pub db: &'a DbHandle,
    pub plugins: &'a PluginManager,
    pub event_log: &'a EventLogWriter,
    /// The changes that wait for their provider.
    pub operations: &'a Arc<Operations>,
    pub notice: &'a dyn WriteNotice,
}

/// `event` without what only the views say of it.
fn as_kept(event: Event) -> Event {
    Event {
        pending: None,
        was: None,
        ..event
    }
}

/// `copy`, from which an edit of the event `id` was made, as that event: where a surface
/// shows an occurrence from its series, it hands in the copy of the series.
fn as_named(copy: Event, id: &str) -> Event {
    match cal_core::split_override_id(id) {
        Ok(Some((_, slot))) if copy.recurrence.is_some() => date_of(&copy, slot),
        _ => copy,
    }
}

fn unread(err: crate::db::DbError) -> Error {
    Error::Internal(format!("the cached event could not be read: {err}"))
}

impl<'a> EventWriteHost<'a> {
    /// What of the series `series` of `account` with its changed occurrences `rows` is shown
    /// otherwise than its provider has it ([`seen_otherwise`]).
    fn seen_otherwise(
        &self,
        account: &str,
        series: &Event,
        rows: &[Event],
    ) -> cal_core::Result<Vec<Event>> {
        let shown = (self.cache).shown_series(account, series.clone(), rows.to_vec());
        let (shown, shown_rows) = shown.map_err(unread)?;
        Ok(seen_otherwise((series, rows), (&shown, &shown_rows)))
    }

    /// The account a calendar belongs to; an unknown calendar is a local one.
    pub(crate) fn account_of(&self, calendar_id: &str) -> String {
        self.registry
            .account_for_calendar(calendar_id)
            .unwrap_or_else(|| LOCAL_ID.to_string())
    }

    /// Whether what is written to the account goes to a provider, whose answer can get lost.
    pub(crate) fn has_provider(&self, account: &str) -> bool {
        account != LOCAL_ID && !self.operations.is_device_account(account)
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

    pub(crate) fn links(&self) -> EventLinks<'a> {
        EventLinks::new(self.db, self.event_log)
    }

    /// Tell the other devices what became of the local event `id`, which was `before` where that
    /// is known: as it is kept, for an edit says more than the row does.
    fn log_updated(&self, before: Option<&Event>, id: &str) {
        let change = self.local.get_event_by_id(id).and_then(|now| {
            now.map(|now| change_of(ConflictKind::Event, id, before, &now))
                .transpose()
        });
        match change {
            Ok(Some(change)) => self.event_log.append(SyncEvent::EventUpdated(change)),
            Ok(None) => {}
            Err(err) => tracing::warn!(%err, "the other devices do not hear of an edit"),
        }
    }

    fn log_created(&self, event: &Event) {
        if let Ok(fields) = serde_json::to_value(event) {
            self.event_log
                .append(SyncEvent::EventCreated(EventPayload::new(
                    event.id.clone(),
                    fields,
                )));
        }
    }

    /// Take `occurrence` out of the local series `id`. The exception rewrites the series:
    /// the other devices are told the row as it now is.
    fn skip_locally(&self, id: &str, occurrence: DateTime<Utc>) -> cal_core::Result<()> {
        let before = self.local.get_event_by_id(id)?;
        self.local.add_event_exdate(id, occurrence)?;
        self.log_updated(before.as_ref(), id);
        Ok(())
    }

    /// The series `id` on this device has an occurrence less, and so has its meeting.
    async fn meeting_of_local(&self, id: &str) {
        match self.local.get_event_by_id(id) {
            Ok(Some(series)) => self.operations.meeting_moves(&series).await,
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(%err, "the meeting of a series still has all its dates");
            }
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

    /// [`Self::turn_now`] for the event `id` of `calendar`, of which a copy is to be made. An
    /// error where a move of it was on its way until then, and took it away.
    async fn turn_of_what_stays(
        &self,
        account: &str,
        (calendar, id): (&str, &str),
    ) -> cal_core::Result<(String, Option<Turn>)> {
        let was_kept = self.is_kept(account, (calendar, id))?;
        let (now, turn) = self.turn_now(account, (calendar, id)).await;
        if was_kept && !is_own_name(&now) && !self.is_kept(account, (calendar, &now))? {
            return Err(moved_away());
        }
        Ok((now, turn))
    }

    /// Whether the store has the event `id` of `calendar`, and it is not on its way out.
    fn is_kept(&self, account: &str, (calendar, id): (&str, &str)) -> cal_core::Result<bool> {
        if account == LOCAL_ID {
            return Ok(self.local.get_event_by_id(id)?.is_some());
        }
        let held = self.cache.held_and_shown(account, calendar, id);
        let shown = held.map_err(unread)?.map(|(_, shown)| shown);
        Ok(shown.is_some_and(|shown| !is_leaving(shown.pending)))
    }

    /// The right to write the event `id`, or the series it is an occurrence of: no
    /// other change of it is on its way. One of this device may be on its way to a provider.
    async fn turn(&self, account: &str, id: &str) -> Option<Turn> {
        Some(self.operations.turn_of(Subject::Event, account, id).await)
    }

    /// The id the event `id` goes by now: one you created may stand by now.
    fn named_now(&self, account: &str, calendar: &str, id: &str) -> String {
        if account == LOCAL_ID {
            return id.to_owned();
        }
        let operations = self.operations;
        operations.named_now::<Event>(account, calendar, id)
    }

    /// [`Self::turn`], and [`Self::named_now`]: the event may have come to stand while its
    /// turn was waited for.
    async fn turn_now(
        &self,
        account: &str,
        (calendar, id): (&str, &str),
    ) -> (String, Option<Turn>) {
        let named = self.named_now(account, calendar, id);
        let turn = self.turn(account, &named).await;
        let again = self.named_now(account, calendar, &named);
        if again == named {
            return (named, turn);
        }
        drop(turn);
        let turn = self.turn(account, &again).await;
        (again, turn)
    }

    /// The event a save wrote lies under `to` now: [`calendar_facts::keep_colour`].
    fn keep_colour(&self, to: (&str, &str), colour: &Colour) {
        calendar_facts::keep_colour(self.registry, self.cache, &self.db.shared(), to, colour);
    }

    /// The event `made` was written anew, and with it the occurrences `apart` that wear a
    /// colour of their own.
    fn keep_colours(&self, made: &Event, colour: &Colour, apart: &[(String, Colour)]) {
        let calendar = made.calendar_id.as_str();
        self.keep_colour((calendar, &made.id), colour);
        for (occurrence, colour) in apart {
            let there = cal_core::split_override_id(occurrence).ok().flatten();
            let there = there.map(|(_, slot)| cal_core::override_id(&made.id, slot));
            if let Some(id) = there {
                self.keep_colour((calendar, &id), colour);
            }
        }
    }

    /// The colours that go to `calendar` with an event written anew, or that is changed,
    /// and with the occurrences it brings along: [`calendar_facts::send_colour`].
    fn send_colours(
        &self,
        calendar: &str,
        (label, hex): (Option<&ColorLabelId>, &mut Option<String>),
        apart: &mut [Event],
    ) -> cal_core::Result<()> {
        let (local, registry, cache) = (self.local, self.registry, self.cache);
        for row in apart {
            let (label, hex) = (row.color_label.as_ref(), &mut row.color_hex);
            calendar_facts::send_colour(local, registry, cache, calendar, label, hex)?;
        }
        calendar_facts::send_colour(local, registry, cache, calendar, label, hex)
    }

    /// The event `id` is gone, and the colour this device kept for it.
    fn forget_colour(&self, id: &str) {
        calendar_facts::forget_colour(&self.db.shared(), id);
    }

    /// The event `made` of another one stands: the private reminders of that are kept with
    /// it as well. It stands whatever becomes of this.
    fn keep_beside(&self, made: &Event, reminders: &[Reminder]) {
        let place = (made.calendar_id.as_str(), made.id.as_str());
        if reminders.is_empty() {
            return;
        }
        let (links, starts) = (self.links(), made.start.to_rfc3339());
        let set = links.set_reminders(place.0, place.1, reminders, &made.title, &starts);
        if let Err(err) = set {
            tracing::warn!(%err, "a new event is without its private reminders");
            return;
        }
        // A scan since the event was created read it without them.
        if self.account_of(place.0) != LOCAL_ID {
            self.notice.external_calendar_written(place.0);
        }
        self.notice.changed();
    }

    /// The private reminders `chosen` in the editor of `saved`, or of its series where that is
    /// an occurrence. `left`: the calendar and the id the same event had when it was opened.
    ///
    /// An emptied list is written where there was one: that is the decision, and a device
    /// that has not heard of it needs something to lose against. Nothing of it fails the
    /// save, which stands.
    pub(crate) fn keep_private(
        &self,
        saved: &Event,
        chosen: &[Reminder],
        left: Option<(&str, &str)>,
    ) {
        let place = (
            saved.calendar_id.as_str(),
            cal_core::series_master_id(&saved.id),
        );
        let shared = self.db.shared();
        let kept = |(calendar, id): (&str, &str)| {
            let row = EventRemindersRepo::new(&shared).get(calendar, id);
            row.unwrap_or_else(|err| {
                tracing::warn!(%err, "the private reminders of an event could not be read");
                None
            })
        };
        let left = left.filter(|left| *left != place && !is_own_name(left.1));
        let left = left.and_then(|left| Some((left, kept(left)?)));
        let left = left.filter(|(_, row)| !row.reminders.is_empty() || !row.title.is_empty());
        let stands = kept(place);
        let had = [left.as_ref().map(|(_, row)| row), stands.as_ref()];
        let had = had.into_iter().flatten().find(|row| !row.title.is_empty());
        let has_none = |row: &EventLocalReminders| row.reminders.is_empty();
        if chosen.is_empty() && had.is_none_or(has_none) {
            return;
        }
        let (title, starts) = match had {
            // The row is the series', whose title and start an occurrence does not say.
            Some(row) if saved.id != place.1 => (row.title.clone(), row.starts_at.clone()),
            _ => (saved.title.clone(), saved.start.to_rfc3339()),
        };
        let links = self.links();
        let mut set = links.set_reminders(place.0, place.1, chosen, &title, &starts);
        if let (Ok(_), Some(((calendar, id), _))) = (&set, left) {
            // Without a title it is not taken for another event of that one.
            set = links.set_reminders(calendar, id, &[], "", "");
        }
        if let Err(err) = set {
            tracing::warn!(%err, "the private reminders of an event could not be kept");
        }
        self.notice.reminders_changed();
    }

    /// The private reminders of a series, for an event made of it that nobody chose others
    /// for: under the name it has now, or under the one it was shown by.
    fn private_of(&self, calendar: &str, names: [&str; 2]) -> Vec<Reminder> {
        let shared = self.db.shared();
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

    /// Why nothing about the event `id` can go out: its provider does not have it yet.
    fn not_there_yet(&self, account: &str, (calendar, id): (&str, &str)) -> Option<Error> {
        let operations = self.operations;
        operations.not_there_yet::<Event>(account, calendar, id)
    }

    /// An error where the event `id` is not shown in `calendar` any more, as its copy, or
    /// that of its series, waits to take its place: whoever changes it still had it open, and
    /// the copy would know nothing of that.
    fn still_here(&self, account: &str, (calendar, id): (&str, &str)) -> cal_core::Result<()> {
        let is_away = |id| (self.operations).is_moved_away::<Event>(account, calendar, id);
        match is_away(id) || is_away(cal_core::series_master_id(id)) {
            true => Err(moved_away()),
            false => Ok(()),
        }
    }

    /// Whether the save `next` of the event `id` waits, is sent now and may wait where
    /// that fails, or is sent as ever. The phone's own calendar is at hand at any time, so
    /// nothing waits for it.
    fn begin(
        &self,
        account: &str,
        (calendar, id): (&str, &str),
        (next, how): (Next<Event>, Meant),
        before: Option<&Event>,
        may_wait: bool,
    ) -> cal_core::Result<ItemBegun<Event>> {
        let operations = self.operations;
        if may_wait && !operations.is_device_account(account) {
            return operations.begin_item(account, calendar, id, next, before, how);
        }
        Ok(ItemBegun::Goes {
            sent: operations.item_outside::<Event>(account, calendar, id, how.tells),
            edit: None,
        })
    }

    /// Whether changes wait that a write to the event `id` was made over: its own, for an
    /// occurrence those of its series, and for a series those of its occurrences. For one
    /// that `keeps` the event, new events that take the place of its occurrences too.
    fn waits(&self, account: &str, calendar: &str, id: &str, keeps: bool) -> bool {
        let operations = self.operations;
        operations.has_waiting::<Event>(account, calendar, id, keeps)
    }

    /// What the event or series `id` says about its changes that have not arrived.
    fn mark(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
    ) -> cal_core::Result<Option<PendingMark>> {
        let kept = self.cache.held_and_shown(account, calendar, id);
        Ok(kept.map_err(unread)?.and_then(|(_, shown)| shown.pending))
    }

    /// Why the event `id` is not in the store. An occurrence nobody deleted may take place
    /// at another time by now.
    fn missing(&self, account: &str, calendar: &str, id: &str) -> Error {
        let row = |id: &str| self.cache.read_event(account, calendar, id).ok().flatten();
        let moved = match cal_core::split_override_id(id) {
            Ok(Some((series, slot))) => {
                let skips = |series: &Event| {
                    let repeat = series.recurrence.as_ref();
                    repeat.is_some_and(|repeat| repeat.exceptions.contains(&slot))
                };
                row(id).is_none() && row(series).is_some_and(|series| !skips(&series))
            }
            _ => false,
        };
        match moved {
            true => {
                Error::Conflict("the series has other occurrences than it was shown with".into())
            }
            false => Error::NotFound(format!("the event '{id}' is gone")),
        }
    }

    /// Send what waits ([`Self::waits`]) now, before a write to the event `id` that
    /// cannot wait. With `keeps`, a save, its deletion is taken back instead. The event
    /// as it was shown until then, and as its provider has it now. Whoever asks does not
    /// hold its turn.
    async fn send_first(
        &self,
        account: &str,
        calendar: &str,
        id: &str,
        keeps: bool,
    ) -> cal_core::Result<(Event, Event)> {
        let copies = || {
            let copies = self.cache.held_and_shown(account, calendar, id);
            let missing = || self.missing(account, calendar, id);
            copies.map_err(unread)?.ok_or_else(missing)
        };
        let (_, shown) = copies()?;
        let operations = self.operations;
        operations
            .send_first::<Event>(account, calendar, id, keeps)
            .await?;
        Ok((shown, copies()?.0))
    }

    /// Write down which meetings go once the event at `place` (its calendar and its id) is
    /// gone; `None`: neither its own nor those of its dates ([`MeetingsRepo::goes_along`]).
    fn meetings_go_along(&self, place: (&str, &str), meetings: Option<&LeavingMeetings>) {
        let shared = self.db.shared();
        let repo = MeetingsRepo::new(&shared);
        let kept = match meetings {
            None => repo.stays(place),
            Some(too) => too
                .of
                .iter()
                .try_for_each(|id| repo.goes_along((place.0, id), too.tells)),
        };
        if let Err(err) = kept {
            tracing::warn!(%err, "whether a meeting goes with its event was not written down");
        }
    }

    /// The meeting of the event at `from` (its calendar and its id) is that of `event` now,
    /// which takes its place.
    fn meeting_moved(&self, from: (&str, &str), event: &Event) {
        let to = (event.calendar_id.as_str(), event.id.as_str());
        let bound = self.db.with_read_conn(|c| bound_to(c, from));
        let moved = match bound {
            Ok(Some(bound)) => MeetingsRepo::new(&self.db.shared())
                .moved((from.0, &bound.event_id), to)
                .map_err(|err| err.to_string()),
            Ok(None) => Ok(()),
            Err(err) => Err(err.to_string()),
        };
        if let Err(err) = moved {
            tracing::warn!(%err, "a meeting stays with the event that another one replaces");
        }
    }

    /// A change of an event of `calendar` waits: the event shows it from here on, so
    /// its reminders are planned anew.
    fn kept(&self, calendar: &str) {
        self.notice.external_calendar_written(calendar);
        self.notice.changed();
    }

    /// A save of the event `id` was kept behind what waits of it, or as the account is
    /// held, and waits as the change of `kept`: the event as it is shown from here on,
    /// `None` where it is gone. One that mails its guests goes out with that at once,
    /// where it can (`tells`: they are to be told; [`Operations::send_with_mail`]).
    async fn waits_or_mails(
        &self,
        account: &str,
        (calendar, id): (&str, &str),
        (shown, change): Shown<Event>,
        tells: bool,
    ) -> cal_core::Result<Option<Event>> {
        self.kept(calendar);
        let (operations, it) = (self.operations, (account, calendar, id));
        let sent = match &change {
            Some(change) => {
                operations
                    .send_with_mail::<Event>(it, change, tells)
                    .await?
            }
            None => false,
        };
        if !sent {
            return Ok(Some(*shown));
        }
        let id = self.named_now(account, calendar, id);
        let now = self.cache.held_and_shown(account, calendar, &id);
        Ok(now.map_err(unread)?.map(|(_, shown)| shown))
    }

    /// The write `sent` failed with `err`: the event as it is shown, where it waits
    /// now. The calendar is read again unless nothing can have changed there.
    fn failed(
        &self,
        (account, calendar): (&str, &str),
        sent: &ItemSent,
        err: Error,
    ) -> cal_core::Result<Event> {
        let shown = self.operations.item_failed(sent, &err);
        if shown.is_none() || err.landed() != Landed::Never {
            let _ = self.cache.invalidate(account, SyncScope::Events, calendar);
        }
        self.kept(calendar);
        shown.ok_or(err)
    }

    /// The event `id` of the calendar `from` (its account and that) stands somewhere else
    /// by now: delete this original. `Some` where it is still there. Whoever asks holds its
    /// turn.
    ///
    /// A move is no cancellation, and its guests are mailed only with `tells`. Nor does the
    /// request name a version, as an original kept for a change made meanwhile would stand
    /// beside the event. Sent only later, it does: you may have changed the original by then
    /// because you want it.
    async fn delete_original(
        &self,
        from: (&str, &str),
        id: &str,
        tells: bool,
    ) -> Option<OriginalLeft> {
        let (account, calendar) = from;
        if account == LOCAL_ID {
            let original = ItemRef::new(calendar, id);
            let deleted = self.local.delete_event(&original, false).await;
            let left = match deleted {
                Ok(()) | Err(Error::NotFound(_)) => {
                    self.log_deleted(id);
                    None
                }
                Err(err) => still_there(from, &err),
            };
            self.notice.changed();
            return left;
        }
        self.operations.item_left::<Event>(account, calendar, id);
        let how = Meant {
            by: SavedBy::Aperio,
            tells,
        };
        let begun = self.begin(account, (calendar, id), (Next::Delete, how), None, true);
        match begun {
            Ok(ItemBegun::Goes { sent, .. }) => self.send_deletion(from, id, &sent).await,
            Ok(ItemBegun::Waits(_)) => {
                self.kept(calendar);
                Some(OriginalLeft {
                    container: calendar.to_string(),
                    deletion: OriginalDeletion::Waits,
                })
            }
            Err(err) => still_there(from, &err),
        }
    }

    /// Send the deletion `sent` of the original `id` of a provider's calendar, as
    /// [`Self::delete_original`] does.
    async fn send_deletion(
        &self,
        from: (&str, &str),
        id: &str,
        sent: &ItemSent,
    ) -> Option<OriginalLeft> {
        let (account, calendar) = from;
        let original = ItemRef::new(calendar, id);
        let left = |deletion| {
            Some(OriginalLeft {
                container: calendar.to_string(),
                deletion,
            })
        };
        let gone = || {
            self.read_again(account, calendar);
            self.notice.changed();
        };
        let Some(ext) = self.registry.calendar_adapter(account) else {
            // Its account went while the editor was open: nothing is left to clean up.
            gone();
            return None;
        };
        // An occurrence nobody changed on its own is skipped by its series.
        let has_row = event_versions::cached(self.cache, account, calendar, id).is_some();
        let tells = provider_may_cancel(self.cache, account, calendar, id, sent.tells());
        let deleted = event_versions::remove(ext.as_ref(), &original, has_row, tells);
        let err = match deleted.await {
            Ok(()) | Err(Error::NotFound(_)) => {
                self.operations.item_saved::<Event>(sent, None);
                gone();
                return None;
            }
            Err(err) => err,
        };
        match self.failed(from, sent, err) {
            Ok(shown) if shown.pending == Some(PendingMark::NotSaved) => {
                left(OriginalDeletion::Refused)
            }
            Ok(_) => left(OriginalDeletion::Waits),
            Err(err) => still_there(from, &err),
        }
    }
}

/// The original of a moved event in `calendar` could not be deleted.
fn still_there((account, calendar): (&str, &str), err: &Error) -> Option<OriginalLeft> {
    tracing::warn!(account, %err, "the original of a moved event may still be there");
    Some(original_left(calendar, err))
}

/// A new event, as both shells hand it in.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct EventCreate {
    pub calendar_id: String,
    #[serde(flatten)]
    pub event: NewEvent,
    /// Whether nobody chose its reminders (an untouched editor, a quick-add): then a
    /// calendar set to "attach" writes its default reminders into it.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub use_calendar_defaults: bool,
    /// Whether it may wait to be created. One read from a file may not.
    #[serde(default)]
    #[cfg_attr(feature = "ts-export", ts(as = "Option<bool>", optional))]
    pub may_wait: bool,
    #[serde(flatten)]
    pub asked: Asked,
}

/// Create an event.
///
/// Before anything reaches a store: the organizer is never an invitee, and only an
/// event the account organizes may notify (decisions 67a, 72a).
pub async fn create_event(
    host: &EventWriteHost<'_>,
    create: EventCreate,
) -> cal_core::Result<Event> {
    let created = Box::pin(create_in_place_of(host, create, Of::Nothing)).await;
    created.map(|(created, _)| created)
}

/// What a new event is made of, where it is to wait together with what becomes of that.
enum Of<'a> {
    Nothing,
    /// It takes the place of another one.
    Original(Replaces<'a, Event>),
    /// It goes on where a series ends, with what is tied to that, which is to be there
    /// before it goes out: Aperio could end in between.
    Cut(Cut<'a>, &'a (dyn Fn(&Event) + Sync)),
}

/// [`create_event`]; one that waits takes the place of the original it is made `of` as soon as it is
/// shown, and that is deleted once it stands. Of one that stands when this returns, the
/// caller deletes that, or cuts the series: with the change that comes along, where there is
/// one ([`Operations::new_saved`]).
async fn create_in_place_of(
    host: &EventWriteHost<'_>,
    create: EventCreate,
    of: Of<'_>,
) -> cal_core::Result<(Event, Option<ItemSent>)> {
    let EventCreate {
        calendar_id: calendar,
        event: mut new,
        use_calendar_defaults: unset,
        may_wait,
        asked,
    } = create;
    let account = host.account_of(&calendar);
    let changed = &new.changed_occurrences;
    event_write::guard_changed_occurrences(new.recurrence.as_ref(), changed, || {
        takes_changed_occurrences(host.plugins, &host.db.shared(), &account)
    })?;
    event_write::guard_create(&mut new);
    calendar_facts::guard_invitations(&mut new, host.local, host.registry, host.cache, &calendar)?;
    let colour = (new.color_label.as_ref(), &mut new.color_hex);
    host.send_colours(&calendar, colour, &mut new.changed_occurrences)?;
    apply_default_reminder_policy(&host.db.shared(), &calendar, &mut new, unset);
    let may_wait = may_wait.then_some(asked);
    let colour = Colour::given(new.color_label.as_ref());
    let apart = own_colours(&new.changed_occurrences);
    let place = (account.as_str(), calendar.as_str());
    let made = create_new(host, place, new, may_wait, of, &mut None).await?;
    host.keep_colours(&made.0, &colour, &apart);
    Ok(made)
}

fn moved_away() -> Error {
    Error::NotFound("the event was moved to another calendar".into())
}

/// The occurrences of a series written anew that wear a colour of their own, by their id
/// in the series they come from.
fn own_colours(apart: &[Event]) -> Vec<(String, Colour)> {
    let coloured = apart.iter().filter(|row| row.color_label.is_some());
    let coloured = coloured.map(|row| (row.id.clone(), Colour::given(row.color_label.as_ref())));
    coloured.collect()
}

/// Create `new` in `calendar`, past the guards. Where its provider cannot take it now it
/// waits, under a name of Aperio's own: the event as it is shown from here on, which says
/// so ([`Event::pending`]), with the changed occurrences of a series.
/// `may_wait` names who asks for it: where nobody is there to be told, one that is turned
/// away stays in the list too, and a request that asked for it before gets no second one.
/// `of`: [`create_in_place_of`]. `turn` is that of what it takes the place of: nobody
/// changes that while the new one is created. What is sent before one that waits may need it.
async fn create_new(
    host: &EventWriteHost<'_>,
    (account, calendar): (&str, &str),
    mut new: NewEvent,
    may_wait: Option<Asked>,
    of: Of<'_>,
    turn: &mut Option<Turn>,
) -> cal_core::Result<(Event, Option<ItemSent>)> {
    let operations = host.operations;
    let request = may_wait.as_ref().and_then(|asked| asked.request.clone());
    let request = request.as_deref();
    if request.is_some() {
        let row = operations.new_event(calendar, new.clone(), request);
        if operations.was_asked_for(&row.id) {
            return Ok((row, None));
        }
    }
    let can_wait = host.has_provider(account) && new.can_wait_to_be_made();
    let may_wait = may_wait.filter(|_| can_wait);
    let Some(Asked { by, .. }) = may_wait else {
        if matches!(of, Of::Cut(..)) {
            return Err(Error::Unsupported("such a series cannot wait".into()));
        }
        let created = create_at_once(host, (account, calendar), new).await?;
        operations.answered(request, (account, calendar), &created.id);
        host.notice.changed();
        return Ok((created, None));
    };
    let ext = host.external(account, calendar)?;
    let tells = new.send_invitations;
    let row = operations.new_event(calendar, new.clone(), request);
    let id = row.id.clone();
    let occurrences = of_series_named(new.changed_occurrences.clone(), &id);
    let as_new = |row: Event| Event {
        calendar_id: calendar.to_owned(),
        etag: None,
        pending: None,
        was: None,
        ..row
    };
    let mut along = Along {
        occurrences: occurrences.into_iter().map(as_new).collect(),
        ..Along::default()
    };
    let mut ties = None;
    match of {
        Of::Nothing => {}
        Of::Original(it) => along.replaces = Some(it),
        Of::Cut(cut, tie) => {
            along.cut = Some(cut);
            ties = Some((tie, row.clone()));
        }
    }
    let begun = operations.begin_new(account, calendar, row, along, Meant { by, tells })?;
    if let Some((tie, row)) = ties {
        tie(&row);
    }
    let sent = match begun {
        ItemBegun::Waits(kept) => {
            drop(turn.take());
            let shown = kept.0.clone();
            let it = (calendar, id.as_str());
            let now = host.waits_or_mails(account, it, kept, tells).await?;
            return Ok((now.unwrap_or(*shown), None));
        }
        ItemBegun::Goes { sent, .. } => sent,
    };
    // It is looked for by this where the answer got lost.
    new.key = key_of_new(&id);
    match ext.create_event(calendar, new).await {
        Ok(mut created) => {
            let _ = host.cache.invalidate_after_create(account, calendar);
            let next = operations.new_saved(&sent, &created);
            created.was = sent.own_name();
            links::stands(host.db, host.event_log, &created);
            host.notice.external_calendar_written(calendar);
            // An original that goes next would be shown beside it for a moment.
            if next.is_none() {
                host.notice.changed();
            }
            Ok((created, next))
        }
        Err(err) => {
            let shown = host.failed((account, calendar), &sent, err)?;
            Ok((shown, None))
        }
    }
}

/// Create `new` in `calendar`, where it does not wait ([`create_in`]). Of what a calendar
/// of this device got the other devices are told, a provider brings them its own. The
/// caller tells the surfaces.
async fn create_at_once(
    host: &EventWriteHost<'_>,
    (account, calendar): (&str, &str),
    new: NewEvent,
) -> cal_core::Result<Event> {
    let created = create_in(host, account, calendar, new).await?;
    if account == LOCAL_ID {
        host.log_created(&created);
    } else {
        host.notice.external_calendar_written(calendar);
    }
    Ok(created)
}

/// Create `new` in `calendar`, once and without a key, as nobody comes back to it. One
/// that failed may still have written: a new series taken back again, or one that may
/// stand (decisions 203, 210). So the calendar is read again either way, and a refresh
/// that read it halfway does not land. What a refresh proved about its other rows stands
/// (decision 106), or the truncate that follows a split's create would write back every
/// field it carries. Of one that stands the caller tells the reminders, once all that
/// belongs to it is in its place.
async fn create_in(
    host: &EventWriteHost<'_>,
    account: &str,
    calendar: &str,
    mut new: NewEvent,
) -> cal_core::Result<Event> {
    if account == LOCAL_ID {
        return host.local.create_event(calendar, new).await;
    }
    let ext = host.external(account, calendar)?;
    // Nobody sends this creation again: a key would leave a series unfinished
    // that a provider could not take whole.
    new.key = None;
    new.resumes = None;
    let created = ext.create_event(calendar, new).await;
    let _ = host.cache.invalidate_after_create(account, calendar);
    if created.is_err() {
        host.notice.external_calendar_written(calendar);
        host.notice.changed();
    }
    created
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
    /// Whether it may wait. What the user saves always may, except where the next step
    /// needs this one to have arrived.
    pub may_wait: bool,
    /// The series that moves, where the surface has it as Aperio last read it
    /// ([`crate::series_read::WholeSeries::kept`]): its provider could not be asked. Such a
    /// move waits, or fails.
    pub kept: Option<KeptSeries>,
}

/// A save of an external event in its calendar.
struct InPlace<'a> {
    event: Event,
    before: Option<Event>,
    may_wait: bool,
    /// The change that says so, where it is on its way already.
    begun: Option<&'a ItemSent>,
}

/// A move under way, past the guards every one of them asks.
struct Move {
    event: Event,
    colour: Colour,
    /// Held until the save returns, however it returns: while it is, and after,
    /// no cached row of the calendar the event was read from counts as an opened
    /// copy until a refresh has read it again (decision 106).
    write: EventWriteTicket,
    /// [`EventSave::kept`].
    kept: Option<KeptSeries>,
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
/// - In place, the save goes to the store ([`save_locally`]), or to the provider,
///   laid over what somebody else changed there meanwhile ([`save_at_provider`]).
///   Where that cannot take it now it may wait: the event as it is shown from here
///   on, which says so ([`Event::pending`]).
/// - A move between two local calendars is one `UPDATE` ([`move_locally`]).
/// - Within one account a meeting invited by file moves as the provider moves
///   it ([`move_at_provider`]).
/// - Any other move creates the event at the target and then deletes the
///   original ([`copy_and_delete`]), and where one of the two providers cannot take
///   that now it may wait. Saved in place instead, it would ask the
///   target for a resource it does not have, under the version of the old one:
///   iCloud answers 412, which reads as a conflict, and the move silently fails.
///
/// A moved event stands at its target as it was shown, with all that waited for it. Once it
/// is saved, its meeting takes its title and its time.
pub async fn update_event(host: &EventWriteHost<'_>, save: EventSave) -> cal_core::Result<Event> {
    let saved = Box::pin(save_or_move(host, save, None)).await?;
    if saved.pending.is_none() {
        host.operations.meeting_moves(&saved).await;
    }
    Ok(saved)
}

/// The series `save` is cut, for which the change `begun` is on its way already. Where nothing
/// of it went out, that waits or is over, as for any save that failed.
async fn cut_series(
    host: &EventWriteHost<'_>,
    save: EventSave,
    begun: Option<&ItemSent>,
) -> cal_core::Result<Event> {
    let Some(sent) = begun else {
        return update_event(host, save).await;
    };
    let calendar = save.event.calendar_id.clone();
    let account = host.account_of(&calendar);
    let saved = match Box::pin(save_or_move(host, save, begun)).await {
        Err(err) => host.failed((&account, &calendar), sent, err),
        saved => saved,
    }?;
    if saved.pending.is_none() {
        host.operations.meeting_moves(&saved).await;
    }
    Ok(saved)
}

async fn save_or_move(
    host: &EventWriteHost<'_>,
    save: EventSave,
    begun: Option<&ItemSent>,
) -> cal_core::Result<Event> {
    let EventSave {
        event,
        previous_calendar_id,
        before,
        changed_occurrences: mut changed,
        may_wait,
        kept,
    } = save;
    let mut event = as_kept(event);
    let target = host.account_of(&event.calendar_id);
    event_write::guard_changed_occurrences(event.recurrence.as_ref(), &changed, || {
        takes_changed_occurrences(host.plugins, &host.db.shared(), &target)
    })?;
    let previous = previous_calendar_id.filter(|previous| *previous != event.calendar_id);
    let read_from = previous
        .clone()
        .unwrap_or_else(|| event.calendar_id.clone());
    let source = host.account_of(&read_from);
    if previous.is_none() && target != LOCAL_ID {
        let colour = (event.color_label.as_ref(), &mut event.color_hex);
        host.send_colours(&event.calendar_id, colour, &mut changed)?;
        // One occurrence saved by itself takes nothing from its series.
        if event.recurrence.is_some() {
            let opened = before.as_ref().unwrap_or(&event);
            has_all_it_shows(host, (&target, &event.calendar_id), opened, None)?;
        }
        // Until it is cut, a series that is split takes place as it did. An end you give it
        // meanwhile would go out even where its new part is turned away.
        let same = |before: &Event| {
            [EventPart::Time, EventPart::Repeat]
                .iter()
                .all(|part| part.same(before, &event))
        };
        if begun.is_none() && !before.as_ref().is_some_and(same) {
            let it = (event.calendar_id.as_str(), event.id.as_str());
            host.operations.is_whole(&target, it.0, it.1)?;
        }
        let colour = Colour::of_edit(&event, before.as_ref());
        let save = InPlace {
            event,
            before: before.map(as_kept),
            may_wait,
            begun,
        };
        let saved = Box::pin(save_at_provider(host, save, &target)).await?;
        host.keep_colour((&saved.calendar_id, &saved.id), &colour);
        return Ok(saved);
    }
    if previous.is_some() {
        host.operations
            .is_no_new_part(&source, &read_from, &event.id)?;
    }
    if previous.is_some() && source != LOCAL_ID {
        host.operations.is_whole(&source, &read_from, &event.id)?;
        // It was opened without the occurrences that wait to be events of their own, so its
        // copy has none of them: where one is turned away after that, it would be lost.
        let operations = host.operations;
        operations
            .create_parts_first::<Event>(&source, &read_from, &event.id)
            .await?;
        let opened = before.as_ref().unwrap_or(&event);
        has_all_it_shows(
            host,
            (&source, &read_from),
            opened,
            event.recurrence.as_ref(),
        )?;
    }
    // Nothing that waited goes out while the event moves. Nor does another move of it that was
    // on its way: a second copy would stand beside that one.
    let it = (read_from.as_str(), event.id.as_str());
    let (id, turn) = match previous.is_some() {
        true => host.turn_of_what_stays(&source, it).await?,
        false => host.turn_now(&source, it).await,
    };
    host.still_here(&source, (&read_from, &id))?;
    event.id = id;
    if source == LOCAL_ID {
        event = over_the_stored(host, event, before.as_ref())?;
    }
    let colour = (event.color_label.as_ref(), &mut event.color_hex);
    host.send_colours(&event.calendar_id, colour, &mut changed)?;
    if is_own_name(&event.id) {
        let edit = (event, before.map(as_kept));
        let from = (read_from.as_str(), source.as_str());
        return create_elsewhere(host, edit, changed, from, &target, may_wait).await;
    }
    if previous.is_some() && source != LOCAL_ID {
        event = with_the_others(host, event, before.as_ref(), (&source, &read_from))?;
    }
    let colour = Colour::of(&event, before.as_ref());
    let write = event_write::guard_update(host.cache, &source, &read_from, &mut event);
    let Some(previous) = previous else {
        return save_locally(host, event).await;
    };
    if source == LOCAL_ID && target == LOCAL_ID {
        return move_locally(host, event, &previous).await;
    }
    let save = Move {
        event,
        colour,
        write,
        kept,
    };
    if source == target {
        if let Some(moved) = move_at_provider(host, &save, &previous, &source).await? {
            return Ok(moved);
        }
    }
    let how = (may_wait, turn);
    copy_and_delete(host, save, changed, (&previous, &source), &target, how).await
}

/// A conflict where the series was `opened` without an occurrence that it shows again: the
/// event of its own that was to take its place was turned away since. Saved like that, the
/// series would lose it. `anew` is what is made of the series: as another calendar gets it,
/// where it moves, or what goes on after a split.
fn has_all_it_shows(
    host: &EventWriteHost<'_>,
    (account, calendar): (&str, &str),
    opened: &Event,
    anew: Option<&EventRecurrence>,
) -> cal_core::Result<()> {
    let without = opened.recurrence.iter();
    let without: Vec<_> = without.flat_map(|repeat| &repeat.exceptions).collect();
    if without.is_empty() {
        return Ok(());
    }
    let place = (account, calendar);
    let given_back = host
        .operations
        .replaced_parts::<Event>(place, &opened.id, false)?;
    for part in given_back {
        let Ok(Some((_, slot))) = cal_core::split_override_id(&part) else {
            continue;
        };
        let is_without = |at: &&DateTime<Utc>| same_slot(**at, slot, opened.all_day);
        if !without.iter().any(is_without) {
            continue;
        }
        // Some providers name each changed occurrence there, as it has a row of its own. A
        // series written anew names the deleted ones only.
        let leaves_out =
            |repeat: &EventRecurrence| repeat.exceptions.iter().any(|at| is_without(&at));
        let series = cal_core::series_master_id(&part);
        let series = host.cache.held_and_shown(account, calendar, series);
        let is_named = |(_, shown): &(_, Event)| shown.recurrence.as_ref().is_some_and(leaves_out);
        let is_named = series.map_err(unread)?.as_ref().is_some_and(is_named);
        if is_named && !anew.is_some_and(leaves_out) {
            continue;
        }
        let shown = host.cache.held_and_shown(account, calendar, &part);
        // You may have deleted it since.
        let stands = |(_, shown): &(_, Event)| shown.pending != Some(PendingMark::Deleting);
        if shown.map_err(unread)?.as_ref().is_some_and(stands) {
            let changed = "the series has an occurrence it was opened without";
            return Err(Error::Conflict(changed.into()));
        }
    }
    Ok(())
}

/// The event `edit` is made of, as it was opened too, moves before its provider has it:
/// it is created in its new calendar instead, and nowhere before. A conflict where it may
/// stand in the calendar `from` (and its account) by now, or something waits for one of
/// its occurrences, which would be lost.
async fn create_elsewhere(
    host: &EventWriteHost<'_>,
    (event, before): (Event, Option<Event>),
    changed: Vec<Event>,
    (previous, source): (&str, &str),
    target: &str,
    may_wait: bool,
) -> cal_core::Result<Event> {
    let by_provider = source == target && host.registry.moves_events(source);
    if event.invites_by_file && by_provider && changed.is_empty() {
        // Its surface left them to the provider, which moves only what it has.
        let held = host.cache.created_with(source, previous, &event.id);
        if !held.map_err(unread)?.is_empty() {
            return Err(still_to_come());
        }
    }
    let operations = host.operations;
    let colour = Colour::of(&event, before.as_ref());
    let before = before.map(|before| as_named(before, &event.id));
    let invites = event.send_invitations;
    let alone = operations.event_here_alone((source, previous), &event, before.as_ref());
    let (event, tells) = alone.map_err(unread)?.ok_or_else(|| {
        let why = host.not_there_yet(source, (previous, &event.id));
        why.unwrap_or_else(|| Error::Conflict("the event to move stands by now".into()))
    })?;
    let calendar = event.calendar_id.as_str();
    let apart = own_colours(&changed);
    let with_it = still_in(&event, &changed).cloned().collect();
    let mut new = event_write::event_at_target(&event, with_it, source != target);
    // Nobody was told of it so far.
    new.send_invitations = tells || invites;
    event_write::guard_create(&mut new);
    calendar_facts::guard_invitations(&mut new, host.local, host.registry, host.cache, calendar)?;
    // What this one was to take the place of may have changed there since. The new one goes on
    // with that, once it is read.
    let original = operations.series_it_replaces((source, previous), &event.id);
    let original = original.map_err(unread)?;
    let waits = |series: &String| {
        may_wait && a_move_can_wait(host.db, series, target) && new.can_wait_to_be_made()
    };
    if original.as_ref().is_some_and(|it| !waits(&it.account)) {
        return Err(still_to_come());
    }
    let of = match &original {
        Some(it) => Of::Original(Replaces {
            account: &it.account,
            list: &it.calendar,
            item: &it.seen,
            apart: &it.apart,
            yours: &it.yours,
            unread: true,
        }),
        None => Of::Nothing,
    };
    // Where it fails, it waits where it was.
    let may_wait = may_wait.then(Asked::default);
    let place = (target, calendar);
    let tells = new.send_invitations;
    let (created, _) = create_new(host, place, new, may_wait, of, &mut None).await?;
    // Before it goes from there, and what hangs on it with it.
    let to = (calendar, created.id.as_str());
    host.links().goes_by((previous, &event.id), to);
    host.keep_colours(&created, &colour, &apart);
    let told = tells && calendar_facts::tells_guests(host.registry, host.cache, &created);
    let was = (source, previous, event.id.as_str());
    operations.went_elsewhere::<Event>(was, (target, to.0, to.1), told);
    host.kept(previous);
    Ok(created)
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

/// `edit` of an event that leaves the calendar (its account and id), made from the copy
/// `opened`, over the event as it is kept by now: its copy is made of this one, and what
/// somebody else changed since would go with the original.
fn with_the_others(
    host: &EventWriteHost<'_>,
    edit: Event,
    opened: Option<&Event>,
    (account, calendar): (&str, &str),
) -> cal_core::Result<Event> {
    let held = host.cache.held_and_shown(account, calendar, &edit.id);
    let opened = opened.map(|opened| as_named(opened.clone(), &edit.id));
    let Some((opened, (_, mut now))) = opened.zip(held.map_err(unread)?) else {
        return Ok(edit);
    };
    // The occurrences of a series were read for this save, whatever it was opened with.
    let rule = |event: &Event| event.recurrence.as_ref().map(|it| it.rrule.clone());
    if rule(&now) == rule(&opened) {
        now.recurrence.clone_from(&opened.recurrence);
    }
    // A colour never stands in the way, and may only be left out where the event goes.
    if edit.color_hex != opened.color_hex {
        now.color_hex.clone_from(&opened.color_hex);
    }
    past_the_others(edit, &opened, &now)
        .ok_or_else(|| Error::Conflict("the event was changed meanwhile".into()))
}

/// A save of a local event in its calendar.
async fn save_locally(host: &EventWriteHost<'_>, event: Event) -> cal_core::Result<Event> {
    let before = host.local.get_event_by_id(&event.id)?;
    let updated = host.local.update_event(event).await?;
    host.links()
        .saved(&updated.calendar_id, &updated.id, None, &updated);
    host.log_updated(before.as_ref(), &updated.id);
    host.notice.changed();
    Ok(updated)
}

/// `event` skips the occurrences that `kept`, its copy in the journal, does. It was shown
/// skipping those whose deletion waits as well (`CacheStore::held_and_shown`): they go out
/// with that, and not with a save of their series.
fn skips_as_kept(event: &mut Event, kept: &Event) {
    if let (Some(repeat), Some(kept)) = (&mut event.recurrence, &kept.recurrence) {
        repeat.exceptions.clone_from(&kept.exceptions);
    }
}

/// A save that leaves an external event in its calendar.
async fn save_at_provider(
    host: &EventWriteHost<'_>,
    save: InPlace<'_>,
    account: &str,
) -> cal_core::Result<Event> {
    let InPlace {
        mut event,
        mut before,
        may_wait,
        begun,
    } = save;
    let ext = host.external(account, &event.calendar_id)?;
    // The id as sent: a provider may hand the event back under a new one
    // (Exchange folds its ChangeKey into the id), and the grouping follows.
    // Left on the old one until a view healed it, a group dialog left open
    // would offer a copy that cannot be found.
    let calendar = event.calendar_id.clone();
    let (id, mut turn) = host.turn_now(account, (&calendar, &event.id)).await;
    host.still_here(account, (&calendar, &id))?;
    // Opened before its provider had it, it names no version of what stands there. An
    // occurrence without one is laid over that anyway (`event_versions::save`).
    let is_unversioned = event.id != id && event.etag.is_none();
    let is_unversioned = is_unversioned && cal_core::series_master_id(&id) == id;
    event.id.clone_from(&id);
    if let Some(before) = &mut before {
        before.id = host.named_now(account, &calendar, &before.id);
    }
    let changed = || Error::Conflict("what you change was changed since you opened it".into());
    let how = Meant {
        tells: event.send_invitations,
        ..Meant::default()
    };
    let seen = before.clone().map(|before| as_named(before, &id));
    let kept = match begun {
        Some(_) => None,
        None => {
            let next = (Next::Edit(Box::new(event.clone())), how);
            Some(host.begin(account, (&calendar, &id), next, seen.as_ref(), may_wait)?)
        }
    };
    let own = match kept {
        None => None,
        Some(ItemBegun::Waits(kept)) => {
            drop(turn);
            let (it, tells) = ((calendar.as_str(), id.as_str()), event.send_invitations);
            let shown = kept.0.clone();
            let now = host.waits_or_mails(account, it, kept, tells).await?;
            return Ok(now.unwrap_or(*shown));
        }
        Some(ItemBegun::Goes { sent, edit }) => {
            if let Some((made, row)) = edit.map(|edit| *edit) {
                skips_as_kept(&mut event, &made);
                if let Some(before) = &mut before {
                    skips_as_kept(before, &row);
                }
            }
            Some(sent)
        }
    };
    let Some(sent) = own.as_ref().or(begun) else {
        return Err(Error::internal("a save that nobody began"));
    };
    if let Some(seen) = seen.as_ref().filter(|_| is_unversioned) {
        let now = host.cache.held_and_shown(account, &calendar, &id);
        if let Some((now, _)) = now.map_err(unread)? {
            let Some(laid) = past_the_others(event, seen, &now) else {
                return host.failed((account, &calendar), sent, changed());
            };
            (event, before) = (laid, Some(now));
        }
    }
    if let Some(err) = host.not_there_yet(account, (&calendar, &id)) {
        if host.named_now(account, &calendar, &id) == id {
            return Err(err);
        }
        // Something else that arrived showed it meanwhile.
        drop(turn);
        let save = InPlace {
            event,
            before,
            may_wait,
            begun,
        };
        return Box::pin(save_at_provider(host, save, account)).await;
    }
    // A cut takes back no deletion: what is left of the series would stay.
    let keeps = !event.truncate_tail_overrides;
    if !sent.is_kept() && host.waits(account, &calendar, &id, keeps) {
        drop(turn);
        let (shown, now) = host.send_first(account, &calendar, &id, keeps).await?;
        let is_shown = event.etag.is_some() && event.etag == shown.etag;
        match seen.or_else(|| is_shown.then(|| shown.clone())) {
            Some(seen) => {
                event = past_the_others(event, &seen, &now).ok_or_else(changed)?;
                before = Some(now);
            }
            // Nobody knows what it was made from.
            None if !is_as_seen(&now, &shown) => return Err(changed()),
            None => {}
        }
        turn = host.turn(account, &id).await;
    }
    if !sent.is_kept() && keeps && event.recurrence.is_some() {
        host.operations
            .no_part_waits::<Event>((account, &calendar), &id)?;
    }
    let _turn = turn;
    // Held until the save returns, as a [`Move`]'s.
    let write = event_write::guard_update(host.cache, account, &calendar, &mut event);
    let copies = before.into_iter().chain(write.held().cloned());
    let saved = event_versions::save(ext.as_ref(), host.cache, account, event, copies);
    let saved = match Box::pin(saved).await {
        Ok(saved) => saved,
        Err(err) => return host.failed((account, &calendar), sent, err),
    };
    // Shown at once, and under the id it has now: served as it was, the next read
    // would show the event under one that no longer exists, and heal its group back
    // onto that.
    host.operations.item_saved(sent, Some(&saved));
    host.links().saved(&calendar, &id, write.held_id(), &saved);
    host.read_again(account, &calendar);
    host.notice.changed();
    Ok(saved)
}

/// A move between two local calendars: one `UPDATE`, and so one `EventUpdated`
/// with the full row.
async fn move_locally(
    host: &EventWriteHost<'_>,
    event: Event,
    previous: &str,
) -> cal_core::Result<Event> {
    let before = host.local.get_event_by_id(&event.id)?;
    let updated = host.local.update_event(event).await?;
    let to = (updated.calendar_id.as_str(), updated.id.as_str());
    host.links().moved(previous, &updated.id, None, to);
    host.log_updated(before.as_ref(), &updated.id);
    host.notice.changed();
    Ok(updated)
}

/// A move within one account as its provider makes it, where a re-create would
/// lose what matters: a meeting invited by file, as the save asks or as it is
/// stored, keeps the UID its guests know it by (DESIGN-invitation-file.md).
/// `None`: not such a move, or the provider cannot, and nothing was written.
async fn move_at_provider(
    host: &EventWriteHost<'_>,
    save: &Move,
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
    let operations = host.operations;
    operations.item_left::<Event>(account, previous, &event.id);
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
    // Before the calendars are read again, or they would show a deleted occurrence that
    // came back until its deletion waits.
    if let Ok(saved) = &saved {
        if saved.id != landed.id {
            host.links().saved_after_move(at, saved);
        }
        host.keep_colour((&saved.calendar_id, &saved.id), &save.colour);
        operations.finish_later(account, &saved.calendar_id, saved);
    }
    written();
    saved.map(Some)
}

/// A move with at least one external side, across providers too. The event is
/// created at the target FIRST, so a move that fails halfway leaves two rather
/// than none. The original goes after that, now or once its provider takes that
/// ([`EventWriteHost::delete_original`]). One that is still there is said on the
/// returned row (`original_left_in`), never in the sync log, and is no error, which would
/// invite moving the event again.
///
/// Where the target cannot take it now it may wait: the copy as it is shown from here on,
/// which says so ([`Event::pending`]). Its original is hidden on this device until then, and
/// goes once the copy stands.
///
/// `from` is the calendar the event leaves and its account. `how`: whether it may wait, and
/// the turn of the original.
async fn copy_and_delete(
    host: &EventWriteHost<'_>,
    save: Move,
    changed: Vec<Event>,
    from: (&str, &str),
    target: &str,
    how: (bool, Option<Turn>),
) -> cal_core::Result<Event> {
    let Move {
        event,
        colour,
        write,
        kept,
    } = save;
    let (previous, source) = from;
    let apart = own_colours(&changed);
    let calendar = event.calendar_id.as_str();
    let mut copy = event_write::event_at_target(&event, changed, source != target);
    event_write::guard_create(&mut copy);
    calendar_facts::guard_invitations(&mut copy, host.local, host.registry, host.cache, calendar)?;
    // A copy in another calendar of somebody else's meeting invites nobody
    // (81b).
    cal_core::attendee::invitees_of_moved_copy(&mut copy);
    let (may_wait, mut turn) = how;
    let waits = may_wait && copy.can_wait_to_be_made();
    let seen = match waits && a_move_can_wait(host.db, source, target) {
        true => original_held(host, (source, previous), &event.id)?,
        false => None,
    };
    if kept.is_some() && seen.is_none() {
        return Err(Error::unreached(
            "the series cannot be read before it moves",
        ));
    }
    let is_unread = kept.is_some();
    // What stands apart of a series goes with it, and is compared before its copy goes out.
    let (seen, stood, yours) = match (seen, kept) {
        // By what the surface was told, not by what was read since.
        (Some(seen), Some(kept)) => {
            let kept = kept.under(&seen.id);
            (Some(kept.series), kept.rows, kept.yours)
        }
        (Some(seen), None) if seen.recurrence.is_some() => {
            let rows = kept_series_rows(host.registry, host.cache, previous, &seen.id)?.rows;
            let rows = rows_under(&seen, rows);
            let yours = host.seen_otherwise(source, &seen, &rows)?;
            (Some(seen), rows, yours)
        }
        (seen, _) => (seen, Vec::new(), Vec::new()),
    };
    let replaces = seen.as_ref().map(|item| Replaces {
        account: source,
        list: previous,
        item,
        apart: &stood,
        yours: &yours,
        unread: is_unread,
    });
    // Where it fails, the source is untouched.
    let place = (target, calendar);
    let (mut created, deletion) = match replaces {
        None => (create_at_once(host, place, copy).await?, None),
        Some(it) => {
            let of = Of::Original(it);
            create_new(host, place, copy, Some(Asked::default()), of, &mut turn).await?
        }
    };
    // The copy lives under an id of its own. Before the original goes, so that
    // nothing takes the event for a deleted one in between.
    let to = (calendar, created.id.as_str());
    if created.pending.is_some() {
        host.links()
            .waits_to_move(previous, &event.id, write.held_id(), to);
        host.keep_colours(&created, &colour, &apart);
        host.kept(previous);
        return Ok(created);
    }
    host.links().moved(previous, &event.id, write.held_id(), to);
    host.keep_colours(&created, &colour, &apart);
    let mut id = event.id;
    if turn.is_none() {
        (id, turn) = host.turn_now(source, (previous, &id)).await;
    }
    let place = (source, previous);
    created.original_left_in = match deletion {
        Some(sent) => host.send_deletion(place, &id, &sent).await,
        None => host.delete_original(place, &id, false).await,
    };
    drop(turn);
    Ok(created)
}

/// Whether an event can wait to move from the account `source` to `target`: not where one of
/// them is this device, which is always there.
pub(crate) fn a_move_can_wait(db: &DbHandle, source: &str, target: &str) -> bool {
    let is_here = |account: &str| is_device_account(db, account);
    target != LOCAL_ID && !is_here(target) && !is_here(source)
}

/// The event `id` as its store holds it, whose move may wait: what somebody else changes
/// of it meanwhile is measured by that. `None` where it is not known, or its deletion
/// could not wait.
fn original_held(
    host: &EventWriteHost<'_>,
    (account, calendar): (&str, &str),
    id: &str,
) -> cal_core::Result<Option<Event>> {
    let held = match account {
        LOCAL_ID => host.local.get_event_by_id(id)?,
        _ => {
            let found = host.cache.held_and_shown(account, calendar, id);
            found.map_err(unread)?.map(|(held, _)| held)
        }
    };
    Ok(held.filter(|held| can_wait(held, None, false)))
}

/// Delete an event, or one occurrence of a series its provider holds as a row of
/// its own. `calendar_id` says whose it is; without one it is the local store's.
/// `send_cancellations`: the organizer asked the provider to tell the guests,
/// which it never does for a meeting invited by file ([`provider_may_cancel`]). One
/// that is gone already counts as deleted.
///
/// `Some`, the event as it is shown, where the deletion waits ([`EventSave::may_wait`]):
/// it stays in sight until it arrived.
///
/// Once the event is gone the `meetings` go too. That one also goes whose event never came
/// to stand there. A
/// deletion that is turned away leaves the event its meeting, and what becomes of the
/// meeting is no failure of the event's. One occurrence leaves the meeting of its series
/// without that date, whatever `meetings` says.
pub(crate) async fn delete_event(
    host: &EventWriteHost<'_>,
    id: &str,
    calendar_id: Option<&str>,
    send_cancellations: bool,
    may_wait: bool,
    meetings: Option<&LeavingMeetings>,
) -> cal_core::Result<Option<Event>> {
    let account = calendar_id.map_or_else(|| LOCAL_ID.to_string(), |c| host.account_of(c));
    let gone = match calendar_id.filter(|_| account != LOCAL_ID) {
        None => {
            let _turn = host.turn(LOCAL_ID, id).await;
            if let Some(calendar) = calendar_id {
                host.still_here(LOCAL_ID, (calendar, id))?;
            }
            let event = ItemRef::new(calendar_id.unwrap_or(LOCAL_ID), id);
            // A local event has nobody to tell.
            host.local.delete_event(&event, false).await?;
            host.log_deleted(id);
            if let Some(calendar) = calendar_id {
                // One that goes too does not go over to the series this one goes on as.
                host.meetings_go_along((calendar, id), meetings);
                host.links().forget(calendar, id);
                host.operations.is_gone_here(calendar, id);
            }
            id.to_owned()
        }
        Some(calendar) => {
            // A deletion that was turned away may have left its own wish.
            host.meetings_go_along((calendar, id), None);
            let tells = send_cancellations;
            match delete_there(host, (&account, calendar, id), tells, may_wait, meetings).await? {
                Deleted::Waits(shown) => return Ok(shown.map(|event| *event)),
                Deleted::Gone(id) => id,
            }
        }
    };
    host.notice.changed();
    if let Some(calendar) = calendar_id.filter(|_| meetings.is_some()) {
        host.meetings_go_along((calendar, &gone), meetings);
        host.operations.meeting_goes(calendar, &gone).await;
    }
    if let Some(calendar) = calendar_id {
        host.operations.meeting_skips(calendar, &gone).await;
    }
    Ok(None)
}

/// The meetings that go once an event is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeavingMeetings {
    /// Whom each was made for: the event itself, or dates of it.
    pub(crate) of: Vec<String>,
    /// Their service tells the guests.
    pub(crate) tells: bool,
}

/// What became of an event you deleted at its provider.
enum Deleted {
    /// It is gone, by the id it had last.
    Gone(String),
    /// Its deletion waits: the event as it is shown. `None` where that arrived meanwhile
    /// after all, and took the meeting along.
    Waits(Option<Box<Event>>),
}

/// [`delete_event`] of the event `id` of `calendar`, which is kept at `account`.
async fn delete_there(
    host: &EventWriteHost<'_>,
    (account, calendar, id): (&str, &str, &str),
    tells: bool,
    may_wait: bool,
    meetings: Option<&LeavingMeetings>,
) -> cal_core::Result<Deleted> {
    let ext = host.external(account, calendar)?;
    let (named, mut turn) = host.turn_now(account, (calendar, id)).await;
    let id = named.as_str();
    let operations = host.operations;
    if operations.drop_here::<Event>(account, calendar, id, tells) {
        host.notice.external_calendar_written(calendar);
        return Ok(Deleted::Gone(named));
    }
    host.still_here(account, (calendar, id))?;
    // From here on the deletion may wait, and arrive when nobody watches.
    host.meetings_go_along((calendar, id), meetings);
    let how = Meant {
        tells,
        ..Meant::default()
    };
    let next = (Next::Delete, how);
    let sent = match host.begin(account, (calendar, id), next, None, may_wait)? {
        ItemBegun::Waits(kept) => {
            drop(turn);
            let shown = host.waits_or_mails(account, (calendar, id), kept, tells);
            return Ok(Deleted::Waits(shown.await?.map(Box::new)));
        }
        ItemBegun::Goes { sent, .. } => sent,
    };
    if let Some(err) = host.not_there_yet(account, (calendar, id)) {
        let now = host.named_now(account, calendar, id);
        if now != id {
            drop(turn);
            let it = (account, calendar, now.as_str());
            return Box::pin(delete_there(host, it, tells, may_wait, meetings)).await;
        }
        return match err {
            // Gone already is what you wanted.
            Error::NotFound(_) => Ok(Deleted::Gone(named)),
            err => Err(err),
        };
    }
    let occurrence = cal_core::series_master_id(id) != id;
    if occurrence && !sent.is_kept() && host.waits(account, calendar, id, false) {
        drop(turn);
        match host.send_first(account, calendar, id, false).await {
            Ok(_) => {}
            // Its deletion arrived, or that of its series.
            Err(Error::NotFound(_)) => return Ok(Deleted::Gone(named)),
            Err(err) => return Err(err),
        }
        turn = host.turn(account, id).await;
    }
    let _turn = turn;
    let (cache, ext) = (host.cache, ext.as_ref());
    let tell = provider_may_cancel(cache, account, calendar, id, tells);
    match event_versions::delete(ext, cache, account, calendar, id, tell).await {
        Ok(()) | Err(Error::NotFound(_)) => {}
        // Its answer may have been lost, or a meeting cancelled before its DELETE failed
        // (decision 277).
        Err(err) => {
            let shown = host.failed((account, calendar), &sent, err)?;
            return Ok(Deleted::Waits(Some(Box::new(shown))));
        }
    }
    operations.item_saved::<Event>(&sent, None);
    host.read_again(account, calendar);
    host.links().forget(calendar, id);
    Ok(Deleted::Gone(named))
}

/// What waits of the event or series `id` arrives now, before writes that are made from
/// it as it is shown and build on one another: its new part is created and then it is
/// cut, one occurrence becomes an event of its own and then leaves it. An error, before
/// any of them, where something still waits or the event is another one by then:
/// refused at the second step, the first would be taken back, and guests would hear of
/// both.
///
/// `opened`: the series as the user opened it, where its parts are made from that. It
/// stays, so its waiting deletion is taken back, and it is read once more, whether or
/// not anything waits: somebody may have changed it since. Without, one occurrence only
/// leaves it, and a series that will be deleted is left to that.
pub async fn settle_event(
    host: &EventWriteHost<'_>,
    id: &str,
    calendar_id: &str,
    opened: Option<Event>,
) -> cal_core::Result<()> {
    let account = host.account_of(calendar_id);
    let as_it_was = if account == LOCAL_ID {
        let Some(opened) = opened else {
            return Ok(());
        };
        host.still_here(LOCAL_ID, (calendar_id, id))?;
        let stored = host.local.get_event_by_id(id)?;
        let gone = || Error::NotFound(format!("the event '{id}' is gone"));
        is_as_seen(&stored.ok_or_else(gone)?, &opened)
    } else {
        let id = host.named_now(&account, calendar_id, id);
        let id = id.as_str();
        let opened = opened.map(|opened| Event {
            id: host.named_now(&account, calendar_id, &opened.id),
            ..opened
        });
        if let Some(err) = host.not_there_yet(&account, (calendar_id, id)) {
            return Err(err);
        }
        host.still_here(&account, (calendar_id, id))?;
        let mut as_shown = true;
        if host.waits(&account, calendar_id, id, opened.is_some()) {
            let mark = host.mark(&account, calendar_id, id)?;
            if opened.is_none() && mark == Some(PendingMark::Deleting) {
                return Ok(());
            }
            let sent = host.send_first(&account, calendar_id, id, opened.is_some());
            let (shown, now) = sent.await?;
            as_shown = is_as_seen(&now, &shown);
        }
        match opened {
            Some(opened) => {
                let place = (account.as_str(), calendar_id);
                host.operations.no_part_waits::<Event>(place, id)?;
                has_all_it_shows(host, place, &opened, None)?;
                let ext = host.external(&account, calendar_id)?;
                event_versions::is_as_opened(ext.as_ref(), host.cache, &account, &opened).await?
            }
            None => as_shown,
        }
    };
    match as_it_was {
        true => Ok(()),
        false => Err(Error::Conflict(
            "the event is another one than it was shown as".into(),
        )),
    }
}

/// Take one occurrence out of a series ("only this one"): its slot joins the
/// series' exceptions, the series itself stays as it is. `send_cancellations`,
/// `meetings` (one of the date's own) and what comes back as for
/// [`delete_event`]. It names no version: nothing of what somebody else changed goes with
/// it.
pub async fn skip_occurrence(
    host: &EventWriteHost<'_>,
    id: &str,
    occurrence: DateTime<Utc>,
    calendar_id: &str,
    send_cancellations: bool,
    meetings: Option<&LeavingMeetings>,
) -> cal_core::Result<Option<Event>> {
    if host.account_of(calendar_id) != LOCAL_ID {
        let id = cal_core::override_id(id, occurrence);
        let calendar = Some(calendar_id);
        return delete_event(host, &id, calendar, send_cancellations, true, meetings).await;
    }
    {
        let _turn = host.turn(LOCAL_ID, id).await;
        host.still_here(LOCAL_ID, (calendar_id, id))?;
        host.skip_locally(id, occurrence)?;
    }
    host.notice.changed();
    host.meeting_of_local(id).await;
    Ok(None)
}

/// What became of your answer to an invitation.
#[derive(Debug, Clone, PartialEq)]
pub struct Answered {
    /// The event as it is shown from here on; `None` where the store has none.
    pub event: Option<Event>,
    pub outcome: AnswerOutcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerOutcome {
    /// It is at the provider now.
    Sent,
    /// It waits on this device, and the event says so.
    Waits,
    /// It is what the provider had already, and one that waited is off with it.
    AsBefore,
}

/// Answer the invitation `id` with `status`, or one occurrence of a series of them
/// ([`rsvp::respond`]). Its organizer is told, so an answer that does not go out at once
/// waits for your word as well.
///
/// `seen` is what you had before you, as you saw it: the event you answer, or the one
/// occurrence of the series you opened. A conflict where that takes place at another time
/// by now, or not at all.
pub async fn answer_event(
    host: &EventWriteHost<'_>,
    id: &str,
    calendar_id: &str,
    status: AttendeeStatus,
    seen: Option<&Event>,
) -> cal_core::Result<Answered> {
    let account = host.account_of(calendar_id);
    if account == LOCAL_ID {
        let nobody = "a calendar of this device has no invitations to answer";
        return Err(Error::Unsupported(nobody.into()));
    }
    let ext = host.external(&account, calendar_id)?;
    let (named, turn) = host.turn_now(&account, (calendar_id, id)).await;
    let id = named.as_str();
    if let Some(err) = host.not_there_yet(&account, (calendar_id, id)) {
        return Err(err);
    }
    // What tells your answer from the others is the address you were invited by.
    let you = host
        .cache
        .noted_address(&account)
        .map_err(unread)?
        .flatten();
    let read = |id: &str| -> cal_core::Result<_> {
        let shown = host.cache.held_and_shown(&account, calendar_id, id);
        Ok(shown.map_err(unread)?.map(|(_, shown)| as_kept(shown)))
    };
    let is_another = match seen.map(|seen| (seen, host.named_now(&account, calendar_id, &seen.id)))
    {
        None => false,
        Some((seen, by_now)) => match (read(&by_now)?, series_of(&by_now)) {
            (Some(now), _) => is_another_to_answer(&now, seen),
            // The store may hold no more than some months of a calendar. Where it has the
            // series, that has no such occurrence any more.
            (None, Some(series)) => read(series)?.is_some(),
            (None, None) => false,
        },
    };
    if is_another {
        let changed = "what you answer was changed since you opened it";
        return Err(Error::Conflict(changed.into()));
    }
    let change = read(id)?
        .zip(you)
        .and_then(|(shown, you)| answer(&shown, &you, status));
    let begun = match change {
        Some(change) => {
            let next = (Next::Own(Box::new(change)), Meant::default());
            host.begin(&account, (calendar_id, id), next, None, true)?
        }
        None => ItemBegun::Goes {
            sent: host
                .operations
                .item_outside::<Event>(&account, calendar_id, id, false),
            edit: None,
        },
    };
    let (sent, answered) = match begun {
        ItemBegun::Waits(kept) => {
            drop(turn);
            let change = kept.1.clone();
            let it = (calendar_id, id);
            let mut event = host.waits_or_mails(&account, it, kept, false).await?;
            let operations = host.operations;
            let outcome = match change {
                Some(change) if operations.has_arrived(&change) => AnswerOutcome::Sent,
                Some(_) => AnswerOutcome::Waits,
                // The same once more, while nobody knows whether the first arrived.
                None if operations.has_open_answer(&account, calendar_id, id) => {
                    let shown = host.cache.held_and_shown(&account, calendar_id, id);
                    event = shown.map_err(unread)?.map(|(_, shown)| shown);
                    AnswerOutcome::Waits
                }
                None => AnswerOutcome::AsBefore,
            };
            return Ok(Answered { event, outcome });
        }
        ItemBegun::Goes { sent, edit } => (sent, edit.map(|edit| edit.0)),
    };
    let invitation = ItemRef::new(calendar_id, id);
    if let Err(err) = rsvp::respond(ext.as_ref(), &invitation, status).await {
        let event = Some(host.failed((&account, calendar_id), &sent, err)?);
        let outcome = AnswerOutcome::Waits;
        return Ok(Answered { event, outcome });
    }
    if let Some(answered) = &answered {
        host.operations.item_saved(&sent, Some(answered));
    }
    host.read_again(&account, calendar_id);
    host.notice.changed();
    Ok(Answered {
        event: answered,
        outcome: AnswerOutcome::Sent,
    })
}

#[cfg(test)]
#[path = "event_save_tests.rs"]
mod tests;
