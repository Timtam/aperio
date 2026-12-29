use std::sync::atomic::AtomicU32;

use cal_core::{SoundConfig, SoundSource};
use host_core::db::DbHandle;
use host_core::user_prefs::UserPrefsRepo;

use super::*;

const LONG_AGO: &str = "2026-11-09T09:00:00Z";

fn at(rfc3339: &str) -> DateTime<Utc> {
    rfc3339.parse().unwrap()
}

/// A reminder as the enumeration makes one.
fn of(id: &str, kind: ItemKind, container: &str) -> Trigger {
    Trigger {
        item_id: id.into(),
        item_kind: kind,
        container_id: container.into(),
        title: id.into(),
        body: Default::default(),
        trigger_at: at(LONG_AGO),
        relevant_until: at(LONG_AGO),
        start: at(LONG_AGO),
        all_day: false,
        sound: SoundConfig {
            source: SoundSource::System,
            volume: 100,
        },
        absolute: false,
        was: None,
    }
}

/// `it`, so many minutes from now.
fn in_minutes(minutes: i64, it: Trigger) -> Trigger {
    let moment = Utc::now() + ChronoDuration::minutes(minutes);
    Trigger {
        trigger_at: moment,
        relevant_until: moment,
        start: moment,
        ..it
    }
}

fn ids<'a>(triggers: impl IntoIterator<Item = &'a Trigger>) -> Vec<&'a str> {
    let mut ids: Vec<_> = triggers.into_iter().map(|t| t.item_id.as_str()).collect();
    ids.sort_unstable();
    ids
}

/// It rang while the item waited to be created, and has another id now.
#[test]
fn a_reminder_that_rang_does_not_ring_again_under_a_new_id() {
    let named = |id: &str| Trigger {
        was: Some("own".into()),
        ..of(id, ItemKind::Event, "cal-1")
    };
    assert_eq!(Rung::of(&named("own")), Rung::of(&named("new")));
    let another = of("e1", ItemKind::Event, "cal-1");
    assert_ne!(Rung::of(&named("new")), Rung::of(&another));
}

/// What was read again of one container takes the place of what was held of it, and of
/// nothing else: a task list with the same id (a CalDAV collection that holds both) keeps
/// its reminders.
#[test]
fn a_container_read_again_replaces_its_own_reminders_only() {
    let held = || Snapshot {
        read_at: Instant::now(),
        triggers: vec![
            of("old-event", ItemKind::Event, "shared-id"),
            of("old-task", ItemKind::Task, "shared-id"),
            of("other", ItemKind::Event, "cal-2"),
        ],
    };
    let after = |kind, fresh| {
        let mut held = held();
        held.replace(kind, "shared-id", fresh);
        ids(&held.triggers).join(" ")
    };
    let fresh = of("new-event", ItemKind::Event, "shared-id");
    let read = ContainerTriggers::Read;
    assert_eq!(
        after(ItemKind::Event, read(vec![fresh])),
        "new-event old-task other"
    );
    assert_eq!(after(ItemKind::Task, read(Vec::new())), "old-event other");
    let unread = after(ItemKind::Event, ContainerTriggers::Unread);
    assert_eq!(unread, "old-event old-task other");
}

/// One account with calendar `cal-1` and list `list-1`, both empty,
/// counting what it is asked.
#[derive(Default)]
struct Counting {
    calendar_listings: AtomicU32,
    list_listings: AtomicU32,
    reads: Mutex<Vec<String>>,
}

