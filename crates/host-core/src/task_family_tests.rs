//! A family on its way, between this device's lists and those of a provider that gives
//! every task an id of its own.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use cal_core::operation::{is_own_name, Next, OperationState, PendingMark, SavedBy};
use cal_core::{OriginalDeletion, Section, TaskList, TaskUser, WriteLeftover, WriteRefusal};

use super::*;
use crate::cache::tests::task_list;
use crate::operations::{ItemBegun, Meant, Run};
use crate::task_write::delete_task;
use crate::write_fixture::Store;

pub(crate) const ACC: &str = "acc-x";

/// Has the lists `L1` and `L2`.
#[derive(Default)]
pub(crate) struct Provider {
    pub(crate) created: Mutex<Vec<Task>>,
    /// The key each creation went out with, also where that failed.
    pub(crate) keys: Mutex<Vec<Option<String>>>,
    pub(crate) updated: Mutex<Vec<Task>>,
    pub(crate) deleted: Mutex<Vec<String>>,
    /// What it answers the next update with.
    pub(crate) comes_back: Mutex<Option<Task>>,
    /// What it has when it is read, with what it created where it `lists_new`.
    pub(crate) has: Mutex<Vec<Task>>,
    pub(crate) lists_new: Mutex<bool>,
    /// Writes nothing for a task of such a title, deletes none for the empty one and not
    /// the one that `delete <id>` names, and puts that of `file <title>` in no section.
    pub(crate) fails_at: Mutex<Vec<(&'static str, fn() -> Error)>>,
    pub(crate) offline: Mutex<bool>,
    /// Where Aperio ends: `create <title>` before that was written, `created <title>` before the
    /// answer comes, and `delete <id>` and `deleted <id>` alike. Or it only stops there, until
    /// it `goes_on`.
    pub(crate) ends_at: Mutex<Option<String>>,
    pub(crate) goes_on: tokio::sync::Notify,
    /// Who you are there, and how often it was asked.
    pub(crate) me: Mutex<(Option<TaskUser>, usize)>,
}

impl Provider {
    fn answers(&self, title: &str) -> cal_core::Result<()> {
        if *self.offline.lock().unwrap() {
            return Err(Error::unreached("no route"));
        }
        self.lets(title)
    }

    fn lets(&self, title: &str) -> cal_core::Result<()> {
        let fails_at = self.fails_at.lock().unwrap();
        match fails_at.iter().find(|(at, _)| *at == title) {
            Some((_, err)) => Err(err()),
            None => Ok(()),
        }
    }

    async fn ends(&self, at: String) {
        let is_here = self.ends_at.lock().unwrap().take_if(|ends| *ends == at);
        if is_here.is_some() {
            self.goes_on.notified().await;
        }
    }

    pub(crate) fn stops_at(&self, title: &'static str, err: fn() -> Error) {
        self.fails_at.lock().unwrap().push((title, err));
    }
}

#[async_trait]
impl TasksFeature for Provider {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        Ok(Vec::new())
    }
    async fn get_tasks(&self, list_id: &str) -> cal_core::Result<Vec<Task>> {
        self.lets(&format!("read {list_id}"))?;
        let mut has = self.has.lock().unwrap().clone();
        has.retain(|task| task.list_id == list_id);
        Ok(has)
    }
    async fn create_task(&self, list_id: &str, new: NewTask) -> cal_core::Result<Task> {
        self.keys.lock().unwrap().push(new.key.clone());
        self.answers(&new.title)?;
        self.ends(format!("create {}", new.title)).await;
        let mut task = new.not_yet_created(list_id, chrono::Utc::now());
        let is_same = |it: &&Task| it.title == task.title;
        let others = self.created.lock().unwrap().iter().filter(is_same).count();
        task.id = match others {
            0 => format!("new-{}", task.title),
            _ => format!("new-{}-{}", task.title, others + 1),
        };
        self.created.lock().unwrap().push(task.clone());
        if *self.lists_new.lock().unwrap() {
            self.has.lock().unwrap().push(task.clone());
        }
        self.ends(format!("created {}", task.title)).await;
        Ok(task)
    }
    async fn update_task(&self, task: Task) -> cal_core::Result<Task> {
        // Its answer takes a moment, in which another save may start.
        tokio::task::yield_now().await;
        self.answers(&task.title)?;
        if task.section_id.is_some() {
            self.lets(&format!("file {}", task.title))?;
        }
        self.updated.lock().unwrap().push(task.clone());
        let mut has = self.has.lock().unwrap();
        let Some(row) = self.comes_back.lock().unwrap().take() else {
            if let Some(there) = has.iter_mut().find(|there| there.id == task.id) {
                there.clone_from(&task);
            }
            return Ok(task);
        };
        has.retain(|other| other.id != row.id);
        has.push(row.clone());
        Ok(row)
    }
    async fn delete_task(&self, task: &cal_core::ItemRef) -> cal_core::Result<()> {
        let task_id = task.id.as_str();
        self.answers("")?;
        self.answers(&format!("delete {task_id}"))?;
        self.ends(format!("delete {task_id}")).await;
        self.deleted.lock().unwrap().push(task_id.to_string());
        self.has.lock().unwrap().retain(|task| task.id != task_id);
        self.ends(format!("deleted {task_id}")).await;
        Ok(())
    }
    async fn list_sections(&self, _list_id: &str) -> cal_core::Result<Vec<Section>> {
        Ok(Vec::new())
    }
    async fn current_user(&self) -> cal_core::Result<Option<TaskUser>> {
        let mut me = self.me.lock().unwrap();
        me.1 += 1;
        Ok(me.0.clone())
    }
}

