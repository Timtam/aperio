//! One read path for both hosts (stage 3-1 of the pending changes,
//! `DESIGN-write-operations.md` §9.5): what a view shows of calendars, task
//! lists, address books, events, tasks and contacts, and what a search finds,
//! is read here, by the desktop's commands and by the phone's `Host` alike. A
//! change that waits is laid over these rows ([`crate::operations`]), so there
//! must be one place they come from.
//!
//! The local store is read directly. An external account is served from the
//! snapshot cache and never waits for its provider: a slow one would hold up
//! the first paint, and on the phone every other read behind it. Where the
//! snapshot is old, missing or does not reach far enough, one deduplicated
//! refresh is queued, and the host's [`CacheObserver`] says when it brought
//! something new. Four reads do ask the provider and wait for it: a contact
//! search ([`ReadHost::search_contacts`]) for what a provider finds by itself,
//! as a company's directory may be too large to keep, a series that is
//! written anew ([`ReadHost::whole_series`]), the sections of a list that
//! was never read ([`ReadHost::listed_sections`]), and the events of a time
//! that never was ([`ReadHost::events_once_read`]): none would be taken for the
//! answer.
//!
//! What stays with the hosts: how a command or a JSON call hands the request
//! in and the rows out, and the phone's switch that hides cancelled events,
//! which the desktop applies in its views.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;

use adapter_local::{prepare_fts_query, LocalAdapter, SearchFilters, SearchResults};
use cal_core::account_gate::held_answer;
use cal_core::event_anchor::{occurrence_of, override_id, split_override_id};
use cal_core::event_change::keeps_occurrences;
use cal_core::operation::is_own_name;
use cal_core::series_cut::runs_alike;
use cal_core::{
    compare_titles, Calendar, CalendarFeature, CollationLanguage, ColorLabelId, Contact,
    ContactList, ContactsFeature, DateRange, Event, Section, Task, TaskList, TaskUser,
    TasksFeature,
};
use chrono::{DateTime, Utc};
use plugin_core::{PluginManager, RecurrenceCapabilities, ReminderCapabilities};

use crate::account_traffic::for_something_waited_for;
use crate::accounts::{AccountsRepo, AdapterKind};
use crate::birthdays::{
    is_birthday_calendar_id, list_birthday_calendars, synthesise_birthday_events,
};
use crate::builtin_adapters::{
    adapter_text, recurrence_capabilities_for_account, reminder_capabilities_for_account,
    task_capabilities_for_account,
};
use crate::cache::{
    covers, event_self_warm, is_stale, own_address, own_person, read_key, refresh_contacts,
    refresh_events, refresh_sections, refresh_tasks, same_contact, spawn_item_refresh,
    spawn_read_refresh, tell_refreshed, CacheObserver, CacheStore, Lookup, ReadRefresh,
    RefreshCoordinator, SyncScope, SWR_TTL_SECS,
};
use crate::contact_sync::PREF_LAST_SYNCED_AT;
use crate::db::{DbError, DbHandle, DbResult};
use crate::event_groups::{heal_event_group_anchors, EventGroupsRepo};
use crate::event_log::EventLogWriter;
use crate::event_save::a_move_can_wait;
use crate::meetings::{heal_event_meeting_anchors, MeetingsRepo};
use crate::operations::links::{event_by_now, follow};
use crate::operations::still_to_come;
use crate::overrides::{
    apply_color_to_calendars, apply_color_to_contact_lists, apply_color_to_events,
    apply_color_to_sections, apply_color_to_task_lists, apply_to_calendars, apply_to_task_lists,
    heal_event_color_anchors, OverridesRepo,
};
use crate::registry::{AdapterRegistry, LOCAL_ID};
use crate::series_read::{seen_otherwise, whole_series, WholeSeries};
use crate::user_prefs::UserPrefsRepo;
use crate::wire::{CalendarRow, ContactListRow, TaskListRow};

/// What a read needs from its host.
pub struct ReadHost<'a> {
    pub local: &'a LocalAdapter,
    pub registry: &'a Arc<AdapterRegistry>,
    pub cache: &'a Arc<CacheStore>,
    pub coord: &'a Arc<RefreshCoordinator>,
    pub db: &'a DbHandle,
    pub event_log: &'a EventLogWriter,
    /// Where the refreshes run, and who hears of them.
    pub runtime: tokio::runtime::Handle,
    pub observer: Arc<dyn CacheObserver>,
}

/// The read of one external calendar behind what a view shows of it.
#[derive(Clone)]
struct EventRead {
    runtime: tokio::runtime::Handle,
    observer: Arc<dyn CacheObserver>,
    registry: Arc<AdapterRegistry>,
    cache: Arc<CacheStore>,
    coord: Arc<RefreshCoordinator>,
    account: String,
    calendar: String,
}

impl EventRead {
    /// Read `range` in the background where the snapshot is old or does not reach it, and
    /// say why. Without the second, days would stay empty when the view moves (issue #1).
    /// Where another range is being read at the moment, this one is asked for after it, by
    /// what holds then.
    fn ask(&self, range: DateRange) -> Option<ReadRefresh> {
        let (account, calendar) = (self.account.clone(), self.calendar.clone());
        let state = self
            .cache
            .get_sync_state(&account, SyncScope::Events, &calendar);
        let mut why = event_self_warm(&state.ok().flatten(), range)?;
        let adapter = self.registry.calendar_adapter(&account)?;
        // Read range by range, the snapshot keeps what it has.
        if let (ReadRefresh::Uncovered(range), true) = (&mut why, adapter.offers_changes()) {
            let key = read_key(SyncScope::Events, &account, &calendar);
            *range = self.coord.with_lately(&key, *range);
        }
        let range = why.range();
        let (read, later) = (self.clone(), self.clone());
        spawn_read_refresh(
            &self.runtime,
            Arc::clone(&self.observer),
            Arc::clone(&self.cache),
            Arc::clone(&self.coord),
            SyncScope::Events,
            account,
            calendar,
            why,
            Some(Box::new(move |range| {
                later.ask(range);
            })),
            move || async move {
                let (account, calendar) = (&read.account, &read.calendar);
                refresh_events(&read.cache, adapter.as_ref(), account, calendar, range).await
            },
        );
        Some(why)
    }
}

