//! The one read path, against the real local store and cache, with a provider
//! that notes what it is asked.

use std::sync::Mutex;

use adapter_local::SearchKind;
use async_trait::async_trait;
use cal_core::{FreeBusy, NewContact, NewEvent, NewTask};
use chrono::{NaiveDate, TimeZone, Utc};
use rusqlite::params;

use super::*;
use crate::birthdays::birthday_calendar_id;
use crate::cache::tests::{
    calendar, contact, contact_list, event, logged, section, task, task_list, ACC, CAL, LIST,
};
use crate::cache::{CacheRefreshStatus, CacheUpdatedPayload};
use crate::event_groups::NewMember;
use crate::event_write::event_at_target;
use crate::overrides::ContainerKind as Named;
use crate::write_fixture::event_log;

#[path = "reads_ranges_tests.rs"]
mod ranges;

/// One account behind all three traits: what it holds, and what it was asked.
#[derive(Default)]
struct Provider {
    calendars: Vec<Calendar>,
    task_lists: Vec<TaskList>,
    books: Vec<ContactList>,
    events: Vec<Event>,
    tasks: Vec<Task>,
    contacts: Vec<Contact>,
    sections: Vec<Section>,
    offline: bool,
    /// It lets nobody read anything.
    refuses: bool,
    /// It hands out no series as one, as Microsoft 365.
    no_series: bool,
    no_sections: bool,
    /// What happens while it reads sections, once.
    meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    asked: Mutex<Vec<String>>,
}

impl Provider {
    fn note(&self, call: String) {
        self.asked.lock().unwrap().push(call);
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn reached(&self) -> cal_core::Result<()> {
        if self.offline {
            return Err(cal_core::Error::Network("offline".into()));
        }
        if self.refuses {
            return Err(cal_core::Error::Forbidden("not yours".into()));
        }
        Ok(())
    }
}

#[async_trait]
impl CalendarFeature for Provider {
    async fn list_calendars(&self) -> cal_core::Result<Vec<Calendar>> {
        self.note("calendars".into());
        Ok(self.calendars.clone())
    }
    async fn get_events(&self, id: &str, _: DateRange) -> cal_core::Result<Vec<Event>> {
        self.note(format!("events {id}"));
        Ok(self.events.clone())
    }
    async fn create_event(&self, _: &str, _: NewEvent) -> cal_core::Result<Event> {
        unreachable!("reads write nothing")
    }
    async fn update_event(&self, _: Event) -> cal_core::Result<Event> {
        unreachable!("reads write nothing")
    }
    async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
        unreachable!("reads write nothing")
    }
    async fn get_free_busy(&self, _: &[&str], _: DateRange) -> cal_core::Result<Vec<FreeBusy>> {
        unreachable!("no view asks for it here")
    }
    async fn get_series_rows(&self, series: &Event) -> cal_core::Result<Vec<Event>> {
        self.note(format!("series {}", series.id));
        self.reached()?;
        if self.no_series && series.recurrence.is_some() {
            return Err(cal_core::Error::Unsupported("no series".into()));
        }
        Ok(self.events.clone())
    }
    async fn current_user_email(&self) -> cal_core::Result<Option<String>> {
        self.note("address".into());
        Ok(None)
    }
    fn moves_events(&self) -> bool {
        true
    }
}

#[async_trait]
impl TasksFeature for Provider {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        self.note("task lists".into());
        Ok(self.task_lists.clone())
    }
    async fn get_tasks(&self, id: &str) -> cal_core::Result<Vec<Task>> {
        self.note(format!("tasks {id}"));
        Ok(self.tasks.clone())
    }
    async fn list_sections(&self, id: &str) -> cal_core::Result<Vec<Section>> {
        self.note(format!("sections {id}"));
        if let Some(meanwhile) = self.meanwhile.lock().unwrap().take() {
            meanwhile();
        }
        self.reached()?;
        Ok(self.sections.clone())
    }
    fn offers_sections(&self) -> bool {
        !self.no_sections
    }
    async fn create_task(&self, _: &str, _: NewTask) -> cal_core::Result<Task> {
        unreachable!("reads write nothing")
    }
    async fn update_task(&self, _: Task) -> cal_core::Result<Task> {
        unreachable!("reads write nothing")
    }
    async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        unreachable!("reads write nothing")
    }
}

#[async_trait]
impl ContactsFeature for Provider {
    async fn list_contact_lists(&self) -> cal_core::Result<Vec<ContactList>> {
        self.note("books".into());
        Ok(self.books.clone())
    }
    async fn get_contacts(&self, id: &str) -> cal_core::Result<Vec<Contact>> {
        self.note(format!("contacts {id}"));
        Ok(self.contacts.clone())
    }
    async fn search_contacts(&self, query: &str) -> cal_core::Result<Vec<Contact>> {
        self.note(format!("search {query}"));
        self.reached()?;
        Ok(self.contacts.clone())
    }
    async fn create_contact(&self, _: &str, _: NewContact) -> cal_core::Result<Contact> {
        unreachable!("reads write nothing")
    }
    async fn update_contact(&self, _: Contact) -> cal_core::Result<Contact> {
        unreachable!("reads write nothing")
    }
    async fn delete_contact(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        unreachable!("reads write nothing")
    }
}

/// What the host was told to read again.
#[derive(Default)]
struct Heard(Mutex<Vec<String>>);

impl CacheObserver for Heard {
    fn cache_updated(&self, payload: &CacheUpdatedPayload) {
        let heard = format!("{} {}", payload.scope, payload.container_id);
        self.0.lock().unwrap().push(heard.trim_end().to_owned());
    }
    fn refresh_status(&self, _: &CacheRefreshStatus) {}
    fn pending_changed(&self) {}
}

/// A host with one external account, `ACC`, that `provider` answers for.
struct Fixture {
    db: DbHandle,
    local: LocalAdapter,
    plugins: Arc<PluginManager>,
    registry: Arc<AdapterRegistry>,
    cache: Arc<CacheStore>,
    coord: Arc<RefreshCoordinator>,
    heard: Arc<Heard>,
    provider: Arc<Provider>,
    log: Arc<EventLogWriter>,
    _logged: tempfile::TempDir,
}

