//! The one task write path, against the real local store, cache and sync log,
//! with a recording provider and a recording notice.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use cal_core::operation::OperationState;
use cal_core::{
    BusyDetail, NewTask, OriginalDeletion, OriginalLeft, RecurrenceAnchor, RecurrenceFrequency,
    RecurrencePlacement, Section, Task, TaskList, TaskRecurrence, TaskStatus, TasksFeature,
};

use super::*;
use crate::write_fixture::{spoken, Store};

const ACC: &str = "acc-x";

/// A provider that records what it is asked, and answers an update and a
/// delete as the test says.
struct Provider {
    created: Mutex<Vec<NewTask>>,
    updated: Mutex<Vec<Task>>,
    deleted: Mutex<Vec<String>>,
    /// The next copy does not get through.
    create_fails: Mutex<Option<Error>>,
    update: fn() -> cal_core::Result<()>,
    delete: fn() -> cal_core::Result<()>,
    /// This happens while an update is under way.
    meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Provider {
    fn answering(
        update: fn() -> cal_core::Result<()>,
        delete: fn() -> cal_core::Result<()>,
    ) -> Arc<Self> {
        Arc::new(Self {
            created: Mutex::default(),
            create_fails: Mutex::default(),
            updated: Mutex::default(),
            deleted: Mutex::default(),
            update,
            delete,
            meanwhile: Mutex::default(),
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
    /// The answer takes a while.
    async fn create_task(&self, list_id: &str, new: NewTask) -> cal_core::Result<Task> {
        self.created.lock().unwrap().push(new.clone());
        tokio::task::yield_now().await;
        if let Some(err) = self.create_fails.lock().unwrap().take() {
            return Err(err);
        }
        let mut task = task("t-new", list_id);
        task.title = new.title;
        Ok(task)
    }
    /// A repeating task goes on to its next turn as it is completed.
    async fn update_task(&self, mut task: Task) -> cal_core::Result<Task> {
        self.updated.lock().unwrap().push(task.clone());
        let happens = self.meanwhile.lock().unwrap().take();
        if let Some(happens) = happens {
            happens();
        }
        if task.recurrence == Some(weekly()) && task.status == TaskStatus::Completed {
            task.status = TaskStatus::Open;
            task.completed_at = None;
            task.scheduled_date = task.scheduled_date.map(|day| day + chrono::Days::new(7));
        }
        (self.update)().map(|()| task)
    }
    async fn delete_task(&self, task: &cal_core::ItemRef) -> cal_core::Result<()> {
        let task_id = task.id.as_str();
        self.deleted.lock().unwrap().push(task_id.to_string());
        (self.delete)()
    }
    async fn list_sections(&self, _list_id: &str) -> cal_core::Result<Vec<Section>> {
        Ok(Vec::new())
    }
}

struct Fixture {
    store: Store,
}

impl std::ops::Deref for Fixture {
    type Target = Store;
    fn deref(&self) -> &Store {
        &self.store
    }
}

impl Fixture {
    /// Must run inside a Tokio runtime ([`Store::new`]).
    fn new() -> Self {
        Self {
            store: Store::new(),
        }
    }

    fn host(&self) -> TaskWriteHost<'_> {
        TaskWriteHost {
            db: &self.store.db,
            local: &self.local,
            registry: &self.registry,
            cache: &self.cache,
            event_log: &self.log,
            operations: &self.operations,
            notice: &self.heard,
        }
    }

    fn local_list(&self, name: &str) -> String {
        self.local
            .create_task_list(name, None, None, None, None)
            .unwrap()
            .id
    }

    fn heard(&self) -> Vec<String> {
        self.heard.take()
    }

    /// How many changes wait, or say how they ended.
    fn kept(&self) -> usize {
        self.db
            .with_conn(|c| c.query_row("SELECT COUNT(*) FROM write_operations", [], |r| r.get(0)))
            .unwrap()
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

/// Save `task` from a surface that shows what the store has now, in the list
/// `previous_list_id` where it moves from there.
async fn update_task(
    host: &TaskWriteHost<'_>,
    task: Task,
    previous_list_id: Option<String>,
    may_wait: bool,
) -> cal_core::Result<Task> {
    super::update_task(host, save_of(host, task, previous_list_id, may_wait)).await
}

/// `task` of a list of this device put on `day`, as it is shown there.
async fn put_on(host: &TaskWriteHost<'_>, task: Task, day: Option<chrono::NaiveDate>) -> Task {
    let save = TaskSave {
        task: Task {
            scheduled_date: day,
            ..task.clone()
        },
        before: task,
        may_wait: false,
        by: SavedBy::You,
    };
    super::update_task(host, save).await.unwrap()
}

/// The save of `task` made by `by`.
async fn update_by(host: &TaskWriteHost<'_>, by: SavedBy, task: Task) -> cal_core::Result<Task> {
    let save = save_of(host, task, None, true);
    super::update_task(host, TaskSave { by, ..save }).await
}

fn save_of(
    host: &TaskWriteHost<'_>,
    task: Task,
    previous_list_id: Option<String>,
    may_wait: bool,
) -> TaskSave {
    let list = previous_list_id.as_ref().unwrap_or(&task.list_id);
    let rows = host.cache.shown_tasks(&host.account_of(list), list);
    let shown = rows.unwrap().into_iter().find(|row| row.id == task.id);
    let kept = || host.local.get_task_by_id(&task.id).unwrap();
    TaskSave {
        before: shown.or_else(kept).unwrap_or_else(|| Task {
            list_id: list.clone(),
            ..task.clone()
        }),
        task,
        may_wait,
        by: SavedBy::You,
    }
}

fn completed(mut task: Task) -> Task {
    task.status = TaskStatus::Completed;
    task.completed_at = Some(chrono::Utc::now());
    task
}

/// Its editor stood open while the day began, or while another device changed it.
#[tokio::test]
async fn a_save_leaves_what_a_local_task_became_meanwhile() {
    let f = Fixture::new();
    let home = f.local_list("Home");
    let on = |day| chrono::NaiveDate::from_ymd_opt(2026, 12, day);
    let opened = f.local.create_task_sync(&home, new_task(None)).unwrap();
    put_on(&f.host(), opened.clone(), on(29)).await;

    let save = TaskSave {
        task: Task {
            title: "Bins in".into(),
            ..opened.clone()
        },
        before: opened,
        may_wait: false,
        by: SavedBy::You,
    };
    let saved = super::update_task(&f.host(), save).await.unwrap();
    assert_eq!(
        (saved.title.as_str(), saved.scheduled_date),
        ("Bins in", on(29))
    );
    let kept = f.local.get_task_by_id(&saved.id).unwrap().unwrap();
    assert_eq!((kept.title, kept.scheduled_date), (saved.title, on(29)));
}

/// A task that was carried over comes back as if it had been done on its own day. Its
/// editor chooses the day it counts from.
#[tokio::test]
async fn a_task_that_was_carried_over_counts_from_its_own_day() {
    let f = Fixture::new();
    let home = f.local_list("Home");
    let on = |day| chrono::NaiveDate::from_ymd_opt(2099, 8, day);
    let fortnightly = cal_core::TaskRecurrence {
        interval: 2,
        ..weekly()
    };
    for (chosen, next) in [(None, 21), (Some(12), 26)] {
        let new = NewTask {
            scheduled_date: on(7),
            ..new_task(Some(fortnightly.clone()))
        };
        let made = create_task(&f.host(), &home, new, Asked::default()).await;
        let made = made.unwrap();
        let mut task = put_on(&f.host(), made, on(10)).await;
        let kept = f.local.get_task_by_id(&task.id).unwrap().unwrap();
        let from_friday = cal_core::MovedFrom {
            scheduled: Some(cal_core::MovedDay {
                from: on(7),
                to: on(10),
                due: None,
            }),
            deadline: None,
        };
        assert_eq!(
            (task.moved_from, kept.moved_from),
            (from_friday, from_friday)
        );

        let edited = Task {
            title: "Bins".into(),
            scheduled_date: chosen.map_or(on(10), on),
            ..task.clone()
        };
        let edit = crate::task_edit::TaskEdit {
            task,
            edited,
            status_chosen: false,
            without_times: false,
            days_only_moved: false,
            subtasks: Vec::new(),
            today: on(10).unwrap(),
        };
        let saved = crate::task_edit::save_task(&f.host(), edit).await.unwrap();
        task = saved.there.rows[0].task.clone();
        let from = chosen.map_or(from_friday, |_| cal_core::MovedFrom::default());
        assert_eq!(task.moved_from, from);

        update_task(&f.host(), completed(task), None, false)
            .await
            .unwrap();
        let rows = f.local.get_tasks(&home).await.unwrap();
        let open = rows.iter().filter(|row| row.status == TaskStatus::Open);
        let days: Vec<_> = open
            .map(|row| (row.scheduled_date, row.moved_from))
            .collect();
        assert_eq!(days, [(on(next), Default::default())]);
        for row in rows {
            f.local.delete_task_sync(&row.id).unwrap();
        }
    }
}

/// Done by mistake and sent back to the backlog, it is as if it had been sent there before:
/// its repeat goes on from the day it had.
#[tokio::test]
async fn a_done_task_sent_back_keeps_its_turn() {
    let f = Fixture::new();
    let home = f.local_list("Home");
    let on = |day| chrono::NaiveDate::from_ymd_opt(2099, 8, day);
    let new = || NewTask {
        scheduled_date: on(7),
        ..new_task(Some(weekly()))
    };
    let made = create_task(&f.host(), &home, new(), Asked::default()).await;
    let sent_back = put_on(&f.host(), made.unwrap(), None).await;
    assert_ne!(sent_back.moved_from, Default::default());

    let made = create_task(&f.host(), &home, new(), Asked::default()).await;
    let done = update_task(&f.host(), completed(made.unwrap()), None, false).await;
    let done = done.unwrap();
    let open = Task {
        status: TaskStatus::Open,
        completed_at: None,
        scheduled_date: None,
        ..done.clone()
    };
    let edit = crate::task_edit::TaskEdit::of(done, open, on(8).unwrap());
    let saved = crate::task_edit::save_task(&f.host(), edit).await.unwrap();
    assert_eq!(saved.there.rows[0].task.moved_from, sent_back.moved_from);
}

/// Taken off the planned day in its editor, it has none it was moved from.
#[tokio::test]
async fn a_task_without_a_day_was_moved_from_none() {
    let f = Fixture::new();
    let home = f.local_list("Home");
    let on = |day| chrono::NaiveDate::from_ymd_opt(2099, 8, day);
    let new = NewTask {
        scheduled_date: on(7),
        ..new_task(Some(weekly()))
    };
    let made = create_task(&f.host(), &home, new, Asked::default()).await;
    let task = put_on(&f.host(), made.unwrap(), on(8)).await;
    assert_ne!(task.moved_from, Default::default());
    let edit = crate::task_edit::TaskEdit {
        edited: Task {
            scheduled_date: None,
            ..task.clone()
        },
        task,
        status_chosen: false,
        without_times: false,
        days_only_moved: false,
        subtasks: Vec::new(),
        today: on(8).unwrap(),
    };
    let saved = crate::task_edit::save_task(&f.host(), edit).await.unwrap();
    let task = &saved.there.rows[0].task;
    assert_eq!(
        (task.scheduled_date, task.moved_from),
        (None, Default::default())
    );
}

/// A new task of a local list is told to the other devices. One of an external list its
/// provider brings them; the list is read again, whether the create went out, was refused, or
/// waits because it may have landed.
#[tokio::test]
async fn a_new_task_is_told_or_read_again() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L1"]);
    let home = f.local_list("Home");
    let made = create_task(&f.host(), &home, new_task(None), Asked::default())
        .await
        .unwrap();
    assert_eq!(f.told().await, [format!("task.created {}", made.id)]);
    assert_eq!(f.heard(), ["changed"]);

    let read = || f.cache.refresh_generation(ACC, SyncScope::Tasks, "L1");
    let lost = Some(Error::Network("reset".into()));
    for (fails, waits) in [(None, false), (read_only().err(), false), (lost, true)] {
        let (before, refused) = (read(), fails.is_some() && !waits);
        *provider.create_fails.lock().unwrap() = fails;
        let made = create_task(&f.host(), "L1", new_task(None), Asked::default()).await;
        assert_eq!(made.is_err(), refused);
        assert_eq!(made.is_ok_and(|made| made.pending.is_some()), waits);
        assert!(read() > before);
        assert_eq!(f.heard(), ["written L1", "changed"]);
    }
    assert_eq!(f.told().await.len(), 1);
}

/// Siri's request is asked for again where Aperio ended before it was off Siri's list. The
/// second try goes nowhere, also where it falls back to one of Aperio's own lists.
#[tokio::test]
async fn a_spoken_task_of_an_own_list_is_created_once() {
    let f = Fixture::new();
    let (home, garden) = (f.local_list("Home"), f.local_list("Garden"));
    for list in [&home, &home, &garden] {
        create_task(&f.host(), list, new_task(None), spoken())
            .await
            .unwrap();
    }
    assert_eq!(f.told().await.len(), 1);
}

/// Of the new tasks of an external list only one that Aperio brings back itself names its
/// series, so that no two devices bring it back. One that names it already keeps it.
#[tokio::test]
async fn a_new_task_that_aperio_brings_back_names_its_series() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L1"]);
    let named = |new: NewTask| async {
        create_task(&f.host(), "L1", new, Asked::default())
            .await
            .unwrap();
        provider.created.lock().unwrap().pop().unwrap().series_id
    };
    assert_eq!(named(new_task(None)).await, None);
    assert_eq!(named(new_task(Some(weekly()))).await, None);
    assert!(named(new_task(Some(on_demand()))).await.is_some());
    let known = NewTask {
        series_id: Some("s-1".into()),
        ..new_task(Some(on_demand()))
    };
    assert_eq!(named(known).await.as_deref(), Some("s-1"));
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

    let saved = update_task(&f.host(), done, Some(from), false)
        .await
        .unwrap();

    assert_eq!(saved.list_id, to);
    let text = f.log_text().await;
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
        f.task_account(ACC, "server", Provider::fine(), &["L2"]);
        let from = f.local_list("Home");
        let original = if stands {
            f.local.create_task_sync(&from, new_task(None)).unwrap()
        } else {
            task("t-gone", &from)
        };
        let mut moved = original;
        moved.list_id = "L2".into();

        let saved = update_task(&f.host(), moved, Some(from), false)
            .await
            .unwrap();

        assert_eq!(saved.id, "t-new");
        assert_eq!(saved.original_left_in, None);
        let text = f.log_text().await;
        assert_eq!(
            text.matches("task.deleted").count(),
            usize::from(stands),
            "stands {stands}: {text}"
        );
        assert_eq!(text.matches("task.created").count(), 0, "{text}");
    }
}

/// A move from a local list whose original cannot be deleted says so, and tells no other
/// device that it is gone.
#[tokio::test]
async fn a_local_original_that_stays_is_not_told_as_deleted() {
    let f = Fixture::new();
    f.task_account(ACC, "server", Provider::fine(), &["L2"]);
    let from = f.local_list("Home");
    let mut moved = f.local.create_task_sync(&from, new_task(None)).unwrap();
    moved.list_id = "L2".into();
    let refuses = "CREATE TRIGGER stays BEFORE DELETE ON tasks
                   BEGIN SELECT RAISE(ABORT, 'no'); END";
    let shared = f.db.shared();
    shared.lock().unwrap().execute_batch(refuses).unwrap();
    let saved = update_task(&f.host(), moved, Some(from.clone()), false)
        .await
        .unwrap();
    assert_eq!(
        saved.original_left_in,
        left(&from, OriginalDeletion::Failed)
    );
    assert_eq!(f.log_text().await, "");
    assert_eq!(f.heard(), ["written L2", "changed"]);
}

fn left(list: &str, deletion: OriginalDeletion) -> Option<OriginalLeft> {
    Some(OriginalLeft {
        container: list.into(),
        deletion,
    })
}

fn unanswered() -> cal_core::Result<()> {
    Err(Error::Network("reset".into()))
}

/// Move `t-old` of the list `L1` to `L2`.
async fn moves(f: &Fixture) -> Task {
    let mut moved = task("t-old", "L1");
    moved.list_id = "L2".into();
    let from = Some("L1".into());
    update_task(&f.host(), moved, from, false).await.unwrap()
}

/// A task stands in its new list, and its original could not be deleted: Aperio does that
/// itself, as soon as the provider takes it. What it turned down stays in the list of
/// changes. The move says which it is, and a held account is not even asked.
#[tokio::test]
async fn an_original_that_stays_is_deleted_later() {
    let (waits, no) = (OriginalDeletion::Waits, OriginalDeletion::Refused);
    let (waiting, refusal) = (OperationState::Waiting, OperationState::Refused);
    type Answer = fn() -> cal_core::Result<()>;
    let cases: [(Answer, bool, Option<(OriginalDeletion, OperationState)>); 5] = [
        (|| Ok(()), false, None),
        (busy, false, Some((waits, waiting))),
        (unanswered, false, Some((waits, waiting))),
        (read_only, false, Some((no, refusal))),
        (|| Ok(()), true, Some((waits, waiting))),
    ];
    for (delete, held, stays) in cases {
        let f = Fixture::new();
        let provider = Provider::answering(|| Ok(()), delete);
        f.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
        f.cache
            .replace_list_tasks(ACC, "L1", &[task("t-old", "L1")])
            .unwrap();
        f.operations.pause(ACC, held).unwrap();
        f.heard();
        let saved = moves(&f).await;
        let expected = stays.and_then(|(deletion, _)| left("L1", deletion));
        assert_eq!(saved.original_left_in, expected);
        assert_eq!(provider.deleted.lock().unwrap().len(), usize::from(!held));
        let listed = f.operations.list().unwrap().changes;
        let listed: Vec<_> = listed.iter().map(|c| (c.of_a_move, c.state)).collect();
        let state = stays.map(|(_, state)| (true, state));
        assert_eq!(listed, Vec::from_iter(state));
        // The move itself says what became of it.
        assert_eq!(f.operations.news().unwrap().len(), 0);
        let cached = f.cache.read_tasks(ACC, "L1").unwrap();
        assert_eq!(cached.len(), usize::from(stays.is_some()));
        assert_eq!(f.heard(), ["written L2", "written L1", "changed"]);
        assert_eq!(f.log_text().await, "", "an external move logs nothing");
    }
}

/// Nothing waits of an original that is not cached, as nothing would tell later which it
/// is: it is named, and its list is read again.
#[tokio::test]
async fn an_original_nobody_knows_is_only_named() {
    type Answer = fn() -> cal_core::Result<()>;
    let cases: [(Answer, Option<OriginalDeletion>); 3] = [
        (|| Err(Error::NotFound("404".into())), None),
        (busy, Some(OriginalDeletion::Busy)),
        (unanswered, Some(OriginalDeletion::Failed)),
    ];
    for (delete, deletion) in cases {
        let f = Fixture::new();
        let provider = Provider::answering(|| Ok(()), delete);
        f.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
        let read = || f.cache.refresh_generation(ACC, SyncScope::Tasks, "L1");
        let before = read();
        let saved = moves(&f).await;
        assert_eq!(*provider.deleted.lock().unwrap(), ["t-old"]);
        let expected = deletion.and_then(|deletion| left("L1", deletion));
        assert_eq!(saved.original_left_in, expected);
        assert!(f.operations.list().unwrap().changes.is_empty());
        assert!(deletion.is_none() || read() > before);
        assert_eq!(f.heard(), ["written L2", "written L1", "changed"]);
    }
}

/// An edit on an external list: the provider gets it with a series id where
/// the repeat needs one, the cache shows it at once, and the scheduling hears
/// of the list, after a failed save too.
#[tokio::test]
async fn an_external_edit_reaches_the_provider_the_cache_and_the_notice() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L1"]);
    // The list the editor read the task from is cached.
    f.cache
        .replace_list_tasks(ACC, "L1", &[task("t-1", "L1")])
        .unwrap();
    let mut edit = task("t-1", "L1");
    edit.title = "Bins out, both".into();
    edit.recurrence = Some(on_demand());

    let saved = update_task(&f.host(), edit, None, false).await.unwrap();

    let sent = provider.updated.lock().unwrap()[0].clone();
    assert!(sent.series_id.is_some(), "the spawner dedups on it");
    assert_eq!(saved.series_id, sent.series_id);
    let cached = f.cache.read_tasks(ACC, "L1").unwrap();
    assert_eq!(cached.len(), 1);
    assert_eq!(cached[0].title, "Bins out, both");
    assert_eq!(f.heard(), ["written L1", "changed"]);

    let f = Fixture::new();
    let provider = Provider::answering(|| Err(cal_core::Error::Network("reset".into())), || Ok(()));
    f.task_account(ACC, "server", provider, &["L1"]);
    let err = update_task(&f.host(), task("t-1", "L1"), None, false)
        .await
        .unwrap_err();
    assert!(matches!(err, cal_core::Error::Network(_)), "{err:?}");
    assert_eq!(f.heard(), ["written L1", "changed"]);
    assert_eq!(f.log_text().await, "", "an external edit logs nothing");
}

/// Completing a native recurring task leaves a record of the turn at the
/// provider, except in the phone's own reminder store, which recurs by
/// itself: a record there would be a second reminder.
#[tokio::test]
async fn the_phone_reminder_store_gets_no_recurrence_step() {
    for (kind, records) in [
        ("server", 1),
        (crate::builtin_adapters::device_calendar_kind(), 0),
    ] {
        let f = Fixture::new();
        let provider = Provider::fine();
        f.task_account(ACC, kind, provider.clone(), &["L1"]);
        let mut open = task("t-1", "L1");
        open.recurrence = Some(weekly());
        let rows = std::slice::from_ref(&open);
        f.cache.replace_list_tasks(ACC, "L1", rows).unwrap();

        update_task(&f.host(), completed(open), None, false)
            .await
            .unwrap();

        assert_eq!(provider.created.lock().unwrap().len(), records, "{kind}");
    }
}

/// The phone's own reminders: its app changes one at any time, and a save made from an older
/// state of it is turned away.
struct Phone {
    stands: Mutex<Task>,
}

#[async_trait]
impl TasksFeature for Phone {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(Vec::new())
    }
    async fn get_tasks(&self, _list_id: &str) -> cal_core::Result<Vec<Task>> {
        Ok(vec![self.stands.lock().unwrap().clone()])
    }
    async fn create_task(&self, _list_id: &str, _new: NewTask) -> cal_core::Result<Task> {
        unreachable!("nothing is made")
    }
    async fn update_task(&self, task: Task) -> cal_core::Result<Task> {
        let mut stands = self.stands.lock().unwrap();
        if task.etag != stands.etag {
            return Err(Error::Conflict("changed since".into()));
        }
        *stands = Task {
            etag: Some("saved".into()),
            ..task
        };
        Ok(stands.clone())
    }
    async fn delete_task(&self, _task: &cal_core::ItemRef) -> cal_core::Result<()> {
        unreachable!("nothing is deleted")
    }
}

