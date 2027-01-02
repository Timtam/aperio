//! Reminder trigger enumeration (DESIGN.md §14) — the Tauri-free core.
//!
//! Walks every reminder source (the local SQLite store + each registered
//! external adapter), expands recurrence, resolves relative offsets to absolute
//! UTC times, and produces a flat list of [`Trigger`]s within a window. The
//! §14.4 notification sound is resolved here too (via [`crate::sound`]), at
//! enumerate time.
//!
//! `aperio-host` makes of them what rings: its clock sleeps until the next
//! trigger, for a frontend that is running then (the desktop), and its calls
//! hand the list over ahead of time, for one whose system rings (the phone).
//! What fires when is said here alone; how it is heard belongs to a frontend.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;

use cal_core::live_activity::LiveOccurrence;
use cal_core::message::{words, Message};
use cal_core::operation::is_leaving;
use cal_core::reminder_rows::{days_before_end, defaults_attached, nearest_day};
use cal_core::reminder_tap::Tap;
use cal_core::reminder_words::{all_day_words, late_words};
use cal_core::series_times::EventTimes;
use cal_core::spawn::moved_turn;
use cal_core::{
    is_mine_or_unassigned, series_master_id, ContactsFeature, DateRange, Event, EventRecurrence,
    ItemKind, MovedFrom, NewEvent, PlacedReminder, RecurrenceEnd, RecurrenceFrequency, Reminder,
    ReminderKind, Series, SoundConfig, Task, TaskRecurrence, TaskUser, Zone,
};
use chrono::{
    DateTime, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc,
};
use ical_mapping::zone_definitions::device_zone;
use rusqlite::params;
use serde::Deserialize;
use tracing::{debug, warn};

use crate::account_traffic::for_something_waited_for;
use crate::accounts::{AccountsRepo, AdapterKind};
use crate::cache::{native_id, own_person_asked, CacheStore, Lookup, SyncScope};
use crate::calendar_settings::default_reminders_key;
use crate::db::{DbResult, SharedConn};
use crate::registry::AdapterRegistry;
use crate::sound::{ContainerKind, SoundPrefs};
use crate::task_reminders::{kept_by_list, tasks_with_some, Kept};
use crate::user_prefs::{settings, UserPrefsRepo};

/// One concrete reminder occurrence, after expanding recurrence and resolving
/// relative offsets to absolute UTC times.
///
/// `relevant_until` is the wall-clock time after which firing this reminder no
/// longer makes sense — the event's end for timed events, the task's due time
/// otherwise. The clock's catch-up logic uses it to decide whether
/// a past-trigger reminder should still fire at app start.
#[derive(Debug, Clone)]
pub struct Trigger {
    pub item_id: String,
    pub item_kind: ItemKind,
    /// The owning container — a task's `list_id`, an event's `calendar_id`. Lets
    /// a reminders UI route a tap on this row to the underlying item's editor.
    pub container_id: String,
    pub title: String,
    /// What stands under the title.
    pub body: Message,
    pub trigger_at: DateTime<Utc>,
    pub relevant_until: DateTime<Utc>,
    /// The occurrence's own start instant (NOT `trigger_at`, which for an all-day
    /// item is the day-carryover fire time).
    pub start: DateTime<Utc>,
    /// The item is an all-day event (its reminders anchor to the day-carryover
    /// time). Tasks and timed events are `false`.
    pub all_day: bool,
    /// Effective notification sound, already resolved through the §14.4
    /// hierarchy (reminder → item → container → global → System).
    pub sound: SoundConfig,
    /// The reminder is at a fixed time rather than relative to the start. On a
    /// series every occurrence reports that same instant; the Live Activity rule
    /// gives it to the one occurrence it belongs to
    /// (`cal_core::live_activity`).
    pub absolute: bool,
    /// The name Aperio gave the item until its provider has it (`Task::was`): a
    /// reminder that rang under it does not ring again once the item has another id.
    pub was: Option<String>,
}

impl Trigger {
    /// What a tap on the notification of this reminder opens.
    pub fn tap(&self) -> Tap {
        let (item, container) = (self.item_id.clone(), self.container_id.clone());
        match self.item_kind {
            ItemKind::Event => Tap::Event {
                event_id: item,
                calendar_id: container,
                start: self.start,
            },
            ItemKind::Task => Tap::Task {
                task_id: item,
                list_id: container,
            },
        }
    }
}

/// A small grace added to the later of `relevant_until` and the reminder's own
/// moment when deciding whether a past-trigger reminder is still worth firing —
/// lets a reminder for an event that started a couple of minutes ago still
/// ring, and one set for after the end ring just as late. The clock reads this when
/// filtering pending triggers; exposed so it and [`catchup_eligible`]'s tests
/// share one value.
pub const CATCH_UP_GRACE: ChronoDuration = ChronoDuration::minutes(5);

/// Window the external-adapter fan-out fetches per pass (now ± these). Slightly
/// wider than the desktop overview's forward window so one fetch serves both.
const EXTERNAL_PAST_DAYS: i64 = 7;
const EXTERNAL_FUTURE_DAYS: i64 = 90;

/// `SELECT id, title, start_utc, end_utc, reminders, rrule, rrule_exceptions,
/// calendar_id, all_day, tzid FROM events` — `end_utc` drives each
/// event's duration (the catch-up relevance window); `rrule`/`rrule_exceptions`
/// drive per-occurrence expansion; `calendar_id` resolves the §14.4 container
/// sound; `all_day` routes the reminder to the day-carryover anchor instead of
/// a minutes-before-midnight offset; `tzid` is the zone a series expands
/// in, the one the calendar views expand it in. `location` and `description`
/// are only read for the Live Activity plan ([`OccurrenceSink`]). One that waits to be created
/// in another account instead is reminded of there (migration 0072).
const EVENT_QUERY: &str = "SELECT id, title, start_utc, end_utc, reminders, \
    rrule, rrule_exceptions, calendar_id, all_day, tzid, location, \
    description FROM events \
    WHERE id NOT IN (SELECT item_id FROM moved_away WHERE account_id = 'local')";

/// `SELECT id, title, scheduled_date, scheduled_time, deadline_date,
/// deadline_time, reminders, recurrence, list_id, status, moved_from FROM tasks` —
/// `recurrence` is the JSON `TaskRecurrence`; `scheduled_time` pairs each date
/// with its own time-of-day; `list_id` resolves the §14.4 container sound;
/// `status` leaves a finished task out ([`stored_status_is_finished`]). One that waits to be
/// created in another account instead is reminded of there (migration 0072).
const TASK_QUERY: &str = "SELECT id, title, \
    scheduled_date, scheduled_time, \
    deadline_date, deadline_time, \
    reminders, recurrence, list_id, status, moved_from FROM tasks \
    WHERE id NOT IN (SELECT item_id FROM moved_away WHERE account_id = 'local')";

/// [`cal_core::TaskStatus::is_over`] for the `status` column of the local store. A done or cancelled task
/// reminds of nothing. Its reminders stay on it (a task reopened rings again), but no scan
/// turns them into triggers.
fn stored_status_is_finished(status: Option<&str>) -> bool {
    matches!(status, Some("completed") | Some("cancelled"))
}

/// Local-only collector: every event + task reminder trigger from the local
/// SQLite store whose absolute trigger time falls inside `[earliest, latest]`.
/// No "already fired" filtering — callers layer that on. Loads the §14.4 sound
/// snapshot ONCE before locking the connection (the scan holds the lock for its
/// whole pass and `std::sync::Mutex` isn't reentrant).
pub fn enumerate_local_triggers(
    db: &SharedConn,
    earliest: DateTime<Utc>,
    latest: DateTime<Utc>,
) -> Vec<Trigger> {
    enumerate_local_scan(db, earliest, latest, None)
}

/// [`enumerate_local_triggers`], and with a `sink` also every occurrence of
/// every local event it reads — reminders or not — for the Live Activity plan.
pub fn enumerate_local_scan(
    db: &SharedConn,
    earliest: DateTime<Utc>,
    latest: DateTime<Utc>,
    mut sink: Option<&mut OccurrenceSink>,
) -> Vec<Trigger> {
    let sound_prefs = SoundPrefs::load(db);
    // Read the day-carryover anchor BEFORE locking the connection — the pref
    // read takes its own lock and `std::sync::Mutex` isn't reentrant.
    let day_start = day_start_time(db);
    // Local calendars have no adapter, so the external fan-out's overlay never
    // sees them: read their configured defaults here, BEFORE the scan locks the
    // connection (each pref read takes its own lock).
    let calendar_defaults = local_calendar_default_reminders(db);
    // The reminders Aperio keeps for single events, read the same way and for
    // the same reason.
    let event_local = event_local_reminder_map(db);
    let conn = match db.lock() {
        Ok(c) => c,
        Err(err) => {
            warn!(?err, "reminder DB mutex poisoned");
            return Vec::new();
        }
    };
    let mut acc: Vec<Trigger> = Vec::new();

    // Events — RRULE-expanded so a recurring local event fires a reminder for
    // each occurrence in the window. `end_utc` flows into each occurrence's
    // `relevant_until` for the catch-up logic.
    if let Ok(mut stmt) = conn.prepare(EVENT_QUERY) {
        if let Ok(mut rows) = stmt.query(params![]) {
            while let Some(row) = rows.next().unwrap_or(None) {
                let id: String = row.get(0).unwrap_or_default();
                let title: String = row.get(1).unwrap_or_default();
                let start_str: String = row.get(2).unwrap_or_default();
                let end_str: String = row.get(3).unwrap_or_default();
                let reminders_json: Option<String> = row.get(4).unwrap_or(None);
                let rrule: Option<String> = row.get(5).unwrap_or(None);
                let exceptions_json: Option<String> = row.get(6).unwrap_or(None);
                let calendar_id: String = row.get(7).unwrap_or_default();
                let all_day: bool = row.get(8).unwrap_or(false);
                let tzid: Option<String> = row.get(9).unwrap_or(None);
                let location: Option<String> = row.get(10).unwrap_or(None);
                let description: Option<String> = row.get(11).unwrap_or(None);
                // The calendar's defaults ride along — the same merge rule
                // `event_triggers` applies to adapter-backed calendars.
                let (reminders, added_defaults) = effective_reminders_by_origin(
                    &parse_reminders(reminders_json.as_deref()).unwrap_or_default(),
                    calendar_defaults
                        .get(&calendar_id)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                    event_local
                        .get(&(calendar_id.clone(), series_master_id(&id).to_string()))
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                );
                let Ok(start) = start_str.parse::<DateTime<Utc>>() else {
                    continue;
                };
                let end = end_str.parse::<DateTime<Utc>>().unwrap_or(start);
                let duration = (end - start).max(ChronoDuration::zero());
                let recurrence = rrule.map(|rule| {
                    EventRecurrence::new(rule, parse_rrule_exceptions(exceptions_json.as_deref()))
                });
                // The stored zone, read as the views and `event_triggers` read
                // it: without it a series stamped with the device's zone
                // stepped in UTC here and its reminders drifted by DST.
                let zone = recurrence.as_ref().and(tzid.as_deref());
                // Every event counts for the plan, reminders or not: one
                // without can still be what comes next. Local events are
                // Aperio's own and never cancelled.
                if let Some(sink) = sink.as_deref_mut() {
                    sink.push(
                        OccurrenceSource {
                            id: &id,
                            was: None,
                            calendar_id: &calendar_id,
                            title: &title,
                            location: location.as_deref(),
                            description: description.as_deref(),
                            start,
                            end,
                            all_day,
                            cancelled: false,
                        },
                        recurrence.as_ref(),
                        zone,
                    );
                }
                if reminders.is_empty() && added_defaults.is_empty() {
                    continue;
                }
                acc.extend(occurrence_triggers(
                    &id,
                    ItemKind::Event,
                    &title,
                    start,
                    recurrence.as_ref(),
                    zone,
                    &reminders,
                    &added_defaults,
                    duration,
                    earliest,
                    latest,
                    &sound_prefs,
                    ContainerKind::Calendar,
                    &calendar_id,
                    all_day.then_some(day_start),
                ));
            }
        }
    }

    // Tasks — recurrence-aware via the same `occurrence_triggers` primitive.
    if let Ok(mut stmt) = conn.prepare(TASK_QUERY) {
        if let Ok(mut rows) = stmt.query(params![]) {
            while let Some(row) = rows.next().unwrap_or(None) {
                let id: String = row.get(0).unwrap_or_default();
                let title: String = row.get(1).unwrap_or_default();
                let scheduled_date: Option<String> = row.get(2).unwrap_or(None);
                let scheduled_time: Option<String> = row.get(3).unwrap_or(None);
                let deadline_date: Option<String> = row.get(4).unwrap_or(None);
                let deadline_time: Option<String> = row.get(5).unwrap_or(None);
                let reminders_json: Option<String> = row.get(6).unwrap_or(None);
                let recurrence_json: Option<String> = row.get(7).unwrap_or(None);
                let list_id: String = row.get(8).unwrap_or_default();
                let status: Option<String> = row.get(9).unwrap_or(None);
                let moved_json: Option<String> = row.get(10).unwrap_or(None);
                if stored_status_is_finished(status.as_deref()) {
                    continue;
                }

                let Some(reminders) = parse_reminders(reminders_json.as_deref()) else {
                    continue;
                };

                let rule = recurrence_json.and_then(|json| serde_json::from_str(&json).ok());
                let moved = moved_json.and_then(|json| serde_json::from_str(&json).ok());
                let days = (
                    day_and_time(scheduled_date, scheduled_time),
                    day_and_time(deadline_date, deadline_time),
                );
                for (due, recurrence) in task_dues(days, moved.unwrap_or_default(), rule.as_ref()) {
                    acc.extend(occurrence_triggers(
                        &id,
                        ItemKind::Task,
                        &title,
                        due,
                        recurrence.as_ref(),
                        None,
                        &reminders,
                        &[],
                        ChronoDuration::zero(),
                        earliest,
                        latest,
                        &sound_prefs,
                        ContainerKind::TaskList,
                        &list_id,
                        None, // tasks are never all-day
                    ));
                }
            }
        }
    }
    acc
}

/// Fan out across every registered external adapter and pull a snapshot of
/// every event + task reminder trigger within the fixed `now ± EXTERNAL_*_DAYS`
/// horizon. An account the account gate holds, and one whose read fails, rings
/// from what the cache keeps (`FamilyRead`); one dead account never blanks
/// the rest. Events with no VALARM fall back to the calendar's stored default
/// reminders (the iOS "Default Alert Times" behaviour). Tasks assigned only to
/// OTHERS in a shared list are dropped (the day-start ownership rule).
pub async fn enumerate_external_triggers(
    registry: &Arc<AdapterRegistry>,
    cache: &CacheStore,
    db: &SharedConn,
) -> Vec<Trigger> {
    enumerate_external_scan(registry, cache, db, None).await
}

/// [`enumerate_external_triggers`], and with a `sink` also every occurrence of
/// every event it reads, for the Live Activity plan.
///
/// With a sink the device-local accounts are READ too, though they still ring
/// nothing here: their appointments are real ones that can come next, or be a
/// copy of an appointment that does have a reminder.
pub async fn enumerate_external_scan(
    registry: &Arc<AdapterRegistry>,
    cache: &CacheStore,
    db: &SharedConn,
    mut sink: Option<&mut OccurrenceSink>,
) -> Vec<Trigger> {
    let mut pass = ExternalPass::load(db);
    let device_accounts = device_local_accounts(db);
    let mut acc: Vec<Trigger> = Vec::new();

    // ── Calendars → events ────────────────────────────────────────────────
    for (account_id, adapter) in registry.snapshot_calendar_adapters() {
        let device_local = device_accounts.contains(&account_id);
        if device_local && sink.is_none() {
            continue;
        }
        let mut read = FamilyRead::new(cache, &account_id);
        let Some(calendars) = read
            .read(
                SyncScope::Calendars,
                "",
                adapter.list_calendars(),
                |cache| cache.read_calendars(&account_id),
            )
            .await
        else {
            continue;
        };
        let range = pass.range;
        for cal in calendars {
            let Some(events) = read
                .read(
                    SyncScope::Events,
                    &cal.id,
                    adapter.get_events(&cal.id, range),
                    |cache| cache.read_events(&account_id, &cal.id, range),
                )
                .await
            else {
                continue;
            };
            if !device_local {
                pass.heal(db, &cal.id, &events);
            }
            let events = events_that_ring(cache, &account_id, &cal.id, range, events);
            if let Some(sink) = sink.as_deref_mut() {
                sink.push_events(&events);
            }
            if device_local {
                continue;
            }
            acc.extend(pass.calendar_triggers(db, &cal.id, &events));
        }
    }

    // ── Task lists → tasks ────────────────────────────────────────────────
    for (account_id, adapter) in registry.snapshot_task_adapters() {
        // Its own reminders ring by themselves, not those Aperio keeps of its tasks.
        let device_local = device_accounts.contains(&account_id);
        if device_local && pass.kept_of_tasks.is_empty() {
            continue;
        }
        // "me" for this account, so a shared list's tasks assigned only to
        // OTHERS produce no reminder. `None` for local-style adapters with no
        // identity → nothing is filtered. Fetched once per account; on the
        // desktop this whole pass is wrapped in the external TTL cache.
        let mut read = FamilyRead::new(cache, &account_id);
        let me = read.person(adapter.as_ref()).await;
        let Some(lists) = read
            .read(
                SyncScope::TaskLists,
                "",
                adapter.list_task_lists(),
                |cache| cache.read_task_lists(&account_id),
            )
            .await
        else {
            continue;
        };
        for list in lists {
            if device_local && !pass.kept_of_tasks.contains_key(&list.id) {
                continue;
            }
            let Some(tasks) = read
                .read(
                    SyncScope::Tasks,
                    &list.id,
                    adapter.get_tasks(&list.id),
                    |cache| cache.read_tasks(&account_id, &list.id),
                )
                .await
            else {
                continue;
            };
            let tasks = tasks_that_ring(cache, &account_id, &list.id, tasks);
            let whose = (me.as_ref(), device_local);
            acc.extend(pass.task_list_triggers(&list.id, tasks, whose));
        }
    }

    acc
}

/// How a reminder read takes one family (calendars or tasks) of one external
/// account (stage 1b-1b-5a-2, Toni 2026-12-21): from what the cache keeps
/// while the account gate holds the family (G1), else from the provider. Once
/// a provider read of the family fails, offline, with a server error, or busy
/// with or without a wait, the rest of the family comes from the cache in
/// this read too (Q2): a failed read used to drop the account's reminders
/// until the next good scan, and on the phone cancelled its notifications.
/// Asking who you are is a read of the tasks family ([`Self::person`]).
/// Nothing here counts a round or writes a failure to the cache; the warm
/// pass does that. The gate's observer under the adapters sees the provider
/// calls made here as any other (stage 1b-1b-3); a held family is not asked, nor
/// one that comes to be held while a call waits for its turn (stage 4-4): nobody
/// pressed anything, but a reminder that is due waits for the answer.
struct FamilyRead<'a> {
    cache: &'a CacheStore,
    account: &'a str,
    /// A provider read of this family failed in this read.
    failed: bool,
    /// The cache answered for a held family, and the log said so once.
    held_said: bool,
}

impl<'a> FamilyRead<'a> {
    fn new(cache: &'a CacheStore, account: &'a str) -> Self {
        Self {
            cache,
            account,
            failed: false,
            held_said: false,
        }
    }

    /// Your own person at the account, so a shared list's tasks assigned only
    /// to others ring nothing (stage 1b-1b-5a), read first, before the
    /// family's lists: the person noted last where the gate holds the tasks,
    /// else asked; a failed lookup is a failed read of the family, so the rest
    /// of it comes from the cache. `None`, which filters nothing, where no
    /// person is known.
    async fn person(&mut self, adapter: &dyn cal_core::TasksFeature) -> Option<TaskUser> {
        let (person, failed) =
            own_person_asked(self.cache, adapter, self.account, Lookup::Waits).await;
        if failed {
            warn!(
                account_id = %self.account,
                "a reminder read of who you are failed; the cache answers for the rest of this family",
            );
            self.failed = true;
        }
        person.ok().flatten()
    }

    /// One `container` of `scope` (`""` for the listing): `live` asks the
    /// provider, `kept` reads the cache. `None` where the cache must answer
    /// but never loaded the container (it rings nothing until a read lands,
    /// G1), or cannot be read.
    async fn read<T>(
        &mut self,
        scope: SyncScope,
        container: &str,
        live: impl Future<Output = cal_core::Result<T>>,
        kept: impl FnOnce(&CacheStore) -> DbResult<T>,
    ) -> Option<T> {
        if !self.failed {
            if self.cache.held(self.account, scope).is_none() {
                match for_something_waited_for(live).await {
                    Ok(rows) => return Some(rows),
                    Err(err) => {
                        warn!(
                            account_id = %self.account,
                            container,
                            ?err,
                            "a reminder read failed; the cache answers for the rest of this family",
                        );
                        self.failed = true;
                    }
                }
            } else if !self.held_said {
                self.held_said = true;
                debug!(
                    account_id = %self.account,
                    scope = scope.as_str(),
                    "the account waits out a named wait; its reminders come from the cache",
                );
            }
        }
        let rows = match self.cache.ever_loaded(self.account, scope, container) {
            Ok(true) => kept(self.cache),
            Ok(false) => return None,
            Err(err) => Err(err),
        };
        rows.map_err(|err| {
            warn!(
                account_id = %self.account,
                container,
                ?err,
                "the cache could not answer a reminder read",
            );
        })
        .ok()
    }
}

/// What reading ONE external calendar or list again came to
/// ([`external_calendar_triggers`], [`external_task_list_triggers`]).
#[derive(Debug)]
pub enum ContainerTriggers {
    /// Read: these replace what a cache holds for the container.
    Read(Vec<Trigger>),
    /// Not read: no route to an adapter, or neither the provider nor the
    /// cache answered (the read failed or the gate holds the account, and the
    /// cache never loaded the container). Keep what the cache holds; the next
    /// full scan settles it. An empty answer here would silence the container
    /// until then.
    Unread,
    /// More than one account lists this container: a calendar shared into
    /// two accounts has the same id in both, and each account reads its own
    /// reminders on it. A route names one of them, so only the full scan
    /// computes this container.
    Shared,
}

/// The reminder triggers of ONE external calendar, computed as the full scan
/// ([`enumerate_external_triggers`]) computes them.
///
/// For a host that keeps the full scan (`aperio-host`'s clock of the reminders):
/// that scan reads every calendar of every account from its server, so it
/// runs every few minutes, not after each write. After a write to one
/// calendar, or when the external refresh reports it changed, the host reads
/// just that one again; else a reminder set or moved a moment ago would ring
/// late, and one of an occurrence deleted a moment ago would still ring.
/// A device-local calendar rings nothing here, as in the full scan, and the
/// read takes the calendar from the provider or the cache as the full scan
/// does (`FamilyRead`).
pub async fn external_calendar_triggers(
    registry: &Arc<AdapterRegistry>,
    cache: &CacheStore,
    db: &SharedConn,
    calendar_id: &str,
) -> ContainerTriggers {
    if listed_by_several_accounts(db, ContainerTable::Calendars, calendar_id) {
        return ContainerTriggers::Shared;
    }
    let Some(account_id) = registry.account_for_calendar(calendar_id) else {
        return ContainerTriggers::Unread;
    };
    if device_local_accounts(db).contains(&account_id) {
        return ContainerTriggers::Read(Vec::new());
    }
    let Some(adapter) = registry.calendar_adapter(&account_id) else {
        return ContainerTriggers::Unread;
    };
    let mut pass = ExternalPass::load(db);
    let range = pass.range;
    let events = FamilyRead::new(cache, &account_id)
        .read(
            SyncScope::Events,
            calendar_id,
            adapter.get_events(calendar_id, range),
            |cache| cache.read_events(&account_id, calendar_id, range),
        )
        .await;
    match events {
        Some(events) => {
            pass.heal(db, calendar_id, &events);
            let events = events_that_ring(cache, &account_id, calendar_id, range, events);
            ContainerTriggers::Read(pass.calendar_triggers(db, calendar_id, &events))
        }
        None => ContainerTriggers::Unread,
    }
}

/// [`external_calendar_triggers`] for ONE external task list: its tasks that
/// are mine or nobody's, as the full scan reads them.
pub async fn external_task_list_triggers(
    registry: &Arc<AdapterRegistry>,
    cache: &CacheStore,
    db: &SharedConn,
    list_id: &str,
) -> ContainerTriggers {
    if listed_by_several_accounts(db, ContainerTable::TaskLists, list_id) {
        return ContainerTriggers::Shared;
    }
    let Some(account_id) = registry.account_for_task_list(list_id) else {
        return ContainerTriggers::Unread;
    };
    let device_local = device_local_accounts(db).contains(&account_id);
    let pass = ExternalPass::load(db);
    if device_local && !pass.kept_of_tasks.contains_key(list_id) {
        return ContainerTriggers::Read(Vec::new());
    }
    let Some(adapter) = registry.task_adapter(&account_id) else {
        return ContainerTriggers::Unread;
    };
    let mut read = FamilyRead::new(cache, &account_id);
    let me = read.person(adapter.as_ref()).await;
    let tasks = read
        .read(
            SyncScope::Tasks,
            list_id,
            adapter.get_tasks(list_id),
            |cache| cache.read_tasks(&account_id, list_id),
        )
        .await;
    match tasks {
        Some(tasks) => {
            let tasks = tasks_that_ring(cache, &account_id, list_id, tasks);
            let whose = (me.as_ref(), device_local);
            ContainerTriggers::Read(pass.task_list_triggers(list_id, tasks, whose))
        }
        None => ContainerTriggers::Unread,
    }
}

/// `tasks`, as the provider or the cache answered them, as they are shown: one
/// with a change that waits rings by what you saved, and one that will be
/// deleted no more.
fn tasks_that_ring(cache: &CacheStore, account: &str, list: &str, tasks: Vec<Task>) -> Vec<Task> {
    let mut tasks = cache.shown_over(account, list, tasks);
    tasks.retain(|task| !is_leaving(task.pending));
    tasks
}

/// [`tasks_that_ring`] for the `events` of a calendar that touch `range`: one you moved
/// rings where you put it.
fn events_that_ring(
    cache: &CacheStore,
    account: &str,
    calendar: &str,
    range: DateRange,
    events: Vec<Event>,
) -> Vec<Event> {
    let mut events = cache.shown_over_events(account, calendar, range, events);
    events.retain_mut(|event| {
        let leaves = is_leaving(event.pending);
        // Its series would ring in its place: it stands there as a deleted one does.
        event.cancelled |= leaves;
        !leaves || !matches!(cal_core::split_override_id(&event.id), Ok(None))
    });
    events
}

#[derive(Clone, Copy)]
enum ContainerTable {
    Calendars,
    TaskLists,
}

/// Whether the external listing cache has this container under more than
/// one account. The route map keeps one account per id, the listing cache
/// one row per account and id. Unreadable counts as no: the container is
/// then read through its route, as if only one account had it.
fn listed_by_several_accounts(db: &SharedConn, table: ContainerTable, id: &str) -> bool {
    let sql = match table {
        ContainerTable::Calendars => {
            "SELECT COUNT(DISTINCT account_id) FROM cache_calendars WHERE id = ?1"
        }
        ContainerTable::TaskLists => {
            "SELECT COUNT(DISTINCT account_id) FROM cache_task_lists WHERE id = ?1"
        }
    };
    let Ok(conn) = db.lock() else {
        return false;
    };
    conn.query_row(sql, params![id], |row| row.get::<_, i64>(0))
        .map(|accounts| accounts > 1)
        .unwrap_or(false)
}

/// What every external collector reads once per pass: the window, the §14.4
/// sound snapshot, the day-carryover anchor and the reminders Aperio keeps
/// for single events. The full scan reads it once for all accounts; a
/// refresh of one calendar or list reads it for itself. Both then turn rows
/// into triggers through the same two methods, so a refreshed calendar rings
/// as the full scan would have it ring.
struct ExternalPass {
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    /// The FETCH window: wider than `[from, to]`, because recurring masters
    /// and single events may sit outside the reminder window yet still ring
    /// inside it. The expansion of each series is bounded per item, by its
    /// own reminders (`occurrence_triggers`).
    range: DateRange,
    sound_prefs: SoundPrefs,
    /// Day-carryover anchor for all-day events.
    day_start: NaiveTime,
    /// The reminders Aperio keeps for single events of these calendars.
    event_local: EventLocalReminderMap,
    /// Those it keeps for tasks, by the lists that have some.
    kept_of_tasks: HashMap<String, Kept>,
}

impl ExternalPass {
    /// No connection lock is held on this async path, so loading the
    /// snapshots here is deadlock-free.
    fn load(db: &SharedConn) -> Self {
        let now = Utc::now();
        let from = now - ChronoDuration::days(EXTERNAL_PAST_DAYS);
        let to = now + ChronoDuration::days(EXTERNAL_FUTURE_DAYS);
        let (occ_from, occ_to) = occurrence_window(from, to);
        Self {
            from,
            to,
            range: DateRange::new(occ_from, occ_to),
            sound_prefs: SoundPrefs::load(db),
            day_start: day_start_time(db),
            event_local: event_local_reminder_map(db),
            kept_of_tasks: kept_of_tasks(db),
        }
    }

    /// The reminders Aperio keeps for events whose provider reminted their id follow
    /// them, in this pass too. `events` is what the provider has of the calendar in the
    /// window a reminder could fire in: one that only looks gone, because its deletion
    /// waits, still has its own.
    fn heal(&mut self, db: &SharedConn, calendar_id: &str, events: &[Event]) {
        let window = (self.range.start, self.range.end);
        for (old_id, new_id) in heal_local_reminders_for_calendar(db, calendar_id, events, window) {
            if let Some(reminders) = self.event_local.remove(&(calendar_id.to_string(), old_id)) {
                self.event_local
                    .insert((calendar_id.to_string(), new_id), reminders);
            }
        }
    }

    /// The triggers of one calendar's events, read in this pass.
    fn calendar_triggers(
        &self,
        db: &SharedConn,
        calendar_id: &str,
        events: &[Event],
    ) -> Vec<Trigger> {
        event_triggers(
            events,
            &calendar_default_reminders(db, calendar_id),
            &self.event_local,
            &self.sound_prefs,
            self.from,
            self.to,
            self.day_start,
            false,
        )
    }