fn account_row(db: &DbHandle, account: &str, kind: &str) {
    let insert = "INSERT INTO accounts
        (id, adapter_kind, display_name, config_json, created_at, updated_at)
        VALUES (?1, ?2, 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')";
    db.with_conn(|c| c.execute(insert, params![account, kind]))
        .unwrap();
}

impl Fixture {
    fn new(kind: &str, provider: Provider) -> Self {
        let logged = tempfile::tempdir().unwrap();
        let db = DbHandle::open_in_memory().unwrap();
        account_row(&db, ACC, kind);
        let plugins = Arc::new(PluginManager::new("0.1.0"));
        let secrets = Arc::new(sync_engine::test_support::FakeSecrets::default());
        let registry = Arc::new(AdapterRegistry::new(Arc::clone(&plugins), secrets));
        let provider = Arc::new(provider);
        registry.register_host_adapter(
            ACC,
            Some(Arc::clone(&provider) as Arc<dyn CalendarFeature>),
            Some(Arc::clone(&provider) as Arc<dyn TasksFeature>),
        );
        registry.register_host_contacts(ACC, Arc::clone(&provider) as Arc<dyn ContactsFeature>);
        Self {
            local: LocalAdapter::new(db.shared()),
            plugins,
            registry,
            cache: Arc::new(CacheStore::new(db.clone())),
            coord: Arc::new(RefreshCoordinator::new()),
            heard: Arc::default(),
            provider,
            log: event_log(logged.path()),
            _logged: logged,
            db,
        }
    }

    fn reads(&self) -> ReadHost<'_> {
        ReadHost {
            local: &self.local,
            registry: &self.registry,
            cache: &self.cache,
            coord: &self.coord,
            db: &self.db,
            event_log: &self.log,
            runtime: tokio::runtime::Handle::current(),
            observer: Arc::clone(&self.heard) as Arc<dyn CacheObserver>,
        }
    }

    /// Make every snapshot kept so far this many seconds old.
    fn age(&self, seconds: i64) {
        let at = (Utc::now() - chrono::Duration::seconds(seconds)).to_rfc3339();
        self.db
            .with_conn(|c| c.execute("UPDATE cache_sync_state SET last_refreshed_at = ?1", [at]))
            .unwrap();
    }

    /// The next read of this cache table fails.
    fn break_table(&self, table: &str) {
        self.db
            .with_conn(|c| c.execute(&format!("ALTER TABLE {table} RENAME TO gone_{table}"), []))
            .unwrap();
    }

    fn heard(&self) -> Vec<String> {
        self.heard.0.lock().unwrap().clone()
    }
}

/// Let what a read queued run to its end: on this one thread the refreshes
/// wait for nothing but their turn.
async fn settled() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
}

fn day(d: u32) -> DateRange {
    let at = |d| Utc.with_ymd_and_hms(2026, 5, d, 0, 0, 0).unwrap();
    DateRange::new(at(d), at(d + 1))
}

fn ids<T>(rows: &[T], id: impl Fn(&T) -> &str) -> Vec<String> {
    rows.iter().map(|row| id(row).to_owned()).collect()
}

#[tokio::test]
async fn calendars_come_from_the_store_and_the_cache_and_ask_nobody() {
    let f = Fixture::new("server", Provider::default());
    let home = f.local.create_calendar("Home", None, None, None).unwrap();
    f.cache.replace_calendars(ACC, &[calendar(CAL)]).unwrap();
    let shared = f.db.shared();
    OverridesRepo::new(&shared)
        .set(CAL, Named::Calendar, "My name for it")
        .unwrap();

    let rows = f.reads().calendars(&f.plugins, "en").await.unwrap();

    let shown = rows
        .iter()
        .filter(|r| r.account_id == ACC || r.inner.id == home.id)
        .map(|r| (r.inner.name.as_str(), r.account_id.as_str(), r.moves_events))
        .collect::<Vec<_>>();
    let expected = [("Home", LOCAL_ID, false), ("My name for it", ACC, true)];
    assert_eq!(shown, expected);
    assert_eq!(f.registry.account_for_calendar(CAL).as_deref(), Some(ACC));
    let local = f.registry.account_for_calendar(&home.id);
    assert_eq!(local.as_deref(), Some(LOCAL_ID));
    settled().await;
    assert_eq!(f.provider.asked(), [""; 0], "the snapshot is fresh");
}

#[tokio::test]
async fn an_account_that_never_said_your_address_is_asked_once_at_a_time() {
    let f = Fixture::new("server", Provider::default());
    let reads = f.reads();
    for round in 1..=2 {
        for _ in 0..3 {
            assert_eq!(reads.address_so_far(ACC), None);
        }
        settled().await;
        assert_eq!(f.provider.asked(), vec!["address"; round]);
    }
}

#[tokio::test]
async fn containers_never_listed_are_asked_for_and_the_host_hears_of_them() {
    let f = Fixture::new(
        "server",
        Provider {
            calendars: vec![calendar(CAL)],
            task_lists: vec![task_list(LIST)],
            books: vec![contact_list("book-1")],
            ..Provider::default()
        },
    );
    let reads = f.reads();
    let calendars = reads.calendars(&f.plugins, "en").await.unwrap();
    let lists = reads.task_lists(&f.plugins).await.unwrap();
    let books = reads.contact_lists(&f.plugins, "en").await.unwrap();
    // The answer does not wait for the provider.
    assert!(calendars.iter().all(|r| r.account_id == LOCAL_ID));
    assert!(lists.iter().all(|r| r.account_id == LOCAL_ID));
    assert!(books.iter().all(|r| r.account_id == LOCAL_ID));
    assert_eq!(f.provider.asked(), [""; 0]);

    settled().await;

    assert_eq!(f.provider.asked(), ["calendars", "task lists", "books"]);
    assert_eq!(f.heard(), ["calendars", "task_lists", "contact_lists"]);
    // The refresh says whose they are too: their items can be read at once.
    let registry = &f.registry;
    assert_eq!(registry.account_for_calendar(CAL).as_deref(), Some(ACC));
    assert_eq!(registry.account_for_task_list(LIST).as_deref(), Some(ACC));
    let book = registry.account_for_contact_list("book-1");
    assert_eq!(book.as_deref(), Some(ACC));
    let calendars = reads.calendars(&f.plugins, "en").await.unwrap();
    assert!(calendars.iter().any(|r| r.inner.id == CAL));
    let lists = reads.task_lists(&f.plugins).await.unwrap();
    assert!(lists.iter().any(|r| r.inner.id == LIST));
    let books = reads.contact_lists(&f.plugins, "en").await.unwrap();
    assert!(books.iter().any(|r| r.inner.id == "book-1"));
}

/// An address book its provider has no name for: the calendar of its birthdays is called
/// after it as well.
#[tokio::test]
async fn a_book_without_a_name_is_called_what_its_adapter_says() {
    let f = Fixture::new("device_calendar", Provider::default());
    let book = |id: &str, key: &str| {
        let mut book = contact_list(id);
        book.name = format!("the book {id}");
        book.name_key = Some(key.into());
        book
    };
    let books = [book(LIST, "kind.name"), book("other", "nobody says it")];
    f.cache.replace_contact_lists(ACC, &books).unwrap();
    let mut max = contact("max");
    max.birthday = NaiveDate::from_ymd_opt(1985, 5, 12);
    f.cache.replace_list_contacts(ACC, LIST, &[max]).unwrap();

    let mut books = f.reads().contact_lists(&f.plugins, "de").await.unwrap();
    books.retain(|row| row.account_id == ACC);
    let names = ids(&books, |row| &row.inner.name);
    assert_eq!(names, ["Dieses Gerät", "the book other"]);

    let rows = f.reads().calendars(&f.plugins, "de").await.unwrap();
    let birthdays = rows.last().unwrap().birthdays.as_ref().unwrap();
    assert_eq!(birthdays.list_name, "Dieses Gerät");
}