/// A check-off of a reminder that was renamed in the phone's own app since Aperio read it
/// arrives, and the new name stays: nobody may be there to do it again.
#[tokio::test]
async fn a_reminder_changed_in_the_phones_app_is_checked_off_all_the_same() {
    let f = Fixture::new();
    let old = Task {
        etag: Some("old".into()),
        ..task("t-1", "L1")
    };
    let phone = Arc::new(Phone {
        stands: Mutex::new(Task {
            title: "Renamed".into(),
            etag: Some("new".into()),
            ..old.clone()
        }),
    });
    let device = crate::builtin_adapters::device_calendar_kind();
    f.task_account(ACC, device, phone.clone(), &["L1"]);
    let rows = std::slice::from_ref(&old);
    f.cache.replace_list_tasks(ACC, "L1", rows).unwrap();

    let saved = update_task(&f.host(), completed(old), None, true).await;
    assert_eq!(saved.unwrap().status, TaskStatus::Completed);
    let stands = phone.stands.lock().unwrap().clone();
    assert_eq!(stands.status, TaskStatus::Completed);
    assert_eq!(stands.title, "Renamed");
    let shown = f.cache.read_tasks(ACC, "L1").unwrap();
    assert_eq!(shown[0].title, "Renamed");
    assert_eq!(shown[0].status, TaskStatus::Completed);
}