    /// The triggers of the tasks of `list`. What its provider stores of reminders rings for
    /// those that are mine or nobody's, and not where the device rings by that itself. What
    /// Aperio keeps of them somebody set here, so it always does.
    fn task_list_triggers(
        &self,
        list: &str,
        mut tasks: Vec<Task>,
        (me, rings_itself): (Option<&TaskUser>, bool),
    ) -> Vec<Trigger> {
        let kept = self.kept_of_tasks.get(list);
        for task in &mut tasks {
            if rings_itself || !is_mine_or_unassigned(&task.assignees, me) {
                task.reminders = kept.map_or(Vec::new(), |kept| kept.reminders_of(task).to_vec());
            }
        }
        task_triggers(&tasks, &self.sound_prefs, self.from, self.to)
    }
}

/// What Aperio keeps of the reminders of tasks. Unread, none of them rings in this pass.
fn kept_of_tasks(db: &SharedConn) -> HashMap<String, Kept> {
    let Ok(conn) = db.lock() else {
        return HashMap::new();
    };
    kept_by_list(&conn).unwrap_or_else(|err| {
        warn!(%err, "reminder scan: what Aperio keeps of tasks could not be read");
        HashMap::new()
    })
}

/// The device-local accounts (iOS EventKit / Android CalendarProvider). They
/// are EXCLUDED from Aperio's reminder scheduling: the OS itself fires the
/// alarms on the device's own calendar + reminders, so scheduling Aperio
/// notifications for them — including via the calendar-default-reminder
/// fallback — would double-notify. Every other external provider (CalDAV /
/// Graph / EWS / Google / Vikunja / Todoist) doesn't self-notify, so it stays
/// in.
///
/// An unreadable account list leaves the set EMPTY, i.e. nothing suppressed.
/// That is the deliberate choice, not an oversight: the two directions trade
/// a duplicate alert against a missing one, and a missing appointment
/// reminder is the worse of the two. The scan re-runs on its own cadence, so
/// the duplicates last at most one pass. Logged so it isn't silent.
fn device_local_accounts(db: &SharedConn) -> HashSet<String> {
    match AccountsRepo::new(db).list() {
        Ok(accounts) => accounts
            .into_iter()
            .filter(|account| account.adapter_kind == AdapterKind::DEVICE_CALENDAR)
            .map(|account| account.id)
            .collect(),
        Err(err) => {
            warn!(
                ?err,
                "reminder scan: couldn't list accounts; device-local calendars may \
                 double-notify for this pass",
            );
            HashSet::new()
        }
    }
}

/// Birthday-calendar reminder triggers. The synthetic birthday calendars
/// (§10.3) aren't adapters, so [`enumerate_external_triggers`] never sees them —
/// left alone they'd fire nothing. This collector synthesises each birthday
/// calendar's all-day events (LOCAL contacts in-process, EXTERNAL from the
/// snapshot cache — never a network fetch) and applies that calendar's
/// configured DEFAULT reminders (`calendar.<id>.defaultReminders`, via
/// [`calendar_default_reminders`]).
///
/// Birthday events carry no per-event reminders of their own, so a birthday
/// calendar with no configured defaults fires nothing — the feature is opt-in
/// per calendar (e.g. the user adds "one week before"). Being all-day, each
/// reminder fires at the day-carryover time a whole number of days before the
/// birthday, exactly like a regular all-day event (see `all_day_trigger_time`).
pub async fn enumerate_birthday_triggers(
    local: &dyn ContactsFeature,
    registry: &Arc<AdapterRegistry>,
    cache: &Arc<CacheStore>,
    db: &SharedConn,
) -> Vec<Trigger> {
    let now = Utc::now();
    let from = now - ChronoDuration::days(EXTERNAL_PAST_DAYS);
    let to = now + ChronoDuration::days(EXTERNAL_FUTURE_DAYS);
    // Birthday events are synthesised here rather than stored, so nothing can
    // key a private reminder to one yet; the map is read anyway so the merge
    // rule stays literally the same call on every path.
    let event_local = event_local_reminder_map(db);
    // Widen the synthesis window (a birthday whose reminder rings inside the
    // window may sit just outside `[from, to]`).
    let (occ_from, occ_to) = occurrence_window(from, to);
    let range = DateRange::new(occ_from, occ_to);

    let sound_prefs = SoundPrefs::load(db);
    let day_start = day_start_time(db);

    let mut acc: Vec<Trigger> = Vec::new();
    // What they are called is nowhere said here.
    let name = |_: &str, list: &cal_core::ContactList| list.name.clone();
    let calendars = crate::birthdays::list_birthday_calendars(local, registry, cache, &name);
    for (cal, _account_id) in calendars.await {
        // Opt-OUT, not opt-in: a birthday calendar nobody has configured gets
        // the built-in default rather than silence. Only a list the user
        // deliberately emptied stays quiet.
        let defaults = configured_calendar_default_reminders(db, &cal.id)
            .unwrap_or_else(birthday_default_reminders);
        if defaults.is_empty() {
            continue;
        }
        let Some(events) =
            crate::birthdays::synthesise_birthday_events(local, registry, cache, &cal.id, range)
                .await
        else {
            continue;
        };
        // A birthday calendar's defaults are its events' own reminders.
        acc.extend(event_triggers(
            &events,
            &defaults,
            &event_local,
            &sound_prefs,
            from,
            to,
            day_start,
            true,
        ));
    }
    acc
}

/// Combined local + external enumeration within `[earliest, latest]`, for
/// callers without the clock's snapshot of the accounts (the phone).
/// External triggers use their own fixed horizon then get filtered to the
/// window. The desktop instead calls the local + external collectors separately
/// so it can wrap the external fetch in its TTL cache.
///
/// With a `sink`, also the occurrences of every event the SAME pass read. The
/// Live Activity plan and the notification list then come from one reading: two
/// passes read every account live and could see two different states, and a
/// reminder would be doubled or lost between them.
pub async fn enumerate_scan(
    db: &SharedConn,
    registry: &Arc<AdapterRegistry>,
    cache: &CacheStore,
    earliest: DateTime<Utc>,
    latest: DateTime<Utc>,
    mut sink: Option<&mut OccurrenceSink>,
) -> Vec<Trigger> {
    let mut acc = enumerate_local_scan(db, earliest, latest, sink.as_deref_mut());
    for t in enumerate_external_scan(registry, cache, db, sink).await {
        if t.trigger_at >= earliest && t.trigger_at <= latest {
            acc.push(t);
        }
    }
    acc
}

/// Where a scan collects the occurrences it reads, for the Live Activity plan
/// (`cal_core::live_activity`): every event, with or without reminders, expanded
/// into occurrences that overlap `[from, to]`, each with its local day on this
/// device.
pub struct OccurrenceSink {
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    device: Zone,
    occurrences: Vec<LiveOccurrence>,
}

/// One event's fields, as both the local rows and the adapters' events have
/// them.
struct OccurrenceSource<'a> {
    id: &'a str,
    /// [`Event::was`]; a local event has none.
    was: Option<&'a str>,
    calendar_id: &'a str,
    title: &'a str,
    location: Option<&'a str>,
    description: Option<&'a str>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    all_day: bool,
    cancelled: bool,
}

impl OccurrenceSink {
    /// On this device's clock.
    pub fn new(from: DateTime<Utc>, to: DateTime<Utc>) -> Self {
        Self::on_clock(from, to, device_clock())
    }

    /// On a given clock, so a test does not depend on the machine's zone.
    fn on_clock(from: DateTime<Utc>, to: DateTime<Utc>, device: Zone) -> Self {
        Self {
            from,
            to,
            device,
            occurrences: Vec::new(),
        }
    }

    pub fn into_occurrences(self) -> Vec<LiveOccurrence> {
        self.occurrences
    }

    /// An adapter's events, with the slots their single changes stand in for
    /// taken out of the series — exactly as [`event_triggers`] takes them out.
    fn push_events(&mut self, events: &[Event]) {
        let overridden = override_slots(events.iter().map(|ev| ev.id.as_str()));
        for ev in events {
            let recurrence = ev
                .recurrence
                .as_ref()
                .map(|rec| without_overridden_slots(rec, overridden.get(ev.id.as_str())));
            self.push(
                OccurrenceSource {
                    id: &ev.id,
                    was: ev.was.as_deref(),
                    calendar_id: &ev.calendar_id,
                    title: &ev.title,
                    location: ev.location.as_deref(),
                    description: ev.description.as_deref(),
                    start: ev.start,
                    end: ev.end,
                    all_day: ev.all_day,
                    cancelled: ev.cancelled,
                },
                recurrence.as_ref(),
                ev.series_zone(),
            );
        }
    }

    fn push(
        &mut self,
        event: OccurrenceSource<'_>,
        recurrence: Option<&EventRecurrence>,
        zone: Option<&str>,
    ) {
        let first = EventTimes {
            start: event.start,
            end: event.end.max(event.start),
        };
        let series = recurrence.map(|rec| (rec, repeating(event.start, rec, event.all_day, zone)));
        let starts = match &series {
            // An occurrence that began before `from` and still runs counts, so the expansion
            // starts a duration earlier. A day may be an hour longer than the first.
            Some((rec, series)) => {
                let from = self.from - first.length() - ChronoDuration::hours(1);
                starts_of(rec, series, self.device, from, self.to)
            }
            None => vec![event.start],
        };
        // A single change of a series names the slot it stands in for; that is
        // its identity, whatever time it has been moved to.
        let slot = cal_core::split_override_id(event.id)
            .ok()
            .flatten()
            .map(|(_, slot)| slot);
        for start in starts {
            let end = match &series {
                Some((_, series)) => series.clock(self.device).times_at(first, start).end,
                None => first.end,
            };
            if end < self.from || start > self.to {
                continue;
            }
            self.occurrences.push(LiveOccurrence {
                item_id: event.id.to_string(),
                lasting_id: event.was.unwrap_or(event.id).to_string(),
                calendar_id: event.calendar_id.to_string(),
                series_id: series_master_id(event.id).to_string(),
                original_start: slot.or(recurrence.map(|_| start)),
                title: event.title.to_string(),
                location: event.location.map(str::to_string),
                description: event.description.map(str::to_string),
                start,
                end,
                local_day: start.with_timezone(&self.device).date_naive(),
                all_day: event.all_day,
                cancelled: event.cancelled,
            });
        }
    }
}

/// How far back a start looks for a moment it has not rung for: a year and a
/// bit, so a yearly series still has one. The same bound for every kind, so a
/// remembered row whose `rung_at` lies further back is one no start can ask for
/// again (a moment never lies after the start that rang it), and pruning it
/// cannot bring a reminder back. An entry whose moment is older reminds of
/// nothing at a start.
const APP_START_LOOKBACK_DAYS: i64 = 400;

/// `app_start` reminders from the LOCAL store that are due at this start: the
/// entry's moment has passed, lies within `APP_START_LOOKBACK_DAYS`, and this
/// device has not rung for it yet ([`mark_app_start_rung`]). Local-only by
/// design — no wire format carries `ReminderKind::AppStart` (CalDAV/Graph/EWS
/// round-trips drop it).
///
/// The moment is an event's start or a task's due time; for a series of
/// either, its LATEST past occurrence, so each occurrence that passes rings
/// once at the next start, and several missed ones ring once (Toni,
/// 2026-11-08). A done or cancelled task rings for nothing
/// ([`cal_core::TaskStatus::is_over`]).
///
/// Until 2026-11 nothing remembered what had rung and no status was asked: a
/// task due yesterday rang at every start for as long as it existed, ticked
/// off or not, and a series rang for its very first occurrence forever.
pub fn enumerate_app_start_triggers(db: &SharedConn) -> Vec<Trigger> {
    let now = Utc::now();
    let horizon = now - ChronoDuration::days(APP_START_LOOKBACK_DAYS);
    let within = |moment: DateTime<Utc>| moment <= now && moment >= horizon;
    let sound_prefs = SoundPrefs::load(db);
    let conn = match db.lock() {
        Ok(c) => c,
        Err(err) => {
            warn!(?err, "reminder DB mutex poisoned");
            return Vec::new();
        }
    };
    let rung = app_start_rung(&conn);
    let already = |kind: ItemKind, id: &str, all_day: bool, moment: DateTime<Utc>| {
        rung.contains(&(
            kind.as_str().to_string(),
            id.to_string(),
            app_start_key(kind, all_day, moment, &Local),
        ))
    };
    let mut acc: Vec<Trigger> = Vec::new();

    if let Ok(mut stmt) = conn.prepare(EVENT_QUERY) {
        if let Ok(mut rows) = stmt.query(params![]) {
            while let Some(row) = rows.next().unwrap_or(None) {
                let id: String = row.get(0).unwrap_or_default();
                let title: String = row.get(1).unwrap_or_default();
                let start_str: String = row.get(2).unwrap_or_default();
                let reminders_json: Option<String> = row.get(4).unwrap_or(None);
                let rrule: Option<String> = row.get(5).unwrap_or(None);
                let exceptions_json: Option<String> = row.get(6).unwrap_or(None);
                let calendar_id: String = row.get(7).unwrap_or_default();
                let all_day: bool = row.get(8).unwrap_or(false);
                let tzid: Option<String> = row.get(9).unwrap_or(None);
                let Some(reminders) = parse_reminders(reminders_json.as_deref()) else {
                    continue;
                };
                if !reminders
                    .iter()
                    .any(|r| matches!(r.kind, ReminderKind::AppStart))
                {
                    continue;
                }
                let Ok(start) = start_str.parse::<DateTime<Utc>>() else {
                    continue;
                };
                let recurrence = rrule.map(|rule| {
                    EventRecurrence::new(rule, parse_rrule_exceptions(exceptions_json.as_deref()))
                });
                let zone = recurrence.as_ref().and(tzid.as_deref());
                let Some(moment) =
                    latest_past_moment(start, recurrence.as_ref(), zone, all_day, now)
                        .filter(|m| within(*m))
                else {
                    continue;
                };
                if already(ItemKind::Event, &id, all_day, moment) {
                    continue;
                }
                for r in &reminders {
                    if matches!(r.kind, ReminderKind::AppStart) {
                        acc.push(Trigger {
                            item_id: id.clone(),
                            item_kind: ItemKind::Event,
                            container_id: calendar_id.clone(),
                            title: title.clone(),
                            body: late_words(moment, all_day),
                            trigger_at: now,
                            relevant_until: moment,
                            start: moment,
                            all_day,
                            sound: sound_prefs.resolve(
                                r.sound.as_ref(),
                                &id,
                                ContainerKind::Calendar,
                                &calendar_id,
                            ),
                            absolute: false,
                            was: None,
                        });
                    }
                }
            }
        }
    }

    for due in app_start_tasks(&conn) {
        let asks = |r: &&Reminder| matches!(r.kind, ReminderKind::AppStart);
        if !due.reminders.iter().any(|r| asks(&r)) {
            continue;
        }
        let past = due.dues.iter().filter_map(|(due, recurrence)| {
            latest_past_moment(*due, recurrence.as_ref(), None, false, now)
        });
        let Some(moment) = past.max().filter(|m| within(*m)) else {
            continue;
        };
        // An account can name a task by its version as well, and by its address once it is
        // read; a new one rang under the name Aperio gave it.
        let (own, after) = (native_id(&due.id), due.id.split_once('|'));
        let mut names = [Some(own), after.map(|(_, id)| id), due.was.as_deref()]
            .into_iter()
            .flatten();
        if names.any(|id| already(ItemKind::Task, id, false, moment)) {
            continue;
        }
        for r in due.reminders.iter().filter(asks) {
            acc.push(Trigger {
                item_id: due.id.clone(),
                item_kind: ItemKind::Task,
                container_id: due.list.clone(),
                title: due.title.clone(),
                body: late_words(moment, false),
                trigger_at: now,
                relevant_until: moment,
                start: moment,
                all_day: false,
                sound: sound_prefs.resolve(
                    r.sound.as_ref(),
                    &due.id,
                    ContainerKind::TaskList,
                    &due.list,
                ),
                absolute: false,
                was: due.was.clone(),
            });
        }
    }
    acc
}

/// A task that may ring at the start of the app.
struct AppStartTask {
    id: String,
    title: String,
    list: String,
    reminders: Vec<Reminder>,
    dues: Vec<(DateTime<Utc>, Option<EventRecurrence>)>,
    was: Option<String>,
}

/// The tasks with reminders that are not finished: those of Aperio's own, and those of an
/// account, with what Aperio keeps of them. No provider stores such a reminder.
fn app_start_tasks(conn: &rusqlite::Connection) -> Vec<AppStartTask> {
    let mut found = Vec::new();
    if let Ok(mut stmt) = conn.prepare(TASK_QUERY) {
        if let Ok(mut rows) = stmt.query(params![]) {
            while let Some(row) = rows.next().unwrap_or(None) {
                let scheduled_date: Option<String> = row.get(2).unwrap_or(None);
                let scheduled_time: Option<String> = row.get(3).unwrap_or(None);
                let deadline_date: Option<String> = row.get(4).unwrap_or(None);
                let deadline_time: Option<String> = row.get(5).unwrap_or(None);
                let reminders_json: Option<String> = row.get(6).unwrap_or(None);
                let recurrence_json: Option<String> = row.get(7).unwrap_or(None);
                let status: Option<String> = row.get(9).unwrap_or(None);
                let moved_json: Option<String> = row.get(10).unwrap_or(None);
                if stored_status_is_finished(status.as_deref()) {
                    continue;
                }
                let Some(reminders) = parse_reminders(reminders_json.as_deref()) else {
                    continue;
                };
                // A series of tasks repeats the way the regular scan and the
                // views read it.
                let rule = recurrence_json.and_then(|json| serde_json::from_str(&json).ok());
                let moved = moved_json.and_then(|json| serde_json::from_str(&json).ok());
                let days = (
                    day_and_time(scheduled_date, scheduled_time),
                    day_and_time(deadline_date, deadline_time),
                );
                found.push(AppStartTask {
                    id: row.get(0).unwrap_or_default(),
                    title: row.get(1).unwrap_or_default(),
                    list: row.get(8).unwrap_or_default(),
                    reminders,
                    dues: task_dues(days, moved.unwrap_or_default(), rule.as_ref()),
                    was: None,
                });
            }
        }
    }
    let of_accounts = tasks_with_some(conn).unwrap_or_else(|err| {
        warn!(%err, "app start: what Aperio keeps of tasks could not be read");
        Vec::new()
    });
    let open = of_accounts
        .into_iter()
        .filter(|task| !task.status.is_over());
    found.extend(open.map(|task| {
        let days = (
            (task.scheduled_date, task.scheduled_time),
            (task.deadline_date, task.deadline_time),
        );
        AppStartTask {
            dues: task_dues(days, task.moved_from, task.recurrence.as_ref()),
            id: task.id,
            title: task.title,
            list: task.list_id,
            reminders: task.reminders,
            was: task.was,
        }
    }));
    found
}

/// The entry's latest moment at or before `now`: `first` itself without a
/// recurrence, else its latest occurrence. The occurrences are looked for in
/// windows that grow back from `now`, because one expansion stops at
/// [`cal_core::MOST_OCCURRENCES`] counted from its OLD end: over 400 days a
/// series by the minute would end a year ago, at a different stale instant at
/// every start. The first window that holds one holds the latest.
fn latest_past_moment(
    first: DateTime<Utc>,
    recurrence: Option<&EventRecurrence>,
    zone: Option<&str>,
    all_day: bool,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    // An all-day occurrence's day begins at the device's midnight, read on
    // the operating system's clock, which can be an hour from the bundled
    // data's: never ring it the evening before.
    let on_device = |moment: DateTime<Utc>| {
        if all_day {
            all_day_midnight_on(moment, &Local)
        } else {
            moment
        }
    };
    let Some(rec) = recurrence else {
        let first = on_device(first);
        return (first <= now).then_some(first);
    };
    for days in [2, 31, APP_START_LOOKBACK_DAYS] {
        let latest = starts_of(
            rec,
            &repeating(first, rec, all_day, zone),
            device_clock(),
            now - ChronoDuration::days(days),
            now + ChronoDuration::seconds(1),
        )
        .into_iter()
        .map(on_device)
        .filter(|occurrence| *occurrence <= now)
        .max();
        if latest.is_some() {
            return latest;
        }
    }
    None
}

/// What a device remembers an app-start moment as. A timed event's start is
/// an instant. A task's due time ("09:00" when it has none) and an all-day
/// event's day are wall-clock values: in another zone the same moment is
/// another instant, so they are remembered as the wall clock reads them in
/// `zone` (the device's), and a trip does not ring them again.
fn app_start_key<Tz: TimeZone>(
    kind: ItemKind,
    all_day: bool,
    moment: DateTime<Utc>,
    zone: &Tz,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let local = moment.with_timezone(zone);
    match (kind, all_day) {
        (ItemKind::Event, false) => moment.to_rfc3339(),
        (ItemKind::Event, true) => all_day_date(moment, zone).format("%Y-%m-%d").to_string(),
        (ItemKind::Task, _) => local.format("%Y-%m-%dT%H:%M:%S").to_string(),
    }
}

/// The moments this device has rung "on next app start" reminders for:
/// (kind, item id, [`app_start_key`]). Empty when the table cannot be read,
/// which costs one more ring, never a lost one.
fn app_start_rung(conn: &rusqlite::Connection) -> HashSet<(String, String, String)> {
    let Ok(mut stmt) = conn.prepare("SELECT item_kind, item_id, moment FROM app_start_rung") else {
        return HashSet::new();
    };
    stmt.query_map(params![], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })
    .map(|rows| rows.flatten().collect())
    .unwrap_or_default()
}

/// Remember that `rung` — triggers [`enumerate_app_start_triggers`] gave and
/// the caller showed — rang on this device, so the next start leaves them
/// out. Rows rung before the lookback go: their moments lie further back
/// still, where no start looks.
pub fn mark_app_start_rung(db: &SharedConn, rung: &[Trigger]) {
    let moments: Vec<AppStartRung> = rung
        .iter()
        .map(|t| AppStartRung {
            item_kind: t.item_kind,
            item_id: t.item_id.clone(),
            all_day: t.all_day,
            start: t.start,
        })
        .collect();
    mark_app_start_moments(db, &moments);
}

/// One app-start reminder a device showed, as much of it as its memory
/// needs: what the phone hands back of an entry `enumerate_app_start_triggers`
/// gave it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct AppStartRung {
    pub item_kind: ItemKind,
    pub item_id: String,
    pub all_day: bool,
    /// The moment it rang for: the trigger's `start`.
    pub start: DateTime<Utc>,
}

/// [`mark_app_start_rung`] for moments rather than whole triggers.
pub fn mark_app_start_moments(db: &SharedConn, rung: &[AppStartRung]) {
    let now = Utc::now();
    let conn = match db.lock() {
        Ok(c) => c,
        Err(err) => {
            warn!(?err, "reminder DB mutex poisoned");
            return;
        }
    };
    for t in rung {
        let id = match t.item_kind {
            ItemKind::Task => native_id(&t.item_id),
            ItemKind::Event => &t.item_id,
        };
        if let Err(err) = conn.execute(
            "INSERT OR IGNORE INTO app_start_rung (item_kind, item_id, moment, rung_at)
             VALUES (?, ?, ?, ?)",
            params![
                t.item_kind.as_str(),
                id,
                app_start_key(t.item_kind, t.all_day, t.start, &Local),
                now.to_rfc3339()
            ],
        ) {
            warn!(?err, item_id = %t.item_id, "could not remember an app-start reminder");
        }
    }
    let horizon = now - ChronoDuration::days(APP_START_LOOKBACK_DAYS);
    if let Err(err) = conn.execute(
        "DELETE FROM app_start_rung WHERE rung_at < ?",
        params![horizon.to_rfc3339()],
    ) {
        warn!(?err, "could not prune remembered app-start reminders");
    }
}

/// Look up the user's "Settings → Kalender" default reminders for `calendar_id`
/// ([`default_reminders_key`]). Empty when nothing is configured — the wire
/// reminders win as-is in that case.
///
/// A failed read also yields an empty list — there is nothing better to fall
/// back to, and the callers treat empty as "no defaults configured". It means a
/// configured default can go unapplied for one scan, so the failure is logged
/// rather than swallowed; the next pass picks the setting up again.
pub fn calendar_default_reminders(db: &SharedConn, calendar_id: &str) -> Vec<PlacedReminder> {
    configured_calendar_default_reminders(db, calendar_id).unwrap_or_default()
}

/// The configured default reminders of every calendar that has local events,
/// keyed by calendar id — only the calendars with a non-empty list. Read once
/// per scan, so the event loop can hold the connection lock without a pref
/// read underneath it (`std::sync::Mutex` isn't reentrant).
fn local_calendar_default_reminders(db: &SharedConn) -> HashMap<String, Vec<PlacedReminder>> {
    let ids: Vec<String> = match db.lock() {
        Ok(conn) => conn
            .prepare("SELECT DISTINCT calendar_id FROM events")
            .and_then(|mut stmt| {
                stmt.query_map([], |row| row.get::<_, String>(0))
                    .map(|rows| rows.flatten().collect::<Vec<String>>())
            })
            .unwrap_or_default(),
        Err(err) => {
            warn!(?err, "reminder DB mutex poisoned");
            return HashMap::new();
        }
    };
    ids.into_iter()
        .filter_map(|id| {
            let defaults = calendar_default_reminders(db, &id);
            (!defaults.is_empty()).then_some((id, defaults))
        })
        .collect()
}

/// The same read, but able to say "the user never answered this question".
///
/// `None` means no stored value at all; `Some(vec![])` means the list was
/// deliberately cleared. Collapsing those two into an empty vec is fine
/// wherever empty simply means "no defaults to apply" — but not where a
/// BUILT-IN default steps in, because there "never asked" must fire and
/// "switched off" must stay silent. See [`birthday_default_reminders`].
pub fn configured_calendar_default_reminders(
    db: &SharedConn,
    calendar_id: &str,
) -> Option<Vec<PlacedReminder>> {
    let key = default_reminders_key(calendar_id);
    let repo = UserPrefsRepo::new(db);
    let raw = match repo.get(&key) {
        Ok(Some(raw)) => raw,
        Ok(None) => return None,
        Err(err) => {
            warn!(
                ?err,
                calendar_id = %calendar_id,
                "couldn't read the calendar's default reminders; \
            treating this pass as if none were configured",
            );
            // Deliberately `Some(empty)`, not `None`: a failed READ must not
            // be mistaken for "never configured" and conjure a built-in
            // reminder the user may have switched off. Silence is the safe
            // answer to a broken read.
            return Some(Vec::new());
        }
    };
    Some(serde_json::from_str::<Vec<PlacedReminder>>(&raw).unwrap_or_default())
}

/// What a birthday calendar reminds you of when you have never said.
///
/// One reminder on the day itself. `minutes_before: 0` is read as whole DAYS
/// for an all-day event (see `all_day_trigger_time`), so it lands at the
/// user's own day-change time — never "two hours before", which for a date
/// carrying no time means nothing.
///
/// A birthday calendar exists BECAUSE somebody wants to be told, so silence
/// was the wrong default: it made the feature look broken to exactly the
/// person who asked for it. The editor still overrules this, including down
/// to nothing — a list cleared on purpose stays cleared.
pub fn birthday_default_reminders() -> Vec<PlacedReminder> {
    vec![PlacedReminder {
        reminder: Reminder {
            kind: ReminderKind::Relative { minutes_before: 0 },
            sound: None,
        },
        attach: false,
    }]
}

/// The entries that stay in Aperio, as plain reminders.
fn local_defaults(defaults: &[PlacedReminder]) -> impl Iterator<Item = &Reminder> {
    defaults.iter().filter(|d| !d.attach).map(|d| &d.reminder)
}

/// The entries written into new appointments, as plain reminders.
fn attached_defaults(defaults: &[PlacedReminder], all_day: bool) -> Vec<Reminder> {
    let attached = defaults_attached(defaults, all_day);
    attached.into_iter().map(|d| d.reminder).collect()
}

/// Every event's Aperio-only reminders, keyed by `(calendar_id, series id)`.
pub type EventLocalReminderMap = HashMap<(String, String), Vec<Reminder>>;

/// Find private-reminder rows of one calendar whose event has been reminted,
/// and point them at the id it carries now.
///
/// Ids belong to the provider and change underneath us — a re-bootstrap
/// remints them, moving an event between calendars remints it, Exchange bakes
/// a change token into its ids. A row that could not be found would simply
/// stop ringing, in silence, which is the worst failure available here. The
/// SIGNATURE stored with each row (the title and start the event had) is what
/// finds it again.
///
/// This runs inside the reminder scan because that is where the evidence
/// already is: the events of this calendar have just been fetched, in the
/// window where a reminder could fire at all. No view has to remember to ask.
///
/// AMBIGUITY HEALS NOTHING. A calendar can hold two events with the same name
/// at the same time, and picking one would move the reminder to an appointment
/// nobody pointed it at — silently, since the repair says nothing. A row that
/// cannot be resolved keeps waiting, which is visible in the editor and
/// fixable, rather than being quietly attached to the wrong appointment.
///
/// Local and silent, like every other repair of Aperio's own bookkeeping:
/// every device sees the same events and fixes its own copy (see
/// [`crate::event_reminders::EventRemindersRepo::heal`]).
///
/// Returns the `(old id, new id)` pairs it moved, so the caller's in-memory
/// map follows in the SAME pass — a row repaired here has to fire now, not one
/// scan later.
fn heal_local_reminders_for_calendar(
    db: &SharedConn,
    calendar_id: &str,
    events: &[Event],
    range: (DateTime<Utc>, DateTime<Utc>),
) -> Vec<(String, String)> {
    let repo = crate::event_reminders::EventRemindersRepo::new(db);
    let rows = match repo.list() {
        Ok(rows) => rows,
        Err(_) => return Vec::new(),
    };
    // ONLY this calendar's rows, and that filter is the decision, not a
    // shortcut. `plan_repairs` would otherwise re-anchor a row of another
    // calendar onto an event that turned up here — right for a colour or a
    // meeting binding, wrong for a private reminder: when an appointment moves
    // between calendars the editor deliberately EMPTIES the old row and writes
    // a new one, because an emptied list is the record of a decision and a
    // peer holding the old one has to stop firing. Adopting the row instead
    // would resurrect what the editor just retired.
    let anchored: Vec<cal_core::Anchored> = rows
        .iter()
        .filter(|r| r.calendar_id == calendar_id)
        .map(|row| cal_core::Anchored {
            event_id: row.event_id.clone(),
            calendar_id: row.calendar_id.clone(),
            title: row.title.clone(),
            starts_at: row.starts_at.clone(),
        })
        .collect();
    let mut moved = Vec::new();
    for repair in cal_core::plan_repairs_with(
        &anchored,
        calendar_id,
        events,
        range,
        &crate::cache::item_key,
    ) {
        match repair {
            // Write down what the event looks like NOW, so a rename or a move
            // keeps the row findable: a signature describing an appointment as
            // it USED to be could never match again once the id is also
            // reminted, and then the reminder would go quiet for good. Nothing
            // else refreshes it — a drag onto another time, an edit in another
            // app, a rename by the organiser all happen far from here.
            cal_core::Repair::Refresh {
                event_id,
                title,
                starts_at,
                ..
            } => {
                if let Err(err) = repo.refresh_signature(calendar_id, &event_id, &title, &starts_at)
                {
                    warn!(?err, "couldn't refresh a private reminder's signature");
                }
            }
            cal_core::Repair::Repoint { event_id, to } => {
                match repo.heal(calendar_id, &event_id, &to) {
                    Ok(true) => moved.push((event_id, to)),
                    Ok(false) => {}
                    Err(err) => warn!(
                        calendar_id = %calendar_id,
                        ?err,
                        "couldn't repoint a private reminder; it stays where it is",
                    ),
                }
            }
        }
    }
    moved
}