#[tokio::test]
async fn an_address_book_that_knows_a_birthday_is_a_calendar_too() {
    let f = Fixture::new("server", Provider::default());
    let mut max = contact("max");
    max.birthday = NaiveDate::from_ymd_opt(1985, 5, 12);
    f.cache
        .replace_contact_lists(ACC, &[contact_list(LIST)])
        .unwrap();
    f.cache.replace_list_contacts(ACC, LIST, &[max]).unwrap();

    let rows = f.reads().calendars(&f.plugins, "en").await.unwrap();

    let id = birthday_calendar_id(LIST);
    let row = rows.last().unwrap();
    assert_eq!(row.inner.id, id, "after every other calendar");
    assert_eq!(row.account_id, ACC);
    assert_eq!(f.registry.account_for_calendar(&id).as_deref(), Some(ACC));
    assert!(row.inner.read_only && row.birthdays.is_some());
    // Its days are made, not read: no calendar of that name exists anywhere.
    let year = DateRange::new(
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap(),
    );
    let events = f.reads().events(&id, year).await.unwrap();
    assert_eq!(ids(&events, |e| &e.title), ["Person max (41)"]);
    // Its book is gone: no days, and no error.
    let gone = birthday_calendar_id("gone");
    assert!(f.reads().events(&gone, year).await.unwrap().is_empty());
    settled().await;
    let asked = f.provider.asked();
    assert!(!asked.iter().any(|a| a.starts_with("events")), "{asked:?}");
}

#[tokio::test]
async fn a_container_wears_the_colour_given_to_it_here() {
    let f = Fixture::new("server", Provider::default());
    f.cache.replace_calendars(ACC, &[calendar(CAL)]).unwrap();
    f.cache.replace_task_lists(ACC, &[task_list(LIST)]).unwrap();
    f.cache
        .replace_contact_lists(ACC, &[contact_list("book-1")])
        .unwrap();
    let label = f.local.create_color_label("Home", "#4285f4").unwrap().id;
    let shared = f.db.shared();
    let overrides = OverridesRepo::new(&shared);
    for (id, kind) in [
        (CAL, Named::Calendar),
        (LIST, Named::TaskList),
        ("book-1", Named::ContactList),
    ] {
        overrides.set_color_label(id, kind, label.as_str()).unwrap();
    }
    let reads = f.reads();

    let calendars = reads.calendars(&f.plugins, "en").await.unwrap();
    let lists = reads.task_lists(&f.plugins).await.unwrap();
    let books = reads.contact_lists(&f.plugins, "en").await.unwrap();

    let calendar = calendars.iter().find(|r| r.inner.id == CAL).unwrap();
    let list = lists.iter().find(|r| r.inner.id == LIST).unwrap();
    let book = books.iter().find(|r| r.inner.id == "book-1").unwrap();
    for worn in [
        &calendar.inner.color_label,
        &list.inner.color_label,
        &book.inner.color_label,
    ] {
        assert_eq!(worn.as_ref(), Some(&label));
    }
}

/// The phone's own reminders keep no subtasks, and their adapter is linked,
/// not loaded: only its built-in manifest says so. The phone once asked the
/// loaded plugins alone, and offered subtasks the reminders dropped.
#[tokio::test]
async fn a_linked_adapter_says_what_its_lists_keep() {
    for (kind, subtasks) in [(AdapterKind::DEVICE_CALENDAR, false), ("nobody", true)] {
        let f = Fixture::new(kind, Provider::default());
        let home = f.local.create_task_list("Home", None, None, None, None);
        let home = home.unwrap().id;
        f.cache.replace_task_lists(ACC, &[task_list(LIST)]).unwrap();
        let shared = f.db.shared();
        OverridesRepo::new(&shared)
            .set(LIST, Named::TaskList, "My name for it")
            .unwrap();
        let rows = f.reads().task_lists(&f.plugins).await.unwrap();
        let row = |id: &str| rows.iter().find(|r| r.inner.id == id).unwrap();
        assert_eq!(row(LIST).task_capabilities.subtasks, subtasks, "{kind}");
        assert_eq!(row(LIST).inner.name, "My name for it");
        assert_eq!(row(LIST).account_id, ACC);
        assert!(row(&home).task_capabilities.subtasks);
        assert_eq!(row(&home).account_id, LOCAL_ID);
    }
}

#[tokio::test]
async fn events_are_served_at_once_and_asked_for_where_the_snapshot_falls_short() {
    let provider = || Provider {
        events: vec![event("new", 10, 11)],
        ..Provider::default()
    };
    let old = [event("old", 8, 9)];
    // How old the snapshot of 30 May is, the day asked for, and whether the
    // provider is asked for it.
    for (age, asked_day, asks) in [
        (0, 30, false),
        (30, 30, false),
        (90, 30, true),
        (30, 29, true),
        // However new it is: that day is not in it.
        (0, 29, true),
    ] {
        let f = Fixture::new("server", provider());
        f.registry.note_calendar_route(CAL, ACC);
        f.cache
            .replace_calendar_events(ACC, CAL, day(30), &old)
            .unwrap();
        f.age(age);
        let events = f.reads().events(CAL, day(asked_day)).await.unwrap();
        let shown: &[&str] = if asked_day == 30 { &["old"] } else { &[] };
        assert_eq!(ids(&events, |e| &e.id), shown, "{age} s, day {asked_day}");
        settled().await;
        let expected: &[&str] = if asks { &["events cal-1"] } else { &[] };
        assert_eq!(f.provider.asked(), expected, "{age} s, day {asked_day}");
        assert_eq!(f.heard(), expected, "{age} s, day {asked_day}");
    }
}

#[tokio::test]
async fn an_events_colour_is_the_providers_before_the_one_given_here() {
    let f = Fixture::new("server", Provider::default());
    f.registry.note_calendar_route(CAL, ACC);
    let label = |name, hex| f.local.create_color_label(name, hex).unwrap().id;
    let (travel, home) = (label("Travel", "#fb8c00"), label("Home", "#4285f4"));
    let plain = event("plain", 8, 9);
    let mut coloured = event("coloured", 10, 11);
    coloured.color_hex = Some("#FB8C00".into());
    f.cache
        .replace_calendar_events(ACC, CAL, day(30), &[plain, coloured])
        .unwrap();
    let shared = f.db.shared();
    let overrides = OverridesRepo::new(&shared);
    for id in ["plain", "coloured"] {
        overrides.set_event_color_label(id, home.as_str()).unwrap();
    }

    let events = f.reads().events(CAL, day(30)).await.unwrap();
    let alone = f.reads().event("coloured", Some(CAL)).unwrap().unwrap();

    assert_eq!(events[0].color_label.as_ref(), Some(&home));
    assert_eq!(events[1].color_label.as_ref(), Some(&travel));
    assert_eq!(alone.color_label.as_ref(), Some(&travel));
}