pub(crate) struct Fixture {
    pub(crate) store: Store,
    pub(crate) provider: Arc<Provider>,
}

impl Fixture {
    /// Must run inside a Tokio runtime ([`Store::new`]).
    pub(crate) fn new() -> Self {
        let (store, provider) = (Store::new(), Arc::new(Provider::default()));
        store.task_account(ACC, "server", provider.clone(), &["L1", "L2"]);
        let lists = ["L1", "L2"].map(task_list);
        store.cache.replace_task_lists(ACC, &lists).unwrap();
        Self { store, provider }
    }

    pub(crate) fn host(&self) -> TaskWriteHost<'_> {
        TaskWriteHost {
            db: &self.store.db,
            local: &self.store.local,
            registry: &self.store.registry,
            cache: &self.store.cache,
            event_log: &self.store.log,
            operations: &self.store.operations,
            notice: &self.store.heard,
        }
    }

    pub(crate) fn has(&self, list: &str, tasks: &[Task]) {
        let cache = &self.store.cache;
        cache.replace_list_tasks(ACC, list, tasks).unwrap();
    }

    pub(crate) fn local_list(&self, name: &str) -> String {
        let made = self
            .store
            .local
            .create_task_list(name, None, None, None, None);
        made.unwrap().id
    }

    /// `Trip` with `Pack` and `Book` below it, and `Shoes` below `Pack`, in a list of this
    /// device.
    pub(crate) fn local_trip(&self) -> (String, Task) {
        let list = self.local_list("Home");
        let trip = self.keeps(&list, "Trip", None);
        let pack = self.keeps(&list, "Pack", Some(&trip));
        self.keeps(&list, "Book", Some(&trip));
        self.keeps(&list, "Shoes", Some(&pack));
        (list, trip)
    }

    pub(crate) fn keeps(&self, list: &str, title: &str, parent: Option<&Task>) -> Task {
        let new = NewTask::copy_of(&task(title, list, parent.map(|parent| &*parent.id)));
        self.store.local.create_task_sync(list, new).unwrap()
    }

    /// The titles of what a list of this device has.
    pub(crate) async fn left(&self, list: &str) -> Vec<String> {
        let rows = self.store.local.get_tasks(list).await.unwrap();
        rows.into_iter().map(|task| task.title).collect()
    }

    pub(crate) async fn moves(&self, task: &Task, to: &str) -> cal_core::Result<FamilyThere> {
        let (task, target, edited) = (task.clone(), target(to), None);
        let family = FamilyMove {
            task,
            target,
            edited,
        };
        move_family(&self.host(), family).await
    }

    async fn copies(&self, task: &Task, to: Option<&str>) -> cal_core::Result<FamilyThere> {
        let (task, target) = (task.clone(), to.map(target));
        copy_task(&self.host(), TaskToCopy { task, target }).await
    }
}

pub(crate) fn target(list: &str) -> FamilyTarget {
    FamilyTarget {
        list_id: list.into(),
        section_id: Some("s-new".into()),
        held_by: None,
    }
}

/// The task named by its title.
pub(crate) fn task(id: &str, list: &str, parent: Option<&str>) -> Task {
    serde_json::from_value(serde_json::json!({
        "id": id, "list_id": list, "title": id, "description": null,
        "status": "open", "priority": "medium", "scheduled_date": "2026-12-14",
        "scheduled_time": "10:00:00", "scheduled_end_time": "11:00:00",
        "deadline_date": "2026-12-20", "deadline_time": "18:00:00", "recurrence": null,
        "resurface_date": null, "series_id": null, "parent_id": parent, "section_id": null,
        "color_label": null, "reminders": [], "sound": null, "deadline_reminder_days": null,
        "assignees": [{"id": "1", "name": "Ada"}],
        "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-01T00:00:00Z",
        "completed_at": null, "etag": null
    }))
    .unwrap()
}

/// `title` with what it is below, `-` for nothing.
pub(crate) fn placed(tasks: &[Task]) -> Vec<String> {
    let said = |task: &Task| {
        let parent = task.parent_id.as_deref().unwrap_or("-");
        format!("{} {parent}", task.title)
    };
    tasks.iter().map(said).collect()
}

pub(crate) fn stands(there: &FamilyThere) -> Vec<Task> {
    there.rows.iter().map(|row| row.task.clone()).collect()
}