/// A list no live adapter serves — its account removed while the editor was
/// open — is not found, for an edit and for a move to it, in words both
/// shells hand on.
#[tokio::test]
async fn a_list_no_adapter_serves_is_not_found() {
    let f = Fixture::new();
    f.registry.note_task_list_route("L9", "acc-gone");
    let from = f.local_list("Home");
    let original = f.local.create_task_sync(&from, new_task(None)).unwrap();
    let mut moved = original.clone();
    moved.list_id = "L9".into();

    for (edit, previous) in [(task("t-1", "L9"), None), (moved, Some(from))] {
        let err = update_task(&f.host(), edit, previous, false)
            .await
            .unwrap_err();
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
    assert_eq!(f.log_text().await, "");
}

fn busy() -> cal_core::Result<()> {
    Err(cal_core::Error::provider_busy(
        BusyDetail::TooManyRequests,
        cal_core::BusyReach::Account,
    ))
}

/// A save and a deletion the provider cannot take now wait: neither fails, and
/// the scheduling looks again. The phone's own reminder store is at hand at any
/// time: nothing waits for it. What may not wait fails.
#[tokio::test]
async fn a_save_and_a_deletion_wait_where_they_may() {
    use cal_core::operation::PendingMark;
    let device = crate::builtin_adapters::device_calendar_kind();
    let once = ["written L1", "changed"];
    for (kind, may_wait) in [("server", true), ("server", false), (device, true)] {
        for (delete, mark) in [(false, PendingMark::NotSent), (true, PendingMark::Deleting)] {
            let f = Fixture::new();
            f.task_account(ACC, kind, Provider::answering(busy, busy), &["L1"]);
            f.cache
                .replace_list_tasks(ACC, "L1", &[task("t-1", "L1")])
                .unwrap();
            let host = f.host();
            let answer = if delete {
                super::delete_task(&host, "t-1".into(), "L1".into(), may_wait).await
            } else {
                let mut edit = task("t-1", "L1");
                edit.title = "Bins out, both".into();
                update_task(&host, edit, None, may_wait).await.map(Some)
            };
            if may_wait && kind == "server" {
                assert_eq!(answer.unwrap().unwrap().pending, Some(mark));
                assert_eq!(f.kept(), 1);
                // The next one meets a provider that said it is busy.
                assert_eq!(f.heard(), once);
                super::delete_task(&host, "t-1".into(), "L1".into(), true)
                    .await
                    .unwrap();
                assert_eq!(f.kept(), 1);
                assert_eq!(f.heard(), once);
            } else {
                assert!(answer.unwrap_err().is_provider_busy(), "{kind}");
                assert_eq!(f.kept(), 0);
                assert_eq!(f.heard(), once);
            }
        }
    }
}

fn read_only() -> cal_core::Result<()> {
    Err(Error::turned_down(403, "read only").unwrap())
}

/// The states of the changes the list shows.
fn listed(f: &Fixture) -> Vec<OperationState> {
    let changes = f.operations.list().unwrap().changes;
    changes.iter().map(|change| change.state).collect()
}

/// What nobody stands next to and is turned away stays in the list, which says
/// it once, also where the next morning brings the same. What you press is said
/// where you pressed it, and nothing of it is kept.
#[tokio::test]
async fn a_refusal_nobody_was_there_for_stays_in_the_list() {
    let f = Fixture::new();
    f.task_account(ACC, "server", Provider::answering(read_only, busy), &["L1"]);
    let rows = [task("t-1", "L1")];
    f.cache.replace_list_tasks(ACC, "L1", &rows).unwrap();
    let host = f.host();
    let on = |day| {
        let mut edit = task("t-1", "L1");
        edit.scheduled_date = chrono::NaiveDate::from_ymd_opt(2026, 12, day);
        edit
    };
    update_task(&host, on(20), None, true).await.unwrap_err();
    assert_eq!(f.kept(), 0);
    for (day, said) in [(20, 1), (21, 0)] {
        update_by(&host, SavedBy::Aperio, on(day))
            .await
            .unwrap_err();
        assert_eq!(listed(&f), [OperationState::Refused]);
        let news = f.operations.news().unwrap();
        assert_eq!(news.len(), said, "{day}");
    }
    // Another change of the same task is news.
    let mut other = task("t-1", "L1");
    other.title = "Bins out, both".into();
    update_by(&host, SavedBy::Aperio, other).await.unwrap_err();
    assert_eq!(listed(&f), [OperationState::Refused; 2]);
    assert_eq!(f.operations.news().unwrap().len(), 1);
    // The task itself reads as the provider has it.
    let shown = f.cache.shown_tasks(ACC, "L1").unwrap();
    assert_eq!(shown[0].title, "Bins out");
    // It is there too where the save could not have waited, as for the family of a
    // task the widget failed to check off.
    let task = completed(task("t-1", "L1"));
    let save = TaskSave {
        by: SavedBy::Widget,
        ..save_of(&host, task, None, false)
    };
    super::update_task(&host, save).await.unwrap_err();
    assert_eq!(listed(&f), [OperationState::Refused; 3]);
}

/// Somebody else changed the task meanwhile: with nobody next to it the save is
/// laid over that by the queue, not lost.
#[tokio::test]
async fn an_outdated_save_nobody_was_there_for_waits() {
    use cal_core::operation::PendingMark;
    fn outdated() -> cal_core::Result<()> {
        Err(Error::Conflict("412".into()))
    }
    let f = Fixture::new();
    f.task_account(ACC, "server", Provider::answering(outdated, busy), &["L1"]);
    let rows = [task("t-1", "L1")];
    f.cache.replace_list_tasks(ACC, "L1", &rows).unwrap();
    let mut edit = task("t-1", "L1");
    edit.title = "Bins out, both".into();
    let shown = update_by(&f.host(), SavedBy::Aperio, edit).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(listed(&f), [OperationState::Waiting]);
}

/// A check-off nobody stood next to whose status arrived, while another part of
/// it was turned away: its next turn is created once.
#[tokio::test]
async fn a_turn_completed_in_part_with_nobody_there_goes_on_once() {
    use cal_core::operation::{OperationKind, OperationState};
    fn status_stands() -> cal_core::Result<()> {
        Err(Error::turned_down(403, "no right")
            .unwrap()
            .after_landed("assignees"))
    }
    let f = Fixture::new();
    let provider = Provider::answering(status_stands, busy);
    f.task_account(ACC, "server", provider.clone(), &["L1"]);
    let mut open = task("t-1", "L1");
    open.recurrence = Some(on_demand());
    open.series_id = Some("s-1".into());
    f.cache
        .replace_list_tasks(ACC, "L1", &[open.clone()])
        .unwrap();
    update_by(&f.host(), SavedBy::Widget, completed(open))
        .await
        .unwrap_err();
    let kinds: Vec<_> = f.operations.list().unwrap().changes;
    let kinds: Vec<_> = kinds
        .iter()
        .map(|change| (change.kind, change.state))
        .collect();
    assert_eq!(
        kinds,
        [
            (OperationKind::EditTask, OperationState::Refused),
            (OperationKind::NextTurn, OperationState::Waiting),
        ]
    );
    assert_eq!(provider.created.lock().unwrap().len(), 0);
}

/// A save that waited behind one whose answer was lost waits on, until the list
/// says what became of that. The scheduling hears of it.
#[tokio::test]
async fn a_save_behind_a_lost_answer_waits_and_says_so() {
    use cal_core::operation::PendingMark;
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L1"]);
    let rows = [task("t-1", "L1")];
    f.cache.replace_list_tasks(ACC, "L1", &rows).unwrap();
    let mut edit = task("t-1", "L1");
    edit.title = "Bins out, both".into();
    let host = f.host();
    let turn = f.operations.turn(ACC, "t-1").await;
    let (saved, ()) = tokio::join!(update_task(&host, edit, None, true), async {
        f.operations.did(ACC, "t-1", Turns::lost);
        drop(turn);
    });
    let saved = saved.unwrap();
    assert_eq!(saved.pending, Some(PendingMark::Unconfirmed));
    assert_eq!(saved.title, "Bins out, both");
    assert_eq!(provider.updated.lock().unwrap().len(), 0);
    assert_eq!(f.heard(), ["written L1", "changed"]);
}

/// A deletion waits for the save before it, and the task is saved again
/// meanwhile: it is not deleted.
#[tokio::test]
async fn a_deletion_taken_back_before_its_turn_is_not_sent() {
    use cal_core::operation::PendingMark;
    for (changed, mark) in [(true, Some(PendingMark::NotSent)), (false, None)] {
        let f = Fixture::new();
        let provider = Provider::fine();
        f.task_account(ACC, "server", provider.clone(), &["L1"]);
        let rows = [task("t-1", "L1")];
        f.cache.replace_list_tasks(ACC, "L1", &rows).unwrap();
        let mut edit = task("t-1", "L1");
        if changed {
            edit.title = "Bins out, both".into();
        }
        let host = f.host();
        let turn = f.operations.turn(ACC, "t-1").await;
        let (deleted, ()) = tokio::join!(
            super::delete_task(&host, "t-1".into(), "L1".into(), true),
            async {
                update_task(&host, edit, None, true).await.unwrap();
                drop(turn);
            }
        );
        let kept = deleted.unwrap().expect("the task stays");
        assert_eq!(kept.pending, mark);
        assert!(provider.deleted.lock().unwrap().is_empty());
        assert_eq!(f.kept(), usize::from(changed), "the save goes on alone");
    }
}

/// What a row said about its waiting change is no part of the task: it is
/// neither sent nor kept.
#[tokio::test]
async fn the_mark_of_a_waiting_change_is_not_saved() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L1"]);
    let mut edit = task("t-1", "L1");
    edit.pending = Some(cal_core::operation::PendingMark::NotSent);

    let saved = update_task(&f.host(), edit, None, false).await.unwrap();

    assert_eq!(saved.pending, None);
    assert_eq!(provider.updated.lock().unwrap()[0].pending, None);
}