/// A task whose change waits is shown as you saved it, and says so.
#[tokio::test]
async fn a_list_shows_the_change_that_waits() {
    use cal_core::operation::{PendingMark, TaskChange};
    let f = Fixture::new("server", Provider::default());
    f.registry.note_task_list_route(LIST, ACC);
    let rows = [task("t1"), task("t2")];
    f.cache.replace_list_tasks(ACC, LIST, &rows).unwrap();
    let mut done = rows[0].clone();
    done.status = cal_core::TaskStatus::Completed;
    let change = TaskChange::edit(rows[0].clone(), done.clone()).unwrap();
    crate::operations::tests::keep(&f.db, ACC, LIST, change);

    let shown = f.reads().tasks(LIST).await.unwrap();

    done.pending = Some(PendingMark::NotSent);
    assert_eq!(shown, [done, rows[1].clone()]);
}

/// A hit opens in the editor, and what the editor shows is saved: one without
/// its colour would lose it at the provider.
#[tokio::test]
async fn a_search_finds_every_account_and_a_hit_wears_its_colour() {
    let f = Fixture::new("server", Provider::default());
    let home = f.local.create_calendar("Home", None, None, None).unwrap();
    let own = event_at_target(&event("sauna", 8, 9), Vec::new(), true);
    f.local.create_event(&home.id, own).await.unwrap();
    let label = f.local.create_color_label("Travel", "#fb8c00").unwrap().id;
    let mut away = event("sauna-away", 10, 11);
    away.color_hex = Some("#FB8C00".into());
    f.cache
        .replace_calendar_events(ACC, CAL, day(30), &[away])
        .unwrap();
    let mut book_it = task("t1");
    book_it.title = "Book the sauna".into();
    f.cache.replace_list_tasks(ACC, LIST, &[book_it]).unwrap();
    let search = |query: &str, kind| {
        let filters = SearchFilters {
            kind,
            ..SearchFilters::default()
        };
        f.reads().search(query, &filters).unwrap()
    };

    let found = search("saun", SearchKind::Both);
    let titles = ids(&found.events, |e| &e.title);
    assert_eq!(titles, ["Event sauna", "Event sauna-away"]);
    assert_eq!(found.events[1].color_label.as_ref(), Some(&label));
    assert_eq!(ids(&found.tasks, |t| &t.title), ["Book the sauna"]);
    assert!(search("saun", SearchKind::Tasks).events.is_empty());
    assert!(search("saun", SearchKind::Events).tasks.is_empty());
    assert!(search(" ", SearchKind::Both).events.is_empty());

    // A cache that cannot be searched takes only its own hits away.
    f.break_table("cache_events_fts");
    let found = search("saun", SearchKind::Both);
    assert_eq!(ids(&found.events, |e| &e.title), ["Event sauna"]);
    assert_eq!(ids(&found.tasks, |t| &t.title), ["Book the sauna"]);
}

/// The one search that asks the providers, for what is stored nowhere here: an account
/// that cannot answer takes only that away.
#[tokio::test]
async fn a_contact_search_asks_every_account_and_outlives_one_that_fails() {
    for offline in [false, true] {
        let f = Fixture::new(
            "server",
            Provider {
                contacts: vec![contact("away")],
                offline,
                ..Provider::default()
            },
        );
        let book = f.local.create_contact_list("Home", None, None).unwrap();
        let own: NewContact = serde_json::from_value(serde_json::json!({
            "display_name": "Person at home",
            "emails": [],
            "phone_numbers": [],
        }))
        .unwrap();
        f.local.create_contact(&book.id, own).await.unwrap();

        let mut found = Vec::new();
        let search = f.reads().search_contacts("person").await;
        found.extend(ids(&search.unwrap(), |c| &c.display_name));

        let expected: &[&str] = if offline {
            &["Person at home"]
        } else {
            &["Person at home", "Person away"]
        };
        assert_eq!(found, expected);
        assert_eq!(f.provider.asked(), ["search person"]);
    }
}

/// What a view lists: the books that are not hidden, those somebody keeps before a
/// directory, each one's people by name.
#[tokio::test]
async fn contacts_are_listed_by_book_and_name() {
    use crate::contact_books::BookView;
    use cal_core::visibility::{SourceKind, Visibility};

    let person = |id: &str, name: &str, book: &str| Contact {
        display_name: name.into(),
        list_id: book.into(),
        ..contact(id)
    };
    let f = Fixture::new(
        "server",
        Provider {
            contacts: vec![
                person("a", "Person of nobody's", "gone"),
                person("b", "Person hidden", "hidden"),
                person("c", "Person in the directory", "directory"),
                person("d", "Person in another", "unlisted"),
            ],
            ..Provider::default()
        },
    );
    let directory = ContactList {
        read_only: true,
        ..contact_list("directory")
    };
    let unlisted = ContactList {
        id: "unlisted".into(),
        ..directory.clone()
    };
    let books = [
        directory,
        unlisted,
        contact_list("hidden"),
        contact_list(LIST),
    ];
    f.cache.replace_contact_lists(ACC, &books).unwrap();
    let stored = ["zoe", "Ärger", "Bob"].map(|name| person(name, name, LIST));
    f.cache.replace_list_contacts(ACC, LIST, &stored).unwrap();
    let home = f.local.create_contact_list("Home", None, None).unwrap();

    let mut visibility = Visibility::default();
    visibility.set(SourceKind::Contacts, vec!["hidden".into()], false);
    visibility.set(SourceKind::Contacts, vec!["directory".into()], true);
    let view = BookView {
        plugins: &f.plugins,
        visibility: &visibility,
        language: "de",
    };
    let names = |books: &[crate::contact_books::ShownBook]| {
        let of = |book: &crate::contact_books::ShownBook| {
            let people = ids(&book.contacts, |contact| &contact.display_name);
            (book.id.clone(), people.join(", "))
        };
        books.iter().map(of).collect::<Vec<_>>()
    };
    let line = |id: &str, people: &str| (id.to_owned(), people.to_owned());

    let all = view.all(&f.reads()).await.unwrap();
    let expected = [
        line(&home.id, ""),
        line(LIST, "Ärger, Bob, zoe"),
        line("directory", ""),
    ];
    assert_eq!(names(&all), expected);
    let said = |book: usize| cal_core::message::spoken::say("de", &all[book].heading);
    assert!(said(0).ends_with("(0 Kontakte)"), "{}", said(0));
    assert!(said(1).ends_with("(3 Kontakte)"), "{}", said(1));

    // A book without a hit is left out, a directory with one never, and nobody found is.
    let found = view.found(&f.reads(), "Person").await.unwrap();
    let expected = [
        line("directory", "Person in the directory"),
        line("unlisted", "Person in another"),
        line("", "Person of nobody's"),
    ];
    assert_eq!(names(&found), expected);
    assert!(found[2].read_only && found[2].name.is_none());
}