/// Which originals are still there, and why.
pub(crate) fn left_behind(there: &FamilyThere) -> Vec<(&str, OriginalDeletion)> {
    let left = |row: &FamilyRow| Some(row.task.original_left_in.as_ref()?.deletion);
    let rows = there.rows.iter();
    rows.filter_map(|row| Some((&*row.from, left(row)?)))
        .collect()
}

/// A subtask may stand in another list of the account. One being deleted stays, and what
/// is below it; a circle of parents ends.
#[tokio::test]
async fn a_family_is_looked_for_in_the_whole_account() {
    let f = Fixture::new();
    f.has(
        "L1",
        &[
            task("shoes", "L1", Some("pack")),
            task("trip", "L1", Some("shoes")),
            task("book", "L1", Some("trip")),
            task("pay", "L1", Some("book")),
            task("other", "L1", None),
        ],
    );
    f.has("L2", &[task("pack", "L2", Some("trip"))]);
    let of_trip = || async {
        let family = task_family(&f.host(), "L1", "trip").await.unwrap();
        placed(&family)
    };
    assert_eq!(
        of_trip().await,
        ["book trip", "pack trip", "pay book", "shoes pack"]
    );
    *f.provider.offline.lock().unwrap() = true;
    let deleted = delete_task(&f.host(), "book".into(), "L1".into(), true).await;
    let mark = deleted.unwrap().and_then(|task| task.pending);
    assert_eq!(mark, Some(PendingMark::Deleting));
    assert_eq!(of_trip().await, ["pack trip", "shoes pack"]);
}

/// Somebody moved a subtask: it stands in both lists until both are read again.
#[tokio::test]
async fn a_subtask_two_lists_show_is_one() {
    let f = Fixture::new();
    for list in ["L1", "L2"] {
        f.has(list, &[task("pack", list, Some("trip"))]);
    }
    let family = task_family(&f.host(), "L1", "trip").await.unwrap();
    assert_eq!(placed(&family), ["pack trip"]);
}

/// A list just made is not among the account's lists before they are read again.
#[tokio::test]
async fn a_family_is_looked_for_in_a_list_just_made() {
    let f = Fixture::new();
    let cache = &f.store.cache;
    cache.replace_task_lists(ACC, &[task_list("L2")]).unwrap();
    f.has("L1", &[task("pack", "L1", Some("trip"))]);
    let family = task_family(&f.host(), "L1", "trip").await.unwrap();
    assert_eq!(placed(&family), ["pack trip"]);
}

/// Out of this device's lists every task is made anew, below its parent's new name, in the
/// section all of them go to and with nobody of the old list; then the original goes.
#[tokio::test]
async fn a_family_goes_below_the_new_names_of_its_parents() {
    let f = Fixture::new();
    let (home, trip) = f.local_trip();
    let there = f.moves(&trip, "L1").await.unwrap();
    assert!(there.stopped.is_none());
    let created = f.provider.created.lock().unwrap().clone();
    assert_eq!(
        placed(&created),
        ["Trip -", "Pack new-Trip", "Book new-Trip", "Shoes new-Pack"]
    );
    assert_eq!(placed(&stands(&there)), placed(&created));
    assert_eq!(there.rows[0].from, trip.id);
    for task in &created {
        assert_eq!(task.section_id.as_deref(), Some("s-new"));
        assert_eq!(task.assignees, []);
        assert!(task.scheduled_time.is_some());
    }
    assert_eq!(f.left(&home).await, [""; 0]);
}

/// Inside a provider's own list each row is only changed, and keeps its people. Their times
/// go where the person agreed to it.
#[tokio::test]
async fn a_family_that_stays_in_its_list_keeps_its_people() {
    let f = Fixture::new();
    let trip = task("trip", "L1", None);
    f.has("L1", &[trip.clone(), task("pack", "L1", Some("trip"))]);
    let family = FamilyMove {
        task: trip,
        target: FamilyTarget {
            held_by: Some(TaskListTakes {
                task_time_of_day: false,
                ..TaskListTakes::default()
            }),
            ..target("L1")
        },
        edited: None,
    };
    let there = move_family(&f.host(), family).await.unwrap();
    assert!(there.stopped.is_none());
    let updated = f.provider.updated.lock().unwrap().clone();
    assert_eq!(placed(&updated), ["trip -", "pack trip"]);
    for task in &updated {
        assert_eq!(task.section_id.as_deref(), Some("s-new"));
        assert_eq!(task.assignees.len(), 1);
        let times = (
            task.scheduled_time,
            task.scheduled_end_time,
            task.deadline_time,
        );
        assert_eq!(times, (None, None, None));
    }
    assert!(f.provider.created.lock().unwrap().is_empty());
}

