//! Changed and deleted events that wait, by the one write path of events and against a
//! server that keeps versions.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use adapter_local::SearchFilters;
use async_trait::async_trait;
use cal_core::operation::{OperationState, PendingMark};
use cal_core::{
    AttendeeStatus, Calendar, CalendarFeature, DateRange, EventRecurrence, FreeBusy, Landed,
    NewEvent, Reminder, ReminderKind, WriteRefusal,
};
use chrono::{DateTime, Utc};

use super::*;
use crate::cache::{CacheObserver, CacheRefreshStatus, CacheUpdatedPayload};
use crate::event_groups::{EventGroupsRepo, NewMember};
use crate::event_save::{delete_event, settle_event, update_event, EventSave, EventWriteHost};
use crate::operations::{PendingChange, Run};
use crate::reminders::occurrence_at;
use crate::series_read::{KeptSeries, WholeSeries};
use crate::write_fixture::{event, knows_server, Store};

const ACC: &str = "acc-x";
const CAL: &str = "cal-a";

/// What the next writes come to.
enum Answer {
    /// Nothing is written.
    Fails(Error),
    /// It is written, and the answer says this.
    Lost(Error),
    /// It is written.
    Goes,
}

/// A server that writes only over the version it holds.
#[derive(Default)]
struct Diary {
    rows: Mutex<Vec<Event>>,
    asked: Mutex<Vec<String>>,
    writes: Mutex<VecDeque<Answer>>,
    /// It never reads one event alone.
    reads_no_event: bool,
    /// It keeps one reminder, as Exchange, and answers as if it kept all.
    keeps_one_reminder: bool,
    /// The deleted occurrences it brings back when a series is saved, as Exchange.
    brings_back: Vec<DateTime<Utc>>,
    /// The ones it brings back and has no time to delete again.
    leaves_back: Vec<DateTime<Utc>>,
    /// It makes an event of its own of a changed occurrence, as Exchange past a neighbour,
    /// and has no time to delete that.
    sets_apart: bool,
    /// It moves an event from one of its calendars to another by itself.
    moves: bool,
    /// It takes forever to read an event.
    stalls: AtomicBool,
    /// Why it cannot read an event the next times.
    unread: Mutex<VecDeque<Error>>,
    /// The keys its events were created with, and the ids it gave them.
    keys: Mutex<Vec<(String, String)>>,
    /// It keeps no key, and finds no event by one.
    knows_no_key: bool,
    /// An event it finds by its key is deleted right after.
    gone_once_found: AtomicBool,
    /// It takes a while to create an event.
    is_slow: AtomicBool,
    /// Where Aperio ends: "before" or "after" it wrote what it is asked for.
    ends: Mutex<Option<&'static str>>,
    /// Its calendars are read whole.
    is_read: AtomicBool,
    /// It answers a creation with the UID of the event, and reads that under the address
    /// it is kept at as well, as CalDAV.
    by_address: bool,
    /// Your address, where it says who you are.
    knows_you_as: Mutex<Option<&'static str>>,
}

/// Whether `id` names the event `row`, or the series it belongs to, as its provider knows it.
fn is_of(row: &Event, id: &str) -> bool {
    let series = row.id.split("::").next();
    series == Some(id) || series.and_then(|it| it.split_once('|')).map(|(_, uid)| uid) == Some(id)
}

impl Diary {
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn ask(&self, what: String) {
        self.asked.lock().unwrap().push(what);
    }

    fn row(&self, id: &str) -> Option<Event> {
        let rows = self.rows.lock().unwrap();
        rows.iter().find(|row| row.id == id).cloned()
    }

    /// Somebody else changes an event there.
    fn elsewhere(&self, id: &str, change: impl FnOnce(&mut Event)) {
        let mut rows = self.rows.lock().unwrap();
        let row = rows.iter_mut().find(|row| row.id == id).unwrap();
        change(row);
        next_version(row);
    }

    /// Aperio ends `here`, if it is to: nobody waits for the answer any more.
    async fn ends(&self, here: &str) {
        let ends = self.ends.lock().unwrap().take_if(|it| *it == here);
        if ends.is_some() {
            std::future::pending::<()>().await;
        }
    }

    /// Delete what the series `id`, which an earlier try made, still has too much.
    fn go_on_with(&self, id: &str, new: NewEvent) -> cal_core::Result<Event> {
        self.ask(format!("go on with {id}"));
        self.write(id, None, |rows, at| {
            rows[at].recurrence = new.recurrence;
            next_version(&mut rows[at]);
            let made = rows[at].clone();
            rows.extend(apart_of(&made, &new.changed_occurrences));
            made
        })
    }

    /// Write what `apply` does to the event `id` under `version`.
    fn write<T>(
        &self,
        id: &str,
        version: Option<&String>,
        apply: impl FnOnce(&mut Vec<Event>, usize) -> T,
    ) -> cal_core::Result<T> {
        let answer = self.writes.lock().unwrap().pop_front();
        if let Some(Answer::Fails(err)) = answer {
            return Err(err);
        }
        let mut rows = self.rows.lock().unwrap();
        let Some(at) = rows.iter().position(|row| {
            names_the_same(&row.id, id, false) || row.ical_uid.as_deref() == Some(id)
        }) else {
            return Err(Error::NotFound(id.to_owned()));
        };
        if version.is_some() && version != rows[at].etag.as_ref() {
            return Err(Error::Conflict("another version".into()));
        }
        let done = apply(&mut rows, at);
        match answer {
            Some(Answer::Lost(err)) => Err(err),
            _ => Ok(done),
        }
    }
}

/// An occurrence gets a row of its own with its first change, where its series takes
/// place then, and under the version of that.
fn first_row(rows: &mut Vec<Event>, id: &str) {
    let Ok(Some((series, slot))) = cal_core::split_override_id(id) else {
        return;
    };
    let series = rows.iter().find(|row| row.id == series);
    let made = series.and_then(|series| {
        let etag = series.etag.clone();
        occurrence_at(series, slot).map(|made| Event { etag, ..made })
    });
    if !rows.iter().any(|row| names_the_same(&row.id, id, false)) {
        rows.extend(made);
    }
}

fn next_version(row: &mut Event) {
    let version: u32 = row.etag.as_ref().map_or(0, |etag| etag.parse().unwrap());
    row.etag = Some((version + 1).to_string());
}