/// What is stored of the address books is searched here. One that was never read is asked
/// for, unless it is a directory nobody can write to. A contact its provider finds as well
/// is there once, in the provider's version.
#[tokio::test]
async fn a_contact_search_reads_what_is_stored_of_the_books() {
    for offline in [false, true] {
        let f = Fixture::new(
            "server",
            Provider {
                contacts: vec![Contact {
                    display_name: "Person anew".into(),
                    ..contact("known")
                }],
                offline,
                ..Provider::default()
            },
        );
        let directory = ContactList {
            read_only: true,
            ..contact_list("directory")
        };
        let books = [contact_list(LIST), contact_list("unread"), directory];
        f.cache.replace_contact_lists(ACC, &books).unwrap();
        let other = Contact {
            display_name: "Somebody else".into(),
            ..contact("other")
        };
        let stored = [contact("known"), contact("stored"), other];
        f.cache.replace_list_contacts(ACC, LIST, &stored).unwrap();

        let found = f.reads().search_contacts(" Person ").await.unwrap();
        let expected: &[&str] = if offline {
            &["Person known", "Person stored"]
        } else {
            &["Person anew", "Person stored"]
        };
        assert_eq!(ids(&found, |c| &c.display_name), expected);
        settled().await;
        assert_eq!(f.provider.asked(), ["search  Person ", "contacts unread"]);
        assert!(f.reads().search_contacts(" ").await.unwrap().is_empty());
        assert_eq!(f.provider.asked().len(), 2, "nothing to search for");
    }
}

/// What is stored of the external address books goes, and the views hear of it: but for a
/// contact with a change that has not arrived. The books stay listed, those on this device
/// stay whole, and opening one reads it again.
#[tokio::test]
async fn the_stored_contacts_are_forgotten_but_for_what_waits() {
    let provider = Provider {
        contacts: vec![contact("anew")],
        ..Provider::default()
    };
    let f = Fixture::new("server", provider);
    let own = f.local.create_contact_list("Own", None, None).unwrap();
    let kept = serde_json::json!({
        "display_name": "Kept", "emails": [], "phone_numbers": [], "addresses": [],
    });
    let kept = serde_json::from_value(kept).unwrap();
    f.local.create_contact(&own.id, kept).await.unwrap();
    f.cache
        .replace_contact_lists(ACC, &[contact_list(LIST)])
        .unwrap();
    // A change is noted under the part of the id that stays (`native_id`).
    let stored = [
        contact("/book/waits.vcf|uid"),
        contact("arrived"),
        contact("goes"),
    ];
    f.cache.replace_list_contacts(ACC, LIST, &stored).unwrap();
    for (item, state) in [("/book/waits.vcf", "refused"), ("arrived", "landed")] {
        f.db.with_conn(|c| {
            c.execute(
                "INSERT INTO write_operations
                    (id, account_id, kind, state, list_id, item_id, title, version, base_json,
                     fields_json, queued, announced, created_at_ms, changed_at_ms)
                 VALUES (?3, ?1, 'edit_contact', ?4, ?2, ?3, 'W', 1, '{}', '[]', 1, 1, 0, 0)",
                params![ACC, LIST, item, state],
            )
        })
        .unwrap();
    }
    let shared = f.db.shared();
    let prefs = UserPrefsRepo::new(&shared);
    prefs
        .set(PREF_LAST_SYNCED_AT, "2026-01-01T00:00:00Z")
        .unwrap();

    // One that is being read meanwhile does not come back with what it began with.
    let began = f.cache.refresh_generation(ACC, SyncScope::Contacts, LIST);
    assert_eq!(f.reads().clear_contacts().await.unwrap(), 1);
    let late = f
        .cache
        .replace_list_contacts_if_current(ACC, LIST, &stored, began);
    assert_eq!(late.unwrap(), None);

    let left = f.cache.read_contacts(ACC, LIST).unwrap();
    assert_eq!(ids(&left, |c| c.id.as_str()), ["/book/waits.vcf|uid"]);
    assert_eq!(f.cache.read_contact_lists(ACC).unwrap().len(), 1);
    assert_eq!(f.local.get_contacts(&own.id).await.unwrap().len(), 1);
    assert_eq!(prefs.get(PREF_LAST_SYNCED_AT).unwrap(), None);
    let heard = f.heard.0.lock().unwrap().clone();
    assert!(heard.contains(&format!("contacts {LIST}")), "{heard:?}");

    f.registry.note_contact_list_route(LIST, ACC);
    f.reads().contacts(LIST).await.unwrap();
    settled().await;
    let read = f.cache.read_contacts(ACC, LIST).unwrap();
    assert_eq!(ids(&read, |c| c.id.as_str()), ["anew"]);
    assert_eq!(f.reads().clear_contacts().await.unwrap(), 1);
    assert_eq!(f.reads().clear_contacts().await.unwrap(), 0, "nothing left");
}

/// A move, a copy and a duplicate write the series anew with the label this
/// names: that of the colour the series has now, not of the one it had when
/// the view read it.
#[tokio::test]
async fn a_series_to_write_anew_wears_the_colour_it_has_now() {
    let blue = "#4285f4";
    let orange = "#fb8c00";
    // What the caller read, what is stored now, and the label it then has.
    for (read, stored, label) in [
        (Some(blue), Some(orange), Some("Travel")),
        (Some(blue), Some(blue), Some("Home")),
        (Some(blue), Some("#123456"), None),
        (Some(blue), None, None),
        (None, Some(orange), Some("Travel")),
    ] {
        let weekly = |hex: Option<&str>| Event {
            recurrence: Some(cal_core::EventRecurrence {
                rrule: "FREQ=WEEKLY".into(),
                exceptions: Vec::new(),
            }),
            color_hex: hex.map(str::to_owned),
            ..event("series", 8, 9)
        };
        let f = Fixture::new(
            "server",
            Provider {
                events: vec![weekly(stored)],
                ..Provider::default()
            },
        );
        f.registry.note_calendar_route(CAL, ACC);
        let travel = f.local.create_color_label("Travel", orange).unwrap().id;
        let home = f.local.create_color_label("Home", blue).unwrap().id;
        let mut held = weekly(read);
        held.color_label = read.map(|_| home.clone());

        let whole = f
            .reads()
            .whole_series(held, true, None)
            .await
            .unwrap()
            .series;

        let expected = label.map(|name| if name == "Home" { &home } else { &travel });
        assert_eq!(whole.color_label.as_ref(), expected, "{read:?} {stored:?}");
        assert_eq!(whole.color_hex.as_deref(), stored);
        assert_eq!(f.provider.asked(), ["series series"]);
    }
}

/// So do its changed occurrences, whose colour this device keeps under their own id.
#[tokio::test]
async fn the_occurrences_to_write_anew_wear_their_own_colour() {
    let own = "ev::rid::2026-07-30T08:00:00Z";
    let provider = Provider {
        events: vec![weekly("ev", &[]), event(own, 10, 11)],
        ..Provider::default()
    };
    let f = Fixture::new("server", provider);
    f.registry.note_calendar_route(CAL, ACC);
    let green = f.local.create_color_label("Green", "#00ff00").unwrap().id;
    OverridesRepo::new(&f.db.shared())
        .set_event_color_label(own, green.as_str())
        .unwrap();

    let read = f.reads().whole_series(weekly("ev", &[]), true, None).await;

    let read = read.unwrap();
    assert_eq!(read.series.color_label, None);
    assert_eq!(read.rows.len(), 1);
    assert_eq!(read.rows[0].color_label.as_ref(), Some(&green));
}