/// One external account's containers, as [`ReadHost::external_containers`]
/// reads them.
struct ContainerKind<T> {
    scope: SyncScope,
    what: &'static str,
    read: fn(&CacheStore, &str) -> DbResult<Vec<T>>,
    replace: fn(&CacheStore, &str, &[T], u64) -> DbResult<bool>,
    /// Tell the registry which account a container belongs to, so that its
    /// items can be read and written.
    route: fn(&AdapterRegistry, &T, &str),
}

impl ReadHost<'_> {
    /// Every calendar of the local store and the external accounts, with the
    /// names and colours given to it on this device, and one read-only calendar
    /// for each address book that knows a birthday (DESIGN.md §10.3). Reading
    /// them tells the registry which account each belongs to, so it comes
    /// before any read or write of their events. An address book its provider has no name
    /// for is named in `lang`.
    pub async fn calendars(
        &self,
        plugins: &PluginManager,
        lang: &str,
    ) -> cal_core::Result<Vec<CalendarRow>> {
        // Local first: that account stays at the top of the list.
        let mut calendars = self.local.list_calendars().await?;
        for calendar in &calendars {
            self.registry.note_calendar_route(&calendar.id, LOCAL_ID);
        }
        calendars.extend(self.external_containers(
            self.registry.snapshot_calendar_adapters(),
            &ContainerKind {
                scope: SyncScope::Calendars,
                what: "calendars listing",
                read: CacheStore::read_calendars,
                replace: CacheStore::replace_calendars_if_current,
                route: |registry, calendar: &Calendar, account| {
                    registry.note_calendar_route(&calendar.id, account)
                },
            },
            |adapter| async move { adapter.list_calendars().await },
        ));
        let shared = self.db.shared();
        let overrides = OverridesRepo::new(&shared);
        apply_to_calendars(&overrides, &mut calendars);
        apply_color_to_calendars(&overrides, &mut calendars);
        let kinds = self.account_kinds();
        let name =
            |account: &str, book: &ContactList| book_name(plugins, &kinds, account, book, lang);
        let birthdays = list_birthday_calendars(self.local, self.registry, self.cache, &name).await;
        for (calendar, account) in &birthdays {
            self.registry.note_calendar_route(&calendar.id, account);
        }
        let mut rows: Vec<CalendarRow> = calendars
            .into_iter()
            .map(|calendar| {
                let account = owner(self.registry.account_for_calendar(&calendar.id));
                let repeats = recurrence_capabilities_for_account(plugins, &account, &kinds);
                let reminders = reminder_capabilities_for_account(plugins, &account, &kinds);
                let moves_events = self.registry.moves_events(&account);
                let kind = kinds.get(&account);
                let is_on_device = kind.is_some_and(|kind| *kind == AdapterKind::DEVICE_CALENDAR);
                CalendarRow {
                    is_on_device,
                    ..CalendarRow::new(calendar, account, repeats, reminders, moves_events)
                }
            })
            .collect();
        rows.extend(birthdays.into_iter().map(|(calendar, account)| {
            // Nothing repeats in it but what Aperio makes, and `new` gives it
            // every reminder a birthday calendar keeps.
            CalendarRow::new(
                calendar,
                account,
                RecurrenceCapabilities::default(),
                ReminderCapabilities::default(),
                false,
            )
        }));
        Ok(rows)
    }

    /// Every task list of the local store and the external accounts, as
    /// [`Self::calendars`] reads calendars.
    pub async fn task_lists(&self, plugins: &PluginManager) -> cal_core::Result<Vec<TaskListRow>> {
        let mut lists = self.local.list_task_lists().await?;
        for list in &lists {
            self.registry.note_task_list_route(&list.id, LOCAL_ID);
        }
        lists.extend(self.external_containers(
            self.registry.snapshot_task_adapters(),
            &ContainerKind {
                scope: SyncScope::TaskLists,
                what: "task-lists listing",
                read: CacheStore::read_task_lists,
                replace: CacheStore::replace_task_lists_if_current,
                route: |registry, list: &TaskList, account| {
                    registry.note_task_list_route(&list.id, account)
                },
            },
            |adapter| async move { adapter.list_task_lists().await },
        ));
        let shared = self.db.shared();
        let overrides = OverridesRepo::new(&shared);
        apply_to_task_lists(&overrides, &mut lists);
        apply_color_to_task_lists(&overrides, &mut lists);
        let kinds = self.account_kinds();
        Ok(lists
            .into_iter()
            .map(|inner| {
                let account_id = owner(self.registry.account_for_task_list(&inner.id));
                TaskListRow {
                    task_capabilities: task_capabilities_for_account(plugins, &account_id, &kinds),
                    inner,
                    account_id,
                }
            })
            .collect())
    }

    /// The calendars as they were listed last, by the names they have on this device. No
    /// provider is asked, and those of the birthdays are not among them.
    pub(crate) async fn known_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        let mut calendars = self.local.list_calendars().await?;
        for (account, _) in self.registry.snapshot_calendar_adapters() {
            let rows = self.cache.read_calendars(&account);
            calendars.extend(rows_or_logged_empty(rows, "calendars listing", &account));
        }
        apply_to_calendars(&OverridesRepo::new(&self.db.shared()), &mut calendars);
        Ok(calendars)
    }

    /// [`Self::known_calendars`], of the task lists.
    pub(crate) async fn known_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        let mut lists = self.local.list_task_lists().await?;
        for (account, _) in self.registry.snapshot_task_adapters() {
            let rows = self.cache.read_task_lists(&account);
            lists.extend(rows_or_logged_empty(rows, "task-lists listing", &account));
        }
        apply_to_task_lists(&OverridesRepo::new(&self.db.shared()), &mut lists);
        Ok(lists)
    }

    /// Every address book of the local store and the external accounts, as
    /// [`Self::calendars`] reads calendars.
    pub async fn contact_lists(
        &self,
        plugins: &PluginManager,
        lang: &str,
    ) -> cal_core::Result<Vec<ContactListRow>> {
        let mut lists = self.local.list_contact_lists().await?;
        for list in &lists {
            self.registry.note_contact_list_route(&list.id, LOCAL_ID);
        }
        lists.extend(self.external_containers(
            self.registry.snapshot_contact_adapters(),
            &ContainerKind {
                scope: SyncScope::ContactLists,
                what: "contact-lists listing",
                read: CacheStore::read_contact_lists,
                replace: CacheStore::replace_contact_lists_if_current,
                route: |registry, list: &ContactList, account| {
                    registry.note_contact_list_route(&list.id, account)
                },
            },
            |adapter| async move { adapter.list_contact_lists().await },
        ));
        apply_color_to_contact_lists(&OverridesRepo::new(&self.db.shared()), &mut lists);
        let kinds = self.account_kinds();
        Ok(lists
            .into_iter()
            .map(|mut inner| {
                let account_id = owner(self.registry.account_for_contact_list(&inner.id));
                inner.name = book_name(plugins, &kinds, &account_id, &inner, lang);
                ContactListRow { inner, account_id }
            })
            .collect())
    }

    /// The events of one calendar that touch `range`, a series as its one row
    /// and its changed occurrences. A birthday calendar's are made from its
    /// address book; one whose book is gone has none.
    ///
    /// The rows of an external calendar are shown with the changes that wait, and
    /// carry the colour label of the provider's own colour, or else the one given to
    /// them on this device. The tables that hang on their ids — colours, meetings, groups — are anchored
    /// again here, where the rows and the window they were read for are at
    /// hand.
    ///
    /// Where the account does not run at the moment, the rows are those it had
    /// last; a calendar that was never read is an error then, not an empty one.
    pub async fn events(&self, calendar: &str, range: DateRange) -> cal_core::Result<Vec<Event>> {
        if is_birthday_calendar_id(calendar) {
            let events =
                synthesise_birthday_events(self.local, self.registry, self.cache, calendar, range);
            return Ok(events.await.unwrap_or_default());
        }
        let account = owner(self.registry.account_for_calendar(calendar));
        if account == LOCAL_ID {
            return self.local.get_events(calendar, range).await;
        }
        let adapter = self.registry.calendar_adapter(&account);
        let state = self.state(&account, SyncScope::Events, calendar);
        if adapter.is_none() {
            tracing::warn!(
                calendar_id = %calendar,
                account_id = %account,
                "the calendar's account has no adapter running",
            );
            if state.as_ref().is_none_or(|s| s.last_refreshed_at.is_none()) {
                return Err(crate::registry::calendar_not_routable(calendar));
            }
        }
        let events = rows_or_logged_empty(
            self.cache.read_events(&account, calendar, range),
            "events",
            calendar,
        );
        // What is tied to an event that has only just come to stand is looked for by its
        // id from here on.
        if follow(self.db, self.event_log) {
            self.coord.look_at_what_waits();
        }
        let shared = self.db.shared();
        let overrides = OverridesRepo::new(&shared);
        let window = (range.start, range.end);
        heal_event_color_anchors(&overrides, calendar, &events, window);
        heal_event_meeting_anchors(&MeetingsRepo::new(&shared), calendar, &events, window);
        heal_event_group_anchors(&EventGroupsRepo::new(&shared), calendar, &events, window);
        // Only now: what is anchored is known by what its provider says of it.
        let mut events = self
            .cache
            .shown_over_events(&account, calendar, range, events);
        self.colour(&overrides, &mut events);
        let read = EventRead {
            runtime: self.runtime.clone(),
            observer: Arc::clone(&self.observer),
            registry: Arc::clone(self.registry),
            cache: Arc::clone(self.cache),
            coord: Arc::clone(self.coord),
            account,
            calendar: calendar.to_owned(),
        };
        let refresh = read.ask(range);
        // At info: a report of missing events is read from this line.
        tracing::info!(
            target: "aperio::cache",
            calendar_id = %calendar,
            account_id = %read.account,
            start = %range.start,
            end = %range.end,
            count = events.len(),
            ?refresh,
            "events served from the cache",
        );
        Ok(events)
    }

    /// Whether what a view shows of `calendar` between two moments is all there is, as far as
    /// Aperio knows: its provider was read for that time at least once. Until then an empty
    /// day says nothing.
    pub fn has_read(&self, calendar: &str, range: DateRange) -> bool {
        let account = owner(self.registry.account_for_calendar(calendar));
        is_birthday_calendar_id(calendar)
            || account == LOCAL_ID
            || crate::cache::covers(&self.state(&account, SyncScope::Events, calendar), range)
    }

    /// One event by its id: the series master, or a changed occurrence by its
    /// own `{series}::rid::{slot}`. `calendar` says where to look; without one,
    /// or with one nobody named, it is the local store.
    ///
    /// An external calendar answers from the snapshot, whether or not its
    /// adapter runs: no provider is asked for one event. An id from before a
    /// save or a refresh minted a new one still finds its event (Exchange folds
    /// a ChangeKey into the id), and so does the name Aperio gave a new one before
    /// its provider had it, in the calendar it stands in by now.
    pub fn event(&self, id: &str, calendar: Option<&str>) -> cal_core::Result<Option<Event>> {
        let by_now = self.db.with_read_conn(|c| event_by_now(c, id));
        let (id, calendar) = match &by_now {
            Some((calendar, id)) => (id.as_str(), Some(calendar.as_str())),
            None => (id, calendar),
        };
        let account = owner(calendar.and_then(|c| self.registry.account_for_calendar(c)));
        let Some(calendar) = calendar.filter(|_| account != LOCAL_ID) else {
            return self.local.get_event_by_id(id);
        };
        // Years of four digits: the cache compares times as text.
        let bound = |at: &str| at.parse().expect("a bound of the whole cache parses");
        let whole = DateRange::new(bound("0001-01-01T00:00:00Z"), bound("9999-12-31T23:59:59Z"));
        let rows = self.cache.shown_events(&account, calendar, whole);
        let mut events = rows_or_logged_empty(rows, "events", calendar);
        self.colour(&OverridesRepo::new(&self.db.shared()), &mut events);
        Ok(self.cache.pick_event(&account, calendar, id, events))
    }

    /// The event `id`, or its occurrence at `slot` where one was picked, and beside it the
    /// series it is or belongs to.
    pub(crate) fn picked(
        &self,
        id: &str,
        calendar: &str,
        slot: Option<DateTime<Utc>>,
    ) -> cal_core::Result<(Event, Option<Event>)> {
        let stored = self.event(id, Some(calendar))?;
        let account = self.registry.account_for_calendar(calendar);
        let event = match (&stored, slot) {
            (_, None) => stored.clone(),
            // This device's own store keeps no row for one date of a series.
            (Some(series), Some(slot)) if owner(account) == LOCAL_ID => date_of(series, slot),
            (_, Some(slot)) => self.event_or_date(&override_id(id, slot), calendar)?,
        };
        let event = event.ok_or_else(|| cal_core::Error::NotFound(format!("event {id}")))?;
        let is_series = |event: &Event| slot.is_some() || event.recurrence.is_some();
        Ok((event, stored.filter(is_series)))
    }

    /// [`Self::event`], and also a date of a series that has no row of its own, as its
    /// series gives it. `None` for one the series leaves out.
    pub(crate) fn event_or_date(
        &self,
        id: &str,
        calendar: &str,
    ) -> cal_core::Result<Option<Event>> {
        if let Some(event) = self.event(id, Some(calendar))? {
            return Ok(Some(event));
        }
        let account = owner(self.registry.account_for_calendar(calendar));
        let is_date = matches!(split_override_id(id), Ok(Some(_)));
        if !is_date {
            return Ok(None);
        }
        let found = self.cache.held_and_shown(&account, calendar, id);
        let found = found.map_err(|err| cal_core::Error::Internal(err.to_string()))?;
        let mut shown: Vec<_> = found.into_iter().map(|(_, shown)| shown).collect();
        self.colour(&OverridesRepo::new(&self.db.shared()), &mut shown);
        Ok(shown.pop())
    }

    /// The event a meeting is created for, or removed from ([`Self::event_or_date`]).
    ///
    /// One that is still to be created is refused: the meeting's provider would act right
    /// away, and tell the guests, while there is no event yet to write the link into.
    pub fn event_for_meeting(&self, id: &str, calendar: &str) -> cal_core::Result<Option<Event>> {
        let event = self.event_or_date(id, calendar)?;
        match event.as_ref().is_some_and(|event| is_own_name(&event.id)) {
            true => Err(still_to_come()),
            false => Ok(event),
        }
    }

    /// Where the organizer's copy of the meeting lies that `event` is a guest's copy of, by
    /// calendar and id; for a changed occurrence, that of the same occurrence. Empty where
    /// Aperio does not have it.
    pub(crate) fn organizers_copy(&self, event: &Event) -> Vec<(String, String)> {
        let uid = event.ical_uid.as_deref();
        let Some(uid) = uid.filter(|_| event.organized_elsewhere) else {
            return Vec::new();
        };
        let rows = self.cache.read_events_by_uid(uid);
        let rows = rows_or_logged_empty(rows, "events", &event.calendar_id);
        let slot = |id: &str| split_override_id(id).map(|it| it.map(|(_, slot)| slot));
        let its_own = slot(&event.id);
        let is_the_same = |row: &Event| match (&its_own, slot(&row.id)) {
            (Ok(own), Ok(slot)) => *own == slot,
            _ => false,
        };
        let rows = rows.into_iter().filter(|row| !row.organized_elsewhere);
        let rows = rows.filter(is_the_same);
        rows.map(|row| (row.calendar_id, row.id)).collect()
    }

    /// The tasks of one list, those of an external one with the changes that
    /// wait for the provider.
    pub async fn tasks(&self, list: &str) -> cal_core::Result<Vec<Task>> {
        let account = owner(self.registry.account_for_task_list(list));
        if account == LOCAL_ID {
            return self.local.get_tasks(list).await;
        }
        let Some(adapter) = self.registry.task_adapter(&account) else {
            return Err(crate::registry::task_list_not_routable(list));
        };
        let rows = self.cache.shown_tasks(&account, list);
        let (cache, acc, id) = (Arc::clone(self.cache), account.clone(), list.to_owned());
        self.refresh_if_old(SyncScope::Tasks, account, list, move || async move {
            refresh_tasks(&cache, adapter.as_ref(), &acc, &id).await
        });
        Ok(rows_or_logged_empty(rows, "tasks", list))
    }

    /// Whether the task lists of each account were ever read. Until then
    /// [`Self::task_lists`] does without them.
    pub fn has_read_task_lists(&self) -> bool {
        let accounts = self.registry.snapshot_task_adapters();
        let mut accounts = accounts.iter().map(|(account, _)| account);
        accounts.all(|account| self.was_ever_read(account, SyncScope::TaskLists, ""))
    }

    /// Whether the tasks of a list were ever read. Until then [`Self::tasks`] says that there
    /// are none, or only those made here.
    pub fn has_read_tasks(&self, list: &str) -> bool {
        let account = owner(self.registry.account_for_task_list(list));
        account == LOCAL_ID || self.was_ever_read(&account, SyncScope::Tasks, list)
    }

    fn was_ever_read(&self, account: &str, scope: SyncScope, container: &str) -> bool {
        let read = self.cache.ever_loaded(account, scope, container);
        read.unwrap_or_else(|err| {
            tracing::warn!(%account, ?scope, %err, "whether it was ever read is unknown");
            false
        })
    }

    /// One task: of Aperio's own by its id, of an account in its `list`, also by the name it
    /// had before its provider gave it one.
    pub async fn task(&self, id: &str, list: Option<&str>) -> cal_core::Result<Option<Task>> {
        if let Some(task) = self.local.get_task_by_id(id)? {
            return Ok(Some(task));
        }
        let Some(list) = list else {
            return Ok(None);
        };
        let tasks = self.tasks(list).await?;
        let goes_by = |task: &Task| task.id == id || task.was.as_deref() == Some(id);
        Ok(tasks.into_iter().find(goes_by))
    }

    /// Who you are in one task list, as far as it is known: a view does not wait for a
    /// provider. An account that was never asked is asked behind the answer, and the
    /// observer hears of the list again once it has said who you are.
    pub fn person_so_far(&self, list: &str) -> Option<TaskUser> {
        let account = self.registry.account_for_task_list(list)?;
        let adapter = self.registry.task_adapter(&account)?;
        self.person_so_far_at(&account, adapter, list)
    }

    /// The same at an account, with one of its lists to tell of.
    fn person_so_far_at(
        &self,
        account: &str,
        adapter: Arc<dyn TasksFeature>,
        list: &str,
    ) -> Option<TaskUser> {
        if !adapter.offers_current_user() {
            return None;
        }
        if let Ok(Some(noted)) = self.cache.noted_person(account) {
            return noted;
        }
        let (cache, observer) = (Arc::clone(self.cache), Arc::clone(&self.observer));
        let (account, list) = (account.to_owned(), list.to_owned());
        self.runtime.spawn(async move {
            let of = (account.as_str(), list.as_str());
            // This answer said that nobody is known, whoever has noted somebody since.
            let lookup = Lookup::OnlyUnknown;
            let _ = person_told(&cache, &*observer, &*adapter, of, lookup, None).await;
        });
        None
    }

    /// The same of every list that was read, by its id. Also of those nobody has listed since
    /// the start: a view may ask for this first.
    pub fn own_people(&self) -> HashMap<String, TaskUser> {
        let mut people = HashMap::new();
        for (account, adapter) in self.registry.snapshot_task_adapters() {
            let lists = self.cache.read_task_lists(&account).unwrap_or_default();
            let Some(first) = lists.first() else {
                continue;
            };
            let Some(me) = self.person_so_far_at(&account, adapter, &first.id) else {
                continue;
            };
            // One that two accounts have is served by one of them.
            let served = |list: &TaskList| {
                let by = self.registry.account_for_task_list(&list.id);
                by.is_none_or(|by| by == account)
            };
            let lists = lists.into_iter().filter(served);
            people.extend(lists.map(|list| (list.id, me.clone())));
        }
        people
    }

    /// Who you are in one task list, as `lookup` asks. The observer hears of the list where
    /// that is news.
    pub async fn person(&self, list: &str, lookup: Lookup) -> cal_core::Result<Option<TaskUser>> {
        let Some(account) = self.registry.account_for_task_list(list) else {
            return Ok(None);
        };
        let Some(adapter) = self.registry.task_adapter(&account) else {
            return Ok(None);
        };
        let of = (account.as_str(), list);
        let knew = self.cache.noted_person(&account).ok().flatten();
        person_told(self.cache, &*self.observer, &*adapter, of, lookup, knew).await
    }

    /// The sections of one task list, with the colours given to them on this
    /// device: a provider has none for them.
    pub fn sections(&self, list: &str) -> cal_core::Result<Vec<Section>> {
        let account = owner(self.registry.account_for_task_list(list));
        if account == LOCAL_ID {
            return self.local.list_sections_sync(list);
        }
        let Some(adapter) = self.registry.task_adapter(&account) else {
            return Err(crate::registry::task_list_not_routable(list));
        };
        let sections = self.stored_sections(&account, list);
        let (cache, acc, id) = (Arc::clone(self.cache), account.clone(), list.to_owned());
        self.refresh_if_old(SyncScope::Sections, account, list, move || async move {
            refresh_sections(&cache, adapter.as_ref(), &acc, &id).await
        });
        Ok(sections)
    }

    fn stored_sections(&self, account: &str, list: &str) -> Vec<Section> {
        let rows = self.cache.read_sections(account, list);
        let mut sections = rows_or_logged_empty(rows, "sections", list);
        apply_color_to_sections(&OverridesRepo::new(&self.db.shared()), &mut sections);
        sections
    }

    /// The events of one calendar as they are shown, once its provider was asked for a time
    /// it was never read for. Where that cannot be, those known by now, and why.
    pub async fn events_once_read(
        &self,
        calendar: &str,
        range: DateRange,
    ) -> (Vec<Event>, Option<cal_core::Error>) {
        let unread = self.first_read_of_events(calendar, range).await.err();
        match self.events(calendar, range).await {
            Ok(events) => (events, unread),
            Err(err) => (Vec::new(), unread.or(Some(err))),
        }
    }

    /// Unless a wait its provider named holds the account (G1): that is the answer then.
    async fn first_read_of_events(&self, calendar: &str, range: DateRange) -> cal_core::Result<()> {
        let account = owner(self.registry.account_for_calendar(calendar));
        let scope = SyncScope::Events;
        let is_read = || covers(&self.state(&account, scope, calendar), range);
        if account == LOCAL_ID || is_birthday_calendar_id(calendar) || is_read() {
            return Ok(());
        }
        let Some(adapter) = self.registry.calendar_adapter(&account) else {
            return Err(crate::registry::calendar_not_routable(calendar));
        };
        // Once more where an event written meanwhile had the read thrown away.
        for _ in 0..3 {
            if let Some((gate, entry)) = self.cache.held(&account, scope) {
                return Err(held_answer(gate, &entry));
            }
            let read = refresh_events(self.cache, adapter.as_ref(), &account, calendar, range);
            if for_something_waited_for(read).await? {
                // A view that reads it after this finds nothing new, and would never hear of it.
                tell_refreshed(&*self.observer, self.cache, scope, &account, calendar);
            }
            if is_read() {
                return Ok(());
            }
        }
        Err(cal_core::Error::Internal(
            "the events could not be kept".into(),
        ))
    }

    /// Whether it is known who you are at the account of a calendar.
    pub(crate) fn knows_own_address(&self, calendar: &str) -> bool {
        let account = self.registry.account_for_calendar(calendar);
        // One it said nothing of may be a question that failed: Google answers so.
        account.is_some_and(|account| self.known_address(&account).is_some())
    }

    /// Your address at `account` as it is known, without asking anybody.
    pub fn known_address(&self, account: &str) -> Option<String> {
        self.cache.noted_address(account).ok()??
    }

    /// The same. An account that has not said it is asked behind the answer, for the next
    /// time: that it said nothing may be a question that failed. One question at a time.
    pub fn address_so_far(&self, account: &str) -> Option<String> {
        if let Some(noted) = self.known_address(account) {
            return Some(noted);
        }
        let adapter = self.registry.calendar_adapter(account)?;
        let turn = self.cache.turn_to_ask_for_address(account)?;
        let (cache, account) = (Arc::clone(self.cache), account.to_owned());
        self.runtime.spawn(async move {
            let _turn = turn;
            // What goes wrong is asked again by the next editor.
            let _ = own_address(&cache, adapter.as_ref(), &account, Lookup::Waits).await;
        });
        None
    }

    /// Your address at the account of a calendar; `None` where it has none, or nobody can say.
    pub async fn own_address(&self, calendar: &str, lookup: Lookup) -> Option<String> {
        let account = self.registry.account_for_calendar(calendar)?;
        let adapter = self.registry.calendar_adapter(&account)?;
        let address = own_address(self.cache, adapter.as_ref(), &account, lookup).await;
        address.unwrap_or(None)
    }

    /// The sections of one task list as they are shown, by name. Of a list that was never
    /// read and cannot be now only those written here, and why.
    pub async fn listed_sections(
        &self,
        list: &str,
        language: CollationLanguage,
    ) -> (Vec<Section>, Option<cal_core::Error>) {
        let read = match self.first_read_of_sections(list).await {
            Ok(()) => self.sections(list),
            Err(err) => Err(err),
        };
        let (mut sections, unread) = match read {
            Ok(sections) => (sections, None),
            Err(err) => {
                let account = owner(self.registry.account_for_task_list(list));
                (self.stored_sections(&account, list), Some(err))
            }
        };
        sections.sort_by(|a, b| compare_titles(&a.name, &b.name, language));
        (sections, unread)
    }

    /// Ask the provider for the sections of a list that was never read, unless a wait it
    /// named holds the account (G1): that is the answer then.
    async fn first_read_of_sections(&self, list: &str) -> cal_core::Result<()> {
        let account = owner(self.registry.account_for_task_list(list));
        if account == LOCAL_ID {
            return Ok(());
        }
        let Some(adapter) = self.registry.task_adapter(&account) else {
            return Err(crate::registry::task_list_not_routable(list));
        };
        if !adapter.offers_sections() {
            return Ok(());
        }
        let failed = |err: DbError| cal_core::Error::Internal(err.to_string());
        let scope = SyncScope::Sections;
        // Once more where a section written meanwhile had the read thrown away.
        for _ in 0..3 {
            if self
                .cache
                .ever_loaded(&account, scope, list)
                .map_err(failed)?
            {
                return Ok(());
            }
            if let Some((gate, entry)) = self.cache.held(&account, scope) {
                return Err(held_answer(gate, &entry));
            }
            let read = refresh_sections(self.cache, adapter.as_ref(), &account, list);
            for_something_waited_for(read).await?;
        }
        match self
            .cache
            .ever_loaded(&account, scope, list)
            .map_err(failed)?
        {
            true => Ok(()),
            false => Err(cal_core::Error::Internal(
                "the sections could not be kept".into(),
            )),
        }
    }

    /// The contacts of one address book, with the changes that wait laid over them.
    pub async fn contacts(&self, list: &str) -> cal_core::Result<Vec<Contact>> {
        let account = owner(self.registry.account_for_contact_list(list));
        if account == LOCAL_ID {
            return self.local.get_contacts(list).await;
        }
        let Some(adapter) = self.registry.contact_adapter(&account) else {
            return Err(crate::registry::contact_list_not_routable(list));
        };
        Ok(self.stored_contacts(&account, adapter, list))
    }

    /// What is stored of a provider's address book, which is read again where that is old
    /// or missing.
    fn stored_contacts(
        &self,
        account: &str,
        adapter: Arc<dyn ContactsFeature>,
        list: &str,
    ) -> Vec<Contact> {
        let rows = self.cache.shown_contacts(account, list);
        let (cache, acc, id) = (Arc::clone(self.cache), account.to_owned(), list.to_owned());
        self.refresh_if_old(SyncScope::Contacts, acc.clone(), list, move || async move {
            refresh_contacts(&cache, adapter.as_ref(), &acc, &id).await
        });
        rows_or_logged_empty(rows, "contacts", list)
    }

    /// The events and tasks that hold every word of `query` (DESIGN.md §13.1):
    /// the local store's first, then what the cache keeps of the external
    /// accounts. Both read the query and the filters alike. A cache that cannot
    /// be searched leaves out only its own hits.
    pub fn search(&self, query: &str, filters: &SearchFilters) -> cal_core::Result<SearchResults> {
        let mut found = self.local.search(query, filters)?;
        let words = prepare_fts_query(query);
        let hits = self.cache.search_events_fts(&words, filters);
        let mut events = rows_or_logged_empty(hits, "events", "search");
        self.colour(&OverridesRepo::new(&self.db.shared()), &mut events);
        found.events.extend(events);
        let hits = self.cache.search_tasks_fts(&words, filters);
        found
            .tasks
            .extend(rows_or_logged_empty(hits, "tasks", "search"));
        Ok(found)
    }

    /// The contacts of every account that match `query`: the local store's first, then
    /// for each account what its provider finds by itself and what is stored of its
    /// address books beside that. A provider that cannot answer takes away only what
    /// nobody but it knows.
    pub async fn search_contacts(&self, query: &str) -> cal_core::Result<Vec<Contact>> {
        let mut found = self.local.search_contacts(query).await?;
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(found);
        }
        for (account, adapter) in self.registry.snapshot_contact_adapters() {
            let hits = adapter.search_contacts(query).await.unwrap_or_else(|err| {
                tracing::warn!(account_id = %account, ?err, "a contact search failed");
                Vec::new()
            });
            let hits = self.cache.shown_over_found(&account, hits);
            let mut stored = self.search_stored_contacts(&account, &adapter, &needle);
            stored.retain(|row| !hits.iter().any(|hit| same_contact(&hit.id, &row.id)));
            found.extend(hits);
            found.extend(stored);
        }
        Ok(found)
    }

    /// The contacts that match `needle` in what is stored of the account's address books.
    /// A directory nobody can write to may hold thousands of people: it is not read for
    /// a search, its provider has one ([`crate::contact_sync`]).
    fn search_stored_contacts(
        &self,
        account: &str,
        adapter: &Arc<dyn ContactsFeature>,
        needle: &str,
    ) -> Vec<Contact> {
        let books = self.cache.read_contact_lists(account);
        let books = rows_or_logged_empty(books, "address books", account);
        let rows = books.into_iter().flat_map(|book| {
            if book.read_only {
                let rows = self.cache.shown_contacts(account, &book.id);
                return rows_or_logged_empty(rows, "contacts", &book.id);
            }
            self.stored_contacts(account, Arc::clone(adapter), &book.id)
        });
        rows.filter(|row| row.matches(needle)).collect()
    }

    /// Forgets what this device keeps of the external address books: what is stored, and
    /// what an adapter holds in memory (Exchange its company directory). The address books
    /// on this device are no copy and stay. The next refresh reads the others again, as does
    /// opening one. Answers of how many accounts something was forgotten.
    pub async fn clear_contacts(&self) -> cal_core::Result<usize> {
        for (account, adapter) in self.registry.snapshot_contact_adapters() {
            if let Err(err) = adapter.invalidate_contacts_cache().await {
                tracing::warn!(account_id = %account, ?err, "an adapter kept its contacts");
            }
        }
        let books = self.cache.forget_contacts();
        let books = books.map_err(|err| cal_core::Error::internal(err.to_string()))?;
        let shared = self.db.shared();
        if let Err(err) = UserPrefsRepo::new(&shared).delete(PREF_LAST_SYNCED_AT) {
            tracing::warn!(?err, "contacts.lastSyncedAt stays");
        }
        for (account, book) in &books {
            let scope = SyncScope::Contacts;
            tell_refreshed(self.observer.as_ref(), self.cache, scope, account, book);
        }
        let accounts: HashSet<_> = books.into_iter().map(|(account, _)| account).collect();
        Ok(accounts.len())
    }

    /// A series to be written anew — moved to another calendar, copied or
    /// duplicated — with every changed occurrence, or an error where nobody can
    /// vouch for them ([`crate::series_read`]). `live` asks the provider even
    /// where the cache is complete: for a move, whose original goes.
    ///
    /// It comes as it is shown, with what you changed of it and has not arrived.
    /// Its colour label, and that of each changed occurrence, is that of the
    /// colour it has now, which another device may have changed since the caller
    /// read it.
    ///
    /// A series of Aperio's own naming ([`is_own_name`]) that is still to be created is all
    /// here, with the changed occurrences it is created with. One that stands by now is read
    /// as what it became, and comes back under the name it was asked by.
    ///
    /// `moves_to`: the calendar it is read to be moved to. Where its provider cannot be asked
    /// now, a series whose move can wait comes as Aperio last read it
    /// ([`WholeSeries::kept`]).
    pub async fn whole_series(
        &self,
        event: Event,
        live: bool,
        moves_to: Option<&str>,
    ) -> cal_core::Result<WholeSeries> {
        let account = |calendar: &str| owner(self.registry.account_for_calendar(calendar));
        let may_wait = !event.invites_by_file
            && moves_to.is_some_and(|to| {
                let accounts = (account(&event.calendar_id), account(to));
                a_move_can_wait(self.db, &accounts.0, &accounts.1)
            });
        if !is_own_name(&event.id) {
            return self.series_that_stands(event, live, may_wait).await;
        }
        let by_now = self.event(&event.id, Some(&event.calendar_id))?;
        let by_now = by_now.ok_or_else(|| {
            cal_core::Error::NotFound("the new series is not to come any more".into())
        })?;
        let Event { id, sound, .. } = event.clone();
        if is_own_name(&by_now.id) {
            let pending = None;
            let series = Event {
                pending,
                sound,
                ..by_now
            };
            let account = owner(self.registry.account_for_calendar(&series.calendar_id));
            let rows = self
                .cache
                .created_with(&account, &series.calendar_id, &series.id)
                .map_err(|err| cal_core::Error::internal(err.to_string()))?;
            let unmarked = rows.into_iter().map(|row| Event { pending, ..row });
            let mut rows: Vec<Event> = unmarked.collect();
            self.colour(&OverridesRepo::new(&self.db.shared()), &mut rows);
            return Ok(WholeSeries {
                series,
                rows,
                kept: None,
            });
        }
        let stands = Event {
            id: by_now.id,
            calendar_id: by_now.calendar_id,
            ..event
        };
        let whole = self.series_that_stands(stands, live, may_wait).await?;
        Ok(whole.under(&id))
    }

    async fn series_that_stands(
        &self,
        event: Event,
        live: bool,
        kept_will_do: bool,
    ) -> cal_core::Result<WholeSeries> {
        let mut read = whole_series(self.registry, self.cache, event, live, kept_will_do).await?;
        let account = owner(self.registry.account_for_calendar(&read.series.calendar_id));
        if account != LOCAL_ID {
            let (series, rows) = (read.series.clone(), read.rows.clone());
            let shown = self.cache.shown_series(&account, series, rows);
            let (series, rows) = shown.map_err(|err| cal_core::Error::internal(err.to_string()))?;
            // A change that moves the series was made while none of its occurrences was
            // changed or deleted. One that ends it earlier moves none.
            let apart = !read.rows.is_empty();
            if keeps_occurrences(&read.series, apart) && !runs_alike(&series, &read.series) {
                return Err(cal_core::Error::Conflict(
                    "occurrences of the series were changed since you moved it".into(),
                ));
            }
            if let Some(kept) = &mut read.kept {
                kept.yours = seen_otherwise((&read.series, &read.rows), (&series, &rows));
            }
            read.series = series;
            read.rows = rows;
            // Written anew, they wait for nothing.
            for event in read.rows.iter_mut().chain([&mut read.series]) {
                event.pending = None;
            }
        }
        let shared = self.db.shared();
        let overrides = OverridesRepo::new(&shared);
        self.colour(&overrides, std::slice::from_mut(&mut read.series));
        self.colour(&overrides, &mut read.rows);
        Ok(read)
    }

    /// Give external events their colour label: the one of the provider's own
    /// colour first, else the one given on this device.
    fn colour(&self, overrides: &OverridesRepo<'_>, events: &mut [Event]) {
        for event in events.iter_mut() {
            let hex = event.color_hex.as_deref();
            let label = hex.and_then(|hex| self.local.match_hex_to_label(hex).ok().flatten());
            if let Some(label) = label {
                event.color_label = Some(ColorLabelId::new(label));
            }
        }
        apply_color_to_events(overrides, events);
    }

    /// The containers the external accounts were last known to have. An
    /// account never listed adds nothing until its refresh lands.
    fn external_containers<T, A, List, Listing>(
        &self,
        adapters: Vec<(String, Arc<A>)>,
        kind: &ContainerKind<T>,
        list: List,
    ) -> Vec<T>
    where
        T: Send + Sync + 'static,
        A: ?Sized + Send + Sync + 'static,
        List: Fn(Arc<A>) -> Listing + Copy + Send + 'static,
        Listing: Future<Output = cal_core::Result<Vec<T>>> + Send + 'static,
    {
        let (replace, route) = (kind.replace, kind.route);
        let mut out = Vec::new();
        for (account, adapter) in adapters {
            let rows = rows_or_logged_empty((kind.read)(self.cache, &account), kind.what, &account);
            for row in &rows {
                route(self.registry, row, &account);
            }
            let (registry, cache) = (Arc::clone(self.registry), Arc::clone(self.cache));
            let acc = account.clone();
            // Taken before the listing is asked for: one read from an adapter that is
            // gone by then, or changed here meanwhile, is not written.
            let generation = cache.refresh_generation(&acc, kind.scope, "");
            let scope = kind.scope;
            self.refresh_if_old(scope, account, "", move || async move {
                let rows = list(adapter).await?;
                if cache.refresh_generation(&acc, scope, "") != generation {
                    return Ok(false);
                }
                for row in &rows {
                    route(&registry, row, &acc);
                }
                Ok(replace(&cache, &acc, &rows, generation).unwrap_or_else(|err| {
                    tracing::warn!(target: "aperio::cache", ?err, "background refresh: cache write failed");
                    false
                }))
            });
            out.extend(rows);
        }
        out
    }

    /// Queue the refresh of a whole container where its snapshot is old or
    /// missing.
    fn refresh_if_old<F, Fut>(&self, scope: SyncScope, account: String, list: &str, refresh: F)
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = cal_core::Result<bool>> + Send + 'static,
    {
        if !is_stale(&self.state(&account, scope, list), SWR_TTL_SECS) {
            return;
        }
        spawn_item_refresh(
            &self.runtime,
            Arc::clone(&self.observer),
            Arc::clone(self.cache),
            Arc::clone(self.coord),
            scope,
            account,
            list.to_owned(),
            refresh,
        );
    }

    fn state(&self, account: &str, scope: SyncScope, id: &str) -> Option<crate::cache::SyncState> {
        self.cache.get_sync_state(account, scope, id).ok().flatten()
    }

    /// Which adapter each account uses. One read for all rows; where it fails,
    /// no account is known, and its rows get what an unknown one gets.
    fn account_kinds(&self) -> HashMap<String, AdapterKind> {
        AccountsRepo::new(&self.db.shared())
            .list()
            .map(|accounts| {
                accounts
                    .into_iter()
                    .map(|a| (a.id, a.adapter_kind))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// What `book` is called: by its adapter in `lang`, where its provider has no name for it.
fn book_name(
    plugins: &PluginManager,
    kinds: &HashMap<String, AdapterKind>,
    account: &str,
    book: &ContactList,
    lang: &str,
) -> String {
    let by_its_adapter = || {
        let kind = kinds.get(account)?;
        adapter_text(plugins, kind.as_str(), book.name_key.as_deref()?, lang)
    };
    by_its_adapter().unwrap_or_else(|| book.name.clone())
}

/// The occurrence of `series` at `slot`, as the series gives it; `None` where the
/// series skips it.
fn date_of(series: &Event, slot: DateTime<Utc>) -> Option<Event> {
    let skipped = &series.recurrence.as_ref()?.exceptions;
    (!skipped.contains(&slot)).then(|| occurrence_of(series, slot))
}

/// The account a container belongs to; one nobody named is the local store's.
fn owner(account: Option<String>) -> String {
    account.unwrap_or_else(|| LOCAL_ID.to_string())
}

/// The rows of a cache read, none where it failed, with a line in the log: a
/// whole container is empty for that answer, and nothing else would say why.
pub(crate) fn rows_or_logged_empty<T>(
    result: DbResult<Vec<T>>,
    what: &'static str,
    container: &str,
) -> Vec<T> {
    result.unwrap_or_else(|err| {
        tracing::warn!(
            target: "aperio::cache",
            what,
            container,
            ?err,
            "cache read failed; serving this container as EMPTY",
        );
        Vec::new()
    })
}

/// Who you are at an account, asked for one of its lists. The views tell your tasks from the
/// others' by it, so they hear of the list where that is not what they `knew`.
async fn person_told(
    cache: &CacheStore,
    observer: &dyn CacheObserver,
    adapter: &dyn TasksFeature,
    (account, list): (&str, &str),
    lookup: Lookup,
    knew: Option<Option<TaskUser>>,
) -> cal_core::Result<Option<TaskUser>> {
    let person = own_person(cache, adapter, account, lookup).await?;
    // What could not be noted is not known the next time either.
    let noted = cache.noted_person(account).ok().flatten();
    if person.is_some() && noted != knew {
        tell_refreshed(observer, cache, SyncScope::Tasks, account, list);
    }
    Ok(person)
}

#[cfg(test)]
#[path = "reads_tests.rs"]
mod tests;