#[async_trait]
impl CalendarFeature for Diary {
    fn moves_events(&self) -> bool {
        self.moves
    }
    async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        Ok(Vec::new())
    }
    async fn get_events(&self, _: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
        let is_read = self.is_read.load(Ordering::Relaxed);
        assert!(is_read, "nothing here reads a whole calendar");
        Ok(self.rows.lock().unwrap().clone())
    }
    async fn current_user_email(&self) -> cal_core::Result<Option<String>> {
        let you = *self.knows_you_as.lock().unwrap();
        if you.is_some() {
            self.ask("who are you".into());
        }
        Ok(you.map(String::from))
    }
    async fn get_series_rows(&self, master: &Event) -> cal_core::Result<Vec<Event>> {
        self.ask(format!("read {}", master.id));
        assert!(!is_own_name(&master.id), "a name of Aperio's own");
        if self.stalls.load(Ordering::Relaxed) {
            std::future::pending::<()>().await;
        }
        if self.reads_no_event {
            return Err(Error::Unsupported("no single event".into()));
        }
        if let Some(err) = self.unread.lock().unwrap().pop_front() {
            return Err(err);
        }
        let rows = self.rows.lock().unwrap();
        let of_it = rows.iter().filter(|row| is_of(row, &master.id));
        Ok(of_it.cloned().collect())
    }
    async fn create_event(&self, calendar: &str, new: NewEvent) -> cal_core::Result<Event> {
        if let Some(id) = new.resumes.clone() {
            return self.go_on_with(&id, new);
        }
        let told = if new.send_invitations { ", told" } else { "" };
        self.ask(format!("create {} in {calendar}{told}", new.title));
        self.ends("before create").await;
        if self.is_slow.load(Ordering::Relaxed) {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let answer = self.writes.lock().unwrap().pop_front();
        if let Some(Answer::Fails(err)) = answer {
            return Err(err);
        }
        let key = new.key.clone();
        let apart = new.changed_occurrences.clone();
        let made = new.not_yet_created(calendar, at("01T00:00")).as_read();
        let mut made = Event {
            id: format!("{}-there", made.title),
            etag: Some("1".into()),
            ..made
        };
        let named = key.map(|key| (key, made.id.clone()));
        self.keys.lock().unwrap().extend(named);
        let answered = made.id.clone();
        if self.by_address {
            made.ical_uid = Some(answered.clone());
            made.id = format!("/cal/{}.ics|{answered}", made.title);
        }
        {
            let mut rows = self.rows.lock().unwrap();
            if let Some(Answer::Lost(err)) = answer {
                // Its deletions and its changed occurrences come after it.
                if let Some(rule) = &mut made.recurrence {
                    rule.exceptions.clear();
                }
                rows.push(made);
                return Err(err);
            }
            rows.push(made.clone());
            rows.extend(apart_of(&made, &apart));
        }
        self.ends("after create").await;
        Ok(Event {
            id: answered,
            ..made
        })
    }
    async fn created_event_id(
        &self,
        calendar: &str,
        new: &NewEvent,
    ) -> cal_core::Result<Option<String>> {
        self.ask(format!("look for {} in {calendar}", new.title));
        if self.knows_no_key {
            return Err(Error::Unsupported("no key".into()));
        }
        let keys = self.keys.lock().unwrap();
        let of_it = keys.iter().find(|(key, _)| Some(key) == new.key.as_ref());
        let mut rows = self.rows.lock().unwrap();
        let stands = |id: &&String| rows.iter().any(|row| is_of(row, id));
        let found = of_it.map(|(_, id)| id).filter(stands).cloned();
        if self.gone_once_found.load(Ordering::Relaxed) {
            rows.retain(|row| Some(&row.id) != found.as_ref());
        }
        Ok(found)
    }
    async fn update_event(&self, event: Event) -> cal_core::Result<Event> {
        let guests = event.attendees.len();
        let with = if guests > 0 { ", with a guest" } else { "" };
        let told = if event.send_invitations { ", told" } else { "" };
        self.ask(format!("save {}{with}{told}", event.title));
        self.ends("before save").await;
        assert_eq!(event.pending, None, "never sent");
        let (id, version) = (event.id.clone(), event.etag.clone());
        if self.sets_apart && cal_core::series_master_id(&id) != id {
            let single = Event {
                id: format!("{}-there", event.title),
                etag: Some("1".into()),
                ..event.as_read()
            };
            self.rows.lock().unwrap().push(single.clone());
            return Ok(Event {
                original_left_in: Some(cal_core::OriginalLeft {
                    container: CAL.into(),
                    deletion: cal_core::OriginalDeletion::Busy,
                }),
                ..single
            });
        }
        let fails = matches!(self.writes.lock().unwrap().front(), Some(Answer::Fails(_)));
        if !fails {
            first_row(&mut self.rows.lock().unwrap(), &id);
        }
        let saved = self.write(&id, version.as_ref(), |rows, at| {
            let etag = rows[at].etag.clone();
            let mut saved = Event {
                etag,
                ..event.as_read()
            };
            next_version(&mut saved);
            rows[at] = saved.clone();
            if let Some(repeat) = &mut rows[at].recurrence {
                let back = |slot: &DateTime<Utc>| self.leaves_back.contains(slot);
                repeat.exceptions.retain(|slot| !back(slot));
            }
            if self.keeps_one_reminder {
                rows[at].reminders.truncate(1);
            }
            if event.truncate_tail_overrides {
                let of_it = |row: &Event| cal_core::series_master_id(&row.id) == event.id;
                rows.retain(|row| !of_it(row) || !ends_before(&event, &row.id));
            }
            saved.deletions_not_restored.clone_from(&self.brings_back);
            saved.deletions_left.clone_from(&self.leaves_back);
            saved.send_invitations = event.send_invitations;
            saved
        });
        self.ends("after save").await;
        saved
    }
    async fn delete_event(&self, event: &ItemRef, tell: bool) -> cal_core::Result<()> {
        let told = if tell { ", told" } else { "" };
        self.ask(format!(
            "delete {} in {}{told}",
            event.id, event.container_id
        ));
        self.write(&event.id, event.version.as_ref(), |rows, at| {
            let id = rows.remove(at).id;
            match cal_core::split_override_id(&id).unwrap() {
                Some((series, slot)) => {
                    let mut rows = rows.iter_mut();
                    skip(rows.find(|row| row.id == series).unwrap(), slot);
                }
                None => rows.retain(|row| !row.id.starts_with(&format!("{id}::"))),
            }
        })
    }
    async fn add_event_exdate(
        &self,
        series: &ItemRef,
        at: DateTime<Utc>,
        tell: bool,
    ) -> cal_core::Result<()> {
        let told = if tell { ", told" } else { "" };
        self.ask(format!("skip {} on {}{told}", series.id, at.date_naive()));
        self.write(&series.id, None, |rows, row| {
            skip(&mut rows[row], at);
        })
    }
    async fn respond_to_event(
        &self,
        event: &ItemRef,
        status: AttendeeStatus,
        tell: bool,
    ) -> cal_core::Result<()> {
        assert!(tell, "the organizer is always told");
        self.ask(format!("answer {}: {status:?}", event.id));
        self.write(&event.id, None, |rows, at| {
            replied(&mut rows[at], ME, status);
            next_version(&mut rows[at]);
        })
    }
    async fn respond_to_occurrence(
        &self,
        series: &ItemRef,
        slot: DateTime<Utc>,
        status: AttendeeStatus,
        tell: bool,
    ) -> cal_core::Result<()> {
        let id = cal_core::override_id(&series.id, slot);
        let fails = matches!(self.writes.lock().unwrap().front(), Some(Answer::Fails(_)));
        if !fails {
            first_row(&mut self.rows.lock().unwrap(), &id);
        }
        self.respond_to_event(&series.sibling(id), status, tell)
            .await
    }
    async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
        Ok(Vec::new())
    }
}