/// A deletion that arrived takes the row out of the cache; one that failed has
/// the list read again; a local one goes to the other devices.
#[tokio::test]
async fn a_deletion_reaches_the_cache_the_sync_log_and_the_notice() {
    let rows = |f: &Fixture| f.cache.read_tasks(ACC, "L1").unwrap().len();
    for (answer, left) in [(Provider::fine(), 0), (Provider::answering(busy, busy), 1)] {
        let f = Fixture::new();
        f.task_account(ACC, "server", answer, &["L1"]);
        f.cache
            .replace_list_tasks(ACC, "L1", &[task("t-1", "L1")])
            .unwrap();
        let read_before = f.cache.refresh_generation(ACC, SyncScope::Tasks, "L1");
        let deleted = super::delete_task(&f.host(), "t-1".into(), "L1".into(), false).await;
        assert_eq!(deleted.is_ok(), left == 0);
        assert_eq!(rows(&f), left);
        assert!(f.cache.refresh_generation(ACC, SyncScope::Tasks, "L1") > read_before);
        assert_eq!(f.heard(), ["written L1", "changed"]);
        assert_eq!(f.log_text().await, "");
    }

    let f = Fixture::new();
    let list = f.local_list("Home");
    let local = f.local.create_task_sync(&list, new_task(None)).unwrap();
    for once in [true, false] {
        let deleted = super::delete_task(&f.host(), local.id.clone(), list.clone(), true).await;
        assert_eq!(deleted.is_ok(), once);
    }
    assert_eq!(f.heard(), ["changed"]);
    assert_eq!(f.log_text().await.matches("task.deleted").count(), 1);
}