/// An event you gave a repeat that still waits is a series: moved, it goes as one, with
/// what its provider has of it. Also where that hands out no series as one: it holds a
/// plain event.
#[tokio::test]
async fn an_event_whose_repeat_waits_is_read_as_a_series() {
    let stored = Event {
        location: Some("Turin".into()),
        ..event("ev", 8, 9)
    };
    let provider = Provider {
        events: vec![stored.clone()],
        no_series: true,
        ..Provider::default()
    };
    let f = Fixture::new("mailbox", provider);
    f.registry.note_calendar_route(CAL, ACC);
    let cached = [event("ev", 8, 9)];
    f.cache
        .replace_calendar_events(ACC, CAL, day(30), &cached)
        .unwrap();
    let weekly = weekly("ev", &[]);
    let failed = f.reads().whole_series(weekly.clone(), true, None).await;
    assert!(matches!(failed, Err(cal_core::Error::NotFound(_))));

    let change = cal_core::change::Change::edit(event("ev", 8, 9), weekly.clone()).unwrap();
    crate::operations::tests::keep(&f.db, ACC, CAL, change);
    let read = f
        .reads()
        .whole_series(weekly.clone(), true, None)
        .await
        .unwrap();
    let recurrence = weekly.recurrence;
    assert_eq!(
        read.series,
        Event {
            recurrence,
            ..stored
        }
    );
}

/// A series read to be moved to another calendar: of its own account, of another one, of
/// this device.
struct ToMove {
    f: Fixture,
}

impl ToMove {
    fn new(offline: bool, kept: &[Event]) -> Self {
        Self::of(
            Provider {
                offline,
                ..Provider::default()
            },
            kept,
        )
    }

    fn of(provider: Provider, kept: &[Event]) -> Self {
        let provider = Provider {
            events: vec![weekly("ev", &[])],
            ..provider
        };
        let f = Fixture::new("server", provider);
        f.db.with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES ('acc-device', ?1, 'Phone', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                ["device_calendar"],
            )
        })
        .unwrap();
        for (calendar, account) in [
            (CAL, ACC),
            ("cal-same", ACC),
            ("cal-far", "acc-far"),
            ("cal-device", "acc-device"),
        ] {
            f.registry.note_calendar_route(calendar, account);
        }
        f.cache
            .replace_calendar_events(ACC, CAL, day(30), kept)
            .unwrap();
        Self { f }
    }

    async fn read(&self, moves_to: Option<&str>) -> cal_core::Result<WholeSeries> {
        self.reads_of(weekly("ev", &[]), moves_to).await
    }

    async fn reads_of(
        &self,
        event: Event,
        moves_to: Option<&str>,
    ) -> cal_core::Result<WholeSeries> {
        self.f.reads().whole_series(event, true, moves_to).await
    }
}

/// A series can move while its provider cannot be asked: it comes as Aperio last read it,
/// with the occurrences changed by then, and says so. Not for a copy, nor where the move
/// itself cannot wait.
#[tokio::test]
async fn a_series_to_move_comes_as_it_was_last_read() {
    let slot = weekly("ev", &[]).start + chrono::Duration::weeks(1);
    let own = cal_core::override_id("ev", slot);
    let renamed = Event {
        title: "Elsewhere".into(),
        ..event(&own, 10, 11)
    };
    let kept = [weekly("ev", &[]), renamed];
    let offline = ToMove::new(true, &kept);
    for to in ["cal-same", "cal-far"] {
        let whole = offline.read(Some(to)).await.unwrap();
        assert!(whole.kept.is_some(), "{to}");
        assert_eq!(whole.series.id, "ev");
        assert_eq!(ids(&whole.rows, |row| &row.id), [own.as_str()]);
        assert_eq!(whole.rows[0].title, "Elsewhere");
    }
    for to in [None, Some("cal-device"), Some("cal-local")] {
        let failed = offline.read(to).await;
        assert!(matches!(failed, Err(cal_core::Error::Network(_))), "{to:?}");
    }
    let by_file = Event {
        invites_by_file: true,
        ..weekly("ev", &[])
    };
    let failed = offline.reads_of(by_file, Some("cal-far")).await;
    assert!(matches!(failed, Err(cal_core::Error::Network(_))));

    // What its provider answers now counts, also where that is a refusal.
    let there = ToMove::new(false, &kept);
    let whole = there.read(Some("cal-far")).await.unwrap();
    assert_eq!(whole.kept, None);
    assert!(whole.rows.is_empty());
    let refuses = Provider {
        refuses: true,
        ..Provider::default()
    };
    let refused = ToMove::of(refuses, &kept).read(Some("cal-far")).await;
    assert!(matches!(refused, Err(cal_core::Error::Forbidden(_))));
}

/// Nothing to go by is no series without changes: Aperio never read it, or as a plain event.
#[tokio::test]
async fn a_series_never_read_does_not_move_unread() {
    for kept in [Vec::new(), vec![event("ev", 8, 9)]] {
        let offline = ToMove::new(true, &kept);
        let failed = offline.read(Some("cal-far")).await;
        assert!(matches!(failed, Err(cal_core::Error::Network(_))));
    }
}

fn weekly(id: &str, exceptions: &[&str]) -> Event {
    let exceptions = exceptions.iter().map(|at| at.parse().unwrap()).collect();
    Event {
        recurrence: Some(cal_core::EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions,
        }),
        ..event(id, 8, 9)
    }
}

/// A new time of the series waits while somebody else deletes one of its occurrences:
/// written anew at that time, the deleted one would be back. Another title goes along, and
/// an earlier end, which moves none.
#[tokio::test]
async fn a_series_moved_past_a_deleted_occurrence_is_not_written_anew() {
    let base = weekly("ev", &[]);
    let moved = Event {
        recurrence: base.recurrence.clone(),
        ..event("ev", 9, 10)
    };
    let renamed = Event {
        title: "Sync".into(),
        ..base.clone()
    };
    let mut cut = weekly("ev", &[]);
    cut.truncate_tail_overrides = true;
    cut.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=4".into();
    for (edit, goes) in [(moved, false), (renamed, true), (cut, true)] {
        let mut slot = base.start;
        slot += chrono::Duration::weeks(1);
        let provider = Provider {
            events: vec![weekly("ev", &[&slot.to_rfc3339()])],
            ..Provider::default()
        };
        let f = Fixture::new("server", provider);
        f.registry.note_calendar_route(CAL, ACC);
        let change = cal_core::change::Change::edit(base.clone(), edit.clone()).unwrap();
        crate::operations::tests::keep(&f.db, ACC, CAL, change);
        let read = f.reads().whole_series(edit.clone(), true, None).await;
        if !goes {
            assert!(matches!(read, Err(cal_core::Error::Conflict(_))));
            continue;
        }
        let series = read.unwrap().series;
        assert_eq!(series.title, edit.title);
        let repeats = series.recurrence.unwrap();
        assert_eq!(repeats.rrule, edit.recurrence.unwrap().rrule);
        assert_eq!(repeats.exceptions, [slot]);
    }
}