/// The address the account is invited by.
const ME: &str = "me@example.org";

/// `who` answers the invitation `row` with `status`.
fn replied(row: &mut Event, who: &str, status: AttendeeStatus) {
    let mut answers = row.attendee_responses.iter_mut();
    let answer = answers.find(|answer| answer.email == who).unwrap();
    answer.status = status;
}

fn skip(series: &mut Event, slot: DateTime<Utc>) {
    series.recurrence.as_mut().unwrap().exceptions.push(slot);
    next_version(series);
}

/// Which calendars the views were told to read again.
#[derive(Default)]
struct Views(Mutex<Vec<String>>);

impl CacheObserver for Views {
    fn cache_updated(&self, update: &CacheUpdatedPayload) {
        if update.scope == SyncScope::Events.as_str() {
            self.0.lock().unwrap().push(update.container_id.clone());
        }
    }
    fn refresh_status(&self, _: &CacheRefreshStatus) {}
    fn pending_changed(&self) {}
}

/// `changed` as the occurrences of the series `made`.
fn apart_of(made: &Event, changed: &[Event]) -> Vec<Event> {
    let named = |row: &Event| {
        let (_, slot) = cal_core::split_override_id(&row.id).unwrap().unwrap();
        Event {
            id: cal_core::override_id(&made.id, slot),
            calendar_id: made.calendar_id.clone(),
            etag: made.etag.clone(),
            ..row.clone()
        }
    };
    changed.iter().map(named).collect()
}

fn at(time: &str) -> DateTime<Utc> {
    format!("2026-08-{time}:00Z").parse().unwrap()
}

fn august() -> DateRange {
    DateRange::new(at("01T00:00"), at("31T00:00"))
}

/// The day of August `day`.
fn day(day: u32) -> DateRange {
    DateRange::new(
        at(&format!("{day:02}T00:00")),
        at(&format!("{day:02}T23:59")),
    )
}

/// Every week, but for `exceptions`.
fn weekly(exceptions: &[&str]) -> Option<EventRecurrence> {
    Some(EventRecurrence {
        rrule: "FREQ=WEEKLY".into(),
        exceptions: exceptions.iter().map(|time| at(time)).collect(),
    })
}

struct Fixture {
    diary: Arc<Diary>,
    views: Arc<Views>,
    operations: Arc<Operations>,
    /// Last: its folder goes only once nothing else holds the database.
    store: Store,
}

/// The event `id`, on Monday the 3rd from eight to nine.
fn named(id: &str) -> Event {
    Event {
        title: id.into(),
        etag: Some("1".into()),
        ..event(id, CAL)
    }
}

/// An occurrence of "Standup" with a row of its own.
fn moved_occurrence() -> Event {
    Event {
        start: at("10T14:00"),
        end: at("10T15:00"),
        ..named("Standup::rid::2026-08-10T08:00:00+00:00")
    }
}

/// `row` with the mark `pending`.
fn marked(row: Option<Event>, pending: Option<PendingMark>) -> Option<Event> {
    row.map(|row| Event { pending, ..row })
}

impl Fixture {
    /// The series "Standup" as Aperio keeps it now, with `rows`, for a surface whose
    /// question is made of that.
    fn as_told(&self, rows: impl IntoIterator<Item = Event>) -> Option<KeptSeries> {
        let series = self.store.cache.read_event(ACC, CAL, "Standup").unwrap();
        let rows = rows.into_iter().collect();
        let yours = Vec::new();
        series.map(|series| KeptSeries {
            series,
            rows,
            yours,
        })
    }

    /// The occurrence `slot` of "Standup" is called `title` from here on.
    async fn calls(&self, slot: &str, title: &str) {
        let series = self.shown("Standup").unwrap();
        let opened = Event {
            id: cal_core::override_id("Standup", at(slot)),
            ..crate::reminders::occurrence_at(&series, at(slot)).unwrap()
        };
        let saved = self.saves_over(opened, |row| row.title = title.into());
        saved.await.unwrap();
    }

    /// "Standup" for a move to `calendar`, as its provider cannot be asked now.
    async fn is_kept(&self, calendar: &str) -> WholeSeries {
        let no_route = Error::unreached("no route");
        self.diary.unread.lock().unwrap().push_back(no_route);
        let coord = Arc::new(crate::cache::RefreshCoordinator::new());
        let (reads, series) = (self.read_host(&coord), self.shown("Standup").unwrap());
        let whole = reads.whole_series(series, true, Some(calendar)).await;
        let whole = whole.unwrap();
        assert!(whole.kept.is_some());
        whole
    }

    /// An account with the event "Call" and the series "Standup" in a calendar that
    /// was read a moment ago. Must run inside a Tokio runtime.
    fn new() -> Self {
        Self::with(Diary::default(), &[])
    }

    /// `more` are rows its calendar has besides.
    fn with(diary: Diary, more: &[Event]) -> Self {
        let series = Event {
            recurrence: weekly(&[]),
            ..named("Standup")
        };
        let mut rows = vec![named("Call"), series];
        rows.extend_from_slice(more);
        *diary.rows.lock().unwrap() = rows.clone();
        let (store, diary) = (Store::new(), Arc::new(diary));
        store.calendar_account(ACC, "server", diary.clone(), &[CAL, "cal-b"]);
        let kept = store
            .cache
            .replace_calendar_events(ACC, CAL, august(), &rows);
        assert!(kept.unwrap());
        let views = Arc::new(Views::default());
        let operations = Arc::new(Operations::new(
            store.registry.clone(),
            store.cache.clone(),
            store.db.clone(),
            store.log.clone(),
            views.clone(),
        ));
        Self {
            store,
            diary,
            views,
            operations,
        }
    }