/// The copy of a moved task is made from what was shown, so what waited for
/// the original ends with it.
#[tokio::test]
async fn a_move_takes_the_waiting_change_along() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
    f.cache
        .replace_list_tasks(ACC, "L1", &[task("t-1", "L1")])
        .unwrap();
    let mut edit = task("t-1", "L1");
    edit.title = "Bins out, both".into();
    f.operations.pause(ACC, true).unwrap();
    let mut moved = update_task(&f.host(), edit, None, true).await.unwrap();
    assert_eq!(f.kept(), 1);
    f.operations.pause(ACC, false).unwrap();
    moved.list_id = "L2".into();

    update_task(&f.host(), moved, Some("L1".into()), true)
        .await
        .unwrap();

    assert_eq!(provider.created.lock().unwrap()[0].title, "Bins out, both");
    assert_eq!(*provider.deleted.lock().unwrap(), ["t-1"]);
    assert_eq!(f.kept(), 0);
}

/// The copy is made once no other change of the original is on its way: what
/// that one leaves goes along.
#[tokio::test]
async fn a_move_waits_for_the_change_on_its_way() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
    let turn = f.operations.turn(ACC, "t-1").await;
    let host = f.host();
    let moving = update_task(&host, task("t-1", "L2"), Some("L1".into()), false);
    tokio::pin!(moving);
    let soon = std::time::Duration::from_millis(50);
    assert!(tokio::time::timeout(soon, &mut moving).await.is_err());
    assert_eq!(provider.created.lock().unwrap().len(), 0);
    drop(turn);
    moving.await.unwrap();
    assert_eq!(provider.created.lock().unwrap().len(), 1);
}