/// Read the whole private-reminder overlay in one pass, ready to look up per
/// event. There is one row per event the user gave a private reminder, so the
/// set is small; reading it per event would take the connection lock once per
/// event instead.
pub fn event_local_reminder_map(db: &SharedConn) -> EventLocalReminderMap {
    match crate::event_reminders::EventRemindersRepo::new(db).list() {
        Ok(rows) => rows
            .into_iter()
            .filter(|row| !row.is_empty())
            .map(|row| ((row.calendar_id, row.event_id), row.reminders))
            .collect(),
        Err(err) => {
            warn!(
                ?err,
                "couldn't read the private reminders; this pass fires only what the events carry",
            );
            HashMap::new()
        }
    }
}

/// What actually fires for one event of a calendar.
///
/// Its own reminders, plus the ones Aperio keeps privately for it — those are
/// the user's decision about this appointment just as much, they simply never
/// went to the provider. Then the calendar's attach entries, but only when the
/// two above are empty (they would have BEEN the event's own had it been
/// created here). Then the calendar's in-Aperio entries, always, on top. Each
/// reminder at most once.
pub fn effective_reminders(
    own: &[Reminder],
    defaults: &[PlacedReminder],
    event_local: &[Reminder],
) -> Vec<Reminder> {
    let (mut out, added) = effective_reminders_by_origin(own, defaults, event_local);
    for reminder in added {
        if !out.contains(&reminder) {
            out.push(reminder);
        }
    }
    out
}

/// [`effective_reminders`], split by where each reminder comes from: first the
/// appointment's own (its reminders and the ones Aperio keeps privately for
/// it), then the calendar defaults the planner adds. An all-day appointment
/// reads the two differently (`AllDayReading`).
pub fn effective_reminders_by_origin(
    own: &[Reminder],
    defaults: &[PlacedReminder],
    event_local: &[Reminder],
) -> (Vec<Reminder>, Vec<Reminder>) {
    let mut mine: Vec<Reminder> = own.to_vec();
    for reminder in event_local {
        if !mine.contains(reminder) {
            mine.push(reminder.clone());
        }
    }
    let mut added: Vec<Reminder> = Vec::new();
    if mine.is_empty() {
        added.extend(attached_defaults(defaults, false));
    }
    // Not checked against `mine`: on an all-day appointment the same value
    // rings at another moment as a default than as its own ("15 minutes
    // before" on the day, or at 23:45 the evening before). The planner drops
    // a default that rings when one of its own does (`occurrence_triggers`).
    for reminder in local_defaults(defaults) {
        if !added.contains(reminder) {
            added.push(reminder.clone());
        }
    }
    (mine, added)
}

/// Write the calendar's attach-marked default reminders into a new
/// appointment. Returns whether the event was changed.
///
/// Applies only when the caller left the reminders UNSET (`reminders_unset`:
/// the editor was never touched and sent an empty list, or a quick-add that
/// has no reminder field at all) and the event carries none. An explicit
/// choice — including "no reminder at all" — is never overridden, and the
/// entries that stay in Aperio never touch the event: the scheduler overlays
/// them. Existing appointments are never touched by this: the update paths do
/// not call it, so an edit of an old event can't silently grow reminders.
pub fn apply_default_reminder_policy(
    db: &SharedConn,
    calendar_id: &str,
    event: &mut NewEvent,
    reminders_unset: bool,
) -> bool {
    if !reminders_unset || !event.reminders.is_empty() {
        return false;
    }
    let defaults = calendar_default_reminders(db, calendar_id);
    let attached = attached_defaults(&defaults, event.all_day);
    if attached.is_empty() {
        return false;
    }
    event.reminders = attached;
    true
}

/// Translate a batch of external events into Trigger entries. The calendar's
/// stored defaults are folded in by [`effective_reminders`]: its in-Aperio
/// entries fire on top of whatever the event carries, and its attach entries
/// stand in when the event carries nothing (mirrors iOS's "Default Alert
/// Times" — the VALARM isn't on the wire, the user wants it applied locally).
///
/// Recurring events (`event.recurrence: Some(...)`) get expanded
/// inside `[window_start, window_end]` so every occurrence whose
/// reminder fires in the scheduler horizon emits its own trigger,
/// not just the series master. EXDATE exceptions from
/// `EventRecurrence.exceptions` are honoured; the rest of the
/// occurrence list flows back through the same trigger emission
/// loop a non-recurring event would.
#[allow(clippy::too_many_arguments)]
fn event_triggers(
    events: &[Event],
    calendar_defaults: &[PlacedReminder],
    event_local: &EventLocalReminderMap,
    sound_prefs: &SoundPrefs,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
    day_start: NaiveTime,
    // A birthday calendar's defaults ARE its events' reminders: nothing else
    // gives one a reminder, and its editor sets them as all-day reminders
    // (day and clock time), so they are read exactly ([`AllDayReading`]).
    defaults_are_their_own: bool,
) -> Vec<Trigger> {
    let overridden = override_slots(events.iter().map(|ev| ev.id.as_str()));
    let mut out = Vec::new();
    for ev in events {
        // A cancelled meeting never nags — skip it unconditionally, regardless
        // of the user's show-cancelled visibility setting (that only governs
        // rendering). EWS/CalDAV surface cancelled events as normal rows; Graph
        // keeps a cancelled whole-series/single. All of them land here.
        if ev.cancelled {
            continue;
        }
        // Private reminders are keyed by the SERIES: a provider-sent override
        // for one occurrence is the same appointment.
        let private = event_local
            .get(&(ev.calendar_id.clone(), series_master_id(&ev.id).to_string()))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let (mut effective, mut added_defaults) =
            effective_reminders_by_origin(&ev.reminders, calendar_defaults, private);
        if defaults_are_their_own {
            effective.append(&mut added_defaults);
        }
        if effective.is_empty() && added_defaults.is_empty() {
            continue;
        }
        // Event-shaped duration: the wall-clock span the event
        // occupies. Drives the catch-up logic — a reminder whose
        // trigger lapsed but whose event is still in progress (or
        // hasn't started yet) is still useful on app start; one for
        // an event already ended isn't.
        let duration = (ev.end - ev.start).max(ChronoDuration::zero());
        let recurrence = ev
            .recurrence
            .as_ref()
            .map(|rec| without_overridden_slots(rec, overridden.get(ev.id.as_str())));
        let triggers = occurrence_triggers(
            &ev.id,
            ItemKind::Event,
            &ev.title,
            ev.start,
            recurrence.as_ref(),
            ev.series_zone(),
            &effective,
            &added_defaults,
            duration,
            window_start,
            window_end,
            sound_prefs,
            ContainerKind::Calendar,
            &ev.calendar_id,
            ev.all_day.then_some(day_start),
        );
        out.extend(called(triggers, &ev.was));
    }
    out
}

/// `triggers` of an item that went by the name `was` until its provider had it.
fn called<'a>(
    triggers: Vec<Trigger>,
    was: &'a Option<String>,
) -> impl Iterator<Item = Trigger> + 'a {
    triggers.into_iter().map(|trigger| Trigger {
        was: was.clone(),
        ..trigger
    })
}

/// Per series, the slots its single changes stand in for: every override row
/// (`{series}::rid::{slot}`) takes its slot out of the series, cancelled or
/// moved (decision 214), as the views drop it (`cal_core::expansion`). A
/// cancelled one then rings nowhere — the row is skipped as every cancelled
/// event is — and a moved one only at its new time, where its own row rings. A
/// slot that does not read is left alone, as the views leave it: never hide
/// what cannot be placed.
fn override_slots<'a>(ids: impl Iterator<Item = &'a str>) -> HashMap<&'a str, Vec<DateTime<Utc>>> {
    let mut slots: HashMap<&str, Vec<DateTime<Utc>>> = HashMap::new();
    for id in ids {
        if let Ok(Some((series, slot))) = cal_core::split_override_id(id) {
            slots.entry(series).or_default().push(slot);
        }
    }
    slots
}

/// A series' recurrence with the slots its single changes stand in for as
/// deletions too, which the expansion matches as it matches its own: exactly
/// on a timed series, by the day they name on a series of days.
fn without_overridden_slots(
    rec: &EventRecurrence,
    slots: Option<&Vec<DateTime<Utc>>>,
) -> EventRecurrence {
    let mut rec = rec.clone();
    if let Some(slots) = slots {
        rec.exceptions.extend(slots.iter().copied());
    }
    rec
}

/// The single primitive every event-trigger emission path funnels
/// through. Given an item's master start + (optional) recurrence
/// spec + reminders + occurrence duration, produce every Trigger
/// whose fire time falls inside `[window_start, window_end]`.
///
/// Recurrence handling: when `recurrence` is `Some`, the master's
/// `start` becomes the DTSTART for an RRULE expansion bounded by a
/// padded version of the window (see `event_expansion_window`).
/// Without recurrence the function emits the single master start.
/// Either way, each occurrence + each reminder produces one Trigger.
///
/// `duration` is the offset added to each occurrence start to
/// compute its `relevant_until` — events pass `event.end -
/// event.start`, tasks pass `Duration::zero()` (a task's "relevant
/// until" is the due time itself).
#[allow(clippy::too_many_arguments)]
fn occurrence_triggers(
    item_id: &str,
    item_kind: ItemKind,
    title: &str,
    master_start: DateTime<Utc>,
    recurrence: Option<&EventRecurrence>,
    zone: Option<&str>,
    // The item's own reminders, and the calendar defaults the planner adds
    // (`effective_reminders_by_origin`). Only an all-day item tells them
    // apart ([`AllDayReading`]); a task or a timed event rings both alike.
    reminders: &[Reminder],
    added_defaults: &[Reminder],
    duration: ChronoDuration,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
    sound_prefs: &SoundPrefs,
    container_kind: ContainerKind,
    container_id: &str,
    // `Some(day_start_local)` for an ALL-DAY item — whole days fire at this
    // time-of-day, anything else as `all_day_trigger_time` reads it. `None`
    // for a timed item (the relative offset subtracts from the start as
    // before). Tasks always pass `None`.
    all_day_anchor: Option<NaiveTime>,
) -> Vec<Trigger> {
    let rung = || {
        reminders
            .iter()
            .map(|r| (r, AllDayReading::Exact))
            .chain(added_defaults.iter().map(|r| (r, AllDayReading::WholeDays)))
    };
    // Expand every occurrence whose reminders can ring inside the window, not
    // only those that START in it: a reminder "30 minutes after the start" of
    // an occurrence that began before `window_start` rings inside it, and so
    // does "1 day before" of one that begins after `window_end`. The phone
    // scans its local store from `now`, so an occurrence under way at a
    // reschedule lost its reminder after the start (TODO B7 222). One day of
    // slack covers the whole-day rounding of all-day reminders.
    // A reminder relative to the end is that many minutes before the START
    // less the occurrence's length.
    let length = duration.num_minutes();
    let (lead, lag) = rung().fold((0_i64, 0_i64), |(lead, lag), (r, _)| match r.kind {
        ReminderKind::Relative { minutes_before } => {
            (lead.max(minutes_before), lag.max(-minutes_before))
        }
        ReminderKind::RelativeToEnd { minutes_before } => (
            lead.max(minutes_before - length),
            lag.max(length - minutes_before),
        ),
        _ => (lead, lag),
    });
    let slack = ChronoDuration::days(1);
    let expand_from = window_start - ChronoDuration::minutes(lag) - slack;
    let expand_to = window_end + ChronoDuration::minutes(lead) + slack;
    let starts: Vec<DateTime<Utc>> = match recurrence {
        Some(rec) => starts_of(
            rec,
            &repeating(master_start, rec, all_day_anchor.is_some(), zone),
            device_clock(),
            expand_from,
            expand_to,
        ),
        None => vec![master_start],
    };

    let mut out = Vec::with_capacity(starts.len() * (reminders.len() + added_defaults.len()));
    for occ_start in starts {
        let relevant_until = occ_start + duration;
        // The moments the occurrence's own reminders ring: a calendar default
        // ringing at one of them is the same reminder, once.
        let mut own_moments: Vec<DateTime<Utc>> = Vec::new();
        // Only an appointment has an end; a task rings no reminder "before
        // the end".
        let occ_end = (item_kind == ItemKind::Event).then_some(relevant_until);
        for (r, reading) in rung() {
            let at = match all_day_anchor {
                Some(day_start) => {
                    all_day_trigger_time(occ_start, occ_end, &r.kind, day_start, reading)
                }
                None => trigger_time_for(&r.kind, occ_start, occ_end),
            };
            let Some(at) = at else {
                continue;
            };
            match reading {
                AllDayReading::Exact => own_moments.push(at),
                AllDayReading::WholeDays if own_moments.contains(&at) => continue,
                AllDayReading::WholeDays => {}
            }
            if at < window_start || at > window_end {
                // Bound the emission to the requested window so a
                // weekly series doesn't fill `out` with months of
                // out-of-range triggers — the caller filters again,
                // but doing it here keeps the cache + sort small.
                continue;
            }
            out.push(Trigger {
                item_id: item_id.to_string(),
                item_kind,
                container_id: container_id.to_string(),
                title: title.to_string(),
                body: body_of(occ_start, relevant_until, all_day_anchor.is_some(), &Local),
                trigger_at: at,
                relevant_until,
                start: occ_start,
                all_day: all_day_anchor.is_some(),
                // §14.4: per-reminder override wins, else fall through
                // item → container → global → System.
                sound: sound_prefs.resolve(r.sound.as_ref(), item_id, container_kind, container_id),
                absolute: matches!(r.kind, ReminderKind::Absolute { .. }),
                was: None,
            });
        }
    }
    out
}

/// The zone this device is in, which a series of days repeats on (48a), read by
/// the core's own rule for names ([`cal_core::zone_of`]). Where the system names
/// none the core knows, it is a zone that runs the same clock.
pub(crate) fn device_clock() -> Zone {
    device_zone().and_then(Zone::named).unwrap_or_else(|| {
        let here = |at: DateTime<Utc>| {
            let offset = Local.offset_from_utc_datetime(&at.naive_utc());
            Some(offset.local_minus_utc())
        };
        zone_that_runs(&here, Utc::now())
    })
}

/// The zone that runs `clock` from `now` on; UTC where none does.
fn zone_that_runs(clock: &impl cal_core::Clock, now: DateTime<Utc>) -> Zone {
    match cal_core::zone_with_clock(clock, now, None) {
        cal_core::ClockMatch::Zone(name) => Zone::named(name).unwrap_or(Zone::UTC),
        cal_core::ClockMatch::Utc | cal_core::ClockMatch::NoZone => Zone::UTC,
    }
}

/// The occurrence `slot` of `series` as the series has it
/// ([`cal_core::occurrence_of`]). `None` where it does not take place there: the
/// slot is skipped, or off its rule. A series of days answers for the day the slot
/// names, as its exceptions do. One whose occurrences are all rows of their own has none
/// but those.
pub(crate) fn occurrence_at(series: &Event, slot: DateTime<Utc>) -> Option<Event> {
    if series.recurrence.as_ref()?.dates_are_rows {
        return None;
    }
    cal_core::occurrence_named(&Series::of(series)?, device_clock(), slot)?;
    Some(date_of(series, slot))
}

/// What `series` has at `slot`, whether it takes place there or not
/// ([`cal_core::occurrence_of`]).
pub(crate) fn date_of(series: &Event, slot: DateTime<Utc>) -> Event {
    cal_core::occurrence_of(series, slot, device_clock())
}

/// What an item that starts at `start` repeats by.
fn repeating<'a>(
    start: DateTime<Utc>,
    repeat: &'a EventRecurrence,
    all_day: bool,
    tzid: Option<&'a str>,
) -> Series<'a> {
    Series {
        start,
        rrule: &repeat.rrule,
        exceptions: &repeat.exceptions,
        all_day,
        tzid,
    }
}

/// When the occurrences of `series` start that start between `from` and `to`
/// ([`cal_core::occurrences_between`]). One whose rule cannot be read has its
/// first, wherever that lies: that is what the calendar shows of it.
pub(crate) fn occurrences(
    series: &Series<'_>,
    device: Zone,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<DateTime<Utc>> {
    cal_core::occurrences_between(series, device, from, to).unwrap_or_else(|| {
        warn!(rrule = %series.rrule, "a rule that cannot be read: only its first occurrence counts");
        vec![series.start]
    })
}

/// The [`occurrences`] of a series that are not rows of their own.
fn starts_of(
    repeat: &EventRecurrence,
    series: &Series<'_>,
    device: Zone,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Vec<DateTime<Utc>> {
    match repeat.dates_are_rows {
        true => Vec::new(),
        false => occurrences(series, device, from, to),
    }
}

/// Buffer added around the reminder window when FETCHING events from an
/// adapter (and synthesising birthdays): a reminder fires `δ` before or after
/// its event, so an event starting at `window_end + δ` still rings inside the
/// window. Fourteen days covers Apple's longest preset (two weeks). The
/// expansion of a fetched series is bounded per item by its own reminders
/// (`occurrence_triggers`); this only decides which events are read.
const EVENT_EXPANSION_PAD: ChronoDuration = ChronoDuration::days(14);

/// Convenience: derive the fetch bounds from the reminder-fire window, the
/// same for the external scan and the birthday synthesis.
fn occurrence_window(
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    (
        window_start - EVENT_EXPANSION_PAD,
        window_end + EVENT_EXPANSION_PAD,
    )
}

/// Translate a batch of external tasks into Trigger entries. They are due as
/// the local ones are ([`task_dues`]).
///
/// Recurring tasks (`task.recurrence: Some(...)`) get expanded the
/// same way recurring events do: the master's due time is the
/// DTSTART, the structured TaskRecurrence is translated to an RFC
/// 5545 RRULE body, [`occurrences`] gives every due time
/// inside the reminder window. A task without recurrence still
/// emits exactly one set of triggers off its master due time.
fn task_triggers(
    tasks: &[Task],
    sound_prefs: &SoundPrefs,
    window_start: DateTime<Utc>,
    window_end: DateTime<Utc>,
) -> Vec<Trigger> {
    let mut out = Vec::new();
    for t in tasks {
        if t.reminders.is_empty() || t.status.is_over() {
            continue;
        }
        let days = (
            (t.scheduled_date, t.scheduled_time),
            (t.deadline_date, t.deadline_time),
        );
        for (due, recurrence) in task_dues(days, t.moved_from, t.recurrence.as_ref()) {
            let triggers = occurrence_triggers(
                &t.id,
                ItemKind::Task,
                &t.title,
                due,
                recurrence.as_ref(),
                None,
                &t.reminders,
                &[],
                // Tasks have no "duration" — they're a point in time,
                // not a span. relevant_until == due time, which means
                // catch-up fires only for not-yet-overdue tasks.
                ChronoDuration::zero(),
                window_start,
                window_end,
                sound_prefs,
                ContainerKind::TaskList,
                &t.list_id,
                None, // tasks are never all-day
            );
            out.extend(called(triggers, &t.was));
        }
    }
    out
}

/// A day of a task with its time of day.
type DayAndTime = (Option<NaiveDate>, Option<NaiveTime>);

/// [`DayAndTime`] as the local store keeps it.
fn day_and_time(date: Option<String>, time: Option<String>) -> DayAndTime {
    let date = date.and_then(|date| NaiveDate::parse_from_str(&date, "%Y-%m-%d").ok());
    (date, time.as_deref().and_then(parse_local_time))
}

/// When a task that is planned and due on `days` is due, with how it goes on from there. One
/// that was `moved` off its turn by `rule` is due where it stands, and its later turns come
/// from that turn. Scheduled wins over deadline. Nothing when neither date is set (purely
/// backlogged tasks).
fn task_dues(
    (scheduled, deadline): (DayAndTime, DayAndTime),
    moved: MovedFrom,
    rule: Option<&TaskRecurrence>,
) -> Vec<(DateTime<Utc>, Option<EventRecurrence>)> {
    let Some(due) = master_due(scheduled.0, scheduled.1, deadline.0, deadline.1) else {
        return Vec::new();
    };
    // Tasks use the same `EventRecurrence` shape as the expansion helper expects — wrap the
    // structured TaskRecurrence into an RRULE body so a single set of primitives serves both
    // kinds of recurring rows.
    let repeats = |rule: &TaskRecurrence, exceptions| {
        task_recurrence_to_rrule_body(rule).map(|rrule| EventRecurrence::new(rrule, exceptions))
    };
    let turn = rule.and_then(|rule| moved_turn((scheduled.0, deadline.0), moved, rule));
    let Some(turn) = turn else {
        return vec![(due, rule.and_then(|rule| repeats(rule, Vec::new())))];
    };
    let day = Some(turn.day);
    let own = match turn.is_planned {
        true => master_due(day, scheduled.1, None, None),
        false => master_due(None, None, day, deadline.1),
    };
    // That turn is the task itself.
    let later = own.and_then(|own| Some((own, Some(repeats(&turn.rule, vec![own])?))));
    std::iter::once((due, None)).chain(later).collect()
}

/// Pairs each date with its OWN time-of-day —
/// `scheduled_date` uses `scheduled_time`, `deadline_date` uses
/// `deadline_time` — and falls back to 09:00 local when no time is
/// set.
fn master_due(
    scheduled_date: Option<chrono::NaiveDate>,
    scheduled_time: Option<NaiveTime>,
    deadline_date: Option<chrono::NaiveDate>,
    deadline_time: Option<NaiveTime>,
) -> Option<DateTime<Utc>> {
    // Scheduled day wins (carrying its time); else the deadline day; else no
    // anchor. A `match` rather than `if let … else if let … else return` so the
    // newer clippy's `question-mark` lint has nothing to fire on.
    let (date, time) = match (scheduled_date, deadline_date) {
        (Some(d), _) => (d, scheduled_time),
        (None, Some(d)) => (d, deadline_time),
        (None, None) => return None,
    };
    let nt = time.unwrap_or_else(|| NaiveTime::from_hms_opt(9, 0, 0).expect("9:00 is valid"));
    let local = chrono::Local
        .from_local_datetime(&NaiveDateTime::new(date, nt))
        .single()?;
    Some(local.with_timezone(&Utc))
}

/// Translate Aperio's structured `TaskRecurrence` into an RFC 5545
/// RRULE body, which the core walks as it walks an event's.
///
/// `None` when the recurrence is incomplete enough that no
/// occurrences would expand — e.g. a `RecurrenceEnd::After { 0 }`
/// or interval 0. Same defensive bailing the JS-side
/// TaskRecurrenceSelector applies before showing the rule.
///
/// Frequency / interval map 1:1. `day_of_week` becomes BYDAY,
/// `day_of_month` becomes BYMONTHDAY. `end`:
///
///   - `Never`           → no UNTIL/COUNT
///   - `After { n }`     → `COUNT=n`
///   - `OnDate { date }` → `UNTIL=YYYYMMDDT235959Z`. The end-of-day
///                         UTC bound matches how the JS selector
///                         interprets the picker — the user picks a
///                         date, and the rule is inclusive of that
///                         day's occurrences.
pub fn task_recurrence_to_rrule_body(rec: &TaskRecurrence) -> Option<String> {
    if rec.interval == 0 {
        return None;
    }
    let freq = match rec.frequency {
        RecurrenceFrequency::Daily => "DAILY",
        RecurrenceFrequency::Weekly => "WEEKLY",
        RecurrenceFrequency::Monthly => "MONTHLY",
        RecurrenceFrequency::Yearly => "YEARLY",
    };
    let mut parts: Vec<String> = vec![format!("FREQ={freq}")];
    if rec.interval > 1 {
        parts.push(format!("INTERVAL={}", rec.interval));
    }
    if let Some(days) = &rec.day_of_week {
        if !days.is_empty() {
            let by_day: Vec<&'static str> = days.iter().map(weekday_to_byday).collect();
            parts.push(format!("BYDAY={}", by_day.join(",")));
        }
    }
    if let Some(dom) = rec.day_of_month {
        if (1..=31).contains(&dom) {
            parts.push(format!("BYMONTHDAY={}", dom));
        }
    }
    match &rec.end {
        Some(RecurrenceEnd::After { occurrences }) => {
            if *occurrences == 0 {
                return None;
            }
            parts.push(format!("COUNT={}", occurrences));
        }
        Some(RecurrenceEnd::OnDate { date }) => {
            // RFC 5545 UNTIL must carry a UTC indicator for
            // DTSTART-with-time series. We use the same trick the
            // CalDAV adapter uses elsewhere — anchor at end-of-day
            // UTC so the picked date is inclusive.
            parts.push(format!("UNTIL={}T235959Z", date.format("%Y%m%d"),));
        }
        Some(RecurrenceEnd::Never) | None => {}
    }
    Some(parts.join(";"))
}

/// Map Aperio's weekday enum into RFC 5545 BYDAY two-letter codes.
fn weekday_to_byday(d: &cal_core::Weekday) -> &'static str {
    use cal_core::Weekday::*;
    match d {
        Monday => "MO",
        Tuesday => "TU",
        Wednesday => "WE",
        Thursday => "TH",
        Friday => "FR",
        Saturday => "SA",
        Sunday => "SU",
    }
}

/// Decide whether a Trigger should fire at `now`. Future triggers
/// always pass (the worker schedules them via `tokio::sleep`); past
/// triggers pass only when the underlying event is still relevant
/// — `relevant_until + grace` lets a reminder for an event that
/// just barely started still ring, useful for the "I'm walking
/// into the meeting" case.
///
/// A reminder set to ring AFTER the event is over ("30 minutes after the
/// start" on a 15-minute meeting) is measured from its own moment instead, so
/// it gets the same grace as any other: decided 2026-11-07 (TODO B7 222) that
/// it rings, on the desktop as on the phone, whose system rings it anyway.
/// Measured from the end alone, a rescan between its moment and its firing —
/// or a second reminder at the same instant — dropped it.
///
/// Pure helper so the filter is unit-testable without spinning up
/// a scheduler instance.
pub fn catchup_eligible(t: &Trigger, now: DateTime<Utc>, grace: ChronoDuration) -> bool {
    t.trigger_at > now || t.relevant_until.max(t.trigger_at) + grace > now
}

/// When a reminder rings: before (or after) `reference`, the start of an
/// appointment or a task's due time, or before the appointment's `end` — `None`
/// for a task, which has none.
fn trigger_time_for(
    kind: &ReminderKind,
    reference: DateTime<Utc>,
    end: Option<DateTime<Utc>>,
) -> Option<DateTime<Utc>> {
    match kind {
        ReminderKind::Relative { minutes_before } => {
            Some(reference - ChronoDuration::minutes(*minutes_before))
        }
        ReminderKind::RelativeToEnd { minutes_before } => {
            end.map(|end| end - ChronoDuration::minutes(*minutes_before))
        }
        ReminderKind::Absolute { at } => Some(*at),
        ReminderKind::AppStart => None, // handled separately at startup
        ReminderKind::Email { .. } => None, // adapter-side, not local
    }
}

/// How an all-day reminder's offset is read: decided with Toni on 2026-11-07
/// (TODO B7 222), after the first rule could not ring "on the day at 18:00".
///
/// One number cannot mean both "1 hour before" and "the day before at 23:00",
/// so the reading follows where the reminder comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AllDayReading {
    /// A reminder of the appointment itself — set on the iPhone, at Google, in
    /// an editor — counts from local 00:00 of its day, as RFC 5545 and every
    /// other client read it: the iPhone's "On day of event (9 AM)" (`PT9H`,
    /// -540) at 09:00, Google's "day before at 17:00" (420) at 17:00 the day
    /// before, "1 hour before" at 23:00 the evening before.
    Exact,
    /// A calendar default the planner adds. Its one list serves timed and
    /// all-day appointments alike, so its minutes are read as whole days,
    /// rounded (12 h → 1 day), at the day-start time: "15 minutes before"
    /// rings on the day itself, not at 23:45 the evening before (the July 2026
    /// rule, fixed for exactly these defaults).
    WholeDays,
}