    fn host(&self) -> EventWriteHost<'_> {
        EventWriteHost {
            local: &self.store.local,
            registry: &self.store.registry,
            cache: &self.store.cache,
            db: &self.store.db,
            plugins: knows_server(),
            event_log: &self.store.log,
            operations: &self.operations,
            notice: &self.store.heard,
        }
    }

    /// The titles shown on `range`, in order of the ids.
    fn shown_in(&self, range: DateRange) -> Vec<Event> {
        let mut rows = self.store.cache.shown_events(ACC, CAL, range).unwrap();
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        rows
    }

    fn shown(&self, id: &str) -> Option<Event> {
        let rows = self.shown_in(august());
        rows.into_iter().find(|row| row.id == id)
    }

    /// Save what `change` makes of the event as an editor opened just now shows it.
    async fn saves(&self, id: &str, change: impl FnOnce(&mut Event)) -> cal_core::Result<Event> {
        let opened = self.shown(id).unwrap();
        self.saves_over(opened, change).await
    }

    /// [`Self::saves`] from an editor that showed `opened`.
    async fn saves_over(
        &self,
        opened: Event,
        change: impl FnOnce(&mut Event),
    ) -> cal_core::Result<Event> {
        let mut event = opened.clone();
        change(&mut event);
        let save = EventSave {
            event,
            previous_calendar_id: Some(CAL.into()),
            before: Some(opened),
            changed_occurrences: Vec::new(),
            may_wait: true,
            kept: None,
        };
        update_event(&self.host(), save).await
    }

    /// What a split of "Standup" asks for first, from an editor opened just now.
    async fn settles_a_split(&self) -> cal_core::Result<()> {
        let opened = self.shown("Standup");
        settle_event(&self.host(), "Standup", CAL, opened).await
    }

    async fn deletes(&self, id: &str) -> cal_core::Result<Option<Event>> {
        delete_event(&self.host(), id, Some(CAL), false, true, None).await
    }

    /// The next write meets no connection.
    fn offline(&self) {
        self.answers(Answer::Fails(Error::unreached("no route")));
    }

    fn answers(&self, answer: Answer) {
        self.diary.writes.lock().unwrap().push_back(answer);
    }

    /// Every pause is over.
    fn no_pause(&self) {
        for table in ["write_lanes", "write_operations"] {
            let sql = format!("UPDATE {table} SET not_before_ms = anchored_at_ms");
            self.store.db.with_conn(|c| c.execute(&sql, [])).unwrap();
        }
    }

    /// Send what waits, once every pause is over. What the provider was asked for that.
    async fn later(&self) -> Vec<String> {
        self.diary.asked();
        self.no_pause();
        self.operations.run(Run::Due).await;
        self.diary.asked()
    }

    fn listed(&self) -> Vec<PendingChange> {
        self.operations.list().unwrap().changes
    }

    fn states(&self) -> Vec<OperationState> {
        let listed = self.listed().into_iter();
        listed.map(|change| change.state).collect()
    }

    /// The parts the only change in the list touches.
    fn parts(&self) -> Vec<EventPart> {
        match self.listed().remove(0).what {
            Some(PendingWhat::Event(what)) => what.fields,
            other => panic!("{other:?}"),
        }
    }

    /// "Call" is in a group with an event of another calendar.
    fn grouped(&self) {
        let member = |calendar: &str, event: &str| NewMember {
            calendar_id: calendar.into(),
            event_id: event.into(),
            title: event.into(),
            starts_at: "2026-08-03T08:00:00Z".into(),
        };
        let shared = self.store.db.shared();
        EventGroupsRepo::new(&shared)
            .group(&[member(CAL, "Call"), member("cal-z", "Copy")])
            .unwrap();
    }

    fn is_grouped(&self) -> bool {
        let shared = self.store.db.shared();
        let copy = [("cal-z".to_string(), "Copy".to_string())];
        let groups = EventGroupsRepo::new(&shared).groups_for_events(&copy);
        !groups.unwrap().is_empty()
    }
}

fn title(text: &str) -> impl FnOnce(&mut Event) + '_ {
    move |row| row.title = text.into()
}

fn place(text: &str) -> impl FnOnce(&mut Event) + '_ {
    move |row| row.location = Some(text.into())
}

/// From `time` on, for an hour.
fn from(time: &str) -> impl FnOnce(&mut Event) + '_ {
    move |row| {
        row.start = at(time);
        row.end = at(time) + chrono::Duration::hours(1);
    }
}

fn guest(row: &mut Event) {
    row.attendees = vec!["guest@example.org".into()];
}

/// It has a guest, who gets the invitation as a file: such a save never waits.
fn guest_by_file(row: &mut Event) {
    guest(row);
    row.invites_by_file = true;
}

/// Without a connection the edit is kept and shown, and goes out later over what the
/// provider has by then. Only the event is read for that, never its calendar.
#[tokio::test]
async fn an_edit_without_a_connection_waits() {
    let f = Fixture::new();
    f.offline();
    let shown = f.saves("Call", title("Mine")).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(f.shown("Call"), Some(shown));
    assert_eq!(f.shown("Standup").unwrap().pending, None);
    assert_eq!(f.diary.row("Call").unwrap().title, "Call");
    let heard = ["written cal-a", "changed"];
    assert_eq!(
        f.store.heard.take(),
        heard,
        "its reminders say the new title"
    );
    assert_eq!(f.parts(), [EventPart::Title]);
    assert_eq!(f.listed()[0].item_id.as_deref(), Some("Call"));

    f.diary.elsewhere("Call", place("Turin"));
    assert_eq!(f.later().await, ["read Call", "save Mine"]);
    let row = f.diary.row("Call").unwrap();
    assert_eq!(
        (row.title.as_str(), row.location.as_deref()),
        ("Mine", Some("Turin"))
    );
    assert_eq!(f.shown("Call"), Some(row));
    assert_eq!(f.states(), [OperationState::Landed]);
    assert!(f.views.0.lock().unwrap().contains(&CAL.to_owned()));
}

/// A deletion waits too. The event stays in sight, and what hangs on it with it, until
/// the deletion arrived. Of a series every occurrence says so.
#[tokio::test]
async fn a_deletion_without_a_connection_waits() {
    let f = Fixture::with(Diary::default(), &[moved_occurrence()]);
    f.grouped();
    for id in ["Call", "Standup"] {
        f.offline();
        let shown = f.deletes(id).await.unwrap().unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Deleting));
        assert_eq!(f.shown(id), Some(shown));
    }
    let marks = f.shown_in(august()).into_iter().map(|row| row.pending);
    assert_eq!(marks.collect::<Vec<_>>(), [Some(PendingMark::Deleting); 3]);
    assert!(f.is_grouped());

    let asked = [
        "read Call",
        "delete Call in cal-a",
        "read Standup",
        "delete Standup in cal-a",
    ];
    assert_eq!(f.later().await, asked);
    assert_eq!(f.shown_in(august()), []);
    assert_eq!(f.states(), [OperationState::Landed; 2]);
    assert!(!f.is_grouped());
}