/// Two presses on the box of a repeating task, at a provider without version
/// tags that goes on to the next turn by itself: one request, one record of the
/// turn. The second press shows the turn that is next.
#[tokio::test]
async fn a_turn_is_completed_once() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "board", provider.clone(), &["L1"]);
    let mut open = task("t-1", "L1");
    open.recurrence = Some(weekly());
    let rows = std::slice::from_ref(&open);
    f.cache.replace_list_tasks(ACC, "L1", rows).unwrap();
    let host = f.host();
    let press = || {
        let save = TaskSave {
            task: completed(open.clone()),
            before: open.clone(),
            may_wait: false,
            by: SavedBy::You,
        };
        super::update_task(&host, save)
    };
    let turn = f.operations.turn(ACC, "t-1").await;
    let (first, second, ()) = tokio::join!(press(), press(), async { drop(turn) });
    let next = chrono::NaiveDate::from_ymd_opt(2026, 12, 21);
    assert_eq!(first.unwrap().scheduled_date, next);
    let shown = second.unwrap();
    assert_eq!((shown.scheduled_date, shown.status), (next, open.status));
    let sent = || {
        let updated = provider.updated.lock().unwrap().len();
        (updated, provider.created.lock().unwrap().len())
    };
    assert_eq!(sent(), (1, 1));

    // From a list that was not read since, too.
    let shown = press().await.unwrap();
    assert_eq!((shown.scheduled_date, shown.status), (next, open.status));
    assert_eq!(sent(), (1, 1));
    // The turn that is next is completed as ever.
    let mut done = completed(open);
    done.scheduled_date = next;
    update_task(&host, done, None, false).await.unwrap();
    assert_eq!(sent(), (2, 2));
}

/// A refresh brings the next turn while the first press is still under way, and
/// the second comes from a view that was not drawn again: nothing is sent for it.
#[tokio::test]
async fn a_press_from_an_old_view_does_not_reach_the_next_turn() {
    let f = Fixture::new();
    f.task_account(ACC, "board", Provider::fine(), &["L1"]);
    let mut open = task("t-1", "L1");
    open.recurrence = Some(weekly());
    let mut next = open.clone();
    next.scheduled_date = chrono::NaiveDate::from_ymd_opt(2026, 12, 21);
    let store = |row: &Task| {
        let rows = std::slice::from_ref(row);
        f.cache.replace_list_tasks(ACC, "L1", rows).unwrap();
    };
    let press = || {
        let done = Next::Edit(Box::new(completed(open.clone())));
        f.operations
            .outside(ACC, "L1", "t-1", done, Some(&open), SavedBy::You)
    };
    store(&open);
    let first = press();
    store(&next);
    let mut second = press();
    f.operations.saved(ACC, "L1", "t-1", Some(&next), first);
    let up = f
        .operations
        .brought_up(completed(open.clone()), &mut second);
    let Err(Stopped::Done(shown)) = up else {
        panic!("its turn is over: {up:?}");
    };
    assert_eq!(*shown, next, "the turn that is next");
}

/// A repeat Aperio keeps itself: a refresh that reads the task as done while the
/// save is under way does not swallow the next turn. One that was done before
/// gets none.
#[tokio::test]
async fn a_refresh_beside_a_check_off_keeps_the_next_turn() {
    for done_before in [false, true] {
        let f = Fixture::new();
        let provider = Provider::fine();
        f.task_account(ACC, "board", provider.clone(), &["L1"]);
        let mut open = task("t-1", "L1");
        open.recurrence = Some(on_demand());
        let done = completed(open.clone());
        let row = if done_before { &done } else { &open };
        f.cache
            .replace_list_tasks(ACC, "L1", std::slice::from_ref(row))
            .unwrap();
        let (cache, read) = (Arc::clone(&f.cache), done.clone());
        *provider.meanwhile.lock().unwrap() = Some(Box::new(move || {
            cache.replace_list_tasks(ACC, "L1", &[read]).unwrap();
        }));
        update_task(&f.host(), done, None, false).await.unwrap();
        let next = provider.created.lock().unwrap().len();
        assert_eq!(next, usize::from(!done_before));
    }
}