#[tokio::test]
async fn what_hangs_on_an_event_follows_it_to_its_new_id() {
    let f = Fixture::new("exchange", Provider::default());
    f.registry.note_calendar_route(CAL, ACC);
    let shared = f.db.shared();
    let label = f.local.create_color_label("Home", "#4285f4").unwrap().id;
    let (before, after) = ("M:item|ck1", "M:item|ck2");
    let overrides = OverridesRepo::new(&shared);
    overrides
        .set_event_color_label(before, label.as_str())
        .unwrap();
    let meetings = MeetingsRepo::new(&shared);
    meetings
        .bind(before, "acc-zoom", "meeting", "https://example.org/j")
        .unwrap();
    let groups = EventGroupsRepo::new(&shared);
    let member = |calendar: &str, event: &str| NewMember {
        calendar_id: calendar.into(),
        event_id: event.into(),
        title: String::new(),
        starts_at: String::new(),
    };
    groups
        .group(&[member(CAL, before), member("cal-2", "copy")])
        .unwrap();

    // The first read learns what the event looks like, the second finds it
    // again under the id a change gave it.
    for id in [before, after] {
        f.cache
            .replace_calendar_events(ACC, CAL, day(30), &[event(id, 8, 9)])
            .unwrap();
        let events = f.reads().events(CAL, day(30)).await.unwrap();
        assert_eq!(events[0].color_label.as_ref(), Some(&label), "{id}");
        assert!(meetings.get(id).unwrap().is_some(), "{id}");
        let grouped = groups.for_events(&[(CAL.to_owned(), id.to_owned())]);
        assert_eq!(grouped.unwrap().len(), 1, "{id}");
    }
}

#[tokio::test]
async fn a_calendar_whose_adapter_does_not_run_shows_what_it_had_last() {
    let f = Fixture::new("server", Provider::default());
    account_row(&f.db, "acc-2", "server");
    f.registry.note_calendar_route(CAL, "acc-2");
    let kept = f
        .cache
        .replace_calendar_events("acc-2", CAL, day(30), &[event("e-1", 8, 9)]);
    assert!(kept.unwrap());
    let shown = f.reads().events(CAL, day(30)).await.unwrap();
    assert_eq!(ids(&shown, |event| &event.id), ["e-1"]);
}

#[tokio::test]
async fn a_container_whose_adapter_does_not_run_is_an_error_not_an_empty_one() {
    let f = Fixture::new("server", Provider::default());
    f.registry.note_calendar_route(CAL, "acc-2");
    f.registry.note_task_list_route(LIST, "acc-2");
    f.registry.note_contact_list_route("book-1", "acc-2");
    let reads = f.reads();
    assert!(reads.events(CAL, day(30)).await.is_err());
    assert!(reads.tasks(LIST).await.is_err());
    assert!(reads.contacts("book-1").await.is_err());
    // One nobody named is the local store's, which has nothing of it.
    assert!(reads.events("unheard", day(30)).await.unwrap().is_empty());
    assert!(reads.tasks("unheard").await.unwrap().is_empty());
    assert!(reads.contacts("unheard").await.unwrap().is_empty());
}

#[tokio::test]
async fn one_event_is_found_by_the_id_it_has_or_had() {
    let f = Fixture::new("server", Provider::default());
    let home = f.local.create_calendar("Home", None, None, None).unwrap();
    let new = event_at_target(&event("own", 8, 9), Vec::new(), true);
    let own = f.local.create_event(&home.id, new).await.unwrap();
    let moved = "M:item|ck2::rid::20260530T080000Z";
    f.cache
        .replace_calendar_events(
            ACC,
            CAL,
            day(30),
            &[event("M:item|ck2", 8, 9), event(moved, 12, 13)],
        )
        .unwrap();
    // No provider is asked for one event, so its adapter need not run.
    f.registry.unregister(ACC);
    f.registry.note_calendar_route(CAL, ACC);
    let reads = f.reads();
    let found = |id: &str, calendar: Option<&str>| {
        let event = reads.event(id, calendar).unwrap();
        event.map(|e| e.id)
    };

    assert_eq!(found(&own.id, None).as_ref(), Some(&own.id));
    assert_eq!(found(&own.id, Some(&home.id)).as_ref(), Some(&own.id));
    let series = Some("M:item|ck2");
    assert_eq!(found("M:item|ck2", Some(CAL)).as_deref(), series);
    assert_eq!(found("M:item|ck1", Some(CAL)).as_deref(), series);
    let before = "M:item|ck1::rid::20260530T080000Z";
    assert_eq!(found(before, Some(CAL)).as_deref(), Some(moved));
    assert_eq!(found("M:other|ck1", Some(CAL)), None);
    assert_eq!(found("M:item|ck2", None), None, "the local store has none");
}

#[tokio::test]
async fn tasks_and_contacts_are_served_at_once_and_asked_for_when_old() {
    for (age, asks) in [(0, false), (90, true)] {
        let f = Fixture::new(
            "server",
            Provider {
                tasks: vec![task("new")],
                contacts: vec![contact("new")],
                ..Provider::default()
            },
        );
        f.registry.note_task_list_route(LIST, ACC);
        f.registry.note_contact_list_route(LIST, ACC);
        f.cache
            .replace_list_tasks(ACC, LIST, &[task("old")])
            .unwrap();
        f.cache
            .replace_list_contacts(ACC, LIST, &[contact("old")])
            .unwrap();
        f.age(age);
        let reads = f.reads();
        let tasks = reads.tasks(LIST).await.unwrap();
        assert_eq!(ids(&tasks, |t| &t.id), ["old"]);
        let contacts = reads.contacts(LIST).await.unwrap();
        assert_eq!(ids(&contacts, |c| &c.id), ["old"]);
        settled().await;
        let expected: &[&str] = if asks {
            &["tasks list-1", "contacts list-1"]
        } else {
            &[]
        };
        assert_eq!(f.provider.asked(), expected, "{age} s old");
        let now = if asks { "new" } else { "old" };
        let tasks = reads.tasks(LIST).await.unwrap();
        assert_eq!(ids(&tasks, |t| &t.id), [now]);
        let contacts = reads.contacts(LIST).await.unwrap();
        assert_eq!(ids(&contacts, |c| &c.id), [now]);
    }
}

#[tokio::test]
async fn sections_come_from_the_store_and_the_cache_in_the_colour_given_here() {
    for (age, asks) in [(0, false), (90, true)] {
        let f = Fixture::new(
            "server",
            Provider {
                sections: vec![section("new", 0)],
                ..Provider::default()
            },
        );
        f.registry.note_task_list_route(LIST, ACC);
        let old = section("old", 0);
        f.cache.replace_sections(ACC, LIST, &[old]).unwrap();
        f.age(age);
        let label = f.local.create_color_label("Home", "#4285f4").unwrap().id;
        let shared = f.db.shared();
        OverridesRepo::new(&shared)
            .set_section_color_label("old", label.as_str())
            .unwrap();
        let reads = f.reads();
        let sections = reads.sections(LIST).unwrap();
        assert_eq!(ids(&sections, |s| &s.id), ["old"]);
        assert_eq!(sections[0].color_label.as_ref(), Some(&label));
        settled().await;
        let expected: &[&str] = if asks { &["sections list-1"] } else { &[] };
        assert_eq!(f.provider.asked(), expected, "{age} s old");
        let now = if asks { "new" } else { "old" };
        assert_eq!(ids(&reads.sections(LIST).unwrap(), |s| &s.id), [now]);
        // The local store's, and a list whose adapter does not run.
        assert!(reads.sections("unheard").unwrap().is_empty());
        f.registry.unregister(ACC);
        f.registry.note_task_list_route(LIST, ACC);
        assert!(reads.sections(LIST).is_err());
    }
}