/// What arrives at once is in no list, and what is gone already counts as deleted.
#[tokio::test]
async fn what_arrives_at_once_waits_nowhere() {
    let f = Fixture::new();
    let saved = f.saves("Call", title("Mine")).await.unwrap();
    assert_eq!(saved.pending, None);
    assert_eq!(f.shown("Call"), f.diary.row("Call"));
    f.diary.rows.lock().unwrap().clear();
    assert_eq!(f.deletes("Call").await.unwrap(), None);
    assert_eq!(f.shown("Call"), None);
    assert!(f.listed().is_empty());
}

/// Somebody deleted an event whose deletion waits: that arrived, and its group ends.
#[tokio::test]
async fn a_deletion_of_what_is_gone_arrived() {
    let f = Fixture::new();
    f.grouped();
    f.offline();
    f.deletes("Call").await.unwrap();
    f.diary.rows.lock().unwrap().clear();
    assert_eq!(f.later().await, ["read Call"]);
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.shown("Call"), None);
    assert!(!f.is_grouped());
}

/// A surface that cannot show it says that it failed, and nothing is kept.
#[tokio::test]
async fn a_save_waits_only_where_the_surface_can_show_it() {
    let f = Fixture::new();
    f.offline();
    let event = Event {
        title: "Mine".into(),
        ..f.shown("Call").unwrap()
    };
    let save = EventSave {
        event,
        previous_calendar_id: None,
        before: None,
        changed_occurrences: Vec::new(),
        may_wait: false,
        kept: None,
    };
    let failed = update_event(&f.host(), save).await;
    assert_eq!(failed.unwrap_err().landed(), Landed::Never);
    f.offline();
    let failed = delete_event(&f.host(), "Call", Some(CAL), false, false, None).await;
    assert_eq!(failed.unwrap_err().landed(), Landed::Never);
    // The phone's own calendar is at hand at any time.
    let device = crate::builtin_adapters::device_calendar_kind();
    let sql = "UPDATE accounts SET adapter_kind = ?1";
    f.store.db.with_conn(|c| c.execute(sql, [device])).unwrap();
    f.offline();
    assert!(f.saves("Call", title("Mine")).await.is_err());
    f.offline();
    assert!(f.deletes("Call").await.is_err());
    assert!(f.listed().is_empty());
}

/// An event moved to another day is shown there and no longer where it was, whichever
/// days a view reads.
#[tokio::test]
async fn a_moved_event_is_shown_where_you_put_it() {
    let f = Fixture::new();
    f.offline();
    f.saves("Call", from("12T10:00")).await.unwrap();
    let on = |range| -> Vec<String> {
        let rows = f.shown_in(range).into_iter();
        rows.map(|row| row.id).collect()
    };
    assert_eq!(on(day(3)), ["Standup"]);
    // A series is asked for whole.
    assert_eq!(on(day(12)), ["Call", "Standup"]);
    assert_eq!(on(day(20)), ["Standup"]);
    // The store may have let go of it since.
    let gone = "DELETE FROM cache_events WHERE id = 'Call'";
    f.store.db.with_conn(|c| c.execute(gone, [])).unwrap();
    assert_eq!(on(day(12)), ["Call", "Standup"]);
    assert_eq!(on(day(3)), ["Standup"]);
}

/// A series waits as a whole. Moving one with changed or deleted occurrences does not:
/// only its provider knows what becomes of those.
#[tokio::test]
async fn a_series_waits_unless_its_occurrences_would_move() {
    let f = Fixture::new();
    f.offline();
    let shown = f.saves("Standup", from("04T10:00")).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(f.parts(), [EventPart::Time]);

    for apart in [false, true] {
        let more = [moved_occurrence()];
        let f = Fixture::with(Diary::default(), if apart { &more } else { &[] });
        if !apart {
            f.diary
                .elsewhere("Standup", |row| row.recurrence = weekly(&["10T08:00"]));
            let row = f.diary.row("Standup").unwrap();
            let put = |c: &Connection| put_event(c, ACC, CAL, &row);
            f.store.db.with_tx(|tx| put(tx)).unwrap();
        }
        f.offline();
        let failed = f.saves("Standup", from("04T10:00")).await;
        assert_eq!(failed.unwrap_err().landed(), Landed::Never);
        f.offline();
        let shown = f.saves("Standup", title("Daily")).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::NotSent), "{apart}");
    }
}

/// The series got a deleted occurrence while its new time waited: nobody asked you what
/// becomes of that, so it is not sent. Its new title would be.
#[tokio::test]
async fn a_waiting_move_stops_at_a_deleted_occurrence() {
    for (moves, state) in [
        (true, OperationState::Refused),
        (false, OperationState::Landed),
    ] {
        let f = Fixture::new();
        f.offline();
        let saved = match moves {
            true => f.saves("Standup", from("04T10:00")).await,
            false => f.saves("Standup", title("Daily")).await,
        };
        saved.unwrap();
        f.diary
            .elsewhere("Standup", |row| row.recurrence = weekly(&["10T08:00"]));
        let asked = f.later().await;
        assert_eq!(asked.len(), if moves { 1 } else { 2 }, "{asked:?}");
        assert_eq!(f.states(), [state]);
        let mark = moves.then_some(PendingMark::NotSaved);
        assert_eq!(f.shown("Standup"), marked(f.diary.row("Standup"), mark));
    }
}