/// Somebody else deleted the task already: that is what a deletion wants, and a
/// move is done. What waited for the task ends with it.
#[tokio::test]
async fn a_task_that_is_gone_is_deleted() {
    let gone = || Err(Error::NotFound("404".into()));
    for moves in [false, true] {
        let f = Fixture::new();
        let provider = Provider::answering(|| Ok(()), gone);
        f.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
        f.cache
            .replace_list_tasks(ACC, "L1", &[task("t-1", "L1")])
            .unwrap();
        let mut edit = task("t-1", "L1");
        edit.title = "Bins out, both".into();
        f.operations.pause(ACC, true).unwrap();
        let mut shown = update_task(&f.host(), edit, None, true).await.unwrap();
        assert_eq!(f.kept(), 1);
        f.operations.pause(ACC, false).unwrap();
        if moves {
            shown.list_id = "L2".into();
            let copy = update_task(&f.host(), shown, Some("L1".into()), false)
                .await
                .unwrap();
            assert_eq!(copy.original_left_in, None);
        } else {
            super::delete_task(&f.host(), "t-1".into(), "L1".into(), false)
                .await
                .unwrap();
        }
        assert_eq!(f.kept(), 0);
        assert!(f.cache.read_tasks(ACC, "L1").unwrap().is_empty());
    }
}

/// Dragged to the list once more while the first drag was under way: there is
/// one copy.
#[tokio::test]
async fn a_task_is_moved_once() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
    f.cache
        .replace_list_tasks(ACC, "L1", &[task("t-1", "L1")])
        .unwrap();
    let host = f.host();
    let turn = f.operations.turn(ACC, "t-1").await;
    let moving = || update_task(&host, task("t-1", "L2"), Some("L1".into()), false);
    let (first, second, ()) = tokio::join!(moving(), moving(), async { drop(turn) });
    assert!(first.is_ok());
    assert!(matches!(second, Err(Error::NotFound(_))));
    // Nor by a drag that began before and ends now.
    assert!(matches!(moving().await, Err(Error::NotFound(_))));
    assert_eq!(provider.created.lock().unwrap().len(), 1);
}

/// The same with a task of a local list.
#[tokio::test]
async fn a_local_task_is_moved_once() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L2"]);
    let from = f.local_list("Home");
    let mut moved = f.local.create_task_sync(&from, new_task(None)).unwrap();
    moved.list_id = "L2".into();
    let host = f.host();
    let turn = f.operations.turn(LOCAL_ID, &moved.id).await;
    let moving = || update_task(&host, moved.clone(), Some(from.clone()), false);
    let (first, second, ()) = tokio::join!(moving(), moving(), async { drop(turn) });
    assert!(first.is_ok());
    assert!(matches!(second, Err(Error::NotFound(_))));
    // Nor by a drag that began before and ends now.
    assert!(matches!(moving().await, Err(Error::NotFound(_))));
    assert_eq!(provider.created.lock().unwrap().len(), 1);
}

/// A subtask that is not moved along, or whose copy does not get through, stays in
/// the list, on the other devices too. It went with its parent's row before.
#[tokio::test]
async fn a_moved_local_task_leaves_its_subtasks() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L2"]);
    let from = f.local_list("Home");
    let made = |title: &str, parent: Option<&Task>| {
        let mut new = new_task(None);
        new.title = title.into();
        new.parent_id = parent.map(|parent| parent.id.clone());
        f.local.create_task_sync(&from, new).unwrap()
    };
    let parent = made("Parent", None);
    let child = made("Child", Some(&parent));
    let grandchild = made("Grandchild", Some(&child));
    let host = f.host();
    let moving = |task: &Task| {
        let mut moved = task.clone();
        moved.list_id = "L2".into();
        update_task(&host, moved, Some(from.clone()), false)
    };
    let stands = |task: &Task| f.local.get_task_by_id(&task.id).unwrap();

    moving(&parent).await.unwrap();
    assert!(stands(&parent).is_none());
    assert_eq!(stands(&child).unwrap().parent_id, None);
    assert_eq!(
        stands(&grandchild).unwrap().parent_id,
        Some(child.id.clone())
    );

    *provider.create_fails.lock().unwrap() = busy().err();
    assert!(moving(&child).await.is_err());
    assert!(stands(&child).is_some());

    moving(&child).await.unwrap();
    // A second drag that began before makes no second copy.
    assert!(matches!(moving(&child).await, Err(Error::NotFound(_))));
    assert_eq!(stands(&grandchild).unwrap().parent_id, None);
    assert_eq!(provider.created.lock().unwrap().len(), 3);

    // The other devices hear of a subtask that stays before its parent goes.
    let logged = f.log_text().await;
    let at = |what: &str, id: &str| {
        let line = |line: &&str| line.contains(what) && line.contains(id);
        logged.lines().position(|l| line(&l)).unwrap()
    };
    assert!(at("task.updated", &child.id) < at("task.deleted", &parent.id));
    assert!(at("task.updated", &grandchild.id) < at("task.deleted", &child.id));
}

/// Where the first copy may have got through, the second drag makes none; one
/// that was turned away says nothing.
#[tokio::test]
async fn a_local_task_is_not_moved_again_where_a_copy_may_stand() {
    let lost = Error::Network("timed out".into());
    for (fails, copies) in [(lost, 1), (busy().unwrap_err(), 2)] {
        let f = Fixture::new();
        let provider = Provider::fine();
        *provider.create_fails.lock().unwrap() = Some(fails);
        f.task_account(ACC, "server", provider.clone(), &["L2"]);
        let from = f.local_list("Home");
        let mut moved = f.local.create_task_sync(&from, new_task(None)).unwrap();
        moved.list_id = "L2".into();
        let host = f.host();
        let turn = f.operations.turn(LOCAL_ID, &moved.id).await;
        let moving = || update_task(&host, moved.clone(), Some(from.clone()), false);
        let (first, second, ()) = tokio::join!(moving(), moving(), async { drop(turn) });
        assert!(first.is_err());
        match copies {
            1 => assert!(matches!(second, Err(Error::Conflict(_))), "{second:?}"),
            _ => assert!(second.is_ok(), "{second:?}"),
        }
        assert_eq!(provider.created.lock().unwrap().len(), copies);
        let stands = f.local.get_task_by_id(&moved.id).unwrap().is_some();
        assert_eq!(stands, copies == 1);
    }
}