/// Fire time for a reminder on an ALL-DAY event (incl. synthesised birthdays).
///
/// Whole days ("1 day before", "on the day") ring at the day-carryover
/// time-of-day (`tasks.dayStartTrigger`, passed in as `day_start`), whichever
/// [`AllDayReading`] applies. Anything else is read as `reading` says. An
/// explicit `Absolute` reminder still wins. The event's date is its LOCAL date
/// — every all-day producer (the editor, CalDAV, and birthdays via
/// `birthdays::birthday_start_instant`) stores the start as
/// local-midnight-as-UTC, so this reads back as the intended day in any zone.
fn all_day_trigger_time(
    occ_start: DateTime<Utc>,
    occ_end: Option<DateTime<Utc>>,
    kind: &ReminderKind,
    day_start: NaiveTime,
    reading: AllDayReading,
) -> Option<DateTime<Utc>> {
    // An all-day appointment ends at the midnight after its last day, stored
    // like its start (local midnight as UTC): "1 hour before the end" rings at
    // 23:00 on that day, "1 day before the end" on the last day itself.
    let (reference, minutes_before) = match kind {
        ReminderKind::Relative { minutes_before } => (occ_start, *minutes_before),
        ReminderKind::RelativeToEnd { minutes_before } => {
            // The end's day, as whole days after the start's: an occurrence's
            // length can be off by the hour a clock change adds or takes, and
            // only the end's local date counts here, so that day's midnight is
            // the reference, read as the nearest midnight like the start. An
            // all-day appointment covers at least its start day, however its
            // end is stored.
            let days = nearest_day((occ_end? - occ_start).num_minutes()).max(1);
            // A calendar default counts in whole days from the end, at least
            // one: it rings on the appointment's last day, never after it.
            let minutes = match reading {
                AllDayReading::WholeDays => days_before_end(*minutes_before) * MINUTES_PER_DAY,
                AllDayReading::Exact => *minutes_before,
            };
            (occ_start + ChronoDuration::days(days), minutes)
        }
        ReminderKind::Absolute { at } => return Some(*at),
        ReminderKind::AppStart | ReminderKind::Email { .. } => return None,
    };
    all_day_fire_instant(
        reference,
        minutes_before,
        day_start,
        reading,
        &chrono::Local,
    )
}

const MINUTES_PER_DAY: i64 = 24 * 60;

/// Pure, zone-parameterised core of [`all_day_trigger_time`]. Generic over the
/// zone only so tests can pin a fixed offset — production always passes
/// `chrono::Local`. Assumes the start is stored local-midnight-as-UTC (every
/// all-day producer does). An exact reading is wall-clock time: "9 AM" stays
/// 09:00 on a day the clocks change, as the iPhone shows it.
///
/// DST-robust so a reminder is never silently dropped: on an ambiguous
/// fall-back hour (the wall clock repeats) it takes the earlier instant; in a
/// spring-forward gap (the chosen wall time doesn't exist that day) it steps
/// past the ≤1 h gap. Only reachable when `day_start` or the named clock time
/// falls inside the transition — the `00:00` default never does.
fn all_day_fire_instant<Tz: TimeZone>(
    occ_start: DateTime<Utc>,
    minutes: i64,
    day_start: NaiveTime,
    reading: AllDayReading,
    tz: &Tz,
) -> Option<DateTime<Utc>> {
    let event_day = all_day_date(occ_start, tz);
    let naive = if minutes % MINUTES_PER_DAY == 0 {
        NaiveDateTime::new(
            event_day - ChronoDuration::days(minutes / MINUTES_PER_DAY),
            day_start,
        )
    } else {
        match reading {
            AllDayReading::Exact => {
                NaiveDateTime::new(event_day, NaiveTime::MIN) - ChronoDuration::minutes(minutes)
            }
            AllDayReading::WholeDays => NaiveDateTime::new(
                event_day - ChronoDuration::days(nearest_day(minutes)),
                day_start,
            ),
        }
    };
    cal_core::WallPolicy::EarlierElseHourLater.resolve(tz, naive)
}

/// The day an all-day occurrence names on `tz`: the date of its NEAREST
/// midnight, within the half day `SAME_DAY_MS` allows. The occurrences are
/// expanded on the device's zone from the tzdata Aperio bundles
/// (`device_clock`), while `tz` is usually `chrono::Local`, the operating
/// system's data; where the two differ by an hour (Vancouver from
/// 2026-11-01 on a phone whose tzdata is older than 2026b), the occurrence
/// sits an hour off its midnight there, and its plain date would be the day
/// before.
fn all_day_date<Tz: TimeZone>(occ_start: DateTime<Utc>, tz: &Tz) -> NaiveDate {
    (occ_start + ChronoDuration::hours(12))
        .with_timezone(tz)
        .date_naive()
}

/// The first and the last day an all-day occurrence covers on `tz`, both
/// included. `occ_end` is the exclusive midnight after the last one.
fn all_day_span<Tz: TimeZone>(
    occ_start: DateTime<Utc>,
    occ_end: DateTime<Utc>,
    tz: &Tz,
) -> (NaiveDate, NaiveDate) {
    let first = all_day_date(occ_start, tz);
    let last = all_day_date(occ_end, tz) - ChronoDuration::days(1);
    (first, last.max(first))
}

/// The instant an all-day occurrence's day begins on `tz`: the midnight of
/// [`all_day_date`]. Where `tz` is the operating system's clock and the
/// occurrence came from the bundled data, the two can be an hour apart.
fn all_day_midnight_on<Tz: TimeZone>(occ_start: DateTime<Utc>, tz: &Tz) -> DateTime<Utc> {
    cal_core::WallPolicy::EarlierElseHourLater
        .resolve(tz, all_day_date(occ_start, tz).and_time(NaiveTime::MIN))
        .unwrap_or(occ_start)
}

/// When the reminders of all-day events and birthdays ring: as the day starts, by what you
/// set. That is midnight too where it starts with the app: such a reminder still shows then,
/// as one that was missed.
fn day_start_time(db: &SharedConn) -> NaiveTime {
    let trigger = settings(db).day_start_trigger;
    NaiveTime::parse_from_str(&trigger, "%H:%M").unwrap_or(NaiveTime::MIN)
}

fn parse_reminders(json: Option<&str>) -> Option<Vec<Reminder>> {
    let raw = json?;
    if raw.is_empty() {
        return None;
    }
    match serde_json::from_str::<Vec<Reminder>>(raw) {
        Ok(list) if !list.is_empty() => Some(list),
        _ => None,
    }
}

/// Parse the `events.rrule_exceptions` JSON column into a list of
/// UTC EXDATE timestamps. Empty / NULL / unparseable falls through
/// to an empty Vec — the caller still expands the rest of the rule
/// normally, so a malformed exceptions field never blocks all
/// reminders on the row.
fn parse_rrule_exceptions(json: Option<&str>) -> Vec<DateTime<Utc>> {
    let Some(raw) = json else {
        return Vec::new();
    };
    if raw.is_empty() {
        return Vec::new();
    }
    serde_json::from_str::<Vec<DateTime<Utc>>>(raw).unwrap_or_default()
}

/// Parse the `HH:MM[:SS]` strings the local SQLite stores into a
/// `NaiveTime`. Returns `None` for empty / unparseable values so the
/// caller can fall back to the 09:00-local default.
fn parse_local_time(raw: &str) -> Option<NaiveTime> {
    if raw.is_empty() {
        return None;
    }
    NaiveTime::parse_from_str(raw, "%H:%M:%S")
        .or_else(|_| NaiveTime::parse_from_str(raw, "%H:%M"))
        .ok()
}

/// What stands under the title of a reminder that rings around its time.
fn body_of<Tz: TimeZone>(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    all_day: bool,
    device: &Tz,
) -> Message {
    if all_day {
        let (first, last) = all_day_span(start, end, device);
        return all_day_words(first, last);
    }
    let clock = start.with_timezone(device).time().format("%H:%M");
    words(clock.to_string()).into()
}

#[cfg(test)]
mod day_start_trigger_reading {
    use super::*;

