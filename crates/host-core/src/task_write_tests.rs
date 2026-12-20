//! The one task write path, against the real local store, cache and sync log,
//! with a recording provider and a recording notice.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use cal_core::{
    BusyDetail, NewTask, RecurrenceAnchor, RecurrenceFrequency, RecurrencePlacement, Section, Task,
    TaskList, TaskRecurrence, TaskStatus, TasksFeature,
};
use sync_core::DeviceId;
use tempfile::TempDir;

use super::*;

const ACC: &str = "acc-x";

/// A provider that records what it is asked, and answers an update and a
/// delete as the test says.
struct Provider {
    created: Mutex<Vec<NewTask>>,
    updated: Mutex<Vec<Task>>,
    deleted: Mutex<Vec<String>>,
    update: fn() -> cal_core::Result<()>,
    delete: fn() -> cal_core::Result<()>,
}

impl Provider {
    fn answering(
        update: fn() -> cal_core::Result<()>,
        delete: fn() -> cal_core::Result<()>,
    ) -> Arc<Self> {
        Arc::new(Self {
            created: Mutex::default(),
            updated: Mutex::default(),
            deleted: Mutex::default(),
            update,
            delete,
        })
    }

    fn fine() -> Arc<Self> {
        Self::answering(|| Ok(()), || Ok(()))
    }
}

#[async_trait]
impl TasksFeature for Provider {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(Vec::new())
    }
    async fn get_tasks(&self, _list_id: &str) -> cal_core::Result<Vec<Task>> {
        Ok(Vec::new())
    }
    async fn create_task(&self, list_id: &str, new: NewTask) -> cal_core::Result<Task> {
        self.created.lock().unwrap().push(new.clone());
        let mut task = task("t-new", list_id);
        task.title = new.title;
        Ok(task)
    }
    async fn update_task(&self, task: Task) -> cal_core::Result<Task> {
        self.updated.lock().unwrap().push(task.clone());
        (self.update)().map(|()| task)
    }
    async fn delete_task(&self, task_id: &str) -> cal_core::Result<()> {
        self.deleted.lock().unwrap().push(task_id.to_string());
        (self.delete)()
    }
    async fn list_sections(&self, _list_id: &str) -> cal_core::Result<Vec<Section>> {
        Ok(Vec::new())
    }
}

/// What the host's scheduling heard, in order.
#[derive(Default)]
struct Heard(Mutex<Vec<String>>);

impl TaskWriteNotice for Heard {
    fn external_list_written(&self, list_id: &str) {
        self.0.lock().unwrap().push(format!("written {list_id}"));
    }
    fn changed(&self) {
        self.0.lock().unwrap().push("changed".into());
    }
}

struct Fixture {
    tmp: TempDir,
    db: DbHandle,
    local: LocalAdapter,
    registry: AdapterRegistry,
    cache: CacheStore,
    log: Arc<EventLogWriter>,
    heard: Heard,
}

impl Fixture {
    /// Must run inside a Tokio runtime: the sync log starts its writer task.
    fn new() -> Self {
        let tmp = TempDir::new().unwrap();
        let db = DbHandle::open(tmp.path().join("test.sqlite")).unwrap();
        let local = LocalAdapter::new(db.shared());
        let registry = AdapterRegistry::new(
            Arc::new(plugin_core::PluginManager::new("0.1.0")),
            Arc::new(sync_engine::test_support::FakeSecrets::default()),
        );
        let cache = CacheStore::new(db.clone());
        let log = EventLogWriter::spawn(
            tmp.path().to_path_buf(),
            DeviceId::from_string("device-a".into()),
        );
        Self {
            tmp,
            db,
            local,
            registry,
            cache,
            log,
            heard: Heard::default(),
        }
    }

    fn host(&self) -> TaskWriteHost<'_> {
        TaskWriteHost {
            local: &self.local,
            registry: &self.registry,
            cache: &self.cache,
            event_log: &self.log,
            db: &self.db,
            notice: &self.heard,
        }
    }

    /// An external account of `kind` with `provider` serving `lists`.
    fn account(&self, account: &str, kind: &str, provider: Arc<Provider>, lists: &[&str]) {
        self.db.with_conn(|c| {
            c.execute(
                "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
                 VALUES (?1, ?2, 'Work', '{}', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
                rusqlite::params![account, kind],
            )
            .unwrap();
        });
        self.registry
            .register_host_adapter(account, None, Some(provider as Arc<dyn TasksFeature>));
        for list in lists {
            self.registry.note_task_list_route(list, account);
        }
    }

    fn local_list(&self, name: &str) -> String {
        self.local
            .create_task_list(name, None, None, None, None)
            .unwrap()
            .id
    }

    fn heard(&self) -> Vec<String> {
        self.heard.0.lock().unwrap().clone()
    }

    /// Everything the sync log holds once it wrote all it was given.
    async fn logged(&self) -> String {
        assert!(self.log.flush().await, "the event-log writer stopped");
        let pending = self.tmp.path().join("sync").join("log").join("pending");
        let Ok(dir) = std::fs::read_dir(&pending) else {
            return String::new();
        };
        dir.map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
            .collect()
    }
}