/// Checked off, and moved while that is still on its way: the move waits for it. A task gone
/// from its list by then would keep the old status in the new one.
#[tokio::test]
async fn a_family_moves_once_its_statuses_are_written() {
    let f = Fixture::new();
    let trip = task("trip", "L1", None);
    let pack = task("pack", "L1", Some("trip"));
    f.has("L1", &[trip.clone(), pack.clone()]);
    let host = f.host();
    let (turn, _) = family_turn(&host, ("L1", "pack")).await.unwrap();
    let mut moves = Box::pin(f.moves(&trip, "L2"));
    let wait = std::time::Duration::from_millis(50);
    assert!(tokio::time::timeout(wait, &mut moves).await.is_err());
    assert!(f.provider.created.lock().unwrap().is_empty());
    drop(turn);
    assert!(moves.await.unwrap().stopped.is_none());
    assert_eq!(f.provider.created.lock().unwrap().len(), 2);
}

/// Copied, too: the copies keep the statuses they are made with.
#[tokio::test]
async fn a_family_is_copied_once_its_statuses_are_written() {
    let f = Fixture::new();
    let trip = task("trip", "L1", None);
    f.has("L1", &[trip.clone(), task("pack", "L1", Some("trip"))]);
    let host = f.host();
    let (turn, _) = family_turn(&host, ("L1", "pack")).await.unwrap();
    let mut copies = Box::pin(f.copies(&trip, Some("L2")));
    let wait = std::time::Duration::from_millis(50);
    assert!(tokio::time::timeout(wait, &mut copies).await.is_err());
    assert!(f.provider.created.lock().unwrap().is_empty());
    drop(turn);
    assert_eq!(copies.await.unwrap().rows.len(), 2);
}

/// The titles of those that say they go without the people of the list they left.
fn without_people(there: &FamilyThere) -> Vec<String> {
    let people = LeftOut::unexplained(TaskPart::Assignees);
    let mut tasks = stands(there);
    tasks.retain(|task| task.left_out == std::slice::from_ref(&people));
    tasks.into_iter().map(|task| task.title).collect()
}

/// Whom a task is assigned to stays behind with the list, and that is said, also where it
/// waits. Not where it is only you, nor of a copy: its original keeps them.
#[tokio::test]
async fn a_move_says_that_people_stay_behind() {
    let f = Fixture::new();
    let of = |ids: &[&str], task: Task| Task {
        assignees: ids
            .iter()
            .map(|id| crate::task_status::tests::person(id))
            .collect(),
        ..task
    };
    let trip = of(&["me", "ada"], task("trip", "L1", None));
    let pack = of(&["me"], task("pack", "L1", Some("trip")));
    let book = of(&[], task("book", "L1", Some("trip")));
    let pay = of(&["ada"], task("pay", "L1", Some("trip")));
    f.has("L1", &[trip.clone(), pack, book, pay]);
    let me = crate::task_status::tests::person("me");
    f.store.cache.note_person(ACC, Some(&me)).unwrap();
    let copied = f.copies(&trip, Some("L2")).await.unwrap();
    assert_eq!((copied.rows.len(), without_people(&copied)), (4, vec![]));
    *f.provider.offline.lock().unwrap() = true;
    let there = f.moves(&trip, "L2").await.unwrap();
    assert!(there.rows.iter().all(|row| row.task.pending.is_some()));
    assert_eq!(without_people(&there), ["trip", "pay"]);
}

/// You alone are given what you start in the editor as it moves: the others stay behind.
#[tokio::test]
async fn people_stay_behind_where_only_you_come_along() {
    let f = Fixture::new();
    let person = crate::task_status::tests::person;
    let me = person("me");
    f.store.cache.note_person(ACC, Some(&me)).unwrap();
    let trip = task("trip", "L1", None);
    f.has("L1", std::slice::from_ref(&trip));
    for (chosen, stay) in [("me", vec!["trip"]), ("bob", vec![])] {
        let edited = Task {
            list_id: "L2".into(),
            assignees: vec![person(chosen)],
            ..trip.clone()
        };
        let family = FamilyMove {
            task: trip.clone(),
            target: target("L2"),
            edited: Some(edited),
        };
        let there = move_family(&f.host(), family).await.unwrap();
        assert_eq!(without_people(&there), stay, "{chosen}");
        f.has("L1", std::slice::from_ref(&trip));
    }
}

/// Who you are there is not known yet: it is said rather than kept quiet.
#[tokio::test]
async fn people_who_may_be_you_stay_behind_not_unsaid() {
    let f = Fixture::new();
    let trip = task("trip", "L1", None);
    f.has("L1", std::slice::from_ref(&trip));
    let there = f.moves(&trip, "L2").await.unwrap();
    assert_eq!(without_people(&there), ["trip"]);
}

/// What an editor made of the task goes as it says, its subtasks as they are.
#[tokio::test]
async fn a_task_goes_as_its_editor_says() {
    let f = Fixture::new();
    let (_, trip) = f.local_trip();
    let ada = TaskUser {
        id: "7".into(),
        ..task("a", "L1", None).assignees[0].clone()
    };
    let edited = Task {
        list_id: "L1".into(),
        title: "Journey".into(),
        assignees: vec![ada],
        ..trip.clone()
    };
    let family = FamilyMove {
        task: trip,
        target: target("L1"),
        edited: Some(edited),
    };
    let there = move_family(&f.host(), family).await.unwrap();
    assert!(!without_people(&there).contains(&"Journey".into()));
    let created = f.provider.created.lock().unwrap().clone();
    assert_eq!(placed(&created[..2]), ["Journey -", "Pack new-Journey"]);
    assert_eq!(created[0].assignees[0].id, "7");
    assert_eq!(created[1].assignees, []);
}