    #[test]
    fn the_day_starts_when_it_is_set_to() {
        let db = crate::db::DbHandle::open_in_memory().unwrap().shared();
        let day_start_time_of = |trigger: Option<&str>| {
            let prefs = UserPrefsRepo::new(&db);
            match trigger {
                Some(trigger) => prefs.set("tasks.dayStartTrigger", trigger).unwrap(),
                None => prefs.delete("tasks.dayStartTrigger").unwrap(),
            }
            day_start_time(&db)
        };
        let at = |h, m| NaiveTime::from_hms_opt(h, m, 0).expect("a time");
        assert_eq!(day_start_time_of(Some("06:00")), at(6, 0));
        assert_eq!(day_start_time_of(Some("08:00")), at(8, 0));
        assert_eq!(day_start_time_of(Some("12:00")), at(12, 0));
        assert_eq!(day_start_time_of(Some("00:00")), at(0, 0));
        assert_eq!(day_start_time_of(Some("app-start")), at(0, 0));
        assert_eq!(day_start_time_of(None), at(0, 0));
        // Not offered: midnight.
        assert_eq!(day_start_time_of(Some("07:00")), at(0, 0));
        assert_eq!(day_start_time_of(Some("08:00:00")), at(0, 0));
        assert_eq!(day_start_time_of(Some("garbage")), at(0, 0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cal_core::{EventRecurrence, Reminder, ReminderKind, Task, TaskStatus, TaskUser};
    use chrono::{NaiveDate, NaiveTime, Timelike};

    fn prefs_db() -> SharedConn {
        crate::db::DbHandle::open_in_memory()
            .expect("in-memory db")
            .shared()
    }

    fn new_event_without_reminders() -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Dentist".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 9, 4, 9, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 9, 4, 10, 0, 0).unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    fn one_hour_before() -> Vec<Reminder> {
        vec![Reminder {
            kind: ReminderKind::Relative { minutes_before: 60 },
            sound: None,
        }]
    }

    fn store_defaults(db: &SharedConn, calendar_id: &str, defaults: &[PlacedReminder]) {
        UserPrefsRepo::new(db)
            .set(
                &format!("calendar.{calendar_id}.defaultReminders"),
                &serde_json::to_string(defaults).unwrap(),
            )
            .unwrap();
    }

    /// A default entry that stays in Aperio (the overlay).
    fn local(reminder: Reminder) -> PlacedReminder {
        PlacedReminder {
            reminder,
            attach: false,
        }
    }

    /// A default entry written into new appointments.
    fn attached(reminder: Reminder) -> PlacedReminder {
        PlacedReminder {
            reminder,
            attach: true,
        }
    }

    fn five_minutes_before() -> Reminder {
        Reminder {
            kind: ReminderKind::Relative { minutes_before: 5 },
            sound: None,
        }
    }

    /// The feature itself: an attach entry + unset reminders → the entry
    /// becomes the appointment's own reminder. The in-Aperio entry beside it
    /// never touches the event.
    #[test]
    fn attach_entries_are_written_into_a_new_event_left_without_reminders() {
        let db = prefs_db();
        store_defaults(
            &db,
            "cal",
            &[
                attached(one_hour_before()[0].clone()),
                local(five_minutes_before()),
            ],
        );
        let mut event = new_event_without_reminders();
        assert!(apply_default_reminder_policy(&db, "cal", &mut event, true));
        assert_eq!(event.reminders, one_hour_before());
    }

    /// Written into a new ALL-DAY appointment, a default becomes its own
    /// reminder and is read exactly from midnight; so it goes in rounded to
    /// whole days, and rings where the planner rings the same default when it
    /// only adds it (TODO B7 222): "1 hour before" on the day itself, not at
    /// 23:00 the evening before. "1 day before" stays as it is.
    #[test]
    fn an_attached_default_goes_into_an_all_day_event_as_whole_days() {
        let db = prefs_db();
        let rel = |minutes_before| Reminder {
            kind: ReminderKind::Relative { minutes_before },
            sound: None,
        };
        store_defaults(&db, "cal", &[attached(rel(60)), attached(rel(24 * 60))]);
        let mut event = new_event_without_reminders();
        event.all_day = true;
        assert!(apply_default_reminder_policy(&db, "cal", &mut event, true));
        assert_eq!(event.reminders, vec![rel(0), rel(24 * 60)]);
        // A timed appointment takes the minutes as they are.
        let mut timed = new_event_without_reminders();
        assert!(apply_default_reminder_policy(&db, "cal", &mut timed, true));
        assert_eq!(timed.reminders, vec![rel(60), rel(24 * 60)]);
    }

    /// Entries that stay in Aperio leave the wire alone — the event is created
    /// reminder-less, exactly as before the choice existed.
    #[test]
    fn in_aperio_entries_leave_a_new_event_reminderless() {
        let db = prefs_db();
        store_defaults(&db, "cal", &[local(one_hour_before()[0].clone())]);
        let mut event = new_event_without_reminders();
        assert!(!apply_default_reminder_policy(&db, "cal", &mut event, true));
        assert!(event.reminders.is_empty());
    }

    /// A choice the user made is never overridden — neither "no reminder at
    /// all" (unset = false with an empty list) nor a reminder of their own.
    #[test]
    fn an_explicit_reminder_choice_is_never_overridden() {
        let db = prefs_db();
        store_defaults(&db, "cal", &[attached(one_hour_before()[0].clone())]);

        let mut none_on_purpose = new_event_without_reminders();
        assert!(!apply_default_reminder_policy(
            &db,
            "cal",
            &mut none_on_purpose,
            false
        ));
        assert!(none_on_purpose.reminders.is_empty());

        let own = vec![five_minutes_before()];
        let mut with_own = new_event_without_reminders();
        with_own.reminders = own.clone();
        assert!(!apply_default_reminder_policy(
            &db,
            "cal",
            &mut with_own,
            true
        ));
        assert_eq!(with_own.reminders, own);
    }

    /// Nothing to attach — no defaults, or a list cleared on purpose — changes
    /// nothing.
    #[test]
    fn no_attach_entries_changes_nothing() {
        let db = prefs_db();
        let mut event = new_event_without_reminders();
        assert!(!apply_default_reminder_policy(&db, "cal", &mut event, true));
        assert!(event.reminders.is_empty());
        store_defaults(&db, "cal", &[]);
        assert!(!apply_default_reminder_policy(&db, "cal", &mut event, true));
        assert!(event.reminders.is_empty());
    }

    /// The merge rule in one place: own reminders first; attach entries only
    /// when there are none of its own; in-Aperio entries always, once.
    #[test]
    fn effective_reminders_merge_own_attach_and_in_aperio_entries() {
        let hour = one_hour_before()[0].clone();
        let five = five_minutes_before();
        let defaults = [attached(hour.clone()), local(five.clone())];
        // No own reminders: the attach entry stands in, the in-Aperio one rides on top.
        assert_eq!(
            effective_reminders(&[], &defaults, &[]),
            vec![hour.clone(), five.clone()]
        );
        // Own reminders: the attach entry is skipped, the in-Aperio one still fires.
        let own = vec![Reminder {
            kind: ReminderKind::Relative { minutes_before: 10 },
            sound: None,
        }];
        assert_eq!(
            effective_reminders(&own, &defaults, &[]),
            vec![own[0].clone(), five.clone()]
        );
        // The same reminder is never doubled.
        assert_eq!(
            effective_reminders(std::slice::from_ref(&five), &defaults, &[]),
            vec![five]
        );
    }

    /// A reminder Aperio keeps privately for one event counts as that event's
    /// own: it fires, and the calendar's attach entry has nothing left to
    /// stand in for.
    #[test]
    fn a_private_reminder_counts_as_the_events_own() {
        let hour = one_hour_before()[0].clone();
        let five = five_minutes_before();
        let ten = Reminder {
            kind: ReminderKind::Relative { minutes_before: 10 },
            sound: None,
        };
        let defaults = [attached(hour.clone()), local(five.clone())];

        // No reminders on the event itself, one private one: the private one
        // fires, the attach entry stays out (the event is not reminder-less),
        // the in-Aperio entry rides on top as always.
        assert_eq!(
            effective_reminders(&[], &defaults, std::slice::from_ref(&ten)),
            vec![ten.clone(), five.clone()]
        );
        // Beside the event's own reminders it simply adds.
        assert_eq!(
            effective_reminders(
                std::slice::from_ref(&hour),
                &defaults,
                std::slice::from_ref(&ten)
            ),
            vec![hour, ten.clone(), five]
        );
        // And is never doubled by a default that says the same thing.
        assert_eq!(
            effective_reminders(&[], &[local(ten.clone())], std::slice::from_ref(&ten)),
            vec![ten]
        );
    }

    /// The window the scan fetched for. Wide enough to hold every event these
    /// tests build, so what they measure is the repair rule and not the
    /// window — which `cal_core::event_anchor` pins on its own.
    fn scan_window() -> (DateTime<Utc>, DateTime<Utc>) {
        (
            Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 6, 30, 0, 0, 0).unwrap(),
        )
    }

    fn event_named(id: &str, calendar_id: &str, title: &str, start: DateTime<Utc>) -> Event {
        let mut ev = make_event(Vec::new());
        ev.id = id.to_string();
        ev.calendar_id = calendar_id.to_string();
        ev.title = title.to_string();
        ev.start = start;
        ev.end = start + ChronoDuration::hours(1);
        ev
    }

    /// The point of the signature: the provider reminted the id, and the scan
    /// — which has the events in hand anyway — finds the row's event again.
    #[test]
    fn a_reminted_id_is_found_again_by_title_and_start() {
        let db = prefs_db();
        let repo = crate::event_reminders::EventRemindersRepo::new(&db);
        let start = Utc.with_ymd_and_hms(2026, 6, 15, 9, 0, 0).unwrap();
        repo.set(
            "cal",
            "old-id",
            &one_hour_before(),
            "Zahnarzt",
            &start.to_rfc3339(),
            "2026-06-01T10:00:00Z",
        )
        .unwrap();

        let events = vec![event_named("new-id", "cal", "  zahnarzt ", start)];
        let moved = heal_local_reminders_for_calendar(&db, "cal", &events, scan_window());
        assert_eq!(moved, vec![("old-id".to_string(), "new-id".to_string())]);
        assert!(repo.get("cal", "old-id").unwrap().is_none());
        assert_eq!(
            repo.get("cal", "new-id").unwrap().unwrap().reminders,
            one_hour_before()
        );
    }

    /// A twin — another event in the calendar with the same title and start,
    /// say the user's placeholder and the invitation — must never inherit the
    /// key an Exchange save left behind. Signed, that key waited out the
    /// ambiguous scans and, once its event was deleted, landed on the twin as
    /// the later write and emptied it.
    #[test]
    fn a_key_left_behind_never_empties_a_twin() {
        let db = prefs_db();
        let repo = crate::event_reminders::EventRemindersRepo::new(&db);
        let start = Utc.with_ymd_and_hms(2026, 6, 15, 9, 0, 0).unwrap();
        let signature = start.to_rfc3339();
        let one_day_before = vec![Reminder {
            kind: ReminderKind::Relative {
                minutes_before: 1440,
            },
            sound: None,
        }];
        repo.set(
            "cal",
            "twin",
            &one_day_before,
            "Jour fixe",
            &signature,
            "2026-06-01T08:00:00Z",
        )
        .unwrap();
        repo.set(
            "cal",
            "S:item|ck1",
            &one_hour_before(),
            "Jour fixe",
            &signature,
            "2026-06-01T09:00:00Z",
        )
        .unwrap();
        // The save, in the order of `EventWriteHost::keep_private`.
        repo.set(
            "cal",
            "S:item|ck2",
            &one_hour_before(),
            "Jour fixe",
            &signature,
            "2026-06-01T10:00:00Z",
        )
        .unwrap();
        repo.retire("cal", "S:item|ck1", "2026-06-01T10:00:01Z")
            .unwrap();

        let both = vec![
            event_named("S:item|ck2", "cal", "Jour fixe", start),
            event_named("twin", "cal", "Jour fixe", start),
        ];
        heal_local_reminders_for_calendar(&db, "cal", &both, scan_window());
        // The user deletes the event; the twin stays.
        repo.forget_event("cal", "S:item|ck2", "2026-06-02T10:00:00Z")
            .unwrap();
        let twin_alone = vec![event_named("twin", "cal", "Jour fixe", start)];
        let moved = heal_local_reminders_for_calendar(&db, "cal", &twin_alone, scan_window());

        assert!(moved.is_empty(), "{moved:?}");
        assert_eq!(
            repo.get("cal", "twin").unwrap().unwrap().reminders,
            one_day_before
        );
    }

    /// An Exchange save mints a new id. The editor writes the reminders under
    /// the new id and retires the old key; the scan that follows must leave
    /// the new row alone. It used to find the emptied row by its signature,
    /// take it for the same event reminted, and — the later write — empty the
    /// event's reminders.
    #[test]
    fn a_retired_key_never_empties_the_event_that_took_it_over() {
        let db = prefs_db();
        let repo = crate::event_reminders::EventRemindersRepo::new(&db);
        let start = Utc.with_ymd_and_hms(2026, 6, 15, 9, 0, 0).unwrap();
        // Before the save: the reminders under the id the event carried then.
        repo.set(
            "cal",
            "S:item|ck1",
            &one_hour_before(),
            "Zahnarzt",
            &start.to_rfc3339(),
            "2026-06-01T09:00:00Z",
        )
        .unwrap();
        // The save: the editor writes them under the new id, then retires
        // the old key — the later write.
        repo.set(
            "cal",
            "S:item|ck2",
            &one_hour_before(),
            "Zahnarzt",
            &start.to_rfc3339(),
            "2026-06-01T10:00:00Z",
        )
        .unwrap();
        repo.retire("cal", "S:item|ck1", "2026-06-01T10:00:01Z")
            .unwrap();

        let events = vec![event_named("S:item|ck2", "cal", "Zahnarzt", start)];
        let moved = heal_local_reminders_for_calendar(&db, "cal", &events, scan_window());
        assert!(moved.is_empty(), "{moved:?}");
        assert_eq!(
            repo.get("cal", "S:item|ck2").unwrap().unwrap().reminders,
            one_hour_before()
        );
    }

    /// A list the user emptied is a decision about the event, and it follows
    /// the event to a reminted id like any other list.
    #[test]
    fn a_list_the_user_emptied_follows_its_event() {
        let db = prefs_db();
        let repo = crate::event_reminders::EventRemindersRepo::new(&db);
        let start = Utc.with_ymd_and_hms(2026, 6, 15, 9, 0, 0).unwrap();
        repo.set(
            "cal",
            "old-id",
            &[],
            "Zahnarzt",
            &start.to_rfc3339(),
            "2026-06-01T10:00:00Z",
        )
        .unwrap();

        let events = vec![event_named("new-id", "cal", "Zahnarzt", start)];
        let moved = heal_local_reminders_for_calendar(&db, "cal", &events, scan_window());
        assert_eq!(moved, vec![("old-id".to_string(), "new-id".to_string())]);
        assert!(repo.get("cal", "new-id").unwrap().unwrap().is_empty());
    }

    /// A row keyed by a series learns the SERIES' signature, not whichever of
    /// its rows the provider happened to send first.
    ///
    /// This is the one place where going through `cal_core::plan_repairs`
    /// changes an answer. The hand-written repair this replaced took the first
    /// event in the batch whose master id matched — so when a provider-sent
    /// override of one occurrence arrived ahead of its master, the row was
    /// stamped with the OCCURRENCE's start. The row is keyed by the master, so
    /// the next scan would look for a master starting then, find nothing, and
    /// the reminder would go quiet exactly as if it had never been repaired.
    #[test]
    fn a_series_row_is_refreshed_from_the_master_not_an_override() {
        let db = prefs_db();
        let repo = crate::event_reminders::EventRemindersRepo::new(&db);
        let master_start = Utc.with_ymd_and_hms(2026, 6, 15, 9, 0, 0).unwrap();
        let override_start = Utc.with_ymd_and_hms(2026, 6, 22, 14, 0, 0).unwrap();
        repo.set(
            "cal",
            "series",
            &one_hour_before(),
            "Alter Name",
            &master_start.to_rfc3339(),
            "2026-06-01T10:00:00Z",
        )
        .unwrap();

        // The override FIRST, which is what made the old repair pick it.
        let events = vec![
            event_named("series::rid::2026-06-22", "cal", "Standup", override_start),
            event_named("series", "cal", "Standup", master_start),
        ];
        assert!(heal_local_reminders_for_calendar(&db, "cal", &events, scan_window()).is_empty());

        let row = repo.get("cal", "series").unwrap().unwrap();
        assert_eq!(row.title, "Standup");
        assert_eq!(
            row.starts_at,
            master_start.to_rfc3339(),
            "the row is keyed by the series, so its signature must describe the series",
        );
    }

    /// Two events with the same name at the same time: moving the reminder to
    /// one of them would attach it to an appointment nobody pointed it at, and
    /// the repair says nothing. So it heals NOTHING and keeps waiting.
    #[test]
    fn an_ambiguous_signature_heals_nothing() {
        let db = prefs_db();
        let repo = crate::event_reminders::EventRemindersRepo::new(&db);
        let start = Utc.with_ymd_and_hms(2026, 6, 15, 9, 0, 0).unwrap();
        repo.set(
            "cal",
            "old-id",
            &one_hour_before(),
            "Standup",
            &start.to_rfc3339(),
            "2026-06-01T10:00:00Z",
        )
        .unwrap();
        let events = vec![
            event_named("a", "cal", "Standup", start),
            event_named("b", "cal", "Standup", start),
        ];
        assert!(heal_local_reminders_for_calendar(&db, "cal", &events, scan_window()).is_empty());
        assert!(repo.get("cal", "old-id").unwrap().is_some());
    }

    /// A row whose event is simply present is left alone, and one whose event
    /// is out of the fetched window waits rather than being re-pointed at
    /// whatever happens to be there.
    #[test]
    fn a_row_that_still_resolves_or_cannot_be_seen_is_left_alone() {
        let db = prefs_db();
        let repo = crate::event_reminders::EventRemindersRepo::new(&db);
        let start = Utc.with_ymd_and_hms(2026, 6, 15, 9, 0, 0).unwrap();
        repo.set(
            "cal",
            "here",
            &one_hour_before(),
            "Zahnarzt",
            &start.to_rfc3339(),
            "2026-06-01T10:00:00Z",
        )
        .unwrap();
        // Present under its own id, though renamed since: nothing to repair.
        let events = vec![event_named("here", "cal", "Zahnarzt, verlegt", start)];
        assert!(heal_local_reminders_for_calendar(&db, "cal", &events, scan_window()).is_empty());
        // Nothing that matches the signature: the row keeps waiting.
        let elsewhere = vec![event_named("other", "cal", "Etwas anderes", start)];
        assert!(
            heal_local_reminders_for_calendar(&db, "cal", &elsewhere, scan_window()).is_empty()
        );
        assert!(repo.get("cal", "here").unwrap().is_some());
    }

    /// The stored shape is the one the settings UI writes, and a list written
    /// before the placement existed still reads — as an in-Aperio entry, which
    /// is the behaviour it always had. An older device parsing a NEWER list
    /// does the same: serde ignores the unknown field, so the entry overlays
    /// there instead of being lost.
    #[test]
    fn the_stored_list_round_trips_with_and_without_the_placement_flag() {
        let stored = r#"[
            {"kind":{"type":"relative","minutes_before":1440},"sound":null},
            {"kind":{"type":"relative","minutes_before":60},"sound":null,"attach":true}
        ]"#;
        let parsed: Vec<PlacedReminder> = serde_json::from_str(stored).expect("stored list parses");
        assert_eq!(parsed.len(), 2);
        assert!(!parsed[0].attach, "no flag means the entry stays in Aperio");
        assert!(parsed[1].attach);
        assert_eq!(
            parsed[1].reminder.kind,
            ReminderKind::Relative { minutes_before: 60 }
        );
        assert_eq!(
            attached_defaults(&parsed, false),
            vec![parsed[1].reminder.clone()]
        );
        // …and what we write is what the UI reads back.
        let written = serde_json::to_string(&parsed).expect("serialises");
        assert_eq!(
            serde_json::from_str::<Vec<PlacedReminder>>(&written).unwrap(),
            parsed
        );
        assert!(written.contains(r#""attach":true"#));
    }

    /// How the reminders are stored, as `shared/contracts/calendarDefaultReminders.json`
    /// has it.
    ///
    /// Everything above builds a value here, serialises it here and parses it
    /// back here, which keeps passing however the text is spelled. Here it is
    /// text another device wrote.
    mod wire_contract {
        use super::*;

        /// `include_str!` on purpose: if the fixture moves or is deleted, this
        /// crate stops COMPILING. A test that silently skips the contract it
        /// exists to check would be worse than no test.
        const CONTRACT: &str =
            include_str!("../../../shared/contracts/calendarDefaultReminders.json");

        fn contract() -> serde_json::Value {
            serde_json::from_str(CONTRACT).expect("the contract fixture is valid JSON")
        }

        #[test]
        fn the_pref_key_is_built_the_way_the_contract_says() {
            // Under another key nothing another device ever stored is found.
            let c = contract();
            let example = &c["prefKey"]["example"];
            let calendar_id = example["calendarId"].as_str().unwrap();
            let expected = example["key"].as_str().unwrap();
            assert_eq!(
                crate::calendar_settings::default_reminders_key(calendar_id),
                expected
            );
            // And it still carries the prefix that puts it on the sync
            // whitelist — a key outside it saves locally and never travels.
            let prefix = c["prefKey"]["syncedUnderPrefix"].as_str().unwrap();
            assert!(expected.starts_with(prefix));
        }

        #[test]
        fn every_shape_that_is_stored_parses_into_what_it_promised() {
            for sample in contract()["samples"].as_array().unwrap() {
                let name = sample["name"].as_str().unwrap();
                let stored = sample["stored"].as_str().unwrap();
                let parsed: Vec<PlacedReminder> = serde_json::from_str(stored)
                    .unwrap_or_else(|err| panic!("sample '{name}' no longer parses: {err}"));
                let entries = sample["entries"].as_array().unwrap();
                assert_eq!(parsed.len(), entries.len(), "sample '{name}': entry count");

                for (got, want) in parsed.iter().zip(entries) {
                    assert_eq!(
                        got.attach,
                        want["attach"].as_bool().unwrap(),
                        "sample '{name}': placement"
                    );
                    assert_eq!(
                        got.reminder.sound.is_some(),
                        want["hasSound"].as_bool().unwrap(),
                        "sample '{name}': sound"
                    );
                    match (&got.reminder.kind, want["kind"].as_str().unwrap()) {
                        (ReminderKind::Relative { minutes_before }, "relative") => assert_eq!(
                            *minutes_before,
                            want["minutes_before"].as_i64().unwrap(),
                            "sample '{name}': lead time"
                        ),
                        (ReminderKind::Absolute { at }, "absolute") => assert_eq!(
                            at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                            want["at"].as_str().unwrap(),
                            "sample '{name}': instant"
                        ),
                        (ReminderKind::Email { minutes_before }, "email") => assert_eq!(
                            *minutes_before,
                            want["minutes_before"].as_i64().unwrap(),
                            "sample '{name}': lead time"
                        ),
                        (ReminderKind::AppStart, "app_start") => {}
                        (kind, expected) => {
                            panic!("sample '{name}': read {kind:?}, contract says {expected}")
                        }
                    }
                }
            }
        }

        #[test]
        fn the_shapes_the_contract_calls_rejected_really_are() {
            // These are not curiosities. Each is what a plausible edit would
            // produce — a camelCase cleanup, a dropped serde tag — and each
            // one takes the WHOLE list down with it,
            // because the Vec parses all-or-nothing. If one of these ever
            // starts parsing, the contract has drifted and this test is the
            // only thing between that and a silent phone.
            for sample in contract()["rejected"].as_array().unwrap() {
                let name = sample["name"].as_str().unwrap();
                let stored = sample["stored"].as_str().unwrap();
                assert!(
                    serde_json::from_str::<Vec<PlacedReminder>>(stored).is_err(),
                    "'{name}' parses now — the contract fixture is out of date"
                );
            }
        }

        /// The sample by name, so a test says WHICH shape it is driving.
        fn sample(name: &str) -> String {
            contract()["samples"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["name"] == name)
                .unwrap_or_else(|| panic!("no contract sample called '{name}'"))["stored"]
                .as_str()
                .unwrap()
                .to_string()
        }

        #[test]
        fn the_bytes_the_apps_store_reach_a_new_appointment_as_its_own_reminder() {
            // The host half of the manual device test, driven by the exact
            // text the settings screen writes rather than by a value built
            // here: pref in the database → a new appointment carrying the
            // alarm that makes the iPhone and a voice assistant announce it.
            // The adapter half — that reminder becoming a VALARM on the wire —
            // is pinned by `a_calendar_default_reaches_the_wire_as_a_valarm`
            // in ical-mapping, off the same fixture.
            let db = prefs_db();
            UserPrefsRepo::new(&db)
                .set(
                    "calendar.work.defaultReminders",
                    &sample("mixed-list-both-placements"),
                )
                .unwrap();

            let mut event = new_event_without_reminders();
            assert!(apply_default_reminder_policy(&db, "work", &mut event, true));
            // ONLY the attached entry travels. The in-Aperio one fires beside
            // whatever the appointment carries, and writing it in would make
            // the provider ring twice for one setting.
            assert_eq!(
                event.reminders,
                vec![Reminder {
                    kind: ReminderKind::Relative { minutes_before: 60 },
                    sound: None,
                }],
            );
        }

        #[test]
        fn a_list_that_is_only_in_aperio_writes_nothing_into_the_appointment() {
            let db = prefs_db();
            UserPrefsRepo::new(&db)
                .set(
                    "calendar.work.defaultReminders",
                    &sample("relative-1440-in-aperio"),
                )
                .unwrap();

            let mut event = new_event_without_reminders();
            assert!(!apply_default_reminder_policy(
                &db, "work", &mut event, true
            ));
            assert!(event.reminders.is_empty());
        }

        #[test]
        fn a_list_stored_before_the_placement_existed_still_writes_nothing() {
            // The upgrade path: a calendar configured by an older version has
            // no flag on its entries, and must keep meaning what it meant —
            // in Aperio. Silently promoting those to real alarms would push
            // reminders onto every appointment on the user's other clients.
            let db = prefs_db();
            UserPrefsRepo::new(&db)
                .set(
                    "calendar.work.defaultReminders",
                    &sample("legacy-without-the-placement-flag"),
                )
                .unwrap();

            let mut event = new_event_without_reminders();
            assert!(!apply_default_reminder_policy(
                &db, "work", &mut event, true
            ));
            assert!(event.reminders.is_empty());
        }

        #[test]
        fn one_malformed_entry_takes_the_whole_calendars_defaults_with_it() {
            // Not a wish — a warning, pinned so nobody is surprised by it. The
            // stored list parses all-or-nothing, so a single entry in a shape
            // Rust cannot read silences every default on that calendar. That
            // is why the contract above exists at all; this test records what
            // the cliff looks like from the bottom.
            let db = prefs_db();
            let contract = contract();
            let bad = contract["rejected"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["name"] == "one-bad-entry-among-good-ones")
                .unwrap()["stored"]
                .as_str()
                .unwrap();
            UserPrefsRepo::new(&db)
                .set("calendar.work.defaultReminders", bad)
                .unwrap();

            let mut event = new_event_without_reminders();
            assert!(!apply_default_reminder_policy(
                &db, "work", &mut event, true
            ));
            assert!(
                event.reminders.is_empty(),
                "the good entry beside the bad one is lost too"
            );
        }

        #[test]
        fn the_clear_marker_reads_as_an_empty_list_not_as_never_configured() {
            // Both apps clear a list by writing an empty STRING rather than
            // deleting the key, because a missing key means "never
            // configured" — and a birthday calendar falls back to its
            // built-in reminder there, so the off switch would turn itself
            // back on. The empty string must decode to an empty list.
            let db = prefs_db();
            let contract = contract();
            let marker = contract["clearMarker"]["stored"].as_str().unwrap();
            UserPrefsRepo::new(&db)
                .set("calendar.cal.defaultReminders", marker)
                .unwrap();
            assert_eq!(
                configured_calendar_default_reminders(&db, "cal"),
                Some(Vec::new()),
                "a cleared list must not read as 'never configured'"
            );
            assert!(calendar_default_reminders(&db, "cal").is_empty());
        }
    }

    /// Whose task it is, by the cases in the shared file.
    ///
    /// The answer is needed before a `Trigger` is ever built: a wrong `true` rings the phone
    /// for a task the app does not list as mine, and a wrong `false` silences one it does.
    /// Nothing crashes, nothing logs.
    mod ownership_contract {
        use cal_core::{is_mine_or_unassigned, TaskUser};

        /// `include_str!` on purpose — see the note on the wire contract above.
        const CONTRACT: &str = include_str!("../../../shared/contracts/taskOwnership.json");

        fn user(id: &str) -> TaskUser {
            TaskUser {
                id: id.to_string(),
                name: format!("name of {id}"),
                email: None,
            }
        }

        #[test]
        fn every_case_in_the_contract_answers_the_same_here() {
            let contract: serde_json::Value =
                serde_json::from_str(CONTRACT).expect("the contract fixture is valid JSON");
            let cases = contract["cases"]
                .as_array()
                .expect("the contract lists its cases");
            // Name, don't count: a floor would pass on exactly the edit that
            // empties this file, and every case below names itself on failure.
            assert!(
                !cases.is_empty(),
                "the ownership contract has no cases — the fixture is there but says nothing"
            );

            for case in cases {
                let name = case["name"].as_str().expect("every case is named");
                let assignees: Vec<TaskUser> = case["assignees"]
                    .as_array()
                    .unwrap_or_else(|| panic!("case {name} lists its assignees"))
                    .iter()
                    .map(|id| user(id.as_str().expect("an assignee is a user id")))
                    .collect();
                let me = case["me"].as_str().map(user);
                let expected = case["mine"]
                    .as_bool()
                    .unwrap_or_else(|| panic!("case {name} states the expected answer"));

                assert_eq!(
                    is_mine_or_unassigned(&assignees, me.as_ref()),
                    expected,
                    "case {name}: Rust disagrees with the contract both languages read"
                );
            }
        }

        /// The one case worth stating twice, because it is the only `false` and
        /// the whole reason the rule exists.
        #[test]
        fn the_contract_still_contains_the_colleagues_task() {
            let contract: serde_json::Value = serde_json::from_str(CONTRACT).unwrap();
            let has_a_false_case = contract["cases"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["mine"].as_bool() == Some(false));
            assert!(
                has_a_false_case,
                "every case now expects `true`, so the contract would pass against a rule \
                 that answers `true` unconditionally — which is the bug it exists to catch"
            );
        }
    }

    fn insert_local_event(
        db: &SharedConn,
        id: &str,
        calendar_id: &str,
        reminders_json: &str,
        start: DateTime<Utc>,
    ) {
        let conn = db.lock().unwrap();
        // The event's calendar has to exist (foreign key); one row per id.
        conn.execute(
            "INSERT OR IGNORE INTO calendars (
                id, source, name, color_hex, color_source, read_only,
                default_sound, created_at, updated_at
             ) VALUES (?, 'local', ?, NULL, NULL, 0, NULL, ?, ?)",
            params![
                calendar_id,
                calendar_id,
                start.to_rfc3339(),
                start.to_rfc3339()
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO events (
                id, calendar_id, title, start_utc, end_utc, all_day,
                reminders, sound, attendees, created_at, updated_at
             ) VALUES (?, ?, ?, ?, ?, 0, ?, NULL, '[]', ?, ?)",
            params![
                id,
                calendar_id,
                id,
                start.to_rfc3339(),
                (start + ChronoDuration::hours(1)).to_rfc3339(),
                reminders_json,
                start.to_rfc3339(),
                start.to_rfc3339(),
            ],
        )
        .unwrap();
    }

    /// A local task due on `deadline` (a day, no time) in list "list".
    fn insert_local_task(
        db: &SharedConn,
        id: &str,
        status: &str,
        deadline: NaiveDate,
        reminders_json: &str,
    ) {
        let conn = db.lock().unwrap();
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT OR IGNORE INTO task_lists (id, source, name, created_at, updated_at)
             VALUES ('list', 'local', 'list', ?, ?)",
            params![now, now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO tasks (
                id, list_id, title, status, priority, deadline_date,
                reminders, created_at, updated_at
             ) VALUES (?, 'list', ?, ?, 'medium', ?, ?, ?, ?)",
            params![
                id,
                id,
                status,
                deadline.format("%Y-%m-%d").to_string(),
                reminders_json,
                now,
                now
            ],
        )
        .unwrap();
    }

    fn app_start_json() -> String {
        serde_json::to_string(&[Reminder {
            kind: ReminderKind::AppStart,
            sound: None,
        }])
        .unwrap()
    }

    fn app_start_ids(db: &SharedConn) -> Vec<String> {
        let mut ids: Vec<String> = enumerate_app_start_triggers(db)
            .into_iter()
            .map(|t| t.item_id)
            .collect();
        ids.sort();
        ids
    }

    /// "On next app start" rang at EVERY start: nothing remembered that it had.
    #[test]
    fn an_app_start_reminder_rings_once_per_moment() {
        let db = prefs_db();
        let yesterday = Utc::now().date_naive() - ChronoDuration::days(1);
        insert_local_task(&db, "task-due", "open", yesterday, &app_start_json());
        let due = enumerate_app_start_triggers(&db);
        assert_eq!(due.len(), 1);
        mark_app_start_rung(&db, &due);
        assert!(
            app_start_ids(&db).is_empty(),
            "rang again at the next start"
        );

        // Moved to another day that has passed too: a new moment, once more.
        db.lock()
            .unwrap()
            .execute(
                "UPDATE tasks SET deadline_date = ? WHERE id = 'task-due'",
                params![(yesterday - ChronoDuration::days(1))
                    .format("%Y-%m-%d")
                    .to_string()],
            )
            .unwrap();
        assert_eq!(app_start_ids(&db), ["task-due"]);
    }

    #[test]
    fn a_finished_task_rings_at_no_start_and_in_no_scan() {
        let db = prefs_db();
        let yesterday = Utc::now().date_naive() - ChronoDuration::days(1);
        let tomorrow = Utc::now().date_naive() + ChronoDuration::days(1);
        for (id, status) in [
            ("open", "open"),
            ("going", "in_progress"),
            ("done", "completed"),
            ("dropped", "cancelled"),
        ] {
            insert_local_task(&db, id, status, yesterday, &app_start_json());
            let later = format!("{id}-later");
            let reminders = serde_json::to_string(&one_hour_before()).unwrap();
            insert_local_task(&db, &later, status, tomorrow, &reminders);
        }
        assert_eq!(app_start_ids(&db), ["going", "open"]);
        for (id, rings) in [
            ("open-later", true),
            ("going-later", true),
            ("done-later", false),
            ("dropped-later", false),
        ] {
            assert_eq!(!local_triggers_for(&db, id).is_empty(), rings, "{id}");
        }
    }

    /// A series rang for its very first occurrence at every start. Now it is
    /// its latest past occurrence, once.
    #[test]
    fn a_series_rings_once_for_its_latest_past_occurrence() {
        let db = prefs_db();
        let now = Utc::now();
        // Whole seconds, as a stored start has: the rule engine drops the rest.
        let first = (now - ChronoDuration::days(10) - ChronoDuration::hours(1))
            .with_nanosecond(0)
            .unwrap();
        insert_local_event(&db, "daily", "cal", &app_start_json(), first);
        db.lock()
            .unwrap()
            .execute(
                "UPDATE events SET rrule = 'FREQ=DAILY' WHERE id = 'daily'",
                params![],
            )
            .unwrap();
        let due = enumerate_app_start_triggers(&db);
        assert_eq!(due.len(), 1);
        let moment = due[0].start;
        assert!(moment <= now, "{moment}");
        assert!(
            now - moment < ChronoDuration::days(1),
            "not the latest: {moment}"
        );
        assert_eq!(
            (moment - first).num_hours() % 24,
            0,
            "not an occurrence: {moment}"
        );
        mark_app_start_rung(&db, &due);
        assert!(app_start_ids(&db).is_empty());
    }

    /// Review of #156: only series had a lookback, and the prune by `rung_at`
    /// would have dropped the memory of an old single entry that the scan
    /// still asked for, so it rang again about every 400 days. Now every kind
    /// has the same bound, and what lies beyond it rings at no start.
    #[test]
    fn a_moment_beyond_the_lookback_rings_at_no_start() {
        let db = prefs_db();
        let old = Utc::now() - ChronoDuration::days(APP_START_LOOKBACK_DAYS + 1);
        insert_local_event(&db, "old-event", "cal", &app_start_json(), old);
        insert_local_task(&db, "old-task", "open", old.date_naive(), &app_start_json());
        let recent = Utc::now() - ChronoDuration::days(3);
        insert_local_event(&db, "recent-event", "cal", &app_start_json(), recent);
        assert_eq!(app_start_ids(&db), ["recent-event"]);
    }

    /// Review of #156: a task series left open rang for its first due time
    /// only; every later occurrence stayed silent.
    #[test]
    fn a_task_series_rings_once_for_its_latest_past_occurrence() {
        let db = prefs_db();
        let ten_days_ago = Utc::now().date_naive() - ChronoDuration::days(10);
        insert_local_task(&db, "daily-task", "open", ten_days_ago, &app_start_json());
        let rec = TaskRecurrence {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            day_of_week: None,
            day_of_month: None,
            end: None,
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        };
        db.lock()
            .unwrap()
            .execute(
                "UPDATE tasks SET recurrence = ? WHERE id = 'daily-task'",
                params![serde_json::to_string(&rec).unwrap()],
            )
            .unwrap();
        let due = enumerate_app_start_triggers(&db);
        assert_eq!(due.len(), 1);
        let moment = due[0].start;
        assert!(moment <= Utc::now(), "{moment}");
        assert!(
            Utc::now() - moment <= ChronoDuration::days(1),
            "not the latest occurrence: {moment}"
        );
        mark_app_start_rung(&db, &due);
        assert!(app_start_ids(&db).is_empty());
    }

    /// Review of #156: one 400-day expansion stops at
    /// [`cal_core::MOST_OCCURRENCES`] counted from its old end, so a series by the
    /// minute picked a stale "latest" occurrence, a different one at every start.
    #[test]
    fn a_dense_series_finds_its_true_latest_occurrence() {
        let db = prefs_db();
        let now = Utc::now();
        let first = (now - ChronoDuration::days(300))
            .with_nanosecond(0)
            .unwrap();
        insert_local_event(&db, "dense", "cal", &app_start_json(), first);
        db.lock()
            .unwrap()
            .execute(
                "UPDATE events SET rrule = 'FREQ=MINUTELY;INTERVAL=10' WHERE id = 'dense'",
                params![],
            )
            .unwrap();
        let due = enumerate_app_start_triggers(&db);
        assert_eq!(due.len(), 1);
        let moment = due[0].start;
        assert!(
            moment <= now && now - moment < ChronoDuration::minutes(10),
            "{moment}"
        );
        mark_app_start_rung(&db, &due);
        assert!(
            app_start_ids(&db).is_empty(),
            "rang again without a new occurrence"
        );
    }

    /// Review of #156: a task's due time is a wall-clock value; remembered as
    /// an instant, a trip to another zone rang it again.
    #[test]
    fn a_wall_clock_moment_is_remembered_as_the_wall_clock_reads() {
        let berlin = Zone::named("Europe/Berlin").expect("bundled");
        let london = Zone::named("Europe/London").expect("bundled");
        let nine = |zone: Zone| {
            zone.with_ymd_and_hms(2026, 11, 7, 9, 0, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        let (in_berlin, in_london) = (nine(berlin), nine(london));
        assert_ne!(in_berlin, in_london);
        assert_eq!(
            app_start_key(ItemKind::Task, false, in_berlin, &berlin),
            app_start_key(ItemKind::Task, false, in_london, &london),
        );
        let midnight = |zone: Zone| {
            zone.with_ymd_and_hms(2026, 11, 7, 0, 0, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        assert_eq!(
            app_start_key(ItemKind::Event, true, midnight(berlin), &berlin),
            app_start_key(ItemKind::Event, true, midnight(london), &london),
        );
        // A timed event is an instant wherever the device is.
        assert_eq!(
            app_start_key(ItemKind::Event, false, in_berlin, &london),
            in_berlin.to_rfc3339()
        );
    }

    fn local_triggers_for(db: &SharedConn, item_id: &str) -> Vec<DateTime<Utc>> {
        let now = Utc::now();
        let mut at: Vec<DateTime<Utc>> =
            enumerate_local_triggers(db, now, now + ChronoDuration::days(2))
                .into_iter()
                .filter(|t| t.item_id == item_id)
                .map(|t| t.trigger_at)
                .collect();
        at.sort();
        at
    }

    /// A zoned local series keeps its wall clock in its reminders across DST.
    ///
    /// The bug this pins down: `enumerate_local_triggers` built the recurrence
    /// with `tzid: None`, so a series created here — stamped with the device's
    /// zone, and shown by the views at 09:00 all year — expanded in UTC for its
    /// reminders. Authored in summer, every reminder after the switch to winter
    /// time came an hour early.
    #[test]
    fn a_local_zoned_series_reminds_at_its_wall_clock_across_dst() {
        let db = prefs_db();
        // Monday 2026-10-19, 09:00 Europe/Berlin in summer time: 07:00 UTC.
        let summer = Utc.with_ymd_and_hms(2026, 10, 19, 7, 0, 0).unwrap();
        let reminders = serde_json::to_string(&one_hour_before()).unwrap();
        insert_local_event(&db, "ev-weekly", "cal", &reminders, summer);
        db.lock()
            .unwrap()
            .execute(
                "UPDATE events SET rrule = ?, tzid = ? WHERE id = ?",
                params!["FREQ=WEEKLY", "Europe/Berlin", "ev-weekly"],
            )
            .unwrap();
        let mut at: Vec<DateTime<Utc>> = enumerate_local_triggers(
            &db,
            Utc.with_ymd_and_hms(2026, 10, 18, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 10, 27, 0, 0, 0).unwrap(),
        )
        .into_iter()
        .filter(|t| t.item_id == "ev-weekly")
        .map(|t| t.trigger_at)
        .collect();
        at.sort();
        assert_eq!(
            at,
            vec![
                // An hour before 09:00 summer time.
                Utc.with_ymd_and_hms(2026, 10, 19, 6, 0, 0).unwrap(),
                // An hour before 09:00 winter time, which is 08:00 UTC.
                Utc.with_ymd_and_hms(2026, 10, 26, 7, 0, 0).unwrap(),
            ]
        );
    }

    /// A local calendar's defaults fire for its reminder-less events. The
    /// overlay used to walk adapter-backed calendars only, so "only in Aperio"
    /// was silent for exactly the calendars that live here.
    #[test]
    fn local_calendar_defaults_overlay_its_reminderless_events() {
        let db = prefs_db();
        let start = Utc::now() + ChronoDuration::hours(6);
        insert_local_event(&db, "ev-empty-list", "cal", "[]", start);
        insert_local_event(&db, "ev-empty-string", "cal", "", start);
        store_defaults(&db, "cal", &[local(one_hour_before()[0].clone())]);
        assert_eq!(
            local_triggers_for(&db, "ev-empty-list"),
            vec![start - ChronoDuration::hours(1)]
        );
        assert_eq!(
            local_triggers_for(&db, "ev-empty-string"),
            vec![start - ChronoDuration::hours(1)]
        );
    }

    /// An in-Aperio entry fires on top of a local event's own reminders; an
    /// attach entry does not — the event has its own.
    #[test]
    fn a_local_events_own_reminders_get_the_in_aperio_entries_on_top() {
        let db = prefs_db();
        let start = Utc::now() + ChronoDuration::hours(6);
        let own = vec![five_minutes_before()];
        insert_local_event(
            &db,
            "ev-own",
            "cal",
            &serde_json::to_string(&own).unwrap(),
            start,
        );
        store_defaults(
            &db,
            "cal",
            &[
                local(one_hour_before()[0].clone()),
                attached(Reminder {
                    kind: ReminderKind::Relative { minutes_before: 30 },
                    sound: None,
                }),
            ],
        );
        assert_eq!(
            local_triggers_for(&db, "ev-own"),
            vec![
                start - ChronoDuration::hours(1),
                start - ChronoDuration::minutes(5)
            ]
        );
    }

    /// No defaults — never configured, or cleared on purpose — means a
    /// reminder-less local event stays silent, as it always did.
    #[test]
    fn a_local_calendar_without_defaults_stays_silent() {
        let db = prefs_db();
        let start = Utc::now() + ChronoDuration::hours(6);
        insert_local_event(&db, "ev-quiet", "cal", "[]", start);
        assert!(local_triggers_for(&db, "ev-quiet").is_empty());
        store_defaults(&db, "cal", &[]);
        assert!(local_triggers_for(&db, "ev-quiet").is_empty());
    }

    /// A series answers for a slot its rule gives and no exception skips. A series
    /// of days answers for the day a slot names, however another writer spelled it.
    #[test]
    fn a_series_answers_for_the_slots_it_takes_place_at() {
        let series = |start: DateTime<Utc>, all_day: bool, exceptions: &[DateTime<Utc>]| Event {
            start,
            end: start + ChronoDuration::hours(1),
            all_day,
            recurrence: Some(EventRecurrence::new(
                "FREQ=WEEKLY".into(),
                exceptions.to_vec(),
            )),
            ..crate::write_fixture::event("ev-1", "cal")
        };
        let monday = Utc.with_ymd_and_hms(2026, 8, 3, 8, 0, 0).unwrap();
        let week = ChronoDuration::weeks(1);
        let timed = series(monday, false, &[monday + week * 2]);
        let there = occurrence_at(&timed, monday + week).unwrap();
        assert_eq!(there, date_of(&timed, monday + week));
        assert_eq!(there.id, "ev-1::rid::2026-08-10T08:00:00Z");
        for off in [
            week * 2,
            week + ChronoDuration::minutes(1),
            ChronoDuration::days(1),
        ] {
            assert!(occurrence_at(&timed, monday + off).is_none(), "{off}");
        }

        // Midnight here, whatever clock the test machine is on.
        let days = Local.with_ymd_and_hms(2026, 8, 3, 0, 0, 0).unwrap();
        let days = days.with_timezone(&Utc);
        let by_day = series(days, true, &[days + week * 2]);
        let two_hours = ChronoDuration::hours(2);
        for (slot, there) in [
            (days + week, true),
            (days + week + two_hours, true),
            (days + week - two_hours, true),
            (days + week * 2 + two_hours, false),
            (days + ChronoDuration::days(1), false),
        ] {
            assert_eq!(occurrence_at(&by_day, slot).is_some(), there, "{slot}");
        }
        let single = Event {
            recurrence: None,
            ..timed
        };
        assert!(occurrence_at(&single, monday).is_none());
    }

    /// A device whose system names no zone still has a clock, and the days of a
    /// series are its days.
    #[test]
    fn a_device_without_a_name_for_its_zone_has_one_that_runs_its_clock() {
        let now = Utc.with_ymd_and_hms(2026, 12, 29, 12, 0, 0).unwrap();
        let berlin = cal_core::TzClock(Zone::named("Europe/Berlin").expect("bundled"));
        let found = zone_that_runs(&berlin, now);
        let window = (now, now + ChronoDuration::days(365));
        let found = cal_core::TzClock(found);
        assert_eq!(
            cal_core::first_clock_difference(&berlin, &found, window),
            None
        );
        let of_no_zone = |_: DateTime<Utc>| Some(1234);
        assert_eq!(zone_that_runs(&of_no_zone, now), Zone::UTC);
    }

    /// What cannot be read rings once: the calendar shows the series' first
    /// occurrence then.
    #[test]
    fn a_rule_that_cannot_be_read_leaves_the_first_occurrence() {
        let start = Utc.with_ymd_and_hms(2026, 1, 5, 8, 0, 0).unwrap();
        let later = start + ChronoDuration::days(30);
        let rule = |rrule| Series {
            start,
            rrule,
            exceptions: &[],
            all_day: false,
            tzid: None,
        };
        let shown = |rrule| occurrences(&rule(rrule), Zone::UTC, later, later);
        assert_eq!(shown("FREQ=SOMETIMES"), [start]);
        assert_eq!(shown("FREQ=DAILY"), [later]);
    }

    fn user(id: &str) -> TaskUser {
        TaskUser {
            id: id.to_string(),
            name: id.to_string(),
            email: None,
        }
    }

    #[test]
    fn ownership_filter_matches_day_start_rule() {
        let me = user("me");
        let other = user("other");
        // No account identity → everything is "mine" (local / personal lists).
        assert!(is_mine_or_unassigned(std::slice::from_ref(&other), None));
        // Unassigned → mine.
        assert!(is_mine_or_unassigned(&[], Some(&me)));
        // Assigned to me (possibly alongside others) → mine.
        assert!(is_mine_or_unassigned(std::slice::from_ref(&me), Some(&me)));
        assert!(is_mine_or_unassigned(
            &[me.clone(), other.clone()],
            Some(&me)
        ));
        // Assigned only to others → NOT mine (no reminder fires).
        assert!(!is_mine_or_unassigned(&[other], Some(&me)));
    }

    /// Test wrappers that inject an empty `SoundPrefs` so the existing
    /// trigger-shape assertions stay terse. These tests assert on timing
    /// and counts, not the resolved sound (every occurrence resolves to
    /// System with an empty snapshot — that precedence is covered in
    /// `crate::sound`'s own unit tests).
    fn ev_triggers(
        events: &[Event],
        calendar_defaults: &[PlacedReminder],
        window_start: DateTime<Utc>,
        window_end: DateTime<Utc>,
    ) -> Vec<Trigger> {
        event_triggers(
            events,
            calendar_defaults,
            &EventLocalReminderMap::new(),
            &SoundPrefs::default(),
            window_start,
            window_end,
            // Day-carryover anchor; only consulted for all-day events, which
            // the all-day test constructs explicitly.
            NaiveTime::from_hms_opt(9, 0, 0).expect("9:00 is valid"),
            false,
        )
    }

    fn tk_triggers(
        tasks: &[Task],
        window_start: DateTime<Utc>,
        window_end: DateTime<Utc>,
    ) -> Vec<Trigger> {
        task_triggers(tasks, &SoundPrefs::default(), window_start, window_end)
    }

    fn rel(minutes_before: i64) -> Reminder {
        Reminder {
            kind: ReminderKind::Relative { minutes_before },
            sound: None,
        }
    }

    fn make_event(reminders: Vec<Reminder>) -> Event {
        Event {
            original_left_in: None,
            keep_attendees: false,
            keep_fields: Vec::new(),
            clear_attendees: false,
            clear_recurrence: false,
            clear_zone: false,
            clear_end_zone: false,
            zone_changed: false,
            end_zone_changed: false,
            pending: None,
            was: None,
            zones_read_only: false,
            organized_elsewhere: false,
            id: "ev-1".into(),
            calendar_id: "cal-1".into(),
            title: "Meeting".into(),
            description: None,
            location: None,
            start: Utc.with_ymd_and_hms(2026, 5, 20, 8, 0, 0).unwrap(),
            end: Utc.with_ymd_and_hms(2026, 5, 20, 9, 0, 0).unwrap(),
            all_day: false,
            recurrence: None as Option<EventRecurrence>,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders,
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            truncate_tail_overrides: false,
            accepts_exception_loss: false,
            moved_occurrences: Vec::new(),
            deletions_not_restored: Vec::new(),
            deletions_left: Vec::new(),
            last_look_error: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            etag: None,
            organizer: None,
            attendee_responses: Vec::new(),
            cancelled: false,
            scheduling_silenced: false,
            invites_by_file: false,
            ical_uid: None,
        }
    }

    /// An all-day event on `day`, stored the way the app stores all-day events:
    /// LOCAL midnight → UTC. Keeps the day unambiguous regardless of the test
    /// machine's timezone.
    fn make_all_day_event(day: NaiveDate, reminders: Vec<Reminder>) -> Event {
        let start_local = chrono::Local
            .from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
            .single()
            .unwrap();
        let mut ev = make_event(reminders);
        ev.all_day = true;
        ev.start = start_local.with_timezone(&Utc);
        ev.end = ev.start + ChronoDuration::days(1);
        ev
    }

    #[test]
    fn a_reminder_says_the_name_its_event_had() {
        let mut ev = make_event(vec![rel(15)]);
        ev.was = Some("aperio-new-1".into());
        let (from, to) = (ev.start - ChronoDuration::days(1), ev.end);
        let rings = ev_triggers(std::slice::from_ref(&ev), &[], from, to);
        let named = |t: &Trigger| (t.item_id.clone(), t.was.clone());
        assert_eq!(
            rings.iter().map(named).collect::<Vec<_>>(),
            [(ev.id, ev.was)]
        );
    }

    #[test]
    fn cancelled_event_schedules_no_reminders() {
        // A cancelled meeting never nags — even with an explicit reminder, and
        // regardless of the visibility setting (which only governs rendering).
        let mut ev = make_event(vec![rel(30)]);
        ev.cancelled = true;
        let ws = Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let we = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        assert!(ev_triggers(&[ev], &[], ws, we).is_empty());
    }

    #[test]
    fn cancelled_event_ignores_calendar_default_reminders_too() {
        // The calendar-default fallback must not resurrect a cancelled event's
        // reminders either.
        let mut ev = make_event(vec![]);
        ev.cancelled = true;
        let ws = Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let we = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        assert!(ev_triggers(&[ev], &[local(rel(15))], ws, we).is_empty());
    }

    #[test]
    fn all_day_reminder_fires_at_day_start_not_the_night_before() {
        // "1 hour before" as a calendar DEFAULT (one list for timed and all-day
        // appointments): timed this would ring 23:00 the night before (the
        // July 2026 bug); all-day it rings at the day-carryover time (9:00
        // here, per ev_triggers) on the event's OWN day.
        let day = NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        let ws = Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let we = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let rung_at = |triggers: Vec<Trigger>| {
            assert_eq!(triggers.len(), 1);
            let local = chrono::Local.from_utc_datetime(&triggers[0].trigger_at.naive_utc());
            (local.date_naive(), local.time())
        };
        let nine = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        let default = ev_triggers(
            &[make_all_day_event(day, vec![])],
            &[local(rel(60))],
            ws,
            we,
        );
        assert_eq!(rung_at(default), (day, nine));

        // The same offset as the appointment's OWN reminder is what the
        // iPhone and every RFC 5545 client ring: 23:00 the evening before
        // (decided 2026-11-07, TODO B7 222).
        let own = ev_triggers(&[make_all_day_event(day, vec![rel(60)])], &[], ws, we);
        assert_eq!(
            rung_at(own),
            (
                day.pred_opt().unwrap(),
                NaiveTime::from_hms_opt(23, 0, 0).unwrap()
            )
        );
    }

    fn before_end(minutes_before: i64) -> Reminder {
        Reminder {
            kind: ReminderKind::RelativeToEnd { minutes_before },
            sound: None,
        }
    }

    /// "5 minutes before the end" (CalDAV `TRIGGER;RELATED=END`) rings five
    /// minutes before the END, on every occurrence of a series.
    #[test]
    fn a_reminder_before_the_end_rings_before_each_end() {
        let mut ev = make_event(vec![before_end(5)]); // 08:00 to 09:00
        let ws = Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let we = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let rung: Vec<_> = ev_triggers(std::slice::from_ref(&ev), &[], ws, we)
            .into_iter()
            .map(|t| t.trigger_at)
            .collect();
        assert_eq!(rung, [Utc.with_ymd_and_hms(2026, 5, 20, 8, 55, 0).unwrap()]);

        ev.recurrence = Some(EventRecurrence::new(
            "FREQ=DAILY;COUNT=3".into(),
            Vec::new(),
        ));
        let mut rung: Vec<_> = ev_triggers(&[ev], &[], ws, we)
            .into_iter()
            .map(|t| t.trigger_at)
            .collect();
        rung.sort();
        assert_eq!(
            rung,
            [
                Utc.with_ymd_and_hms(2026, 5, 20, 8, 55, 0).unwrap(),
                Utc.with_ymd_and_hms(2026, 5, 21, 8, 55, 0).unwrap(),
                Utc.with_ymd_and_hms(2026, 5, 22, 8, 55, 0).unwrap(),
            ]
        );
    }

    /// An occurrence that began long before the window still rings its
    /// reminder before the end inside it: the expansion reaches back by the
    /// occurrence's length.
    #[test]
    fn a_long_occurrence_rings_before_its_end_inside_a_later_window() {
        let mut ev = make_event(vec![before_end(5)]);
        // Three days, weekly.
        ev.end = ev.start + ChronoDuration::days(3);
        ev.recurrence = Some(EventRecurrence::new("FREQ=WEEKLY".into(), Vec::new()));
        let ws = Utc.with_ymd_and_hms(2026, 5, 22, 12, 0, 0).unwrap();
        let we = Utc.with_ymd_and_hms(2026, 5, 23, 12, 0, 0).unwrap();
        let rung: Vec<_> = ev_triggers(&[ev], &[], ws, we)
            .into_iter()
            .map(|t| t.trigger_at)
            .collect();
        assert_eq!(rung, [Utc.with_ymd_and_hms(2026, 5, 23, 7, 55, 0).unwrap()]);
    }

    /// An all-day appointment ends at the midnight after its day: "1 hour
    /// before the end" rings at 23:00 on the day, "1 day before the end" on
    /// the day itself at the day-start time.
    #[test]
    fn an_all_day_reminder_before_the_end_rings_on_its_last_day() {
        let day = NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        let ws = Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let we = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let rung_at = |reminder: Reminder| {
            let triggers = ev_triggers(&[make_all_day_event(day, vec![reminder])], &[], ws, we);
            assert_eq!(triggers.len(), 1);
            let local = chrono::Local.from_utc_datetime(&triggers[0].trigger_at.naive_utc());
            (local.date_naive(), local.time())
        };
        assert_eq!(
            rung_at(before_end(60)),
            (day, NaiveTime::from_hms_opt(23, 0, 0).unwrap())
        );
        assert_eq!(
            rung_at(before_end(24 * 60)),
            (day, NaiveTime::from_hms_opt(9, 0, 0).unwrap())
        );
    }

    /// A calendar default "before the end" (or "at the end") on an all-day
    /// appointment rings on its last day at the day-start time, not the
    /// morning after it is over; written into a new one, it is one day before
    /// the end. An appointment stored without length still covers its day.
    #[test]
    fn an_all_day_default_before_the_end_rings_on_the_last_day() {
        let day = NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        let ws = Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let we = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let nine = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        let rung_at = |ev: Event, defaults: &[PlacedReminder]| {
            let triggers = ev_triggers(&[ev], defaults, ws, we);
            assert_eq!(triggers.len(), 1);
            let local = chrono::Local.from_utc_datetime(&triggers[0].trigger_at.naive_utc());
            (local.date_naive(), local.time())
        };
        for minutes in [15, 0, 60 * 11] {
            assert_eq!(
                rung_at(
                    make_all_day_event(day, vec![]),
                    &[local(before_end(minutes))]
                ),
                (day, nine),
                "{minutes} minutes before the end"
            );
        }
        // A two-day appointment: its last day.
        let mut two = make_all_day_event(day, vec![]);
        two.end = two.start + ChronoDuration::days(2);
        assert_eq!(
            rung_at(two, &[local(before_end(15))]),
            (day.succ_opt().unwrap(), nine)
        );
        // Stored without length: its own reminder one hour before the end
        // rings at 23:00 on its day, not the evening before.
        let mut zero = make_all_day_event(day, vec![before_end(60)]);
        zero.end = zero.start;
        assert_eq!(
            rung_at(zero, &[]),
            (day, NaiveTime::from_hms_opt(23, 0, 0).unwrap())
        );

        // Attached to a new all-day appointment: one day before the end.
        let db = prefs_db();
        store_defaults(&db, "cal", &[attached(before_end(15))]);
        let mut event = new_event_without_reminders();
        event.all_day = true;
        assert!(apply_default_reminder_policy(&db, "cal", &mut event, true));
        assert_eq!(
            event.reminders[0].kind,
            ReminderKind::RelativeToEnd {
                minutes_before: MINUTES_PER_DAY
            }
        );
    }

    /// A task has no end: a reminder "before the end" does not ring on it.
    #[test]
    fn a_task_rings_no_reminder_before_the_end() {
        let due = NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        let task = make_task(
            None,
            None,
            Some(due),
            NaiveTime::from_hms_opt(12, 0, 0),
            vec![before_end(5)],
        );
        let ws = Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let we = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        assert!(tk_triggers(&[task], ws, we).is_empty());
    }

    /// The days are read on the device's clock, where local midnight lies on
    /// the UTC day before (Berlin) or on the same one (New York), and are
    /// counted as days, also across a clock change.
    #[test]
    fn an_all_day_span_names_the_days_of_the_device() {
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        for tz in [
            "Europe/Berlin",
            "America/New_York",
            "Pacific/Auckland",
            "UTC",
        ] {
            let tz = Zone::named(tz).expect("bundled");
            let midnight = |d: NaiveDate| {
                tz.from_local_datetime(&d.and_time(NaiveTime::MIN))
                    .earliest()
                    .unwrap()
                    .with_timezone(&Utc)
            };
            let span = |from, until| all_day_span(midnight(from), midnight(until), &tz);
            assert_eq!(span(day(6, 24), day(6, 27)), (day(6, 24), day(6, 26)));
            assert_eq!(span(day(6, 24), day(6, 25)), (day(6, 24), day(6, 24)));
            // Two days of 23 and 24 hours, and of 25 and 24, around the
            // changes in Europe, New York and Auckland.
            for (from, until, last) in [
                (day(3, 29), day(3, 31), day(3, 30)),
                (day(10, 25), day(10, 27), day(10, 26)),
                (day(3, 8), day(3, 10), day(3, 9)),
                (day(11, 1), day(11, 3), day(11, 2)),
                (day(9, 27), day(9, 29), day(9, 28)),
                (day(4, 5), day(4, 7), day(4, 6)),
            ] {
                assert_eq!(span(from, until), (from, last));
            }
            // No end after the start: the one day.
            assert_eq!(span(day(6, 24), day(6, 24)), (day(6, 24), day(6, 24)));
        }
    }

    #[test]
    fn a_reminder_says_the_time_or_the_days_of_the_device() {
        let berlin = Zone::named("Europe/Berlin").expect("bundled");
        let at = |instant: &str| instant.parse::<DateTime<Utc>>().unwrap();
        let said = |from, until, all_day| {
            let body = body_of(at(from), at(until), all_day, &berlin);
            cal_core::message::spoken::say("de", &body)
        };
        let (start, end) = ("2026-06-24T12:30:00Z", "2026-06-24T13:30:00Z");
        assert_eq!(said(start, end, false), "14:30");
        let (start, end) = ("2026-06-23T22:00:00Z", "2026-06-26T22:00:00Z");
        assert_eq!(said(start, end, true), "Ganztägig · 24. Juni bis 26. Juni");
    }

    /// The occurrences come from the bundled tzdata, the day is read on the
    /// operating system's clock. An hour between the two must not move the
    /// day either way: Vancouver from 2026-11-01 stays on -07:00 in tzdata
    /// 2026f, while a phone with older data still falls back to -08:00.
    #[test]
    fn an_hour_between_the_bundled_and_the_os_clock_keeps_the_day() {
        let monday = NaiveDate::from_ymd_opt(2026, 11, 2).unwrap();
        let nine = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
        let os_behind = chrono::FixedOffset::west_opt(8 * 3600).unwrap();
        let os_ahead = chrono::FixedOffset::west_opt(6 * 3600).unwrap();
        // Monday's midnight on the bundled -07:00 clock.
        let occ_start = Utc.with_ymd_and_hms(2026, 11, 2, 7, 0, 0).unwrap();
        for os in [os_behind, os_ahead] {
            let at = all_day_fire_instant(occ_start, 0, nine, AllDayReading::WholeDays, &os)
                .expect("09:00 exists");
            assert_eq!(at.with_timezone(&os).date_naive(), monday, "{os}");
            assert_eq!(at.with_timezone(&os).time(), nine, "{os}");
            assert_eq!(all_day_date(occ_start, &os), monday, "{os}");
            assert_eq!(
                app_start_key(ItemKind::Event, true, occ_start, &os),
                "2026-11-02",
                "{os}"
            );
            assert_eq!(
                all_day_midnight_on(occ_start, &os)
                    .with_timezone(&os)
                    .naive_local(),
                monday.and_time(NaiveTime::MIN),
                "{os}"
            );
        }
        // "1 day before the end" of a one-day appointment rings on its day.
        let end = occ_start + ChronoDuration::days(1);
        let at = all_day_trigger_time(
            occ_start,
            Some(end),
            &ReminderKind::RelativeToEnd {
                minutes_before: MINUTES_PER_DAY,
            },
            nine,
            AllDayReading::WholeDays,
        );
        assert!(at.is_some());
    }

    #[test]
    fn all_day_fire_instant_is_correct_west_of_utc() {
        // Deterministic west-of-UTC guard (independent of the test machine's
        // timezone; CI runs UTC, where the "one day early" bug is invisible). An
        // all-day start stored local-midnight-as-UTC in UTC−5 is 05:00Z.
        let west = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
        let occ_start = Utc.with_ymd_and_hms(2026, 5, 20, 5, 0, 0).unwrap();
        let day_start = NaiveTime::from_hms_opt(9, 0, 0).unwrap();

        // "1 week before" → 7 days earlier at day-start, in that same zone.
        let at = all_day_fire_instant(
            occ_start,
            7 * 24 * 60,
            day_start,
            AllDayReading::Exact,
            &west,
        )
        .unwrap();
        let local = at.with_timezone(&west);
        assert_eq!(
            local.date_naive(),
            NaiveDate::from_ymd_opt(2026, 5, 13).unwrap()
        );
        assert_eq!(local.time(), day_start);

        // A default's "1 h before" collapses to 0 days → the event's OWN day at
        // day-start, NOT the day before (the exact west-of-UTC failure mode).
        let same = all_day_fire_instant(occ_start, 60, day_start, AllDayReading::WholeDays, &west)
            .unwrap();
        assert_eq!(
            same.with_timezone(&west).date_naive(),
            NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()
        );
        // Read exactly, it is 23:00 the evening before in THAT zone, not in UTC.
        let exact = all_day_fire_instant(occ_start, 60, day_start, AllDayReading::Exact, &west)
            .unwrap()
            .with_timezone(&west);
        assert_eq!(
            exact.date_naive(),
            NaiveDate::from_ymd_opt(2026, 5, 19).unwrap()
        );
        assert_eq!(exact.time(), NaiveTime::from_hms_opt(23, 0, 0).unwrap());
    }

    /// One value, two moments: on an all-day appointment its own "15 minutes
    /// before" rings at 23:45 the evening before, the calendar's in-Aperio
    /// "15 minutes before" on the day itself. Both ring; a value they share is
    /// not one reminder. On a timed appointment the two are the same moment,
    /// and it rings once.
    #[test]
    fn a_default_rings_beside_an_own_reminder_of_the_same_value_at_its_own_moment() {
        let day = NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        let ws = Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let we = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let all_day = ev_triggers(
            &[make_all_day_event(day, vec![rel(15)])],
            &[local(rel(15))],
            ws,
            we,
        );
        let local_times: Vec<_> = all_day
            .iter()
            .map(|t| chrono::Local.from_utc_datetime(&t.trigger_at.naive_utc()))
            .map(|l| (l.date_naive(), l.time()))
            .collect();
        assert_eq!(
            local_times,
            vec![
                (
                    day.pred_opt().unwrap(),
                    NaiveTime::from_hms_opt(23, 45, 0).unwrap()
                ),
                (day, NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
            ]
        );
        let timed = ev_triggers(&[make_event(vec![rel(15)])], &[local(rel(15))], ws, we);
        assert_eq!(timed.len(), 1, "{timed:?}");
    }

    /// Decided 2026-11-07 (TODO B7 222): an all-day appointment's OWN reminder
    /// counts from local 00:00 of its day, as RFC 5545, the iPhone and Google
    /// read it; a calendar default is read as whole days at the day-start time.
    #[test]
    fn all_day_reminders_read_their_own_exactly_and_defaults_as_days() {
        // West of UTC, so a mix-up of the local and the UTC date shows; 08:00 as
        // the day-start time, so it cannot be taken for a named 00:00 or 09:00.
        let west = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
        let occ_start = Utc.with_ymd_and_hms(2026, 5, 20, 5, 0, 0).unwrap();
        let day_start = NaiveTime::from_hms_opt(8, 0, 0).unwrap();
        let fires = |minutes: i64, reading: AllDayReading| {
            let at = all_day_fire_instant(occ_start, minutes, day_start, reading, &west)
                .unwrap()
                .with_timezone(&west);
            (
                at.date_naive().format("%m-%d").to_string(),
                at.time().format("%H:%M").to_string(),
            )
        };
        let on = |md: &str, hm: &str| (md.to_string(), hm.to_string());
        let own = |minutes| fires(minutes, AllDayReading::Exact);
        let default = |minutes| fires(minutes, AllDayReading::WholeDays);

        // The iPhone's alerts, at 09:00 as on the iPhone.
        assert_eq!(
            own(-540),
            on("05-20", "09:00"),
            "On day of event (9 AM), PT9H"
        );
        assert_eq!(
            own(900),
            on("05-19", "09:00"),
            "1 day before (9 AM), -PT15H"
        );
        assert_eq!(
            own(2340),
            on("05-18", "09:00"),
            "2 days before (9 AM), -P1DT15H"
        );
        assert_eq!(own(9540), on("05-13", "09:00"), "1 week before, -P6DT15H");
        // Google's "day before at 17:00", and any time on the day itself.
        assert_eq!(own(420), on("05-19", "17:00"));
        assert_eq!(own(-1080), on("05-20", "18:00"));
        assert_eq!(own(-1980), on("05-21", "09:00"), "the day after at 09:00");
        assert_eq!(own(60), on("05-19", "23:00"));
        // Whole days, Aperio's own "N days before": the day-start time, read
        // either way.
        for minutes in [0, 1440, -1440] {
            assert_eq!(own(minutes), default(minutes), "{minutes}");
        }
        assert_eq!(own(0), on("05-20", "08:00"));
        assert_eq!(own(1440), on("05-19", "08:00"));
        assert_eq!(own(-1440), on("05-21", "08:00"));
        // A default rounds to whole days, always at the day-start time.
        assert_eq!(default(60), on("05-20", "08:00"), "1 hour before");
        assert_eq!(default(900), on("05-19", "08:00"));
        assert_eq!(default(-540), on("05-20", "08:00"));
    }

    /// Decision 214: a single change takes its slot out of its series, as the
    /// views drop it. A deleted occurrence (Google keeps every deletion as such
    /// a cancelled row) rang at its slot, and a moved one rang twice — at its
    /// slot through the series and at its new time through its own row.
    #[test]
    fn a_single_change_takes_its_slot_out_of_the_series() {
        let at = |d: u32, m: u32, h: u32| Utc.with_ymd_and_hms(2026, m, d, h, 0, 0).unwrap();
        let mut series = make_event(vec![rel(15)]);
        series.id = "cal|s".into();
        series.start = at(19, 5, 9);
        series.end = at(19, 5, 10);
        series.recurrence = Some(EventRecurrence::new(
            "FREQ=WEEKLY;BYDAY=TU".into(),
            Vec::new(),
        ));
        let mut deleted = make_event(vec![rel(15)]);
        deleted.id = "cal|s::rid::2026-05-26T09:00:00Z".into();
        deleted.start = at(26, 5, 9);
        deleted.end = at(26, 5, 10);
        deleted.cancelled = true;
        let mut moved = make_event(vec![rel(15)]);
        // The slot in another spelling names the same instant.
        moved.id = "cal|s::rid::2026-06-02T11:00:00+02:00".into();
        moved.start = at(2, 6, 14);
        moved.end = at(2, 6, 15);

        let triggers = ev_triggers(&[moved, series, deleted], &[], at(18, 5, 0), at(10, 6, 0));
        let mut rung: Vec<DateTime<Utc>> = triggers.iter().map(|t| t.start).collect();
        rung.sort();
        assert_eq!(rung, vec![at(19, 5, 9), at(2, 6, 14), at(9, 6, 9)]);
    }

    /// TODO B7 222: an occurrence is expanded wherever its reminder rings in
    /// the window, not only when it STARTS in it. The phone scans from `now`, so
    /// a meeting under way at a reschedule lost its reminder after the start.
    #[test]
    fn a_series_rings_in_the_window_whatever_its_occurrence_started() {
        let at = |d: u32, h: u32, m: u32| Utc.with_ymd_and_hms(2026, 5, d, h, m, 0).unwrap();
        let daily = |reminder: Reminder| {
            let mut ev = make_event(vec![reminder]);
            ev.start = at(18, 9, 0);
            ev.end = at(18, 10, 0);
            ev.recurrence = Some(EventRecurrence::new("FREQ=DAILY".into(), Vec::new()));
            ev
        };

        // 30 minutes after the start; the 09:00 meeting began before the window.
        let after = ev_triggers(&[daily(rel(-30))], &[], at(20, 9, 10), at(20, 12, 0));
        assert_eq!(
            after.iter().map(|t| t.trigger_at).collect::<Vec<_>>(),
            vec![at(20, 9, 30)]
        );
        assert_eq!(after[0].start, at(20, 9, 0));

        // One day before; tomorrow's meeting begins after the window ends.
        let before = ev_triggers(&[daily(rel(24 * 60))], &[], at(20, 8, 0), at(20, 10, 0));
        assert_eq!(
            before.iter().map(|t| t.trigger_at).collect::<Vec<_>>(),
            vec![at(20, 9, 0)]
        );
        assert_eq!(before[0].start, at(21, 9, 0));
    }

    #[test]
    fn all_day_reminder_reads_the_offset_as_whole_days() {
        // "1 week before" (10080 min) → 7 days before at the day-start time.
        let day = NaiveDate::from_ymd_opt(2026, 5, 20).unwrap();
        let ev = make_all_day_event(day, vec![rel(7 * 24 * 60)]);
        let ws = Utc.with_ymd_and_hms(2026, 5, 1, 0, 0, 0).unwrap();
        let we = Utc.with_ymd_and_hms(2026, 6, 1, 0, 0, 0).unwrap();
        let triggers = ev_triggers(&[ev], &[], ws, we);
        assert_eq!(triggers.len(), 1);
        let local = chrono::Local.from_utc_datetime(&triggers[0].trigger_at.naive_utc());
        assert_eq!(
            local.date_naive(),
            NaiveDate::from_ymd_opt(2026, 5, 13).unwrap()
        );
        assert_eq!(local.time(), NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    }

    #[tokio::test]
    async fn birthday_calendar_reminders_default_on_and_fire_at_day_start() {
        use crate::cache::CacheStore;
        use crate::db::DbHandle;
        use crate::user_prefs::UserPrefsRepo;
        use adapter_local::LocalAdapter;
        use cal_core::{ContactsFeature, NewContact};
        use chrono::Datelike;

        let db = DbHandle::open_in_memory().expect("in-memory db");
        let shared = db.shared();
        let adapter = LocalAdapter::new(db.shared());
        let cache = Arc::new(CacheStore::new(db.clone()));
        let registry = Arc::new(AdapterRegistry::new(
            Arc::new(plugin_core::PluginManager::new("0.1.0")),
            Arc::new(sync_engine::test_support::FakeSecrets::default()),
        ));

        // A contact whose birthday is ~30 days out, so a "1 week before" reminder
        // lands comfortably inside the 90-day scan horizon. Birth year 2000 (a
        // leap year) keeps `from_ymd_opt` panic-free even on a Feb-29 anniversary.
        let list = adapter
            .create_contact_list("Friends", None, None)
            .expect("create list");
        let target = (Utc::now() + ChronoDuration::days(30))
            .with_timezone(&chrono::Local)
            .date_naive();
        let bday = NaiveDate::from_ymd_opt(2000, target.month(), target.day()).unwrap();
        adapter
            .create_contact(
                &list.id,
                NewContact {
                    urls: Vec::new(),
                    anniversary: None,
                    job_title: None,
                    department: None,
                    name_prefix: None,
                    name_suffix: None,
                    display_name: "Alex".into(),
                    given_name: None,
                    family_name: None,
                    organization: None,
                    emails: vec![],
                    phone_numbers: vec![],
                    birthday: Some(bday),
                    notes: None,
                    addresses: vec![],
                    members: None,
                    photo: None,
                    key: None,
                },
            )
            .await
            .expect("create contact");

        let cal_id = crate::birthdays::birthday_calendar_id(&list.id);

        // Nothing configured → the BUILT-IN default fires, on the day itself
        // at the day-change time. This used to assert silence, and silence is
        // what made the feature look broken to the people who wanted it: a
        // birthday calendar exists because somebody wants to be told.
        let built_in = enumerate_birthday_triggers(&adapter, &registry, &cache, &shared).await;
        assert_eq!(
            built_in.len(),
            1,
            "an unconfigured birthday calendar reminds on the day itself"
        );
        assert_eq!(
            built_in[0]
                .trigger_at
                .with_timezone(&chrono::Local)
                .date_naive(),
            target,
            "the built-in default fires ON the birthday, not before it"
        );

        // Cleared ON PURPOSE stays silent — otherwise the built-in default
        // would be impossible to switch off, which is a worse bug than the
        // one it fixes.
        UserPrefsRepo::new(&shared)
            .set(&format!("calendar.{cal_id}.defaultReminders"), "[]")
            .expect("set pref");
        let silenced = enumerate_birthday_triggers(&adapter, &registry, &cache, &shared).await;
        assert!(
            silenced.is_empty(),
            "an emptied list must stay empty, not fall back to the built-in"
        );

        // Configure "one week before" (10080 min) for this birthday calendar.
        UserPrefsRepo::new(&shared)
            .set(
                &format!("calendar.{cal_id}.defaultReminders"),
                r#"[{"kind":{"type":"relative","minutes_before":10080}}]"#,
            )
            .expect("set pref");

        let triggers = enumerate_birthday_triggers(&adapter, &registry, &cache, &shared).await;
        assert!(
            !triggers.is_empty(),
            "a configured default reminder now fires"
        );
        for t in &triggers {
            let local = chrono::Local.from_utc_datetime(&t.trigger_at.naive_utc());
            // Fires AT the day-carryover time (default 00:00), not a clock offset.
            assert_eq!(local.time(), NaiveTime::from_hms_opt(0, 0, 0).unwrap());
            // …a whole 7 days before the birthday's month/day.
            let anniversary = local.date_naive() + ChronoDuration::days(7);
            assert_eq!(anniversary.month(), bday.month());
            assert_eq!(anniversary.day(), bday.day());
        }

        // A clock time: its editor sets all-day reminders, and its defaults
        // are the birthdays' own, so "the day before at 09:00" (900) rings at
        // 09:00, not rounded to the day-start time (TODO B7 222).
        UserPrefsRepo::new(&shared)
            .set(
                &format!("calendar.{cal_id}.defaultReminders"),
                r#"[{"kind":{"type":"relative","minutes_before":900}}]"#,
            )
            .expect("set pref");
        let timed = enumerate_birthday_triggers(&adapter, &registry, &cache, &shared).await;
        assert_eq!(timed.len(), 1);
        let local = chrono::Local.from_utc_datetime(&timed[0].trigger_at.naive_utc());
        assert_eq!(local.time(), NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        assert_eq!(local.date_naive() + ChronoDuration::days(1), target);
    }

    fn make_task(
        scheduled_date: Option<NaiveDate>,
        scheduled_time: Option<NaiveTime>,
        deadline_date: Option<NaiveDate>,
        deadline_time: Option<NaiveTime>,
        reminders: Vec<Reminder>,
    ) -> Task {
        Task {
            left_out: Vec::new(),
            pending: None,
            was: None,
            original_left_in: None,
            assignees: Vec::new(),
            id: "task-1".into(),
            list_id: "list-1".into(),
            title: "Write report".into(),
            description: None,
            status: TaskStatus::Open,
            priority: cal_core::TaskPriority::Medium,
            effort: cal_core::TaskEffort::Medium,
            deadline_reminder_days: None,
            scheduled_date,
            scheduled_time,
            scheduled_end_time: None,
            deadline_date,
            deadline_time,
            recurrence: None,
            unread_repeat: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders,
            sound: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            completed_at: None,
            etag: None,
        }
    }

    /// Generous test window that comfortably contains every
    /// fixture's start date — `event_triggers` filters to it, so
    /// tests that don't care about windowing use this as a no-op
    /// pair.
    fn wide_window() -> (DateTime<Utc>, DateTime<Utc>) {
        (
            Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap(),
        )
    }

    #[test]
    fn event_with_explicit_reminder_uses_it_and_ignores_an_attach_default() {
        // The event carries its own VALARM-equivalent. An attach entry would
        // have been written into the event had it been created here, so it
        // stands in only for events that have none of their own.
        let ev = make_event(vec![rel(15)]);
        let (ws, we) = wide_window();
        let triggers = ev_triggers(&[ev], &[attached(rel(60))], ws, we);
        assert_eq!(triggers.len(), 1);
        // 8:00 start − 15 min = 7:45.
        assert_eq!(
            triggers[0].trigger_at,
            Utc.with_ymd_and_hms(2026, 5, 20, 7, 45, 0).unwrap(),
        );
    }

    #[test]
    fn event_with_explicit_reminder_still_gets_an_in_aperio_default_on_top() {
        // An entry that stays in Aperio is the calendar's baseline: it fires
        // for every event, beside whatever the event brought itself.
        let ev = make_event(vec![rel(15)]);
        let (ws, we) = wide_window();
        let mut at: Vec<DateTime<Utc>> = ev_triggers(&[ev], &[local(rel(60))], ws, we)
            .into_iter()
            .map(|t| t.trigger_at)
            .collect();
        at.sort();
        assert_eq!(
            at,
            vec![
                Utc.with_ymd_and_hms(2026, 5, 20, 7, 0, 0).unwrap(),
                Utc.with_ymd_and_hms(2026, 5, 20, 7, 45, 0).unwrap(),
            ],
        );
    }

    #[test]
    fn event_with_empty_reminders_falls_back_to_calendar_default() {
        // The exact iCloud "Standard-Hinweis" case: the event came
        // back with no VALARM, the calendar has a default configured
        // in Settings → Kalender, the trigger fires from the
        // default.
        let ev = make_event(Vec::new());
        let (ws, we) = wide_window();
        let triggers = ev_triggers(&[ev], &[local(rel(15))], ws, we);
        assert_eq!(triggers.len(), 1);
        assert_eq!(
            triggers[0].trigger_at,
            Utc.with_ymd_and_hms(2026, 5, 20, 7, 45, 0).unwrap(),
        );
    }

    #[test]
    fn event_with_no_reminders_and_no_default_emits_nothing() {
        let ev = make_event(Vec::new());
        let (ws, we) = wide_window();
        let triggers = ev_triggers(&[ev], &[], ws, we);
        assert!(triggers.is_empty());
    }

    #[test]
    fn event_with_multiple_defaults_emits_one_trigger_each() {
        let ev = make_event(Vec::new());
        let (ws, we) = wide_window();
        let triggers = ev_triggers(&[ev], &[local(rel(60)), attached(rel(10))], ws, we);
        assert_eq!(triggers.len(), 2);
    }

    fn make_recurring_event(rrule: &str, exceptions: Vec<DateTime<Utc>>) -> Event {
        let mut ev = make_event(vec![rel(15)]);
        ev.recurrence = Some(EventRecurrence::new(rrule.to_string(), exceptions));
        ev
    }

    #[test]
    fn recurring_event_emits_a_trigger_per_occurrence_in_window() {
        // Weekly Wednesday meeting (DTSTART 2026-05-20 is also a
        // Wednesday). Within a four-week window we expect four
        // occurrences and therefore four triggers — one per week,
        // each firing 15 minutes before the 08:00 start.
        let ev = make_recurring_event("FREQ=WEEKLY;BYDAY=WE", Vec::new());
        let triggers = ev_triggers(
            &[ev],
            &[],
            Utc.with_ymd_and_hms(2026, 5, 19, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 6, 17, 0, 0, 0).unwrap(),
        );
        assert_eq!(triggers.len(), 4, "expected 4 weekly occurrences");
        // First occurrence's reminder: 2026-05-20 07:45.
        assert_eq!(
            triggers[0].trigger_at,
            Utc.with_ymd_and_hms(2026, 5, 20, 7, 45, 0).unwrap(),
        );
        // Last occurrence's reminder: 2026-06-10 07:45.
        assert_eq!(
            triggers[3].trigger_at,
            Utc.with_ymd_and_hms(2026, 6, 10, 7, 45, 0).unwrap(),
        );
    }

    #[test]
    fn recurring_event_honours_exdate_exceptions() {
        // Same weekly series, but the user excluded the 2026-05-27
        // occurrence (e.g. via the "delete only this occurrence"
        // flow). Triggers for that date must NOT appear.
        let ev = make_recurring_event(
            "FREQ=WEEKLY;BYDAY=WE",
            vec![Utc.with_ymd_and_hms(2026, 5, 27, 8, 0, 0).unwrap()],
        );
        let triggers = ev_triggers(
            &[ev],
            &[],
            Utc.with_ymd_and_hms(2026, 5, 19, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 6, 4, 0, 0, 0).unwrap(),
        );
        // Master + week 3 expected (week 2 skipped).
        let dates: Vec<_> = triggers.iter().map(|t| t.trigger_at.date_naive()).collect();
        assert!(dates.contains(&chrono::NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()));
        assert!(!dates.contains(&chrono::NaiveDate::from_ymd_opt(2026, 5, 27).unwrap()));
        assert!(dates.contains(&chrono::NaiveDate::from_ymd_opt(2026, 6, 3).unwrap()));
    }

    #[test]
    fn recurring_event_falls_back_to_master_on_bad_rrule() {
        // Garbage RRULE — the expansion helper warn-logs and
        // degrades to the master start. The first occurrence's
        // reminder still fires; subsequent ones simply don't. Better
        // than dropping the row entirely.
        let ev = make_recurring_event("BOGUS=NOPE", Vec::new());
        let triggers = ev_triggers(
            &[ev],
            &[],
            Utc.with_ymd_and_hms(2026, 5, 19, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 6, 4, 0, 0, 0).unwrap(),
        );
        assert_eq!(triggers.len(), 1);
        assert_eq!(
            triggers[0].trigger_at,
            Utc.with_ymd_and_hms(2026, 5, 20, 7, 45, 0).unwrap(),
        );
    }

    #[test]
    fn recurring_event_window_filter_excludes_out_of_range_occurrences() {
        // Weekly series, but the window is "next two weeks only".
        // Occurrences outside that window must NOT emit triggers
        // even if the RRULE rolls them out — keeps cache sizes
        // bounded for daily or hourly rules.
        let ev = make_recurring_event("FREQ=WEEKLY;BYDAY=WE", Vec::new());
        let triggers = ev_triggers(
            &[ev],
            &[],
            Utc.with_ymd_and_hms(2026, 5, 19, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 6, 3, 0, 0, 0).unwrap(),
        );
        assert_eq!(triggers.len(), 2, "only the first two weekly occurrences");
    }

    fn task_window() -> (DateTime<Utc>, DateTime<Utc>) {
        (
            Utc.with_ymd_and_hms(2026, 5, 19, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).unwrap(),
        )
    }

    /// Moved to a Monday, a task every other Friday reminds of that Monday and of its later
    /// Fridays, as the calendar shows them.
    #[test]
    fn a_task_that_was_moved_reminds_of_the_days_it_comes() {
        let on = |day| NaiveDate::from_ymd_opt(2026, 5, day);
        let mut task = make_task(on(25), None, None, None, vec![rel(0)]);
        task.recurrence = cal_core::rrule_to_task_recurrence("FREQ=WEEKLY;INTERVAL=2;BYDAY=FR");
        let rings = |task: &Task| {
            let (from, to) = task_window();
            let triggers = tk_triggers(std::slice::from_ref(task), from, to);
            let day = |it: &Trigger| it.trigger_at.with_timezone(&Local).date_naive();
            triggers.iter().map(day).collect::<Vec<_>>()
        };
        let june = |day| NaiveDate::from_ymd_opt(2026, 6, day).unwrap();
        let moved = |from| cal_core::MovedDay {
            from,
            to: on(25),
            due: None,
        };
        task.moved_from.scheduled = Some(moved(on(22)));
        assert_eq!(rings(&task), [on(25).unwrap(), june(5), june(19)]);
        // Planned for once, a task with a deadline comes again on that.
        task.deadline_date = on(29);
        task.moved_from.scheduled = Some(moved(None));
        assert_eq!(rings(&task), [on(25).unwrap(), june(12), june(26)]);
    }

    #[test]
    fn a_finished_external_task_reminds_of_nothing() {
        // A task ticked off before its reminder rang anyway: no scan asked
        // for its state.
        let open = make_task(
            None,
            None,
            Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()),
            Some(NaiveTime::from_hms_opt(18, 0, 0).unwrap()),
            vec![rel(30)],
        );
        let (ws, we) = task_window();
        assert_eq!(tk_triggers(std::slice::from_ref(&open), ws, we).len(), 1);
        for status in [TaskStatus::Completed, TaskStatus::Cancelled] {
            let finished = Task {
                status,
                ..open.clone()
            };
            assert!(tk_triggers(&[finished], ws, we).is_empty(), "{status:?}");
        }
        let started = Task {
            status: TaskStatus::InProgress,
            ..open.clone()
        };
        assert_eq!(tk_triggers(&[started], ws, we).len(), 1);
    }

    #[test]
    fn task_triggers_prefer_scheduled_over_deadline_date() {
        // Both scheduled and deadline are set; the reference time
        // comes from scheduled.
        let task = make_task(
            Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()),
            Some(NaiveTime::from_hms_opt(10, 0, 0).unwrap()),
            Some(NaiveDate::from_ymd_opt(2026, 5, 25).unwrap()),
            Some(NaiveTime::from_hms_opt(18, 0, 0).unwrap()),
            vec![rel(0)], // fire at the reference time itself
        );
        let (ws, we) = task_window();
        let triggers = tk_triggers(&[task], ws, we);
        assert_eq!(triggers.len(), 1);
        // 10:00 local = depends on zone; assert just the date so the
        // test is portable. The original date wins (scheduled), not
        // 2026-05-25 (deadline).
        let dt_local = chrono::Local.from_utc_datetime(&triggers[0].trigger_at.naive_utc());
        assert_eq!(
            dt_local.date_naive(),
            NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()
        );
    }

    #[test]
    fn task_triggers_default_to_nine_am_when_time_missing() {
        // No time-of-day → 09:00 local, same convention as the local
        // SQLite path.
        let task = make_task(
            Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()),
            None,
            None,
            None,
            vec![rel(0)],
        );
        let (ws, we) = task_window();
        let triggers = tk_triggers(&[task], ws, we);
        assert_eq!(triggers.len(), 1);
        let dt_local = chrono::Local.from_utc_datetime(&triggers[0].trigger_at.naive_utc());
        assert_eq!(dt_local.time(), NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    }

    #[test]
    fn task_without_any_date_emits_nothing() {
        let task = make_task(None, None, None, None, vec![rel(15)]);
        let (ws, we) = task_window();
        assert!(tk_triggers(&[task], ws, we).is_empty());
    }

    #[test]
    fn task_with_no_reminders_emits_nothing() {
        let task = make_task(
            Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()),
            None,
            None,
            None,
            Vec::new(),
        );
        let (ws, we) = task_window();
        assert!(tk_triggers(&[task], ws, we).is_empty());
    }

    // ── TaskRecurrence → RRULE conversion ────────────────────────

    fn weekday(d: cal_core::Weekday) -> Vec<cal_core::Weekday> {
        vec![d]
    }

    #[test]
    fn task_recurrence_weekly_with_interval_and_byday_serialises() {
        // Every two weeks on Wed & Fri, ends after 4 occurrences.
        let rec = TaskRecurrence {
            frequency: RecurrenceFrequency::Weekly,
            interval: 2,
            day_of_week: Some(vec![
                cal_core::Weekday::Wednesday,
                cal_core::Weekday::Friday,
            ]),
            day_of_month: None,
            end: Some(RecurrenceEnd::After { occurrences: 4 }),
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        };
        let body = task_recurrence_to_rrule_body(&rec).expect("valid rrule");
        // The exact ordering of parts is deterministic in the
        // helper; assert each fragment is present to keep the test
        // tolerant if we later reorder for readability.
        assert!(body.contains("FREQ=WEEKLY"), "got: {body}");
        assert!(body.contains("INTERVAL=2"), "got: {body}");
        assert!(body.contains("BYDAY=WE,FR"), "got: {body}");
        assert!(body.contains("COUNT=4"), "got: {body}");
    }

    #[test]
    fn task_recurrence_monthly_on_day_of_month_until_date() {
        let rec = TaskRecurrence {
            frequency: RecurrenceFrequency::Monthly,
            interval: 1,
            day_of_week: None,
            day_of_month: Some(15),
            end: Some(RecurrenceEnd::OnDate {
                date: NaiveDate::from_ymd_opt(2026, 12, 31).unwrap(),
            }),
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        };
        let body = task_recurrence_to_rrule_body(&rec).expect("valid rrule");
        assert!(body.contains("FREQ=MONTHLY"), "got: {body}");
        // Interval omitted when 1 — keeps the rule compact.
        assert!(!body.contains("INTERVAL"), "got: {body}");
        assert!(body.contains("BYMONTHDAY=15"), "got: {body}");
        assert!(body.contains("UNTIL=20261231T235959Z"), "got: {body}");
    }

    #[test]
    fn task_recurrence_with_zero_interval_rejects() {
        // Defensive: a corrupt persisted value with interval=0 would
        // produce an infinite loop in some RRULE implementations.
        // We reject it before handing to the expansion helper.
        let rec = TaskRecurrence {
            frequency: RecurrenceFrequency::Daily,
            interval: 0,
            day_of_week: None,
            day_of_month: None,
            end: None,
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        };
        assert!(task_recurrence_to_rrule_body(&rec).is_none());
    }

    #[test]
    fn task_recurrence_count_zero_rejects() {
        // After-zero-occurrences is a degenerate rule (no triggers
        // would ever fire). Bail rather than emit `COUNT=0` which
        // the rrule crate would reject in validation anyway.
        let rec = TaskRecurrence {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            day_of_week: None,
            day_of_month: None,
            end: Some(RecurrenceEnd::After { occurrences: 0 }),
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        };
        assert!(task_recurrence_to_rrule_body(&rec).is_none());
    }

    // ── End-to-end recurring task triggers ──────────────────────

    fn make_recurring_task(rec: TaskRecurrence) -> Task {
        let mut t = make_task(
            Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()),
            Some(NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
            None,
            None,
            vec![rel(0)],
        );
        t.recurrence = Some(rec);
        t
    }

    #[test]
    fn recurring_task_emits_a_trigger_per_occurrence_in_window() {
        // Weekly on Wednesdays (2026-05-20 IS a Wednesday).
        // 4-week window → 4 triggers.
        let task = make_recurring_task(TaskRecurrence {
            frequency: RecurrenceFrequency::Weekly,
            interval: 1,
            day_of_week: Some(weekday(cal_core::Weekday::Wednesday)),
            day_of_month: None,
            end: None,
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        });
        let triggers = tk_triggers(
            &[task],
            Utc.with_ymd_and_hms(2026, 5, 19, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 6, 17, 0, 0, 0).unwrap(),
        );
        assert_eq!(
            triggers.len(),
            4,
            "expected four weekly Wednesday occurrences"
        );
    }

    #[test]
    fn recurring_task_after_n_occurrences_stops_at_n() {
        // After 2 occurrences: master + 1 more.
        let task = make_recurring_task(TaskRecurrence {
            frequency: RecurrenceFrequency::Weekly,
            interval: 1,
            day_of_week: Some(weekday(cal_core::Weekday::Wednesday)),
            day_of_month: None,
            end: Some(RecurrenceEnd::After { occurrences: 2 }),
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        });
        let triggers = tk_triggers(
            &[task],
            Utc.with_ymd_and_hms(2026, 5, 19, 0, 0, 0).unwrap(),
            // Window wide enough to see four if the rule allowed.
            Utc.with_ymd_and_hms(2026, 6, 20, 0, 0, 0).unwrap(),
        );
        assert_eq!(triggers.len(), 2, "COUNT=2 should cap at two triggers");
    }

    // ── Catch-up filter ─────────────────────────────────────────

    fn future_trigger(at_offset_min: i64, relevant_offset_min: i64) -> Trigger {
        let now = Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap();
        Trigger {
            item_id: "t".into(),
            item_kind: ItemKind::Event,
            container_id: "cal".into(),
            title: "T".into(),
            body: Message::default(),
            trigger_at: now + ChronoDuration::minutes(at_offset_min),
            relevant_until: now + ChronoDuration::minutes(relevant_offset_min),
            start: now + ChronoDuration::minutes(at_offset_min),
            all_day: false,
            sound: SoundConfig::default(),
            absolute: false,
            was: None,
        }
    }

    #[test]
    fn catchup_keeps_future_triggers_unconditionally() {
        // The worker sleeps until future triggers fire; the filter
        // must not preemptively drop them.
        let t = future_trigger(30, 60);
        let now = Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap();
        assert!(catchup_eligible(&t, now, CATCH_UP_GRACE));
    }

    #[test]
    fn catchup_fires_recently_missed_when_event_not_started() {
        // The exact scenario the user reported: trigger 22 min ago,
        // event still 38 min in the future. The reminder must fire
        // immediately on the next scan.
        let t = future_trigger(-22, 38);
        let now = Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap();
        assert!(
            catchup_eligible(&t, now, CATCH_UP_GRACE),
            "missed reminder for an event 38 min away should still fire",
        );
    }

    #[test]
    fn catchup_drops_reminders_for_events_already_over() {
        // Trigger 90 min ago, event ended 30 min ago. No useful
        // notification any more — drop.
        let t = future_trigger(-90, -30);
        let now = Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap();
        assert!(
            !catchup_eligible(&t, now, CATCH_UP_GRACE),
            "reminder for a finished event should NOT fire",
        );
    }

    #[test]
    fn catchup_fires_during_grace_after_event_start() {
        // Event started 3 min ago (timed events have
        // relevant_until == start, so this is the
        // "walked-into-the-meeting" case). With CATCH_UP_GRACE=5
        // min, the reminder still fires.
        let t = future_trigger(-15, -3);
        let now = Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap();
        assert!(catchup_eligible(&t, now, CATCH_UP_GRACE));
    }

    #[test]
    fn catchup_keeps_a_reminder_after_the_end_for_its_own_grace() {
        // "30 minutes after the start" on a 15-minute meeting: it rang 2 min
        // ago, the meeting ended 17 min ago. Measured from the end it would be
        // gone; measured from its own moment it is as fresh as any reminder.
        let t = future_trigger(-2, -17);
        let now = Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap();
        assert!(catchup_eligible(&t, now, CATCH_UP_GRACE));
        // And it, too, is gone once its own grace has passed.
        let late = future_trigger(-6, -21);
        assert!(!catchup_eligible(&late, now, CATCH_UP_GRACE));
    }

    #[test]
    fn catchup_drops_after_grace_window_passes() {
        // Same as above but the event started 10 min ago — past
        // the CATCH_UP_GRACE window. Drop.
        let t = future_trigger(-25, -10);
        let now = Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap();
        assert!(!catchup_eligible(&t, now, CATCH_UP_GRACE));
    }

    #[test]
    fn event_trigger_uses_event_end_as_relevance() {
        // A 1-hour timed event: master_start=08:00, end=09:00.
        // The emitted trigger should carry relevant_until=09:00,
        // not 08:00 — gives the catch-up logic a full hour of
        // grace during which a missed reminder still rings.
        let ev = make_event(vec![rel(15)]);
        let (ws, we) = wide_window();
        let triggers = ev_triggers(&[ev], &[], ws, we);
        assert_eq!(triggers.len(), 1);
        assert_eq!(
            triggers[0].relevant_until,
            Utc.with_ymd_and_hms(2026, 5, 20, 9, 0, 0).unwrap(),
        );
    }

    #[test]
    fn task_trigger_uses_due_time_as_relevance() {
        // A task with reminder 15 min before 09:00 (the default-
        // when-no-time case): triggers at 08:45, relevant_until at
        // 09:00. After 09:00 the task is overdue and the catch-up
        // filter drops it.
        let task = make_task(
            Some(NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()),
            None,
            None,
            None,
            vec![rel(15)],
        );
        let (ws, we) = task_window();
        let triggers = tk_triggers(&[task], ws, we);
        assert_eq!(triggers.len(), 1);
        // relevant_until == due time. Local-time 09:00 round-trips
        // through chrono::Local to UTC; assert the date-level fact.
        let due_local = chrono::Local.from_utc_datetime(&triggers[0].relevant_until.naive_utc());
        assert_eq!(due_local.time(), NaiveTime::from_hms_opt(9, 0, 0).unwrap(),);
    }

    #[test]
    fn recurring_task_until_date_excludes_later_occurrences() {
        // UNTIL bounds the rule — occurrences strictly after the
        // until date must not appear, even if the window extends
        // beyond it.
        let task = make_recurring_task(TaskRecurrence {
            frequency: RecurrenceFrequency::Weekly,
            interval: 1,
            day_of_week: Some(weekday(cal_core::Weekday::Wednesday)),
            day_of_month: None,
            end: Some(RecurrenceEnd::OnDate {
                date: NaiveDate::from_ymd_opt(2026, 6, 3).unwrap(),
            }),
            anchor: Default::default(),
            placement: Default::default(),
            fixed_dates: None,
        });
        let triggers = tk_triggers(
            &[task],
            Utc.with_ymd_and_hms(2026, 5, 19, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).unwrap(),
        );
        // 2026-05-20, 05-27, 06-03 — 3 occurrences, 06-10 excluded.
        assert_eq!(triggers.len(), 3, "UNTIL=06-03 should leave three triggers");
    }

    // ── Occurrences for the Live Activity plan ────────────────────────────

    fn berlin_sink(from: DateTime<Utc>, to: DateTime<Utc>) -> OccurrenceSink {
        OccurrenceSink::on_clock(from, to, Zone::named("Europe/Berlin").expect("bundled"))
    }

    #[test]
    fn the_local_scan_collects_every_occurrence_reminders_or_not() {
        let db = prefs_db();
        let start = Utc.with_ymd_and_hms(2026, 11, 9, 9, 0, 0).unwrap();
        let reminders = serde_json::to_string(&one_hour_before()).unwrap();
        insert_local_event(&db, "with", "cal", &reminders, start);
        insert_local_event(
            &db,
            "without",
            "cal",
            "[]",
            start + ChronoDuration::hours(2),
        );
        // Late on the 9th in UTC, already the 10th in Berlin.
        insert_local_event(&db, "late", "cal", "[]", start + ChronoDuration::hours(14));
        db.lock()
            .unwrap()
            .execute(
                "UPDATE events SET location = 'Raum 2.14', description = 'Agenda' WHERE id = 'with'",
                params![],
            )
            .unwrap();
        let (from, to) = (
            start - ChronoDuration::days(1),
            start + ChronoDuration::days(1),
        );
        let mut sink = berlin_sink(from, to);
        let triggers = enumerate_local_scan(&db, from, to, Some(&mut sink));
        // The reminders are what they were without a sink.
        let fired: Vec<&str> = triggers.iter().map(|t| t.item_id.as_str()).collect();
        assert_eq!(fired, vec!["with"]);
        let mut occurrences = sink.into_occurrences();
        occurrences.sort_by_key(|o| o.start);
        let ids: Vec<&str> = occurrences.iter().map(|o| o.item_id.as_str()).collect();
        assert_eq!(ids, vec!["with", "without", "late"]);
        let with = &occurrences[0];
        assert_eq!(with.location.as_deref(), Some("Raum 2.14"));
        assert_eq!(with.description.as_deref(), Some("Agenda"));
        assert_eq!(with.end, start + ChronoDuration::hours(1));
        assert_eq!(with.original_start, None);
        assert_eq!(with.series_id, "with");
        assert_eq!(
            with.local_day,
            NaiveDate::from_ymd_opt(2026, 11, 9).unwrap()
        );
        assert_eq!(
            occurrences[2].local_day,
            NaiveDate::from_ymd_opt(2026, 11, 10).unwrap()
        );
    }

    #[test]
    fn a_local_series_gives_each_occurrence_its_own_slot() {
        let db = prefs_db();
        let start = Utc.with_ymd_and_hms(2026, 11, 9, 9, 0, 0).unwrap();
        insert_local_event(&db, "daily", "cal", "[]", start);
        db.lock()
            .unwrap()
            .execute(
                "UPDATE events SET rrule = 'FREQ=DAILY;COUNT=3' WHERE id = 'daily'",
                params![],
            )
            .unwrap();
        let mut sink = berlin_sink(
            start - ChronoDuration::hours(1),
            start + ChronoDuration::days(5),
        );
        enumerate_local_scan(&db, start, start + ChronoDuration::days(5), Some(&mut sink));
        let slots: Vec<Option<DateTime<Utc>>> = sink
            .into_occurrences()
            .into_iter()
            .map(|o| o.original_start)
            .collect();
        assert_eq!(
            slots,
            (0..3)
                .map(|day| Some(start + ChronoDuration::days(day)))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_moved_single_change_keeps_its_slot_and_takes_it_out_of_the_series() {
        let master = make_recurring_event("FREQ=DAILY;COUNT=3", Vec::new());
        let slot = master.start + ChronoDuration::days(1);
        let mut moved = make_event(Vec::new());
        moved.id = format!("{}::rid::{}", master.id, slot.to_rfc3339());
        moved.start = slot + ChronoDuration::hours(2);
        moved.end = moved.start + ChronoDuration::hours(1);
        let mut sink = berlin_sink(
            master.start - ChronoDuration::hours(1),
            master.start + ChronoDuration::days(4),
        );
        sink.push_events(&[master.clone(), moved.clone()]);
        let mut occurrences = sink.into_occurrences();
        occurrences.sort_by_key(|o| o.start);
        let seen: Vec<(String, DateTime<Utc>, Option<DateTime<Utc>>)> = occurrences
            .iter()
            .map(|o| (o.item_id.clone(), o.start, o.original_start))
            .collect();
        assert_eq!(
            seen,
            vec![
                (master.id.clone(), master.start, Some(master.start)),
                (moved.id.clone(), moved.start, Some(slot)),
                (
                    master.id.clone(),
                    master.start + ChronoDuration::days(2),
                    Some(master.start + ChronoDuration::days(2))
                ),
            ]
        );
        assert!(occurrences.iter().all(|o| o.series_id == master.id));
        assert!(occurrences.iter().all(|o| o.lasting_id == o.item_id));
    }

    #[test]
    fn an_event_keeps_its_lasting_id_once_its_provider_named_it() {
        let started = make_event(Vec::new());
        let named = |id: &str| Event {
            id: id.into(),
            was: Some("aperio-new-1".into()),
            ..started.clone()
        };
        let mut sink = berlin_sink(started.start, started.end);
        sink.push_events(&[named("aperio-new-1")]);
        sink.push_events(&[named("there")]);
        let occurrences = sink.into_occurrences();
        assert_eq!(occurrences.len(), 2);
        assert!(occurrences.iter().all(|o| o.lasting_id == "aperio-new-1"));
    }

    #[test]
    fn a_trigger_says_whether_its_reminder_is_at_a_fixed_time() {
        let at = Utc.with_ymd_and_hms(2026, 5, 20, 7, 0, 0).unwrap();
        let ev = make_event(vec![
            Reminder {
                kind: ReminderKind::Absolute { at },
                sound: None,
            },
            rel(15),
        ]);
        let triggers = ev_triggers(
            &[ev],
            &[],
            Utc.with_ymd_and_hms(2026, 5, 19, 0, 0, 0).unwrap(),
            Utc.with_ymd_and_hms(2026, 5, 21, 0, 0, 0).unwrap(),
        );
        let mut flags: Vec<(DateTime<Utc>, bool)> = triggers
            .iter()
            .map(|t| (t.trigger_at, t.absolute))
            .collect();
        flags.sort();
        assert_eq!(
            flags,
            vec![
                (at, true),
                (Utc.with_ymd_and_hms(2026, 5, 20, 7, 45, 0).unwrap(), false)
            ]
        );
    }

    /// After a write to one external calendar or list, the desktop reads that
    /// one again rather than every account (`external_calendar_triggers`,
    /// `external_task_list_triggers`). These pin that the refresh reads only
    /// it, and computes what the full scan computes for it.
    mod external_refresh {
        use super::*;
        use crate::db::DbHandle;
        use async_trait::async_trait;
        use cal_core::{
            Calendar, CalendarFeature, FreeBusy, NewEvent, NewTask, TaskList, TasksFeature,
        };
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Mutex as StdMutex;

        /// One account with calendar `cal-1` holding `events`, and list
        /// `list-1` holding `tasks`; counts what it is asked.
        struct Account {
            /// The calendars it lists; `cal-1` unless a test names more.
            calendars: Vec<&'static str>,
            events: Vec<Event>,
            tasks: Vec<Task>,
            me: Option<TaskUser>,
            /// Reading events and tasks fails, offline.
            fail: bool,
            /// Listing calendars and task lists fails, offline.
            fail_listings: bool,
            /// Asking who you are fails, offline.
            fail_me: bool,
            calendar_listings: AtomicU32,
            list_listings: AtomicU32,
            /// Every read of events, tasks or the own person, in order.
            reads: StdMutex<Vec<String>>,
        }

        impl Account {
            fn new(events: Vec<Event>, tasks: Vec<Task>, me: Option<TaskUser>) -> Self {
                Self {
                    calendars: vec!["cal-1"],
                    events,
                    tasks,
                    me,
                    fail: false,
                    fail_listings: false,
                    fail_me: false,
                    calendar_listings: AtomicU32::new(0),
                    list_listings: AtomicU32::new(0),
                    reads: StdMutex::new(Vec::new()),
                }
            }
        }

        #[async_trait]
        impl CalendarFeature for Account {
            async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
                assert!(crate::account_traffic::heeds_a_wait(), "nobody asked");
                self.calendar_listings.fetch_add(1, Ordering::SeqCst);
                if self.fail_listings {
                    return Err(cal_core::Error::Network("offline".into()));
                }
                Ok(self.calendars.iter().map(|id| calendar(id)).collect())
            }
            async fn get_events(
                &self,
                calendar_id: &str,
                _: DateRange,
            ) -> cal_core::Result<Vec<Event>> {
                assert!(crate::account_traffic::heeds_a_wait(), "nobody asked");
                self.reads
                    .lock()
                    .unwrap()
                    .push(format!("events {calendar_id}"));
                if self.fail {
                    return Err(cal_core::Error::Network("offline".into()));
                }
                Ok(self.events.clone())
            }
            async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
                unreachable!()
            }
            async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
                unreachable!()
            }
            async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
                unreachable!()
            }
            async fn get_free_busy(
                &self,
                _: &[&str],
                _: DateRange,
            ) -> cal_core::Result<Vec<FreeBusy>> {
                unreachable!()
            }
        }

        #[async_trait]
        impl TasksFeature for Account {
            async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
                assert!(crate::account_traffic::heeds_a_wait(), "nobody asked");
                self.list_listings.fetch_add(1, Ordering::SeqCst);
                if self.fail_listings {
                    return Err(cal_core::Error::Network("offline".into()));
                }
                Ok(vec![inbox()])
            }
            async fn get_tasks(&self, list_id: &str) -> cal_core::Result<Vec<Task>> {
                assert!(crate::account_traffic::heeds_a_wait(), "nobody asked");
                self.reads.lock().unwrap().push(format!("tasks {list_id}"));
                if self.fail {
                    return Err(cal_core::Error::Network("offline".into()));
                }
                Ok(self.tasks.clone())
            }
            async fn create_task(&self, _: &str, _: NewTask) -> cal_core::Result<Task> {
                unreachable!()
            }
            async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
                unreachable!()
            }
            async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
                unreachable!()
            }
            async fn current_user(&self) -> cal_core::Result<Option<TaskUser>> {
                assert!(crate::account_traffic::heeds_a_wait(), "nobody asked");
                self.reads.lock().unwrap().push("me".to_string());
                if self.fail_me {
                    return Err(cal_core::Error::Network("offline".into()));
                }
                Ok(self.me.clone())
            }
        }

        fn calendar(id: &str) -> Calendar {
            Calendar {
                color_label: None,
                supports_scheduling: false,
                supports_event_color: false,
                always_notifies_attendees: false,
                invitations_reply_only: false,
                stores_occurrence_exceptions: false,
                notifier_name: None,
                invites_by_file: false,
                id: id.into(),
                name: "Work".into(),
                color: None,
                read_only: false,
                default_sound: None,
                invitation_import: Default::default(),
                keeps_uid: false,
                time_zones: cal_core::CalendarZones::Every,
                end_zone: true,
                occurrence_zone: false,
                clears_zone: true,
                organized_by_account: false,
            }
        }

        fn inbox() -> TaskList {
            TaskList {
                id: "list-1".into(),
                name: "Inbox".into(),
                color: None,
                read_only: false,
                parent_id: None,
                color_label: None,
                default_sound: None,
                embedded_in_calendar: None,
            }
        }

        /// The account row the cache and the gate hang off.
        fn add_account(shared: &SharedConn) {
            shared
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO accounts (id, display_name, adapter_kind, config_json, created_at, updated_at) \
                     VALUES ('acc-1', 'acc-1', 'board', '{}', '2026-12-21T00:00:00Z', '2026-12-21T00:00:00Z')",
                    [],
                )
                .unwrap();
        }

        /// What the cache keeps of `acc-1`: `calendars` with `events` each,
        /// and `list-1` with `tasks`.
        fn keep(
            cache: &CacheStore,
            shared: &SharedConn,
            calendars: &[&str],
            events: &[Event],
            tasks: &[Task],
        ) {
            let range = ExternalPass::load(shared).range;
            let listed: Vec<_> = calendars.iter().map(|id| calendar(id)).collect();
            cache.replace_calendars("acc-1", &listed).unwrap();
            for id in calendars {
                let events: Vec<_> = events
                    .iter()
                    .map(|e| Event {
                        calendar_id: (*id).into(),
                        id: format!("{}@{id}", e.id),
                        ..e.clone()
                    })
                    .collect();
                cache
                    .replace_calendar_events("acc-1", id, range, &events)
                    .unwrap();
            }
            cache.replace_task_lists("acc-1", &[inbox()]).unwrap();
            cache.replace_list_tasks("acc-1", "list-1", tasks).unwrap();
        }

        /// A wait the provider named, holding `family` of `acc-1`.
        fn hold(db: &DbHandle, family: cal_core::account_gate::Family) {
            crate::account_gate::AccountGates::new(db.clone())
                .note(
                    "acc-1",
                    Some(family),
                    &cal_core::Error::provider_busy_waiting(
                        cal_core::BusyDetail::TooManyRequests,
                        cal_core::BusyReach::Family,
                        Some(std::time::Duration::from_secs(600)),
                    ),
                )
                .unwrap();
        }

        fn registry_with(account: Arc<Account>) -> Arc<AdapterRegistry> {
            let registry = Arc::new(AdapterRegistry::new(
                Arc::new(plugin_core::PluginManager::new("0.1.0")),
                Arc::new(sync_engine::test_support::FakeSecrets::default()),
            ));
            registry.register_host_adapter(
                "acc-1",
                Some(account.clone() as Arc<dyn CalendarFeature>),
                Some(account as Arc<dyn TasksFeature>),
            );
            // A write routed to the container, so its route is known.
            registry.note_calendar_route("cal-1", "acc-1");
            registry.note_task_list_route("list-1", "acc-1");
            registry
        }

        /// A meeting two hours from now with a reminder 15 minutes before.
        fn soon() -> Event {
            let start = Utc::now().with_nanosecond(0).unwrap() + ChronoDuration::hours(2);
            Event {
                start,
                end: start + ChronoDuration::hours(1),
                ..make_event(vec![rel(15)])
            }
        }

        fn user(id: &str) -> TaskUser {
            TaskUser {
                id: id.into(),
                name: id.into(),
                email: None,
            }
        }

        /// A task due tomorrow at 10:00 with a reminder 15 minutes before,
        /// assigned to `assignees`.
        fn due_tomorrow(id: &str, assignees: Vec<TaskUser>) -> Task {
            let tomorrow = Local::now().date_naive() + ChronoDuration::days(1);
            Task {
                id: id.into(),
                assignees,
                ..make_task(
                    None,
                    None,
                    Some(tomorrow),
                    Some(NaiveTime::from_hms_opt(10, 0, 0).unwrap()),
                    vec![rel(15)],
                )
            }
        }

        fn moments(triggers: &[Trigger]) -> Vec<(String, DateTime<Utc>)> {
            let mut out: Vec<_> = triggers
                .iter()
                .map(|t| (t.item_id.clone(), t.trigger_at))
                .collect();
            out.sort();
            out
        }

        #[tokio::test]
        async fn one_calendar_is_read_again_alone_and_rings_as_the_full_scan_has_it() {
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            let event = soon();
            let account = Arc::new(Account::new(vec![event.clone()], Vec::new(), None));
            let registry = registry_with(account.clone());

            let ContainerTriggers::Read(refreshed) =
                external_calendar_triggers(&registry, &cache, &shared, "cal-1").await
            else {
                panic!("a routed calendar is read");
            };
            assert_eq!(
                moments(&refreshed),
                vec![(
                    "ev-1".to_string(),
                    event.start - ChronoDuration::minutes(15)
                )]
            );
            assert_eq!(refreshed[0].container_id, "cal-1");
            // That calendar alone: no listing of the account, one read of it.
            assert_eq!(account.calendar_listings.load(Ordering::SeqCst), 0);
            assert_eq!(
                *account.reads.lock().unwrap(),
                vec!["events cal-1".to_string()]
            );

            // The same as the full scan has for it.
            let full = enumerate_external_triggers(&registry, &cache, &shared).await;
            let of_calendar: Vec<_> = full
                .into_iter()
                .filter(|t| t.item_kind == ItemKind::Event)
                .collect();
            assert_eq!(moments(&of_calendar), moments(&refreshed));
        }

        #[tokio::test]
        async fn one_list_is_read_again_alone_with_only_my_tasks() {
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            let mine = due_tomorrow("mine", vec![user("me")]);
            let theirs = due_tomorrow("theirs", vec![user("someone-else")]);
            let nobodys = due_tomorrow("nobodys", Vec::new());
            let account = Arc::new(Account::new(
                Vec::new(),
                vec![mine, theirs, nobodys],
                Some(user("me")),
            ));
            let registry = registry_with(account.clone());

            let ContainerTriggers::Read(refreshed) =
                external_task_list_triggers(&registry, &cache, &shared, "list-1").await
            else {
                panic!("a routed list is read");
            };
            let ids: Vec<_> = moments(&refreshed).into_iter().map(|(id, _)| id).collect();
            assert_eq!(ids, vec!["mine".to_string(), "nobodys".to_string()]);
            assert!(refreshed.iter().all(|t| t.container_id == "list-1"));
            assert_eq!(account.list_listings.load(Ordering::SeqCst), 0);
            assert_eq!(*account.reads.lock().unwrap(), ["me", "tasks list-1"]);

            let full = enumerate_external_triggers(&registry, &cache, &shared).await;
            let of_list: Vec<_> = full
                .into_iter()
                .filter(|t| t.item_kind == ItemKind::Task)
                .collect();
            assert_eq!(moments(&of_list), moments(&refreshed));
        }

        /// What Aperio is to keep of the task `id` of `list-1`.
        fn kept(shared: &SharedConn, id: &str, reminder: Reminder) {
            let row = cal_core::TaskLocalReminders {
                list_id: "list-1".into(),
                task_id: id.into(),
                reminders: vec![reminder],
                updated_at: "2026-11-09T00:00:00Z".into(),
            };
            crate::task_reminders::put(&shared.lock().unwrap(), &row).unwrap();
        }

        /// A reminder Aperio keeps itself rings beside those of the provider, and also for a
        /// task of somebody else: you set it here. The phone rings by its own ones, and by
        /// none of these.
        #[tokio::test]
        async fn what_aperio_keeps_of_a_task_rings_whoever_has_it() {
            for on_device in [false, true] {
                let db = DbHandle::open_in_memory().expect("in-memory db");
                let shared = db.shared();
                let cache = CacheStore::new(db.clone());
                add_account(&shared);
                if on_device {
                    let conn = shared.lock().unwrap();
                    let sql = "UPDATE accounts SET adapter_kind = ?1";
                    conn.execute(sql, [AdapterKind::DEVICE_CALENDAR]).unwrap();
                }
                let tasks = vec![
                    due_tomorrow("mine", vec![user("me")]),
                    due_tomorrow("theirs", vec![user("someone-else")]),
                ];
                let account = Account::new(Vec::new(), tasks, Some(user("me")));
                let registry = registry_with(Arc::new(account));
                let rings = || async {
                    let full = enumerate_external_triggers(&registry, &cache, &shared).await;
                    let alone =
                        external_task_list_triggers(&registry, &cache, &shared, "list-1").await;
                    let ContainerTriggers::Read(alone) = alone else {
                        panic!("a routed list is read");
                    };
                    assert_eq!(moments(&full), moments(&alone));
                    ids(&alone)
                };
                let of_provider: &[&str] = if on_device { &[] } else { &["mine"] };
                assert_eq!(rings().await, of_provider);
                kept(&shared, "mine", rel(60));
                kept(&shared, "theirs", rel(60));
                let all = [of_provider, &["mine", "theirs"]].concat();
                assert_eq!(rings().await, all, "{on_device}");
            }
        }

        /// No provider stores one that rings when the app is opened.
        #[test]
        fn one_aperio_keeps_rings_when_the_app_is_opened() {
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            add_account(&shared);
            let yesterday = Local::now().date_naive() - ChronoDuration::days(1);
            let past = |id: &str, status| Task {
                deadline_date: Some(yesterday),
                status,
                ..due_tomorrow(id, Vec::new())
            };
            let done = past("done", cal_core::TaskStatus::Completed);
            let open = past("open", cal_core::TaskStatus::Open);
            keep(&cache, &shared, &[], &[], &[done, open]);
            assert!(enumerate_app_start_triggers(&shared).is_empty());
            for id in ["done", "open", "gone"] {
                let at_start = Reminder {
                    kind: ReminderKind::AppStart,
                    sound: None,
                };
                kept(&shared, id, at_start);
            }
            let rings = enumerate_app_start_triggers(&shared);
            assert_eq!(ids(&rings), ["open"]);
            assert_eq!(rings[0].container_id, "list-1");
        }

        /// Exchange names a task anew by each change, and CalDAV by its address as well once
        /// it is read: that has nothing ring once more.
        #[test]
        fn one_that_rang_rings_no_more_by_another_id_of_its_task() {
            let yesterday = Local::now().date_naive() - ChronoDuration::days(1);
            for (key, rang, now) in [
                ("item", "item|version-1", "item|version-2"),
                ("uid", "uid", "/list/uid.ics|uid"),
            ] {
                let db = DbHandle::open_in_memory().expect("in-memory db");
                let shared = db.shared();
                let cache = CacheStore::new(db.clone());
                add_account(&shared);
                let stands_as = |id: &str| {
                    let due = Task {
                        deadline_date: Some(yesterday),
                        ..due_tomorrow(id, Vec::new())
                    };
                    keep(&cache, &shared, &[], &[], &[due]);
                };
                let at_start = Reminder {
                    kind: ReminderKind::AppStart,
                    sound: None,
                };
                kept(&shared, key, at_start);
                stands_as(rang);
                let rings = enumerate_app_start_triggers(&shared);
                assert_eq!(ids(&rings), [rang]);
                mark_app_start_rung(&shared, &rings);
                stands_as(now);
                assert!(enumerate_app_start_triggers(&shared).is_empty(), "{now}");
            }
        }

        #[tokio::test]
        async fn nothing_is_claimed_for_a_container_without_a_route_or_a_failed_read() {
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            let mut account = Account::new(vec![soon()], vec![due_tomorrow("t", Vec::new())], None);
            let registry = registry_with(Arc::new(Account::new(Vec::new(), Vec::new(), None)));
            // No route: nothing to read, and the caller keeps what it had.
            assert!(matches!(
                external_calendar_triggers(&registry, &cache, &shared, "elsewhere").await,
                ContainerTriggers::Unread
            ));
            assert!(matches!(
                external_task_list_triggers(&registry, &cache, &shared, "elsewhere").await,
                ContainerTriggers::Unread
            ));

            // A read that fails, with nothing kept in the cache, is not "no
            // reminders": an empty answer would silence the calendar until the
            // next full scan.
            account.fail = true;
            let failing = registry_with(Arc::new(account));
            assert!(matches!(
                external_calendar_triggers(&failing, &cache, &shared, "cal-1").await,
                ContainerTriggers::Unread
            ));
            assert!(matches!(
                external_task_list_triggers(&failing, &cache, &shared, "list-1").await,
                ContainerTriggers::Unread
            ));
        }

        /// A calendar shared into two accounts carries each account's own
        /// reminders; one route reads one account. Only the full scan can
        /// compute it, so the refresh says so instead of answering for both.
        #[tokio::test]
        async fn a_container_two_accounts_list_is_left_to_the_full_scan() {
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            {
                let conn = shared.lock().unwrap();
                for account in ["acc-1", "acc-2"] {
                    conn.execute(
                        "INSERT INTO accounts (id, display_name, adapter_kind, config_json, created_at, updated_at) \
                         VALUES (?1, ?1, 'suite', '{}', '2026-11-09T00:00:00Z', '2026-11-09T00:00:00Z')",
                        params![account],
                    )
                    .unwrap();
                    for (table, id) in
                        [("cache_calendars", "cal-1"), ("cache_task_lists", "list-1")]
                    {
                        conn.execute(
                            &format!(
                                "INSERT INTO {table} (account_id, id, payload, cached_at) \
                                 VALUES (?1, ?2, '{{}}', '2026-11-09T00:00:00Z')"
                            ),
                            params![account, id],
                        )
                        .unwrap();
                    }
                }
            }
            let account = Arc::new(Account::new(
                vec![soon()],
                vec![due_tomorrow("t", Vec::new())],
                None,
            ));
            let registry = registry_with(account.clone());
            assert!(matches!(
                external_calendar_triggers(&registry, &cache, &shared, "cal-1").await,
                ContainerTriggers::Shared
            ));
            assert!(matches!(
                external_task_list_triggers(&registry, &cache, &shared, "list-1").await,
                ContainerTriggers::Shared
            ));
            assert!(
                account.reads.lock().unwrap().is_empty(),
                "nothing read for one account"
            );
        }

        fn ids(triggers: &[Trigger]) -> Vec<String> {
            moments(triggers).into_iter().map(|(id, _)| id).collect()
        }

        /// While a wait the provider named holds an account's calendars, they
        /// ring from what the cache keeps and are not asked, in the full scan
        /// and read alone; its tasks, which the wait does not reach, are asked
        /// (G1, G7, stage 1b-1b-5a-2).
        #[tokio::test]
        async fn a_held_calendar_family_rings_from_the_cache_and_asks_nothing() {
            use cal_core::account_gate::Family;
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            add_account(&shared);
            keep(&cache, &shared, &["cal-1"], &[soon()], &[]);
            hold(&db, Family::Calendars);
            let live = Event {
                id: "live".into(),
                ..soon()
            };
            let account = Arc::new(Account::new(
                vec![live],
                vec![due_tomorrow("t", Vec::new())],
                None,
            ));
            let registry = registry_with(account.clone());

            let full = enumerate_external_triggers(&registry, &cache, &shared).await;
            assert_eq!(ids(&full), ["ev-1@cal-1", "t"]);
            let ContainerTriggers::Read(alone) =
                external_calendar_triggers(&registry, &cache, &shared, "cal-1").await
            else {
                panic!("the cache answers");
            };
            assert_eq!(ids(&alone), ["ev-1@cal-1"]);
            assert_eq!(account.calendar_listings.load(Ordering::SeqCst), 0);
            assert_eq!(*account.reads.lock().unwrap(), ["me", "tasks list-1"]);
        }

        /// While a wait holds an account's tasks, its lists ring from the
        /// cache for the person noted last (stage 1b-1b-5a), and neither the
        /// lists nor the person are asked; its calendars are.
        #[tokio::test]
        async fn a_held_task_family_rings_mine_from_the_cache_by_the_noted_person() {
            use cal_core::account_gate::Family;
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            add_account(&shared);
            keep(
                &cache,
                &shared,
                &[],
                &[],
                &[
                    due_tomorrow("mine", vec![user("me")]),
                    due_tomorrow("theirs", vec![user("someone-else")]),
                    due_tomorrow("nobodys", Vec::new()),
                ],
            );
            cache.note_person("acc-1", Some(&user("me"))).unwrap();
            hold(&db, Family::Tasks);
            // Asked, the account would name someone else, with other tasks.
            let account = Arc::new(Account::new(
                Vec::new(),
                vec![due_tomorrow("live", Vec::new())],
                Some(user("someone-else")),
            ));
            let registry = registry_with(account.clone());

            let full = enumerate_external_triggers(&registry, &cache, &shared).await;
            assert_eq!(ids(&full), ["mine", "nobodys"]);
            let ContainerTriggers::Read(alone) =
                external_task_list_triggers(&registry, &cache, &shared, "list-1").await
            else {
                panic!("the cache answers");
            };
            assert_eq!(ids(&alone), ["mine", "nobodys"]);
            assert_eq!(account.list_listings.load(Ordering::SeqCst), 0);
            assert_eq!(*account.reads.lock().unwrap(), ["events cal-1"]);
        }

        /// A read that fails, here offline, rings from what the cache keeps
        /// (Q2, Toni 2026-12-21), and the rest of the family comes from the
        /// cache too, not asked again; a calendar the cache never loaded
        /// rings nothing, and read alone stays unread.
        #[tokio::test]
        async fn a_failed_read_rings_from_the_cache_and_asks_no_more_of_the_family() {
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            add_account(&shared);
            keep(
                &cache,
                &shared,
                &["cal-1", "cal-2"],
                &[soon()],
                &[
                    due_tomorrow("t", Vec::new()),
                    due_tomorrow("theirs", vec![user("someone-else")]),
                ],
            );
            let mut account = Account::new(Vec::new(), Vec::new(), Some(user("me")));
            account.calendars = vec!["cal-1", "cal-2", "cal-3"];
            account.fail = true;
            let account = Arc::new(account);
            let registry = registry_with(account.clone());
            registry.note_calendar_route("cal-3", "acc-1");

            let full = enumerate_external_triggers(&registry, &cache, &shared).await;
            assert_eq!(ids(&full), ["ev-1@cal-1", "ev-1@cal-2", "t"]);
            assert_eq!(
                *account.reads.lock().unwrap(),
                ["events cal-1", "me", "tasks list-1"]
            );
            let ContainerTriggers::Read(alone) =
                external_calendar_triggers(&registry, &cache, &shared, "cal-1").await
            else {
                panic!("the cache answers for a failed read");
            };
            assert_eq!(ids(&alone), ["ev-1@cal-1"]);
            assert!(matches!(
                external_calendar_triggers(&registry, &cache, &shared, "cal-3").await,
                ContainerTriggers::Unread
            ));
            // A list read alone after its read failed: what the cache keeps,
            // for the person the account named.
            let ContainerTriggers::Read(list) =
                external_task_list_triggers(&registry, &cache, &shared, "list-1").await
            else {
                panic!("the cache answers for a failed read");
            };
            assert_eq!(ids(&list), ["t"]);
        }

        /// Listings that fail, here offline, ring what the cache listed, and
        /// nothing more of either family is asked (Q2): the path every
        /// reminder takes without a network.
        #[tokio::test]
        async fn a_failed_listing_rings_what_the_cache_listed() {
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            add_account(&shared);
            keep(
                &cache,
                &shared,
                &["cal-1"],
                &[soon()],
                &[due_tomorrow("t", Vec::new())],
            );
            let live = Event {
                id: "live".into(),
                ..soon()
            };
            let mut account =
                Account::new(vec![live], vec![due_tomorrow("live-t", Vec::new())], None);
            account.fail_listings = true;
            let account = Arc::new(account);
            let registry = registry_with(account.clone());

            let full = enumerate_external_triggers(&registry, &cache, &shared).await;
            assert_eq!(ids(&full), ["ev-1@cal-1", "t"]);
            assert_eq!(account.calendar_listings.load(Ordering::SeqCst), 1);
            assert_eq!(account.list_listings.load(Ordering::SeqCst), 1);
            assert_eq!(*account.reads.lock().unwrap(), ["me"]);
        }

        /// Asking who you are is a read of the tasks family: where it fails,
        /// the person noted last filters, and the lists and tasks come from
        /// the cache, in the full scan and read alone (Q2, review round 1 of
        /// #348).
        #[tokio::test]
        async fn a_failed_lookup_of_who_you_are_reads_the_tasks_from_the_cache() {
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            add_account(&shared);
            keep(
                &cache,
                &shared,
                &[],
                &[],
                &[
                    due_tomorrow("mine", vec![user("me")]),
                    due_tomorrow("theirs", vec![user("someone-else")]),
                    due_tomorrow("nobodys", Vec::new()),
                ],
            );
            cache.note_person("acc-1", Some(&user("me"))).unwrap();
            let mut account = Account::new(
                Vec::new(),
                vec![due_tomorrow("live", Vec::new())],
                Some(user("someone-else")),
            );
            account.fail_me = true;
            let account = Arc::new(account);
            let registry = registry_with(account.clone());

            let full = enumerate_external_triggers(&registry, &cache, &shared).await;
            assert_eq!(ids(&full), ["mine", "nobodys"]);
            assert_eq!(account.list_listings.load(Ordering::SeqCst), 0);
            assert_eq!(*account.reads.lock().unwrap(), ["events cal-1", "me"]);
            let ContainerTriggers::Read(alone) =
                external_task_list_triggers(&registry, &cache, &shared, "list-1").await
            else {
                panic!("the cache answers");
            };
            assert_eq!(ids(&alone), ["mine", "nobodys"]);
            assert_eq!(*account.reads.lock().unwrap(), ["events cal-1", "me", "me"]);
        }

        /// While the gate holds the tasks and no person was ever noted,
        /// nothing is filtered, as after a failed lookup: every task rings.
        #[tokio::test]
        async fn a_held_task_family_with_nobody_noted_rings_every_task() {
            use cal_core::account_gate::Family;
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            add_account(&shared);
            keep(
                &cache,
                &shared,
                &[],
                &[],
                &[
                    due_tomorrow("mine", vec![user("me")]),
                    due_tomorrow("theirs", vec![user("someone-else")]),
                    due_tomorrow("nobodys", Vec::new()),
                ],
            );
            hold(&db, Family::Tasks);
            let account = Arc::new(Account::new(Vec::new(), Vec::new(), Some(user("me"))));
            let registry = registry_with(account.clone());

            let full = enumerate_external_triggers(&registry, &cache, &shared).await;
            assert_eq!(ids(&full), ["mine", "nobodys", "theirs"]);
            assert_eq!(*account.reads.lock().unwrap(), ["events cal-1"]);
        }

        /// A task with a change that waits rings by what you saved, whether the
        /// provider answers or the cache does; one that will be deleted rings
        /// no more.
        #[tokio::test]
        async fn a_task_rings_by_the_change_that_waits() {
            use cal_core::operation::TaskChange;
            for fail in [false, true] {
                let db = DbHandle::open_in_memory().expect("in-memory db");
                let shared = db.shared();
                let cache = CacheStore::new(db.clone());
                add_account(&shared);
                let tasks = ["as-it-was", "deleted", "done", "sooner"]
                    .map(|id| due_tomorrow(id, Vec::new()));
                keep(&cache, &shared, &[], &[], &tasks);
                let [_, deleted, done, sooner] = tasks.clone();
                let mut finished = done.clone();
                finished.status = TaskStatus::Completed;
                let mut early = sooner.clone();
                early.deadline_time = NaiveTime::from_hms_opt(9, 0, 0);
                for change in [
                    TaskChange::deletion(deleted),
                    TaskChange::edit(done, finished).unwrap(),
                    TaskChange::edit(sooner, early).unwrap(),
                ] {
                    crate::operations::tests::keep(&db, "acc-1", "list-1", change);
                }
                let mut account = Account::new(Vec::new(), tasks.to_vec(), None);
                account.fail = fail;
                let registry = registry_with(Arc::new(account));

                let full = enumerate_external_triggers(&registry, &cache, &shared).await;
                assert_eq!(ids(&full), ["as-it-was", "sooner"], "{fail}");
                let rung = moments(&full);
                assert_eq!(rung[0].1 - rung[1].1, ChronoDuration::hours(1), "{fail}");
                let ContainerTriggers::Read(alone) =
                    external_task_list_triggers(&registry, &cache, &shared, "list-1").await
                else {
                    panic!("read");
                };
                assert_eq!(moments(&alone), rung, "{fail}");
            }
        }

        /// An event you deleted, but not at its provider yet, rings no more and keeps
        /// the reminder Aperio keeps for it: another one with its name and start does
        /// not get it.
        #[tokio::test]
        async fn an_event_to_be_deleted_keeps_its_own_reminder() {
            use crate::event_reminders::EventRemindersRepo;
            for full in [false, true] {
                let db = DbHandle::open_in_memory().expect("in-memory db");
                let shared = db.shared();
                let cache = CacheStore::new(db.clone());
                add_account(&shared);
                let deleted = soon();
                let twin = Event {
                    id: "ev-2".into(),
                    ..deleted.clone()
                };
                let change = cal_core::change::Change::deletion(deleted.clone());
                crate::operations::tests::keep(&db, "acc-1", "cal-1", change);
                let repo = EventRemindersRepo::new(&shared);
                let (start, now) = (deleted.start.to_rfc3339(), "2026-06-01T10:00:00Z");
                let own = [rel(60)];
                repo.set("cal-1", "ev-1", &own, &deleted.title, &start, now)
                    .unwrap();
                let account = Account::new(vec![deleted, twin.clone()], Vec::new(), None);
                let registry = registry_with(Arc::new(account));

                let rings = match full {
                    true => enumerate_external_triggers(&registry, &cache, &shared).await,
                    false => {
                        let one = external_calendar_triggers(&registry, &cache, &shared, "cal-1");
                        let ContainerTriggers::Read(rings) = one.await else {
                            panic!("read");
                        };
                        rings
                    }
                };
                let at = twin.start - ChronoDuration::minutes(15);
                assert_eq!(moments(&rings), [("ev-2".to_owned(), at)], "{full}");
                assert!(repo.get("cal-1", "ev-1").unwrap().is_some(), "{full}");
            }
        }

        /// The reminder read counts no round and records no failure, held or
        /// failed: the cache's sync state is as it was, and the gate still
        /// holds.
        #[tokio::test]
        async fn the_reminder_read_counts_no_round_and_keeps_the_gate() {
            use cal_core::account_gate::Family;
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            add_account(&shared);
            keep(
                &cache,
                &shared,
                &["cal-1"],
                &[soon()],
                &[due_tomorrow("t", Vec::new())],
            );
            hold(&db, Family::Calendars);
            let state = || -> Vec<String> {
                let conn = shared.lock().unwrap();
                let mut stmt = conn.prepare("SELECT * FROM cache_sync_state").unwrap();
                let columns = stmt.column_count();
                let rows = stmt
                    .query_map([], |row| {
                        (0..columns)
                            .map(|i| row.get_ref(i).map(|v| format!("{v:?}")))
                            .collect::<rusqlite::Result<Vec<_>>>()
                    })
                    .unwrap();
                rows.map(|row| row.unwrap().join("|")).collect()
            };
            let before = state();
            assert!(!before.is_empty(), "the cache keeps a sync state");
            let mut account = Account::new(Vec::new(), Vec::new(), None);
            account.fail = true;
            let registry = registry_with(Arc::new(account));

            let full = enumerate_external_triggers(&registry, &cache, &shared).await;
            assert_eq!(ids(&full), ["ev-1@cal-1", "t"]);
            external_calendar_triggers(&registry, &cache, &shared, "cal-1").await;
            external_task_list_triggers(&registry, &cache, &shared, "list-1").await;
            assert_eq!(state(), before);
            assert!(cache.held("acc-1", SyncScope::Events).is_some());
        }

        /// The phone's Live Activity plan takes a held calendar's events from
        /// the cache too, and asks nothing of it.
        #[tokio::test]
        async fn the_live_activity_plan_reads_a_held_calendar_from_the_cache() {
            use cal_core::account_gate::Family;
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            add_account(&shared);
            keep(&cache, &shared, &["cal-1"], &[soon()], &[]);
            hold(&db, Family::Calendars);
            let live = Event {
                id: "live".into(),
                ..soon()
            };
            let account = Arc::new(Account::new(vec![live], Vec::new(), None));
            let registry = registry_with(account.clone());
            let now = Utc::now();
            let mut sink = OccurrenceSink::new(
                now - ChronoDuration::hours(1),
                now + ChronoDuration::days(1),
            );

            enumerate_external_scan(&registry, &cache, &shared, Some(&mut sink)).await;
            let seen: Vec<_> = sink
                .into_occurrences()
                .into_iter()
                .map(|o| o.item_id)
                .collect();
            assert_eq!(seen, ["ev-1@cal-1"]);
            assert_eq!(account.calendar_listings.load(Ordering::SeqCst), 0);
            assert!(!account
                .reads
                .lock()
                .unwrap()
                .iter()
                .any(|read| read.starts_with("events")));
        }

        /// A held container the cache never loaded is left unread, not read as
        /// empty, and nothing of the account is asked (G1); with nothing
        /// noted, the own person waits too.
        #[tokio::test]
        async fn a_held_container_never_loaded_is_left_unread() {
            use cal_core::account_gate::Family;
            let db = DbHandle::open_in_memory().expect("in-memory db");
            let shared = db.shared();
            let cache = CacheStore::new(db.clone());
            add_account(&shared);
            hold(&db, Family::Calendars);
            hold(&db, Family::Tasks);
            let account = Arc::new(Account::new(
                vec![soon()],
                vec![due_tomorrow("t", Vec::new())],
                Some(user("me")),
            ));
            let registry = registry_with(account.clone());

            assert!(enumerate_external_triggers(&registry, &cache, &shared)
                .await
                .is_empty());
            assert!(matches!(
                external_calendar_triggers(&registry, &cache, &shared, "cal-1").await,
                ContainerTriggers::Unread
            ));
            assert!(matches!(
                external_task_list_triggers(&registry, &cache, &shared, "list-1").await,
                ContainerTriggers::Unread
            ));
            assert_eq!(account.calendar_listings.load(Ordering::SeqCst), 0);
            assert_eq!(account.list_listings.load(Ordering::SeqCst), 0);
            assert!(account.reads.lock().unwrap().is_empty());
        }
    }
}