fn task(id: &str, list_id: &str) -> Task {
    serde_json::from_value(serde_json::json!({
        "id": id, "list_id": list_id, "title": "Bins out", "description": null,
        "status": "open", "priority": "medium", "scheduled_date": "2026-12-14",
        "scheduled_time": null, "scheduled_end_time": null, "deadline_date": null,
        "deadline_time": null, "recurrence": null, "resurface_date": null,
        "series_id": null, "parent_id": null, "section_id": null, "color_label": null,
        "reminders": [], "sound": null, "deadline_reminder_days": null,
        "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T00:00:00Z",
        "completed_at": null, "etag": null
    }))
    .unwrap()
}

fn new_task(recurrence: Option<TaskRecurrence>) -> NewTask {
    let mut new: NewTask = serde_json::from_value(serde_json::json!({
        "title": "Bins out", "description": null, "status": "open", "priority": "medium",
        "scheduled_date": "2026-12-14", "scheduled_time": null, "deadline_date": null,
        "deadline_time": null, "recurrence": null, "parent_id": null, "color_label": null,
        "reminders": [], "sound": null
    }))
    .unwrap();
    new.recurrence = recurrence;
    new
}

fn weekly() -> TaskRecurrence {
    TaskRecurrence {
        frequency: RecurrenceFrequency::Weekly,
        interval: 1,
        day_of_week: None,
        day_of_month: None,
        end: None,
        anchor: RecurrenceAnchor::FromDate,
        placement: RecurrencePlacement::Schedule,
        fixed_dates: None,
    }
}

/// A repeat no provider holds: the next turn counts from the completion.
fn on_demand() -> TaskRecurrence {
    TaskRecurrence {
        anchor: RecurrenceAnchor::FromCompletion,
        ..weekly()
    }
}

fn completed(mut task: Task) -> Task {
    task.status = TaskStatus::Completed;
    task.completed_at = Some(chrono::Utc::now());
    task
}

/// A move between two local lists that completes a recurring task sends its
/// next turn to the other devices, as an edit in place does: before, the
/// move dropped the spawned row's `task.created`.
#[tokio::test]
async fn a_local_move_that_completes_a_recurring_task_logs_its_next_turn() {
    let f = Fixture::new();
    let (from, to) = (f.local_list("Home"), f.local_list("Garden"));
    let original = f
        .local
        .create_task_sync(&from, new_task(Some(weekly())))
        .unwrap();
    let mut done = completed(original);
    done.list_id = to.clone();

    let saved = update_task(&f.host(), done, Some(from)).await.unwrap();

    assert_eq!(saved.list_id, to);
    let text = f.logged().await;
    assert_eq!(text.matches("task.updated").count(), 1, "{text}");
    assert_eq!(
        text.matches("task.created").count(),
        1,
        "the next turn: {text}"
    );
    assert_eq!(f.heard(), ["changed"]);
}

/// A move from a local list sends the original's deletion to the other
/// devices only where the delete went through: one that failed left the
/// original standing here.
#[tokio::test]
async fn a_local_original_is_logged_deleted_only_where_its_delete_went_through() {
    for stands in [true, false] {
        let f = Fixture::new();
        f.account(ACC, "caldav", Provider::fine(), &["L2"]);
        let from = f.local_list("Home");
        let original = if stands {
            f.local.create_task_sync(&from, new_task(None)).unwrap()
        } else {
            task("t-gone", &from)
        };
        let mut moved = original;
        moved.list_id = "L2".into();

        let saved = update_task(&f.host(), moved, Some(from)).await.unwrap();

        assert_eq!(saved.id, "t-new");
        assert_eq!(saved.original_left_in, None);
        let text = f.logged().await;
        assert_eq!(
            text.matches("task.deleted").count(),
            usize::from(stands),
            "stands {stands}: {text}"
        );
        assert_eq!(text.matches("task.created").count(), 0, "{text}");
    }
}