/// A move that stops at a subtask says what stands, and what did not go. `deeper`: one of
/// those was below another subtask.
#[tokio::test]
async fn a_family_that_stops_says_how_far_it_came() {
    let refused = || Error::Forbidden("no".into());
    // Never said as where the task itself stopped.
    let in_part = || Error::Forbidden("no".into()).after_landed("parent");
    let all = vec!["Pack", "Book", "Shoes"];
    for (at, err, went, missing, deeper) in [
        (
            "Pack",
            refused as fn() -> Error,
            vec!["Trip"],
            all.clone(),
            true,
        ),
        ("Pack", in_part, vec!["Trip"], all, true),
        (
            "Book",
            refused,
            vec!["Trip", "Pack"],
            vec!["Book", "Shoes"],
            true,
        ),
        (
            "Shoes",
            refused,
            vec!["Trip", "Pack", "Book"],
            vec!["Shoes"],
            true,
        ),
    ] {
        let f = Fixture::new();
        let (_, trip) = f.local_trip();
        f.provider.stops_at(at, err);
        let there = f.moves(&trip, "L1").await.unwrap();
        let titles: Vec<_> = stands(&there).into_iter().map(|task| task.title).collect();
        assert_eq!(titles, went);
        let stopped = there.stopped.unwrap();
        assert_eq!(
            (stopped.missing, stopped.deeper),
            (
                missing.iter().map(|title| title.to_string()).collect(),
                deeper
            )
        );
        assert_eq!(stopped.failure.leftover, Some(WriteLeftover::PartlySaved));
        assert_eq!(stopped.failure.step.as_deref(), Some("subtasks"));
        let cause = stopped.failure.cause.unwrap();
        assert_eq!(cause.class, cal_core::ErrorClass::Forbidden);
    }
}