/// A meeting invited by file does not wait. It was edited over what waits, so that goes
/// out first, and its guests hear of the event as it is then.
#[tokio::test]
async fn a_meeting_goes_out_after_what_waits() {
    let f = Fixture::new();
    f.offline();
    f.saves("Call", from("12T10:00")).await.unwrap();
    f.diary.elsewhere("Call", place("Turin"));
    f.diary.asked();
    let saved = f.saves("Call", guest_by_file).await.unwrap();
    assert_eq!(saved.pending, None);
    let asked = ["read Call", "save Call", "save Call, with a guest"];
    assert_eq!(f.diary.asked(), asked);
    let row = f.diary.row("Call").unwrap();
    assert_eq!((row.start, row.attendees.len()), (at("12T10:00"), 1));
    assert_eq!(row.location.as_deref(), Some("Turin"));
    assert_eq!(f.shown("Call"), Some(row));
    assert_eq!(f.states(), [OperationState::Landed]);

    // From then on it waits for nothing.
    f.offline();
    let failed = f.saves("Call", title("Mine")).await;
    assert_eq!(failed.unwrap_err().landed(), Landed::Never);
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// Where what waits cannot go out, neither does what was made over it and cannot wait.
#[tokio::test]
async fn nothing_overtakes_what_waits() {
    let f = Fixture::with(Diary::default(), &[moved_occurrence()]);
    for id in ["Call", "Standup"] {
        f.offline();
        f.saves(id, title("Mine")).await.unwrap();
    }
    let host = f.host();
    let occurrence = moved_occurrence().id;
    for write in ["by file", "occurrence", "deletes one"] {
        f.offline();
        f.diary.asked();
        let failed = match write {
            "by file" => f.saves("Call", guest_by_file).await.map(drop),
            "occurrence" => f.saves(&occurrence, guest_by_file).await.map(drop),
            _ => {
                let gone = delete_event(&host, &occurrence, Some(CAL), false, false, None);
                gone.await.map(drop)
            }
        };
        assert_eq!(failed.unwrap_err().landed(), Landed::Never, "{write}");
        let asked = f.diary.asked();
        assert_eq!(
            (asked.len(), asked[1].as_str()),
            (2, "save Mine"),
            "{write}"
        );
        assert_eq!(f.states(), [OperationState::Waiting; 2], "{write}");
    }
}

/// An event you save after deleting it stays, also where that save cannot wait: its
/// deletion is not sent before it.
#[tokio::test]
async fn a_meeting_saved_after_its_deletion_stays() {
    for lost in [false, true] {
        let f = Fixture::new();
        let failure = match lost {
            true => Error::Network("timed out".into()),
            false => Error::unreached("no route"),
        };
        f.answers(Answer::Fails(failure));
        let shown = f.deletes("Call").await.unwrap().unwrap();
        f.diary.asked();
        f.saves_over(shown, guest_by_file).await.unwrap();
        // What may have arrived is looked up first.
        let asked = f.diary.asked();
        assert_eq!(asked.last().unwrap(), "save Call, with a guest");
        assert_eq!(asked.len(), if lost { 2 } else { 1 }, "{asked:?}");
        assert_eq!(f.diary.row("Call").unwrap().attendees.len(), 1);
        assert_eq!(f.shown("Call"), f.diary.row("Call"));
        assert!(f.listed().is_empty());
    }
}

/// An occurrence taken out by hand of a series whose deletion waits: that one is sent,
/// and nothing is left to take out.
#[tokio::test]
async fn an_occurrence_goes_with_its_deleted_series() {
    let f = Fixture::with(Diary::default(), &[moved_occurrence()]);
    f.offline();
    f.deletes("Standup").await.unwrap();
    f.diary.asked();
    let (host, id) = (f.host(), moved_occurrence().id);
    let gone = delete_event(&host, &id, Some(CAL), false, false, None).await;
    assert_eq!(gone.unwrap(), None);
    assert_eq!(f.diary.asked(), ["read Standup", "delete Standup in cal-a"]);
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// What waits for your decision is not decided by a save that cannot wait behind it.
#[tokio::test]
async fn a_meeting_waits_for_your_decision() {
    let f = Fixture::new();
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    f.diary.elsewhere("Call", title("Theirs"));
    f.later().await;
    assert_eq!(f.states(), [OperationState::Question]);
    let failed = f.saves("Call", guest_by_file).await.unwrap_err();
    assert_eq!(failed.refusal(), Some(WriteRefusal::EarlierChangeWaits));
    assert_eq!(failed.landed(), Landed::Never);
    assert_eq!(f.diary.asked(), [] as [String; 0]);
}

/// An occurrence is changed after what waits of its series, and not at all where that
/// left the series with other occurrences than you saw.
#[tokio::test]
async fn an_occurrence_goes_out_after_its_series() {
    let f = Fixture::new();
    f.offline();
    f.saves("Standup", from("04T10:00")).await.unwrap();
    f.diary.asked();
    let id_of = |slot: &str| cal_core::override_id("Standup", at(slot));
    let (host, id) = (f.host(), id_of("11T10:00"));
    let gone = delete_event(&host, &id, Some(CAL), false, false, None).await;
    assert_eq!(gone.unwrap(), None);
    let asked = ["read Standup", "save Standup", "skip Standup on 2026-08-11"];
    assert_eq!(f.diary.asked(), asked);

    let f = Fixture::new();
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.diary.elsewhere("Standup", from("05T10:00"));
    f.diary.asked();
    let (host, id) = (f.host(), id_of("10T08:00"));
    let failed = delete_event(&host, &id, Some(CAL), false, false, None).await;
    assert!(matches!(failed, Err(Error::Conflict(_))), "{failed:?}");
    assert_eq!(f.diary.asked(), ["read Standup", "save Daily"]);

    // One that somebody else deleted moves no other.
    let f = Fixture::new();
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    let deleted = weekly(&["10T08:00"]);
    f.diary.elsewhere("Standup", |row| row.recurrence = deleted);
    let (host, id) = (f.host(), id_of("17T08:00"));
    let gone = delete_event(&host, &id, Some(CAL), false, false, None).await;
    gone.unwrap();
    let row = f.diary.row("Standup").unwrap();
    assert_eq!(row.recurrence, weekly(&["10T08:00", "17T08:00"]));
}

/// A new time that was refused is not sent along with the next save: the guest would
/// hear of a time you did not see.
#[tokio::test]
async fn nobody_is_invited_to_a_time_you_did_not_see() {
    let f = Fixture::new();
    f.offline();
    f.saves("Call", from("12T10:00")).await.unwrap();
    let shown = f.shown("Call").unwrap();
    f.answers(Answer::Fails(Error::server_refused(403, "read only")));
    f.diary.asked();
    let failed = f.saves_over(shown, guest_by_file).await;
    assert!(matches!(failed, Err(Error::Conflict(_))), "{failed:?}");
    assert_eq!(f.diary.asked(), ["read Call", "save Call"]);
    assert_eq!(f.states(), [OperationState::Refused]);
}

/// Before the first of several writes that build on one another, what waits is sent.
/// Where something still waits, or the event is another one by then, none of them is
/// made.
#[tokio::test]
async fn what_waits_is_settled_before_a_series_is_split() {
    let f = Fixture::new();
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.offline();
    f.diary.asked();
    let failed = f.settles_a_split().await.unwrap_err();
    assert_eq!(failed.landed(), Landed::Never);
    assert_eq!(f.states(), [OperationState::Waiting]);

    f.diary.asked();
    f.settles_a_split().await.unwrap();
    let asked = ["read Standup", "save Daily", "read Standup"];
    assert_eq!(f.diary.asked(), asked);
    assert_eq!(f.states(), [OperationState::Landed]);
    let shown = f.shown("Standup");
    let cut = f.saves("Standup", |row| {
        row.truncate_tail_overrides = true;
        row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=2".into();
    });
    cut.await.unwrap();
    assert_eq!(f.diary.asked(), ["save Daily"], "{shown:?}");

    // Somebody else gave it another place: the new part would have the old one.
    let f = Fixture::new();
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.diary.elsewhere("Standup", place("Turin"));
    let failed = f.settles_a_split().await;
    assert!(matches!(failed, Err(Error::Conflict(_))), "{failed:?}");

    // You are asked about it.
    let f = Fixture::new();
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    f.diary.elsewhere("Standup", title("Theirs"));
    f.later().await;
    let failed = f.settles_a_split().await.unwrap_err();
    assert_eq!(failed.refusal(), Some(WriteRefusal::EarlierChangeWaits));
}

/// Nothing waits, and somebody else has changed the series since it was opened: its new
/// part would lack that, and the cut be refused after its guests heard of it. What this
/// app saved since stands in the way of neither.
#[tokio::test]
async fn a_series_somebody_changed_is_not_split() {
    for reads_no_event in [false, true] {
        let diary = || Diary {
            reads_no_event,
            ..Diary::default()
        };
        let f = Fixture::with(diary(), &[]);
        let opened = f.shown("Standup").unwrap();
        let host = f.host();
        let settles = || settle_event(&host, "Standup", CAL, Some(opened.clone()));
        settles().await.unwrap();
        assert_eq!(f.diary.asked(), ["read Standup"]);

        f.saves("Standup", title("Daily")).await.unwrap();
        settles().await.unwrap();

        f.diary.elsewhere("Standup", place("Turin"));
        let rows = [
            f.diary.row("Call").unwrap(),
            f.diary.row("Standup").unwrap(),
        ];
        let cache = &f.store.cache;
        let read = cache.replace_calendar_events(ACC, CAL, august(), &rows);
        assert!(read.unwrap());
        let failed = settles().await;
        assert!(matches!(failed, Err(Error::Conflict(_))), "{failed:?}");
        // One occurrence may leave it all the same.
        f.diary.asked();
        settle_event(&f.host(), "Standup", CAL, None).await.unwrap();
        assert_eq!(f.diary.asked(), [] as [String; 0]);
    }

    let f = Fixture::new();
    let opened = f.shown("Standup").unwrap();
    f.diary.rows.lock().unwrap().clear();
    let failed = settle_event(&f.host(), "Standup", CAL, Some(opened)).await;
    assert!(matches!(failed, Err(Error::NotFound(_))), "{failed:?}");
}

/// A save of yours brings what somebody else changed before it. Of that an editor may show
/// the texts by then: it put a meeting's link into them.
#[tokio::test]
async fn a_series_is_split_by_an_editor_that_shows_what_a_save_brought() {
    let f = Fixture::new();
    let opened = f.shown("Standup").unwrap();
    f.diary.elsewhere("Standup", place("Turin"));
    f.saves("Standup", title("Daily")).await.unwrap();

    let host = f.host();
    let failed = settle_event(&host, "Standup", CAL, Some(opened.clone())).await;
    assert!(matches!(failed, Err(Error::Conflict(_))), "{failed:?}");
    let shown = Event {
        location: Some("Turin".into()),
        ..opened
    };
    let settled = settle_event(&host, "Standup", CAL, Some(shown)).await;
    settled.unwrap();
}

/// What a provider does not keep of a save of yours is no change of somebody else's,
/// whether that waited or not.
#[tokio::test]
async fn a_series_is_split_where_its_provider_keeps_less_than_it_was_sent() {
    let reminds = |minutes_before| Reminder {
        kind: ReminderKind::Relative { minutes_before },
        sound: None,
    };
    let twice = |row: &mut Event| row.reminders = vec![reminds(5), reminds(60)];
    for (waited, before) in [(false, false), (false, true), (true, false), (true, true)] {
        let diary = Diary {
            keeps_one_reminder: true,
            ..Diary::default()
        };
        let f = Fixture::with(diary, &[]);
        let host = f.host();
        let earlier = f.shown("Standup");
        if waited {
            f.offline();
        }
        f.saves("Standup", twice).await.unwrap();
        let opened = if before { earlier } else { f.shown("Standup") };
        let settled = settle_event(&host, "Standup", CAL, opened).await;
        settled.unwrap_or_else(|e| panic!("{waited} {before}: {e}"));
        assert_eq!(f.diary.row("Standup").unwrap().reminders.len(), 1);
    }
}

/// The same in a calendar of this device, where a sync brings the other devices' changes.
#[tokio::test]
async fn a_local_series_another_device_changed_is_not_split() {
    let f = Fixture::new();
    let local = &f.store.local;
    let home = local.create_calendar("Home", None, None, None).unwrap().id;
    let series = Event {
        recurrence: weekly(&[]),
        ..event("Standup", &home)
    };
    let new = crate::event_write::event_at_target(&series, Vec::new(), true);
    let made = local.create_event(&home, new).await.unwrap();
    let opened = local.get_event_by_id(&made.id).unwrap().unwrap();
    let host = f.host();
    let settles = || settle_event(&host, &made.id, &home, Some(opened.clone()));
    settles().await.unwrap();
    let synced = Event {
        location: Some("Turin".into()),
        ..opened.clone()
    };
    local.update_event(synced).await.unwrap();
    let failed = settles().await;
    assert!(matches!(failed, Err(Error::Conflict(_))), "{failed:?}");

    local
        .delete_event(&ItemRef::new(&home, &made.id), false)
        .await
        .unwrap();
    let failed = settles().await;
    assert!(matches!(failed, Err(Error::NotFound(_))), "{failed:?}");
}

/// One occurrence leaves a series that will be deleted: that goes on being deleted, and
/// is left alone. Where you are asked about its deletion, nothing is written before you
/// have decided, and a cut decides it neither.
#[tokio::test]
async fn an_occurrence_that_leaves_its_series_keeps_none_of_it() {
    let f = Fixture::new();
    f.offline();
    f.deletes("Standup").await.unwrap();
    f.diary.asked();
    settle_event(&f.host(), "Standup", CAL, None).await.unwrap();
    assert_eq!(f.diary.asked(), [] as [String; 0]);
    assert_eq!(f.states(), [OperationState::Waiting]);
    let mark = |f: &Fixture| f.shown("Standup").unwrap().pending;
    assert_eq!(mark(&f), Some(PendingMark::Deleting));

    f.diary.elsewhere("Standup", title("Theirs"));
    f.later().await;
    assert_eq!(mark(&f), Some(PendingMark::DeletionQuestion));
    f.diary.asked();
    let settled = settle_event(&f.host(), "Standup", CAL, None).await;
    let cut = f.saves("Standup", |row| {
        row.truncate_tail_overrides = true;
        row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=2".into();
    });
    for refused in [settled, cut.await.map(|_| ())] {
        let refused = refused.unwrap_err();
        assert_eq!(refused.refusal(), Some(WriteRefusal::EarlierChangeWaits));
    }
    assert_eq!(mark(&f), Some(PendingMark::DeletionQuestion));
    assert_eq!(f.diary.asked(), [] as [String; 0]);
}

/// The copy a series is cut from was read before what waited of it arrived, and its
/// provider had another version by then without a change of the series.
#[tokio::test]
async fn a_series_is_cut_from_the_copy_read_before_it_was_settled() {
    let f = Fixture::new();
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    let read = f.shown("Standup").unwrap();
    f.diary.elsewhere("Standup", |_| ());
    let opened = Some(read.clone());
    settle_event(&f.host(), "Standup", CAL, opened)
        .await
        .unwrap();
    let cut = f.saves_over(read, |row| {
        row.truncate_tail_overrides = true;
        row.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=2".into();
    });
    assert_eq!(cut.await.unwrap().title, "Daily");
}

/// An occurrence with a row of its own says what its series says.
#[tokio::test]
async fn an_occurrence_says_what_waits_of_its_series() {
    let f = Fixture::with(Diary::default(), &[moved_occurrence()]);
    f.offline();
    f.saves("Standup", title("Daily")).await.unwrap();
    let occurrence = moved_occurrence().id;
    let mark = |f: &Fixture| f.shown(&occurrence).unwrap().pending;
    assert_eq!(mark(&f), Some(PendingMark::NotSent));
    f.offline();
    f.deletes("Standup").await.unwrap();
    assert_eq!(mark(&f), Some(PendingMark::Deleting));
    let hits = (f.store.cache).search_events_fts("\"Standup\"", &SearchFilters::default());
    let hits = hits.unwrap().into_iter();
    let marks: Vec<_> = hits.map(|event| (event.id, event.pending)).collect();
    assert!(
        marks.contains(&(occurrence.clone(), Some(PendingMark::Deleting))),
        "{marks:?}"
    );
}

/// What the edit leaves alone counts as the provider has it, where a waiting change
/// did not arrive. Where it changes the same, you are told and nothing is sent.
#[tokio::test]
async fn a_meeting_is_saved_over_what_really_stands_there() {
    for clashes in [false, true] {
        let f = Fixture::new();
        f.offline();
        f.saves("Call", title("Mine")).await.unwrap();
        let shown = f.shown("Call").unwrap();
        f.answers(Answer::Fails(Error::server_refused(403, "read only")));
        f.diary.elsewhere("Call", place("Turin"));
        f.diary.asked();
        let saved = f.saves_over(shown, |row| {
            guest_by_file(row);
            if clashes {
                row.location = Some("Rome".into());
            }
        });
        let saved = saved.await;
        let row = f.diary.row("Call").unwrap();
        assert_eq!(
            (row.title.as_str(), row.location.as_deref()),
            ("Call", Some("Turin"))
        );
        if clashes {
            assert!(matches!(saved, Err(Error::Conflict(_))), "{saved:?}");
            assert_eq!(f.diary.asked(), ["read Call", "save Mine"]);
        } else {
            assert_eq!(saved.unwrap().title, "Call");
            let asked = ["read Call", "save Mine", "save Call, with a guest"];
            assert_eq!(f.diary.asked(), asked);
        }
        assert_eq!(f.states(), [OperationState::Refused]);
    }
}

/// Somebody was invited while your change waited: it might be mailed, so you are asked.
#[tokio::test]
async fn what_became_a_meeting_is_a_question() {
    for deletes in [false, true] {
        let f = Fixture::new();
        f.offline();
        match deletes {
            true => f.deletes("Call").await.map(drop).unwrap(),
            false => f.saves("Call", title("Mine")).await.map(drop).unwrap(),
        }
        f.diary.elsewhere("Call", guest);
        assert_eq!(f.later().await, ["read Call"]);
        assert_eq!(f.states(), [OperationState::Question]);
        let mark = match deletes {
            true => PendingMark::DeletionQuestion,
            false => PendingMark::Question,
        };
        assert_eq!(f.shown("Call").unwrap().pending, Some(mark));
        let listed = f.listed().remove(0);
        assert!(f.operations.decide(&listed.id, true).unwrap());
        let asked = f.later().await;
        assert!(asked.len() == 2, "{asked:?}");
        assert_eq!(f.diary.row("Call").is_none(), deletes);
    }
}

/// An event that goes to another calendar goes as it was shown, and nothing that waited
/// is left to send.
#[tokio::test]
async fn a_moved_event_takes_what_waits_along() {
    let f = Fixture::new();
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    f.diary.asked();
    let shown = f.shown("Call").unwrap();
    let to = |row: &mut Event| row.calendar_id = "cal-b".into();
    let moved = f.saves_over(shown, to).await.unwrap();
    assert_eq!((moved.title.as_str(), moved.pending), ("Mine", None));
    assert_eq!(
        f.diary.asked(),
        ["create Mine in cal-b", "delete Call in cal-a"]
    );
    assert!(f.listed().is_empty());
    assert_eq!(f.later().await, [] as [String; 0]);
}

/// A provider that reads no single event cannot say whether the change still fits: that
/// is said once, instead of trying forever.
#[tokio::test]
async fn a_change_that_cannot_be_looked_up_fails() {
    let f = Fixture::with(
        Diary {
            reads_no_event: true,
            ..Diary::default()
        },
        &[],
    );
    f.offline();
    f.saves("Call", title("Mine")).await.unwrap();
    assert_eq!(f.later().await, ["read Call"]);
    assert_eq!(f.states(), [OperationState::Refused]);
    let theirs = marked(f.diary.row("Call"), Some(PendingMark::NotSaved));
    assert_eq!(f.shown("Call"), theirs);
}

/// A save whose answer got lost is looked up before anything is sent once more.
#[tokio::test]
async fn a_save_without_an_answer_is_looked_up() {
    for arrived in [false, true] {
        let f = Fixture::new();
        let lost = Error::Network("timed out".into());
        f.answers(match arrived {
            true => Answer::Lost(lost),
            false => Answer::Fails(lost),
        });
        let shown = f.saves("Call", title("Mine")).await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
        let sent: &[&str] = match arrived {
            true => &["read Call"],
            false => &["read Call", "save Mine"],
        };
        assert_eq!(f.later().await, sent);
        assert_eq!(f.states(), [OperationState::Landed]);
        assert_eq!(f.shown("Call"), f.diary.row("Call"));
        assert_eq!(f.shown("Call").unwrap().title, "Mine");
    }
}

#[path = "answers_tests.rs"]
mod answers;

#[path = "cuts_tests.rs"]
mod cuts;

#[path = "detaches_tests.rs"]
mod detaches;

#[path = "links_tests.rs"]
mod links;

#[path = "mail_tests.rs"]
mod mail;

#[path = "moves_tests.rs"]
mod moves;

#[path = "new_events_tests.rs"]
mod new_events;

#[path = "occurrences_tests.rs"]
mod occurrences;

#[path = "splits_tests.rs"]
mod splits;