/// The same with a task of an account, and where its original could not be
/// deleted: it stands in both lists then.
#[tokio::test]
async fn a_task_is_not_moved_again_where_a_copy_may_stand() {
    let lost = Error::Network("timed out".into());
    let fine: fn() -> cal_core::Result<()> = || Ok(());
    for (fails, delete, copies) in [
        (Some(lost), fine, 1),
        (busy().err(), fine, 2),
        (None, busy as fn() -> cal_core::Result<()>, 1),
    ] {
        let f = Fixture::new();
        let provider = Provider::answering(|| Ok(()), delete);
        let copied = fails.is_none();
        *provider.create_fails.lock().unwrap() = fails;
        f.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
        let rows = [task("t-1", "L1")];
        f.cache.replace_list_tasks(ACC, "L1", &rows).unwrap();
        let host = f.host();
        let turn = f.operations.turn(ACC, "t-1").await;
        let moving = || update_task(&host, task("t-1", "L2"), Some("L1".into()), false);
        let (first, second, ()) = tokio::join!(moving(), moving(), async { drop(turn) });
        assert_eq!(first.is_ok(), copied);
        match copies {
            1 => assert!(matches!(second, Err(Error::Conflict(_))), "{second:?}"),
            _ => assert!(second.is_ok(), "{second:?}"),
        }
        assert_eq!(provider.created.lock().unwrap().len(), copies);
    }
}

/// What you do to a local task while it goes to a provider is not lost without a
/// word: the task is gone from here by then.
#[tokio::test]
async fn a_local_task_that_is_being_moved_takes_no_change() {
    let f = Fixture::new();
    let provider = Provider::fine();
    f.task_account(ACC, "server", provider.clone(), &["L2"]);
    let from = f.local_list("Home");
    let edit = f.local.create_task_sync(&from, new_task(None)).unwrap();
    let mut moved = edit.clone();
    moved.list_id = "L2".into();
    let host = f.host();
    let turn = f.operations.turn(LOCAL_ID, &moved.id).await;
    let (moving, edited, deleted, ()) = tokio::join!(
        update_task(&host, moved.clone(), Some(from.clone()), false),
        update_task(&host, completed(edit), None, true),
        super::delete_task(&host, moved.id.clone(), from.clone(), true),
        async { drop(turn) },
    );
    assert!(moving.is_ok());
    assert!(matches!(edited, Err(Error::NotFound(_))), "{edited:?}");
    assert!(matches!(deleted, Err(Error::NotFound(_))), "{deleted:?}");
    assert_eq!(f.log_text().await.matches("task.deleted").count(), 1);
}

/// The move of a task comes to wait while a save or a deletion of it waits for its turn: its
/// copy stands for it from then on, and would know of neither.
#[tokio::test]
async fn a_task_whose_move_came_to_wait_takes_no_change() {
    for case in 0..8 {
        let [is_here, is_before, is_deleted] = [1, 2, 4].map(|bit| case & bit != 0);
        let f = Fixture::new();
        let provider = Provider::fine();
        f.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
        let (account, old) = if is_here {
            let home = f.local_list("Home");
            let old = f.local.create_task_sync(&home, new_task(None));
            (LOCAL_ID, old.unwrap())
        } else {
            (ACC, task("t-1", "L1"))
        };
        if !is_here {
            let rows = std::slice::from_ref(&old);
            f.cache.replace_list_tasks(ACC, "L1", rows).unwrap();
        }
        *provider.create_fails.lock().unwrap() = Some(Error::unreached("no route"));
        let mut moved = old.clone();
        moved.list_id = "L2".into();
        let host = f.host();
        // It asks before the copy is on its way, or while it is.
        let turn = match is_before {
            true => Some(f.operations.turn(account, &old.id).await),
            false => None,
        };
        let changed = async {
            if is_deleted {
                let (id, list) = (old.id.clone(), old.list_id.clone());
                super::delete_task(&host, id, list, true).await.map(drop)
            } else {
                let done = completed(old.clone());
                update_task(&host, done, None, true).await.map(drop)
            }
        };
        let (moving, changed, ()) = tokio::join!(
            update_task(&host, moved, Some(old.list_id.clone()), true),
            changed,
            async { drop(turn) },
        );
        assert!(moving.unwrap().pending.is_some());
        let case = (is_here, is_before, is_deleted);
        assert!(
            matches!(changed, Err(Error::NotFound(_))),
            "{case:?} {changed:?}"
        );
        assert_eq!(provider.updated.lock().unwrap().len(), 0, "{case:?}");
        assert_eq!(provider.deleted.lock().unwrap().len(), 0, "{case:?}");
        assert_eq!(f.kept(), 1, "only the copy waits: {case:?}");
        if is_here {
            let kept = f.local.get_task_by_id(&old.id).unwrap().unwrap();
            assert_eq!(kept.status, old.status, "{case:?}");
        }
        let told = format!("written {}", old.list_id);
        assert!(f.heard().contains(&told), "{case:?}");
    }
}

/// Of a copy that may stand without a part of it nobody knows whether the task is still
/// meant here: what you do to it meanwhile is refused, and says so.
#[tokio::test]
async fn a_task_whose_move_may_stand_takes_no_change() {
    for is_deleted in [false, true] {
        let f = Fixture::new();
        let provider = Provider::fine();
        f.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
        let old = task("t-1", "L1");
        let rows = std::slice::from_ref(&old);
        f.cache.replace_list_tasks(ACC, "L1", rows).unwrap();
        let partly = Error::Forbidden("no".into()).after_landed("assignees");
        *provider.create_fails.lock().unwrap() = Some(partly);
        let mut moved = old.clone();
        moved.list_id = "L2".into();
        let host = f.host();
        let changed = async {
            if is_deleted {
                let gone = super::delete_task(&host, "t-1".into(), "L1".into(), true);
                gone.await.map(drop)
            } else {
                let done = completed(old.clone());
                update_task(&host, done, None, true).await.map(drop)
            }
        };
        let from = Some("L1".into());
        let (moving, changed) = tokio::join!(update_task(&host, moved, from, true), changed);
        assert!(moving.is_err(), "{moving:?}");
        assert!(matches!(changed, Err(Error::Conflict(_))), "{changed:?}");
        assert_eq!(provider.updated.lock().unwrap().len(), 0);
        assert_eq!(provider.deleted.lock().unwrap().len(), 0);
    }
}

/// Deleted while it goes to another list or after, from a view that still shows it
/// here, a task stands there: that is said.
#[tokio::test]
async fn a_deletion_during_a_move_says_the_task_is_elsewhere() {
    for may_wait in [false, true] {
        let f = Fixture::new();
        let provider = Provider::answering(|| Ok(()), || Err(Error::NotFound("404".into())));
        f.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
        f.cache
            .replace_list_tasks(ACC, "L1", &[task("t-1", "L1")])
            .unwrap();
        let mut moved = task("t-1", "L1");
        moved.list_id = "L2".into();
        let host = f.host();
        let turn = f.operations.turn(ACC, "t-1").await;
        let (moving, deleted, ()) = tokio::join!(
            update_task(&host, moved, Some("L1".into()), false),
            super::delete_task(&host, "t-1".into(), "L1".into(), may_wait),
            async { drop(turn) },
        );
        assert!(moving.is_ok());
        assert!(matches!(deleted, Err(Error::NotFound(_))), "{deleted:?}");
        assert_eq!(*provider.deleted.lock().unwrap(), ["t-1"], "the move's own");
        let late = super::delete_task(&host, "t-1".into(), "L1".into(), may_wait).await;
        assert!(matches!(late, Err(Error::NotFound(_))), "{late:?}");
        assert_eq!(f.kept(), 0);
    }
}