impl Counting {
    fn listings(&self) -> u32 {
        self.calendar_listings.load(Ordering::SeqCst) + self.list_listings.load(Ordering::SeqCst)
    }
    fn reads(&self) -> Vec<String> {
        self.reads.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl cal_core::CalendarFeature for Counting {
    async fn list_calendars(&self) -> cal_core::Result<Vec<cal_core::Calendar>> {
        self.calendar_listings.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }
    async fn get_events(
        &self,
        calendar_id: &str,
        _: cal_core::DateRange,
    ) -> cal_core::Result<Vec<cal_core::Event>> {
        self.reads
            .lock()
            .unwrap()
            .push(format!("events {calendar_id}"));
        Ok(Vec::new())
    }
    async fn create_event(
        &self,
        _: &str,
        _: cal_core::NewEvent,
    ) -> cal_core::Result<cal_core::Event> {
        unreachable!()
    }
    async fn update_event(&self, _: cal_core::Event) -> cal_core::Result<cal_core::Event> {
        unreachable!()
    }
    async fn delete_event(&self, _: &cal_core::ItemRef, _: bool) -> cal_core::Result<()> {
        unreachable!()
    }
    async fn get_free_busy(
        &self,
        _: &[&str],
        _: cal_core::DateRange,
    ) -> cal_core::Result<Vec<cal_core::FreeBusy>> {
        unreachable!()
    }
}

#[async_trait::async_trait]
impl cal_core::TasksFeature for Counting {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<cal_core::TaskList>> {
        self.list_listings.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }
    async fn get_tasks(&self, list_id: &str) -> cal_core::Result<Vec<cal_core::Task>> {
        self.reads.lock().unwrap().push(format!("tasks {list_id}"));
        Ok(Vec::new())
    }
    async fn create_task(&self, _: &str, _: cal_core::NewTask) -> cal_core::Result<cal_core::Task> {
        unreachable!()
    }
    async fn update_task(&self, _: cal_core::Task) -> cal_core::Result<cal_core::Task> {
        unreachable!()
    }
    async fn delete_task(&self, _: &cal_core::ItemRef) -> cal_core::Result<()> {
        unreachable!()
    }
}

/// Hears what rings.
#[derive(Default)]
struct Heard(Mutex<Vec<String>>);

impl Bell for Heard {
    fn ring(&self, reminder: &UpcomingReminder) {
        self.0.lock().unwrap().push(reminder.item_id.clone());
    }
}

/// Hears what is told.
impl HostObserver for Heard {
    fn told(&self, event: HostEvent) {
        let told = serde_json::to_value(event).unwrap();
        self.0.lock().unwrap().push(told["kind"].to_string());
    }
}

/// A clock that holds `held`, read `age` ago, over an account that answers through
/// `account`.
fn clock(account: &Arc<Counting>, held: Vec<Trigger>, age: Duration) -> ReminderClock {
    let db = DbHandle::open_in_memory().unwrap();
    let registry = Arc::new(AdapterRegistry::new(
        Arc::new(plugin_core::PluginManager::new("0.1.0")),
        Arc::new(sync_engine::test_support::FakeSecrets::default()),
    ));
    registry.register_host_adapter("acc-1", Some(account.clone()), Some(account.clone()));
    registry.note_calendar_route("cal-1", "acc-1");
    registry.note_task_list_route("list-1", "acc-1");
    let cache = Arc::new(CacheStore::new(db.clone()));
    let nobody = Arc::new(Heard::default());
    let clock = ReminderClock::new(db.shared(), registry, cache, nobody);
    assert!(clock.bell.set(Arc::new(Heard::default())).is_ok());
    let read_at = Instant::now().checked_sub(age);
    *lock(&clock.snapshot) = Some(Snapshot {
        read_at: read_at.expect("the clock of the system reaches back that far"),
        triggers: held,
    });
    clock
}

const JUST_NOW: Duration = Duration::from_secs(10);

async fn wakes(clock: &ReminderClock) -> bool {
    let woken = tokio::time::timeout(Duration::from_millis(50), clock.wake.notified());
    woken.await.is_ok()
}

#[tokio::test]
async fn a_written_calendar_is_read_again_alone_and_the_rest_stays() {
    let account = Arc::new(Counting::default());
    let held = vec![
        // An occurrence deleted a moment ago.
        of("deleted", ItemKind::Event, "cal-1"),
        of("other", ItemKind::Event, "cal-2"),
        of("task", ItemKind::Task, "list-1"),
    ];
    let clock = clock(&account, held, JUST_NOW);
    let all = clock.external(true).await;
    assert_eq!(ids(&all), ["deleted", "other", "task"]);
    assert!(account.reads().is_empty());

    clock.external_calendar_written("cal-1");
    assert_eq!(ids(&clock.external(true).await), ["other", "task"]);
    assert_eq!(account.reads(), ["events cal-1"]);
    assert_eq!(account.listings(), 0, "no scan of every account");

    // Read once: the snapshot answers again.
    assert_eq!(ids(&clock.external(true).await), ["other", "task"]);
    assert_eq!(account.reads().len(), 1);
}

#[tokio::test]
async fn a_written_list_is_read_again_and_a_removed_one_is_not_read() {
    let account = Arc::new(Counting::default());
    let held = vec![
        of("t1", ItemKind::Task, "list-1"),
        of("t2", ItemKind::Task, "both"),
        of("e1", ItemKind::Event, "cal-1"),
        of("e2", ItemKind::Event, "both"),
    ];
    let clock = clock(&account, held, JUST_NOW);
    clock.external_list_written("list-1");
    clock.external_list_removed("both");
    clock.external_calendar_removed("both");
    assert_eq!(ids(&clock.external(true).await), ["e1"]);
    assert_eq!(account.reads(), ["tasks list-1"]);
    assert_eq!(account.listings(), 0);
}

/// The refresh interval you chose says how long the snapshot answers.
#[tokio::test]
async fn the_snapshot_lives_as_long_as_the_refresh_interval() {
    let account = Arc::new(Counting::default());
    let held = vec![of("kept", ItemKind::Event, "cal-9")];
    let clock = clock(&account, held, Duration::from_secs(6 * 60));
    UserPrefsRepo::new(&clock.db)
        .set(cal_core::settings::REFRESH_MINUTES, "15")
        .unwrap();
    assert_eq!(ids(&clock.external(true).await), ["kept"]);
    assert_eq!(account.listings(), 0, "six minutes are fresh at 15");

    UserPrefsRepo::new(&clock.db)
        .set(cal_core::settings::REFRESH_MINUTES, "5")
        .unwrap();
    clock.external_calendar_written("cal-1");
    assert!(clock.external(true).await.is_empty());
    assert_eq!(account.listings(), 2, "every calendar and every list");
}

#[tokio::test]
async fn the_overview_reads_what_changed_and_leaves_it_to_the_clock() {
    let account = Arc::new(Counting::default());
    let held = vec![of("deleted", ItemKind::Event, "cal-1")];
    let clock = clock(&account, held, JUST_NOW);
    clock.external_calendar_written("cal-1");
    assert!(clock.external(false).await.is_empty());
    assert_eq!(account.reads().len(), 1);
    // The clock plans from a read of its own, not from one that may not have landed yet.
    assert!(clock.external(true).await.is_empty());
    assert_eq!(account.reads().len(), 2);
    assert!(clock.external(true).await.is_empty());
    assert_eq!(account.reads().len(), 2, "taken once");
}

#[tokio::test]
async fn a_calendar_two_accounts_list_is_left_to_the_full_read() {
    let account = Arc::new(Counting::default());
    let held = vec![of("old", ItemKind::Event, "cal-1")];
    let clock = clock(&account, held, JUST_NOW);
    {
        let conn = clock.db.lock().unwrap();
        for id in ["acc-1", "acc-2"] {
            conn.execute(
                "INSERT INTO accounts (id, display_name, adapter_kind, config_json, created_at, \
                 updated_at) VALUES (?1, ?1, 'google', '{}', ?2, ?2)",
                [id, LONG_AGO],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO cache_calendars (account_id, id, payload, cached_at) \
                 VALUES (?1, 'cal-1', '{}', ?2)",
                [id, LONG_AGO],
            )
            .unwrap();
        }
    }
    clock.external_calendar_written("cal-1");
    assert!(clock.external(true).await.is_empty());
    assert_eq!(account.listings(), 2);
}

/// What changed at the provider is read as closely as it is told, and planned at once.
#[tokio::test]
async fn a_change_at_the_provider_wakes_the_clock() {
    let after = |scope: &'static str, id: &'static str| async move {
        let account = Arc::new(Counting::default());
        let held = vec![
            of("birthday", ItemKind::Event, "aperio-birthdays:list-1"),
            of("event", ItemKind::Event, "cal-1"),
            of("other", ItemKind::Event, "cal-2"),
            of("task", ItemKind::Task, "list-1"),
        ];
        let clock = clock(&account, held, JUST_NOW);
        clock.container_updated(scope, id);
        let woken = wakes(&clock).await;
        let left = ids(&clock.external(true).await).join(" ");
        (woken, left, account.reads().join(" "), account.listings())
    };
    let all = "birthday event other task";
    let read = |left: &str, reads: &str| (true, left.to_owned(), reads.to_owned(), 0);
    let events = after("events", "cal-1").await;
    assert_eq!(events, read("birthday other task", "events cal-1"));
    let tasks = after("tasks", "list-1").await;
    assert_eq!(tasks, read("birthday event other", "tasks list-1"));
    // No contact has a birthday here: the old one goes, and no server is asked.
    for scope in ["contacts", "contact_lists"] {
        assert_eq!(after(scope, "list-1").await, read("event other task", ""));
    }
    for scope in ["calendars", "task_lists"] {
        let (woken, left, _, listings) = after(scope, "").await;
        assert_eq!((woken, left.as_str(), listings), (true, "", 2), "{scope}");
    }
    assert_eq!(
        after("sections", "list-1").await,
        (false, all.to_owned(), String::new(), 0)
    );
}

/// The reminders of a deleted account go at once, not when one of them would ring.
#[tokio::test]
async fn a_deleted_account_takes_its_reminders_along() {
    let account = Arc::new(Counting::default());
    let held = vec![of("gone", ItemKind::Event, "cal-1")];
    let clock = clock(&account, held, JUST_NOW);
    clock.registry.unregister("acc-1");
    clock.accounts_changed();
    assert!(wakes(&clock).await);
    assert!(clock.external(true).await.is_empty());
    assert_eq!(account.listings(), 0, "the deleted account is not asked");
}

/// A full read that began before may hold the account that went.
#[tokio::test]
async fn a_read_begun_before_an_account_went_is_not_kept() {
    let account = Arc::new(Counting::default());
    let clock = clock(
        &account,
        vec![of("kept", ItemKind::Event, "cal-2")],
        JUST_NOW,
    );
    let held = || ids(&lock(&clock.snapshot).as_ref().unwrap().triggers).join(" ");
    let began_at = clock.generation.load(Ordering::SeqCst);
    clock.accounts_changed();
    clock.keep(began_at, &[of("gone", ItemKind::Event, "cal-1")]);
    assert_eq!(held(), "kept");
    let now = clock.generation.load(Ordering::SeqCst);
    clock.keep(now, &[of("fresh", ItemKind::Event, "cal-1")]);
    assert_eq!(held(), "fresh");
}

/// No refresh tells of a contact of this device.
#[tokio::test]
async fn a_written_contact_makes_the_birthdays_anew() {
    let account = Arc::new(Counting::default());
    let held = vec![
        of("birthday", ItemKind::Event, "aperio-birthdays:list-1"),
        of("other", ItemKind::Event, "cal-2"),
    ];
    let clock = clock(&account, held, JUST_NOW);
    clock.contacts_changed();
    assert!(wakes(&clock).await);
    assert_eq!(ids(&clock.external(true).await), ["other"]);
    assert!(account.reads().is_empty());
}

/// A default reminder is another: what was planned of the accounts was planned with the old.
#[tokio::test]
async fn other_settings_have_everything_read_anew() {
    let account = Arc::new(Counting::default());
    let clock = clock(
        &account,
        vec![of("old", ItemKind::Event, "cal-1")],
        JUST_NOW,
    );
    clock.reminders_changed();
    assert!(wakes(&clock).await);
    assert!(clock.external(true).await.is_empty());
    assert_eq!(account.listings(), 2);
}

/// What rang, what is long over, a second of the same moment and what a hidden calendar
/// holds do not ring any more.
#[tokio::test]
async fn what_is_still_to_ring_comes_in_its_order() {
    let account = Arc::new(Counting::default());
    let event = |id: &str| of(id, ItemKind::Event, "cal-2");
    let held = vec![
        in_minutes(30, event("later")),
        in_minutes(10, event("soon")),
        in_minutes(-2, event("just over")),
        in_minutes(-60, event("long over")),
        in_minutes(-1, event("rang")),
        in_minutes(5, of("hidden", ItemKind::Event, "cal-3")),
        in_minutes(5, of("task", ItemKind::Task, "cal-3")),
        in_minutes(60 * 24 * 40, event("far ahead")),
    ];
    let twin = held[1].clone();
    let clock = clock(&account, [held.clone(), vec![twin]].concat(), JUST_NOW);
    clock.ring(&held[4]);
    UserPrefsRepo::new(&clock.db)
        .set("device.visibility", r#"{"calendars":{"cal-3":false}}"#)
        .unwrap();
    let pending = clock.pending().await;
    let pending: Vec<_> = pending.iter().map(|t| t.item_id.as_str()).collect();
    assert_eq!(pending, ["just over", "task", "soon", "later"]);

    let listed = |with_past| {
        let clock = &clock;
        async move {
            let (listed, more) = clock.overview(with_past).await;
            assert!(!more);
            let ids: Vec<_> = listed.iter().map(|t| t.item_id.clone()).collect();
            ids.join(", ")
        }
    };
    assert_eq!(listed(false).await, "task, soon, later, far ahead");
    let with_past = "long over, just over, rang, task, soon, later, far ahead";
    assert_eq!(listed(true).await, with_past);
}

/// So many that nobody reads them to their end: what rang does not count.
#[tokio::test]
async fn the_overview_ends_after_a_hundred_to_come() {
    let account = Arc::new(Counting::default());
    let event = |n: i64| in_minutes(n, of(&n.to_string(), ItemKind::Event, "cal-2"));
    let clock = clock(&account, (-5..200).map(event).collect(), JUST_NOW);
    let (listed, more) = clock.overview(true).await;
    assert!(more);
    assert_eq!(
        listed.iter().filter(|t| t.trigger_at > Utc::now()).count(),
        100
    );
    assert!(ids(&listed).contains(&"-5"));
}

/// Where the system rings, or a widget shows what is next, the frontend makes it anew.
#[tokio::test]
async fn whatever_wakes_the_clock_is_told() {
    let heard = Arc::new(Heard::default());
    let clock = ReminderClock {
        observer: heard.clone(),
        ..clock(&Arc::default(), Vec::new(), JUST_NOW)
    };
    let wakes: [&dyn Fn(); 5] = [
        &|| clock.changed(),
        &|| clock.contacts_changed(),
        &|| clock.accounts_changed(),
        &|| clock.reminders_changed(),
        &|| clock.container_updated("events", "cal-1"),
    ];
    for wake in wakes {
        wake();
        assert_eq!(
            std::mem::take(&mut *heard.0.lock().unwrap()),
            [r#""upcoming""#]
        );
    }
    clock.container_updated("sections", "list-1");
    clock.external_calendar_written("cal-1");
    assert!(heard.0.lock().unwrap().is_empty());
}

/// Where the system rings there is nothing to keep: every look reads the accounts, and
/// what changes meanwhile is not gathered.
#[tokio::test]
async fn without_a_bell_nothing_is_kept() {
    let account = Arc::new(Counting::default());
    let with_bell = clock(
        &account,
        vec![of("held", ItemKind::Event, "cal-1")],
        JUST_NOW,
    );
    let clock = ReminderClock {
        bell: OnceLock::new(),
        ..with_bell
    };
    clock.external_calendar_written("cal-1");
    assert_eq!(*lock(&clock.changed), Changed::default());
    assert!(clock.external(false).await.is_empty());
    assert_eq!(account.listings(), 2);
}

/// From the start on: what waited for it, what is due by then, and what becomes due.
#[tokio::test(flavor = "multi_thread")]
async fn it_rings_what_is_due_and_plans_anew_with_every_change() {
    let account = Arc::new(Counting::default());
    let held = vec![
        in_minutes(-1, of("due", ItemKind::Event, "cal-2")),
        in_minutes(30, of("later", ItemKind::Event, "cal-2")),
    ];
    let clock = Arc::new(ReminderClock {
        bell: OnceLock::new(),
        ..clock(&account, held, JUST_NOW)
    });
    let bell = Arc::new(Heard::default());
    clock.start(bell.clone(), &tokio::runtime::Handle::current());
    let rang = |expected: &'static str| {
        let bell = &bell;
        async move {
            for _ in 0..200 {
                if bell.0.lock().unwrap().join(" ") == expected {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("{expected} expected, {:?} rang", bell.0.lock().unwrap());
        }
    };
    rang("due").await;
    let now = in_minutes(0, of("new", ItemKind::Task, "list-2"));
    lock(&clock.snapshot).as_mut().unwrap().triggers.push(now);
    clock.changed();
    rang("due new").await;
    // Each once, however often it plans.
    clock.changed();
    tokio::time::sleep(Duration::from_millis(100)).await;
    rang("due new").await;
}