/// The originals go once the whole family stands, a subtask before its parent, as a
/// provider may delete with a task what is below it. Where the family stops, each one with
/// a missing one below it stays, and Aperio does not come back to it.
#[tokio::test]
async fn an_original_goes_once_all_below_it_stands() {
    use OriginalDeletion::Kept;
    let trip = || task("trip", "L1", None);
    let below = |id, parent| task(id, "L1", Some(parent));
    let whole = vec![
        trip(),
        below("pack", "trip"),
        below("rest", "trip"),
        below("shoes", "pack"),
    ];
    let flat = whole[..3].to_vec();
    type Left = Vec<(&'static str, OriginalDeletion)>;
    let both: Left = vec![("trip", Kept), ("pack", Kept)];
    for (family, stops_at, deleted, left, deeper) in [
        (
            &whole,
            None,
            vec!["shoes", "rest", "pack", "trip"],
            vec![],
            false,
        ),
        (&whole, Some("shoes"), vec!["rest"], both.clone(), true),
        (&whole, Some("rest"), vec![], both, true),
        (
            &flat,
            Some("rest"),
            vec!["pack"],
            vec![("trip", Kept)],
            false,
        ),
    ] {
        let f = Fixture::new();
        f.has("L1", family);
        if let Some(title) = stops_at {
            f.provider.stops_at(title, || Error::Forbidden("no".into()));
        }
        let there = f.moves(&trip(), "L2").await.unwrap();
        assert_eq!(*f.provider.deleted.lock().unwrap(), deleted, "{stops_at:?}");
        assert_eq!(left_behind(&there), left, "{stops_at:?}");
        let stopped = there.stopped.as_ref();
        assert_eq!(stopped.is_some(), stops_at.is_some());
        assert_eq!(stopped.is_some_and(|stopped| stopped.deeper), deeper);
        assert!(f.store.operations.list().unwrap().changes.is_empty());
        let kept = f.store.cache.read_tasks(ACC, "L1").unwrap();
        assert_eq!(kept.len(), family.len() - deleted.len());
    }
}

/// A subtask that is in the new list already only changes its parent, and has no original
/// to go. One below it that did not go keeps only what it was below in the old list.
#[tokio::test]
async fn a_subtask_that_is_there_already_leaves_nothing() {
    let f = Fixture::new();
    let trip = task("trip", "L1", None);
    f.has("L1", &[trip.clone(), task("shoes", "L1", Some("pack"))]);
    f.has("L2", &[task("pack", "L2", Some("trip"))]);
    f.provider
        .stops_at("shoes", || Error::Forbidden("no".into()));
    let there = f.moves(&trip, "L2").await.unwrap();
    assert_eq!(placed(&stands(&there)), ["trip -", "pack new-trip"]);
    assert_eq!(left_behind(&there), [("trip", OriginalDeletion::Kept)]);
    assert!(f.provider.deleted.lock().unwrap().is_empty());
}

/// Originals the provider cannot be reached for are deleted later, in the same order.
#[tokio::test]
async fn the_originals_of_a_family_wait_to_be_deleted() {
    let f = Fixture::new();
    let trip = task("trip", "L1", None);
    let pack = task("pack", "L1", Some("trip"));
    let family = [trip.clone(), pack, task("shoes", "L1", Some("pack"))];
    f.has("L1", &family);
    *f.provider.has.lock().unwrap() = family.to_vec();
    f.provider.stops_at("", || Error::unreached("no route"));
    let there = f.moves(&trip, "L2").await.unwrap();
    assert!(there.stopped.is_none());
    let waits = OriginalDeletion::Waits;
    let left = [("trip", waits), ("pack", waits), ("shoes", waits)];
    assert_eq!(left_behind(&there), left);
    let listed = f.store.operations.list().unwrap().changes;
    assert_eq!(listed.len(), 3);
    assert!(listed.iter().all(|change| change.of_a_move));

    f.provider.fails_at.lock().unwrap().clear();
    f.store.operations.run(Run::Everything).await;
    assert_eq!(
        *f.provider.deleted.lock().unwrap(),
        ["shoes", "pack", "trip"]
    );
    let told = f.store.operations.news().unwrap();
    let told: Vec<_> = told.iter().map(|n| (n.of_a_move, n.state)).collect();
    assert_eq!(told, [(true, OperationState::Landed); 3]);
}

/// `trip` with `pack` below it, moved while nobody could delete: both originals wait, and
/// the provider can be reached again.
async fn both_wait() -> Fixture {
    let f = Fixture::new();
    let trip = task("trip", "L1", None);
    let family = [trip.clone(), task("pack", "L1", Some("trip"))];
    f.has("L1", &family);
    *f.provider.has.lock().unwrap() = family.to_vec();
    f.provider.stops_at("", || Error::unreached("no route"));
    f.moves(&trip, "L2").await.unwrap();
    f.provider.fails_at.lock().unwrap().clear();
    f
}

impl Fixture {
    /// What is listed: of which task, how it stands, and why.
    fn waiting(&self) -> Vec<(String, OperationState, Option<WriteRefusal>)> {
        let listed = self.store.operations.list().unwrap().changes;
        let open = listed.into_iter();
        let open = open.filter(|change| change.state != OperationState::Landed);
        open.map(|change| {
            assert!(change.of_a_move);
            let why = change.reason.and_then(|reason| reason.refusal);
            (change.title, change.state, why)
        })
        .collect()
    }

    /// The change that waits of the task `title`.
    pub(crate) fn waits_of(&self, title: &str) -> String {
        let listed = self.store.operations.list().unwrap().changes;
        let mut of = listed.into_iter().filter(|change| change.title == title);
        of.next().unwrap().id
    }

    /// Somebody else changes `pack`, and you are asked about it.
    async fn asks_about_pack(&self) {
        for task in self.provider.has.lock().unwrap().iter_mut() {
            if task.id == "pack" {
                task.description = Some("two bags".into());
                task.etag = Some("2".into());
            }
        }
        self.store.operations.run(Run::Everything).await;
        let (trip, pack) = ("trip".to_owned(), "pack".to_owned());
        let asked = self.waiting();
        let waits = asked.iter().map(|(title, state, _)| (title, *state));
        let waits: Vec<_> = waits.collect();
        let expected = [
            (&pack, OperationState::Question),
            (&trip, OperationState::Waiting),
        ];
        assert_eq!(waits, expected);
        assert!(self.provider.deleted.lock().unwrap().is_empty());
    }
}

/// Many a provider deletes the subtasks along with their task: the original waits until
/// you said what becomes of the one below it.
#[tokio::test]
async fn an_original_waits_for_the_question_about_its_subtask() {
    let f = both_wait().await;
    f.asks_about_pack().await;
    let listed = f.store.operations.list().unwrap().changes;
    assert!(listed.iter().any(|c| c.title == "trip" && c.behind_another));
    // Nor does it go because you ask for it before you answered.
    let trip = f.waits_of("trip");
    f.store.operations.retry(&trip).await.unwrap();
    f.store.operations.run(Run::Operation(trip)).await;
    assert!(f.provider.deleted.lock().unwrap().is_empty());

    let pack = f.waits_of("pack");
    f.store.operations.decide(&pack, true).unwrap();
    f.store.operations.run(Run::Everything).await;
    assert_eq!(*f.provider.deleted.lock().unwrap(), ["pack", "trip"]);
    assert_eq!(f.waiting(), []);
}

/// A subtask you keep in the old list keeps its task there, until you want that gone all
/// the same.
#[tokio::test]
async fn a_subtask_that_is_kept_keeps_its_task() {
    let f = both_wait().await;
    f.asks_about_pack().await;
    f.store
        .operations
        .decide(&f.waits_of("pack"), false)
        .unwrap();
    f.store.operations.run(Run::Everything).await;
    let below = Some(WriteRefusal::SubtasksBelow);
    let stays = [("trip".to_owned(), OperationState::Refused, below)];
    assert_eq!(f.waiting(), stays);
    assert!(f.provider.deleted.lock().unwrap().is_empty());

    let trip = f.waits_of("trip");
    f.store.operations.retry(&trip).await.unwrap();
    f.store.operations.run(Run::Operation(trip)).await;
    assert_eq!(*f.provider.deleted.lock().unwrap(), ["trip"]);
}

/// What came below an original since it was copied is not deleted with it.
#[tokio::test]
async fn a_subtask_added_since_keeps_its_task() {
    let f = both_wait().await;
    let ticket = task("ticket", "L1", Some("trip"));
    f.provider.has.lock().unwrap().push(ticket);
    f.store.operations.run(Run::Everything).await;
    assert_eq!(*f.provider.deleted.lock().unwrap(), ["pack"]);
    let below = Some(WriteRefusal::SubtasksBelow);
    let stays = ("trip".to_owned(), OperationState::Refused, below);
    assert_eq!(f.waiting(), [stays]);
}

/// Deleted right away, an original stays as well where that of its subtask had to.
#[tokio::test]
async fn an_original_stays_with_the_one_below_it() {
    let f = Fixture::new();
    let trip = task("trip", "L1", None);
    let family = [trip.clone(), task("pack", "L1", Some("trip"))];
    f.has("L1", &family);
    *f.provider.has.lock().unwrap() = family.to_vec();
    f.provider
        .stops_at("delete pack", || Error::Forbidden("no".into()));
    let there = f.moves(&trip, "L2").await.unwrap();
    let (waits, refused) = (OriginalDeletion::Waits, OriginalDeletion::Refused);
    assert_eq!(left_behind(&there), [("trip", waits), ("pack", refused)]);
    f.store.operations.run(Run::Everything).await;
    let below = Some(WriteRefusal::SubtasksBelow);
    let stays = ("trip".to_owned(), OperationState::Refused, below);
    let refused = ("pack".to_owned(), OperationState::Refused, None);
    assert_eq!(f.waiting(), [refused, stays]);
    assert!(f.provider.deleted.lock().unwrap().is_empty());

    f.provider.fails_at.lock().unwrap().clear();
    for title in ["pack", "trip"] {
        let id = f.waits_of(title);
        f.store.operations.retry(&id).await.unwrap();
        f.store.operations.run(Run::Operation(id)).await;
    }
    assert_eq!(*f.provider.deleted.lock().unwrap(), ["pack", "trip"]);
}

impl Fixture {
    /// Aperio deletes the original `id` by itself.
    fn deletes_original(&self, id: &str) -> Result<ItemBegun<Task>, Error> {
        let how = Meant {
            by: SavedBy::Aperio,
            tells: false,
        };
        let operations = &self.store.operations;
        operations.begin_item::<Task>(ACC, "L1", id, Next::Delete, None, how)
    }
}

/// An edit of the original that waited does not make its deletion yours.
#[tokio::test]
async fn an_original_you_edited_stays_over_its_subtask() {
    let f = Fixture::new();
    let trip = task("trip", "L1", None);
    let family = [trip.clone(), task("pack", "L1", Some("trip"))];
    f.has("L1", &family);
    *f.provider.has.lock().unwrap() = family.to_vec();
    f.store.operations.pause(ACC, true).unwrap();
    let mut edited = trip.clone();
    edited.description = Some("by train".into());
    let edit = Next::Edit(Box::new(edited));
    let how = Meant::default();
    let operations = &f.store.operations;
    let begun = operations.begin_item(ACC, "L1", "trip", edit, Some(&trip), how);
    assert!(matches!(begun.unwrap(), ItemBegun::Waits(_)));
    let begun = f.deletes_original("trip").unwrap();
    assert!(matches!(begun, ItemBegun::Waits(_)));
    operations.pause(ACC, false).unwrap();
    operations.run(Run::Everything).await;
    let below = Some(WriteRefusal::SubtasksBelow);
    let stays = ("trip".to_owned(), OperationState::Refused, below);
    assert_eq!(f.waiting(), [stays]);
    assert!(f.provider.deleted.lock().unwrap().is_empty());
}

/// Where its deletion cannot wait, an original stays over its subtask.
#[tokio::test]
async fn an_original_that_cannot_wait_stays_over_its_subtask() {
    let f = Fixture::new();
    f.has("L1", &[task("pack", "L1", Some("trip"))]);
    let err = f.deletes_original("trip").unwrap_err();
    assert_eq!(err.refusal(), Some(WriteRefusal::SubtasksBelow));
    assert!(err.never_landed());
    f.has("L1", &[]);
    let begun = f.deletes_original("trip").unwrap();
    assert!(matches!(begun, ItemBegun::Goes { .. }));
}

/// Two that stand below one another do not wait for each other for good.
#[tokio::test]
async fn originals_below_one_another_are_refused() {
    let f = Fixture::new();
    let (trip, pack) = (
        task("trip", "L1", Some("pack")),
        task("pack", "L1", Some("trip")),
    );
    f.has("L1", &[trip.clone(), pack.clone()]);
    *f.provider.has.lock().unwrap() = vec![trip, pack];
    for id in ["pack", "trip"] {
        let begun = f.deletes_original(id).unwrap();
        assert!(matches!(begun, ItemBegun::Waits(_)));
    }
    f.store.operations.run(Run::Everything).await;
    let below = Some(WriteRefusal::SubtasksBelow);
    let stays = ["pack", "trip"].map(|id| (id.to_owned(), OperationState::Refused, below));
    assert_eq!(f.waiting(), stays);
}

/// Where the task itself does not go, none of its subtasks does.
#[tokio::test]
async fn a_task_that_stays_keeps_its_family() {
    let f = Fixture::new();
    let (home, trip) = f.local_trip();
    f.provider
        .stops_at("Trip", || Error::Forbidden("no".into()));
    let err = f.moves(&trip, "L1").await.unwrap_err();
    assert!(err.never_landed());
    assert_eq!(f.left(&home).await.len(), 4);
    assert!(f.provider.created.lock().unwrap().is_empty());
}

/// The copies are tasks of their own: the originals stay, and no copy goes on with the
/// series of its original.
#[tokio::test]
async fn a_family_is_copied_whole() {
    let f = Fixture::new();
    let (trip, pack) = (
        task("trip", "L1", Some("year")),
        task("pack", "L1", Some("trip")),
    );
    let series_id = Some("s-1".into());
    let trip = Task { series_id, ..trip };
    f.has("L1", &[trip.clone(), pack]);
    let there = f.copies(&trip, Some("L2")).await.unwrap();
    assert_eq!(placed(&stands(&there)), ["trip -", "pack new-trip"]);
    let created = f.provider.created.lock().unwrap().clone();
    for task in &created {
        assert_eq!(
            (task.list_id.as_str(), task.series_id.as_deref()),
            ("L2", None)
        );
        assert_eq!(task.assignees, []);
    }
    assert!(f.provider.deleted.lock().unwrap().is_empty());
}

/// Beside its original a copy is on its own and leaves the subtasks out; it keeps the
/// people, who are of the same list.
#[tokio::test]
async fn a_duplicate_stands_beside_its_original() {
    let f = Fixture::new();
    let mut trip = task("trip", "L1", Some("year"));
    trip.section_id = Some("s-1".into());
    f.has("L1", &[trip.clone(), task("pack", "L1", Some("trip"))]);
    let there = f.copies(&trip, None).await.unwrap();
    let [copy] = &stands(&there)[..] else {
        panic!("{there:?}")
    };
    assert_eq!(
        (copy.id.as_str(), copy.parent_id.as_deref()),
        ("new-trip", None)
    );
    assert_eq!(
        (copy.list_id.as_str(), copy.section_id.as_deref()),
        ("L1", Some("s-1"))
    );
    assert_eq!(copy.assignees.len(), 1);
}

/// With nobody to reach the copies wait, each below the one that waits.
#[tokio::test]
async fn a_copied_family_waits_as_one() {
    let f = Fixture::new();
    let (_, trip) = f.local_trip();
    *f.provider.offline.lock().unwrap() = true;
    let there = f.copies(&trip, Some("L1")).await.unwrap();
    assert!(there.stopped.is_none());
    let rows = stands(&there);
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|task| is_own_name(&task.id)));
    assert!(rows
        .iter()
        .all(|task| task.pending == Some(PendingMark::NotSent)));
    let parents: Vec<_> = rows.iter().map(|task| task.parent_id.as_ref()).collect();
    let [trip, pack] = [&rows[0].id, &rows[1].id];
    assert_eq!(parents, [None, Some(trip), Some(trip), Some(pack)]);
}

/// To another section of its list a task takes along what is below it in that list. A
/// subtask in another list stays there, each keeps its parent, and one that is in the
/// section already is not written.
#[tokio::test]
async fn a_family_goes_to_a_section_of_its_list() {
    let f = Fixture::new();
    let trip = task("trip", "L1", None);
    let there = Task {
        section_id: Some("s-new".into()),
        ..task("book", "L1", Some("trip"))
    };
    let below = [
        task("pack", "L1", Some("trip")),
        there,
        task("shoes", "L1", Some("socks")),
    ];
    f.has("L1", &[[trip.clone()].as_slice(), &below].concat());
    f.has("L2", &[task("socks", "L2", Some("pack"))]);
    let family = FamilyMove {
        task: trip,
        target: target("L1"),
        edited: None,
    };
    let there = move_family(&f.host(), family).await.unwrap();
    assert!(there.stopped.is_none());
    let updated = f.provider.updated.lock().unwrap().clone();
    assert_eq!(placed(&updated), ["trip -", "pack trip", "shoes socks"]);
    let is_there = |task: &Task| task.section_id.as_deref() == Some("s-new");
    assert!(updated.iter().all(is_there));
    assert!(f.provider.created.lock().unwrap().is_empty());
}