/// A move between external lists: the cache drops the original only where
/// its delete went through. Where it failed, the original may still stand and
/// the list is read again; a busy provider that kept it is named on the row
/// (decision 277).
#[tokio::test]
async fn the_cache_drops_a_moved_original_only_where_its_delete_went_through() {
    let cases: [(fn() -> cal_core::Result<()>, bool, Option<&str>); 3] = [
        (|| Ok(()), false, None),
        (|| Err(cal_core::Error::Network("reset".into())), true, None),
        (
            || {
                Err(cal_core::Error::provider_busy(
                    BusyDetail::TooManyRequests,
                    cal_core::BusyReach::Account,
                ))
            },
            true,
            Some("L1"),
        ),
    ];
    for (delete, cached_after, left_in) in cases {
        let f = Fixture::new();
        let provider = Provider::answering(|| Ok(()), delete);
        f.account(ACC, "caldav", provider.clone(), &["L1", "L2"]);
        f.cache
            .replace_list_tasks(ACC, "L1", &[task("t-old", "L1")])
            .unwrap();
        let mut moved = task("t-old", "L1");
        moved.list_id = "L2".into();
        let read_before = f.cache.refresh_generation(ACC, SyncScope::Tasks, "L1");

        let saved = update_task(&f.host(), moved, Some("L1".into()))
            .await
            .unwrap();

        assert_eq!(*provider.deleted.lock().unwrap(), ["t-old"]);
        assert_eq!(saved.original_left_in.as_deref(), left_in);
        let cached = f.cache.read_tasks(ACC, "L1").unwrap();
        assert_eq!(
            cached.iter().any(|t| t.id == "t-old"),
            cached_after,
            "left in {left_in:?}: {cached:?}"
        );
        assert!(
            f.cache.refresh_generation(ACC, SyncScope::Tasks, "L1") > read_before,
            "the source list is read again, left in {left_in:?}"
        );
        assert_eq!(f.heard(), ["written L2", "written L1", "changed"]);
        assert_eq!(f.logged().await, "", "an external move logs nothing");
    }
}

/// An edit on an external list: the provider gets it with a series id where
/// the repeat needs one, the cache shows it at once, and the scheduling hears
/// of the list, after a failed save too.
#[tokio::test]
async fn an_external_edit_reaches_the_provider_the_cache_and_the_notice() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.account(ACC, "caldav", provider.clone(), &["L1"]);
    // The list the editor read the task from is cached.
    f.cache
        .replace_list_tasks(ACC, "L1", &[task("t-1", "L1")])
        .unwrap();
    let mut edit = task("t-1", "L1");
    edit.title = "Bins out, both".into();
    edit.recurrence = Some(on_demand());

    let saved = update_task(&f.host(), edit, None).await.unwrap();

    let sent = provider.updated.lock().unwrap()[0].clone();
    assert!(sent.series_id.is_some(), "the spawner dedups on it");
    assert_eq!(saved.series_id, sent.series_id);
    let cached = f.cache.read_tasks(ACC, "L1").unwrap();
    assert_eq!(cached.len(), 1);
    assert_eq!(cached[0].title, "Bins out, both");
    assert_eq!(f.heard(), ["written L1", "changed"]);

    let f = Fixture::new();
    let provider = Provider::answering(|| Err(cal_core::Error::Network("reset".into())), || Ok(()));
    f.account(ACC, "caldav", provider, &["L1"]);
    let err = update_task(&f.host(), task("t-1", "L1"), None)
        .await
        .unwrap_err();
    assert!(matches!(err, cal_core::Error::Network(_)), "{err:?}");
    assert_eq!(f.heard(), ["written L1", "changed"]);
    assert_eq!(f.logged().await, "", "an external edit logs nothing");
}

/// Completing a native recurring task leaves a record of the turn at the
/// provider, except in the phone's own reminder store, which recurs by
/// itself: a record there would be a second reminder.
#[tokio::test]
async fn the_phone_reminder_store_gets_no_recurrence_step() {
    for (kind, records) in [
        ("caldav", 1),
        (crate::builtin_adapters::device_calendar_kind(), 0),
    ] {
        let f = Fixture::new();
        let provider = Provider::fine();
        f.account(ACC, kind, provider.clone(), &["L1"]);
        let mut done = completed(task("t-1", "L1"));
        done.recurrence = Some(weekly());

        update_task(&f.host(), done, None).await.unwrap();

        assert_eq!(provider.created.lock().unwrap().len(), records, "{kind}");
    }
}

/// A list no live adapter serves — its account removed while the editor was
/// open — is not found, for an edit and for a move to it, in words the
/// desktop hands on (the phone keeps only the kind until stage 2-3).
#[tokio::test]
async fn a_list_no_adapter_serves_is_not_found() {
    let f = Fixture::new();
    f.registry.note_task_list_route("L9", "acc-gone");
    let from = f.local_list("Home");
    let original = f.local.create_task_sync(&from, new_task(None)).unwrap();
    let mut moved = original.clone();
    moved.list_id = "L9".into();

    for (edit, previous) in [(task("t-1", "L9"), None), (moved, Some(from))] {
        let err = update_task(&f.host(), edit, previous).await.unwrap_err();
        match err {
            cal_core::Error::NotFound(message) => {
                assert_eq!(message, "task list 'L9' is not routable")
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(
        f.local.get_task_by_id(&original.id).unwrap().is_some(),
        "nothing moved"
    );
    assert_eq!(f.logged().await, "");
}