/// The sections as a view lists them, each by its name, and whether the list is unread.
async fn listed(f: &Fixture, list: &str) -> (Vec<String>, Option<cal_core::Error>) {
    let (sections, unread) = f
        .reads()
        .listed_sections(list, cal_core::CollationLanguage::from_tag("de"))
        .await;
    (sections.into_iter().map(|s| s.name).collect(), unread)
}

fn named(id: &str, name: &str) -> Section {
    Section {
        name: name.into(),
        ..section(id, 0)
    }
}

/// A list that was read is served as it is kept, by name. One that never was is asked for
/// first: none would be taken for the answer.
#[tokio::test]
async fn a_list_never_read_asks_for_its_sections_once() {
    let f = Fixture::new(
        "server",
        Provider {
            sections: ["zoo", "Büro 10", "Ärzte", "Büro 2"]
                .map(|name| named(name, name))
                .into(),
            ..Provider::default()
        },
    );
    f.registry.note_task_list_route(LIST, ACC);
    for _ in 0..2 {
        let (sections, unread) = listed(&f, LIST).await;
        assert_eq!(sections, ["Ärzte", "Büro 2", "Büro 10", "zoo"]);
        assert!(unread.is_none());
        settled().await;
        assert_eq!(f.provider.asked(), ["sections list-1"], "read once");
    }
    let (sections, unread) = listed(&f, "of this device").await;
    assert!(sections.is_empty() && unread.is_none());
}

/// Where a list was never read and its provider does not answer, or a wait it named holds
/// the account, what was written here shows, and why the others are missing.
#[tokio::test]
async fn a_list_that_cannot_be_read_says_why_and_shows_what_was_written() {
    let f = Fixture::new(
        "server",
        Provider {
            offline: true,
            ..Provider::default()
        },
    );
    f.registry.note_task_list_route(LIST, ACC);
    let written = named("s1", "Written here");
    f.cache.write_through_section(ACC, LIST, &written).unwrap();
    let (sections, unread) = listed(&f, LIST).await;
    assert_eq!(sections, ["Written here"]);
    assert!(matches!(unread, Some(cal_core::Error::Network(_))));
    settled().await;
    assert_eq!(
        f.provider.asked(),
        ["sections list-1"],
        "not twice for one look"
    );

    let busy = cal_core::Error::provider_busy_waiting(
        cal_core::BusyDetail::TooManyRequests,
        cal_core::BusyReach::Account,
        Some(std::time::Duration::from_secs(600)),
    );
    let gates = crate::account_gate::AccountGates::new(f.db.clone());
    gates.note(ACC, None, &busy).unwrap();
    let (sections, unread) = listed(&f, LIST).await;
    assert_eq!(sections, ["Written here"]);
    assert!(unread.unwrap().busy().is_some());
    assert_eq!(f.provider.asked().len(), 1, "nothing is asked meanwhile");

    // A list that was read is whole, whatever holds the account.
    f.cache.replace_sections(ACC, LIST, &[]).unwrap();
    let (sections, unread) = listed(&f, LIST).await;
    assert!(sections.is_empty() && unread.is_none());

    f.registry.unregister(ACC);
    f.registry.note_task_list_route(LIST, ACC);
    let (_, unread) = listed(&f, LIST).await;
    assert!(unread.is_some(), "its account does not run");
}

/// A list of a provider without sections has none, whatever holds its account.
#[tokio::test]
async fn a_provider_without_sections_is_never_missing_any() {
    let f = Fixture::new(
        "server",
        Provider {
            no_sections: true,
            ..Provider::default()
        },
    );
    f.registry.note_task_list_route(LIST, ACC);
    let busy = cal_core::Error::provider_busy_waiting(
        cal_core::BusyDetail::TooManyRequests,
        cal_core::BusyReach::Account,
        Some(std::time::Duration::from_secs(600)),
    );
    let gates = crate::account_gate::AccountGates::new(f.db.clone());
    gates.note(ACC, None, &busy).unwrap();
    let (sections, unread) = listed(&f, LIST).await;
    assert!(sections.is_empty() && unread.is_none(), "{unread:?}");
    assert!(f.provider.asked().is_empty());
}

/// A section written while the list is read for the first time: that read is not kept, and
/// the next has both.
#[tokio::test]
async fn a_first_read_a_write_overtook_is_read_again() {
    let f = Fixture::new(
        "server",
        Provider {
            sections: vec![named("s1", "Theirs")],
            ..Provider::default()
        },
    );
    f.registry.note_task_list_route(LIST, ACC);
    let cache = Arc::clone(&f.cache);
    *f.provider.meanwhile.lock().unwrap() = Some(Box::new(move || {
        let written = named("s2", "Written here");
        cache.write_through_section(ACC, LIST, &written).unwrap();
    }));
    let (sections, unread) = listed(&f, LIST).await;
    assert_eq!(sections, ["Theirs"], "as the provider had them last");
    assert!(unread.is_none());
    assert_eq!(f.provider.asked().len(), 2);
}

/// A cache that cannot be read shows its container empty rather than taking
/// the whole view with it: the other calendars and lists are still there.
#[tokio::test]
async fn a_cache_that_cannot_be_read_leaves_its_containers_empty() {
    let f = Fixture::new("server", Provider::default());
    let home = f.local.create_calendar("Home", None, None, None).unwrap();
    f.cache.replace_calendars(ACC, &[calendar(CAL)]).unwrap();
    f.break_table("cache_calendars");
    let rows = f.reads().calendars(&f.plugins, "en").await.unwrap();
    assert!(rows.iter().any(|r| r.inner.id == home.id));
    assert!(rows.iter().all(|r| r.inner.id != CAL));
    let f = Fixture::new("server", Provider::default());
    f.registry.note_calendar_route(CAL, ACC);
    f.registry.note_task_list_route(LIST, ACC);
    f.registry.note_contact_list_route("book-1", ACC);
    for table in ["cache_events", "cache_tasks", "cache_contacts"] {
        f.break_table(table);
    }
    let reads = f.reads();
    assert!(reads.events(CAL, day(30)).await.unwrap().is_empty());
    assert_eq!(reads.event("any", Some(CAL)).unwrap(), None);
    assert!(reads.tasks(LIST).await.unwrap().is_empty());
    assert!(reads.contacts("book-1").await.unwrap().is_empty());
    // Empty without a word would read as an empty calendar.
    let log = logged(|| assert!(reads.event("any", Some(CAL)).unwrap().is_none()));
    assert!(log.contains("cache read failed"), "{log}");
}
