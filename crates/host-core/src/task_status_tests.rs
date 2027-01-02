//! A press on a task's status and what its family does with it, in lists of this device and
//! in those of a provider.

use cal_core::operation::PendingMark;
use cal_core::ErrorClass;

use super::*;
use crate::task_family::tests::{task, Fixture, ACC};
use crate::user_prefs::UserPrefsRepo;

const REFUSES: fn() -> Error = || Error::InvalidInput("no".into());
const UNREACHED: fn() -> Error = || Error::unreached("no route");

pub(crate) fn today() -> NaiveDate {
    "2026-12-25".parse().unwrap()
}

/// [`task`] with `status`, nobody's and on no day.
pub(crate) fn row(id: &str, parent: Option<&str>, status: TaskStatus) -> Task {
    Task {
        status,
        assignees: Vec::new(),
        scheduled_date: None,
        scheduled_time: None,
        scheduled_end_time: None,
        ..task(id, "L1", parent)
    }
}

pub(crate) fn open(id: &str, parent: Option<&str>) -> Task {
    row(id, parent, TaskStatus::Open)
}

pub(crate) fn person(id: &str) -> TaskUser {
    serde_json::from_value(serde_json::json!({"id": id, "name": id})).unwrap()
}

/// `title status`, and `waits` where it does.
pub(crate) fn became(tasks: &[Task]) -> Vec<String> {
    let said = |task: &Task| {
        let waits = task.pending.map_or("", |_| " waits");
        format!("{} {:?}{waits}", task.title, task.status)
    };
    tasks.iter().map(said).collect()
}

impl Fixture {
    pub(crate) fn says(&self, key: &str, value: &str) {
        let db = self.store.db.shared();
        UserPrefsRepo::new(&db).set(key, value).unwrap();
    }

    pub(crate) fn is_offline(&self, offline: bool) {
        *self.provider.offline.lock().unwrap() = offline;
    }

    pub(crate) fn you_are(&self, id: &str) {
        self.provider.me.lock().unwrap().0 = Some(person(id));
    }

    /// The tasks the provider took a save of.
    pub(crate) fn sent(&self) -> Vec<Task> {
        self.provider.updated.lock().unwrap().clone()
    }

    async fn press(&self, task: &Task, status: Option<TaskStatus>) -> StatusChanged {
        self.asks(task, status, Asked::default()).await
    }

    async fn asks(&self, task: &Task, status: Option<TaskStatus>, asked: Asked) -> StatusChanged {
        let change = StatusChange {
            task: task.clone(),
            status,
            today: today(),
            asked,
        };
        change_status(&self.host(), change).await.unwrap()
    }

    /// A tick on the widget, by the name its file has.
    async fn ticks(&self, task: &Task, tick: &str) -> StatusChanged {
        let asked = Asked {
            by: SavedBy::Widget,
            request: Some(tick.into()),
        };
        self.asks(task, None, asked).await
    }

    pub(crate) async fn completes(&self, task: &Task) -> StatusesWritten {
        self.press(task, Some(TaskStatus::Completed)).await.written
    }

    async fn deletes(&self, task: &Task) -> cal_core::Result<TaskDeleted> {
        let (task, today) = (task.clone(), today());
        delete_task(&self.host(), TaskToDelete { task, today }).await
    }

    async fn adds(&self, title: &str, parent: &str) -> cal_core::Result<SubtaskCreated> {
        let subtask = SubtaskToCreate {
            parent: open(parent, None),
            title: title.into(),
            today: today(),
        };
        create_subtask(&self.host(), subtask).await
    }
}

/// `trip` with `pack` below it, and `shoes` and `book` below that. Another list has a
/// subtask too.
pub(crate) fn trip(f: &Fixture) -> [Task; 4] {
    let family = [
        open("trip", None),
        open("pack", Some("trip")),
        open("shoes", Some("pack")),
        open("book", Some("pack")),
    ];
    f.has("L1", &family);
    family
}

/// Two presses in one family, the second while the first is still on its way: a parent, then
/// a task below it. The second goes by what the first left.
#[tokio::test]
async fn two_presses_in_one_family_go_one_after_the_other() {
    let f = Fixture::new();
    let [trip, _, shoes, _] = trip(&f);
    tokio::join!(f.completes(&trip), f.completes(&shoes));
    let last: HashMap<String, TaskStatus> = f
        .sent()
        .into_iter()
        .map(|task| (task.title, task.status))
        .collect();
    assert_eq!(last.len(), 4);
    let is_done = |status: &TaskStatus| *status == TaskStatus::Completed;
    assert!(last.values().all(is_done), "{last:?}");
}

/// Another family does not wait for it.
#[tokio::test]
async fn another_family_does_not_wait() {
    let f = Fixture::new();
    let [trip, ..] = trip(&f);
    let host = f.host();
    let _turn = host.operations.family_turn(ACC, &trip.id).await;
    let other = Task {
        list_id: "L2".into(),
        ..open("other", None)
    };
    f.has("L2", std::slice::from_ref(&other));
    let written = f.completes(&other).await;
    assert_eq!(became(&written.saved), ["other Completed"]);
}

/// What is below goes with it and what is above follows, the pressed one first.
#[tokio::test]
async fn a_task_that_is_done_takes_its_family_along() {
    let f = Fixture::new();
    let [_, pack, ..] = trip(&f);
    let elsewhere = Task {
        list_id: "L2".into(),
        ..open("socks", Some("pack"))
    };
    f.has("L2", &[elsewhere]);
    let done = f.press(&pack, Some(TaskStatus::Completed)).await;
    assert_eq!(done.others, 4);
    let written = done.written;
    let mut told = became(&written.saved);
    assert_eq!(told.remove(0), "pack Completed");
    assert_eq!(told.pop().unwrap(), "trip Completed");
    told.sort();
    assert_eq!(
        told,
        ["book Completed", "shoes Completed", "socks Completed"]
    );
    assert!(f.sent().iter().all(|task| task.completed_at.is_some()));
    assert!(written.own_failure.is_none() && written.failures.is_empty());
}

#[tokio::test]
async fn a_family_of_this_device_goes_the_same_way() {
    let f = Fixture::new();
    let list = f.local_list("Home");
    let trip = f.keeps(&list, "Trip", None);
    let pack = f.keeps(&list, "Pack", Some(&trip));
    f.keeps(&list, "Book", Some(&trip));
    let written = f.completes(&pack).await;
    assert_eq!(
        became(&written.saved),
        ["Pack Completed", "Trip InProgress"]
    );
    let trip = &written.saved[1];
    assert_eq!(trip.scheduled_date, task("x", "L1", None).scheduled_date);
    let again = f.press(&written.saved[0], None).await;
    assert_eq!(again.status, TaskStatus::Open);
    assert_eq!(became(&again.written.saved), ["Pack Open", "Trip Open"]);
    assert_eq!(again.written.saved[0].completed_at, None);
}

/// The surface may show a task as it was before another device wrote it.
#[tokio::test]
async fn what_was_changed_meanwhile_stays() {
    let f = Fixture::new();
    let shown = open("trip", None);
    let now = Task {
        description: Some("by train".into()),
        ..shown.clone()
    };
    f.has("L1", &[now]);
    f.completes(&shown).await;
    assert_eq!(f.sent()[0].description.as_deref(), Some("by train"));
    // Its list was not read again since it was created.
    f.completes(&open("new", None)).await;
    assert_eq!(became(&f.sent())[1], "new Completed");
}

#[tokio::test]
async fn a_task_that_is_that_already_is_not_written() {
    let f = Fixture::new();
    let done = row("trip", None, TaskStatus::Completed);
    f.has("L1", std::slice::from_ref(&done));
    let written = f.completes(&done).await;
    assert!(written.saved.is_empty() && written.own_failure.is_none());
    assert!(f.sent().is_empty());
}

/// The surface may show the turn that was just done: a second press is not one on the next.
#[tokio::test]
async fn a_second_press_does_not_complete_the_next_turn() {
    let f = Fixture::new();
    let daily = serde_json::json!({"frequency": "daily", "interval": 1});
    let shown = Task {
        scheduled_date: Some(today()),
        recurrence: Some(serde_json::from_value(daily).unwrap()),
        ..open("water", None)
    };
    f.has("L1", std::slice::from_ref(&shown));
    f.completes(&shown).await;
    let next = Task {
        scheduled_date: today().succ_opt(),
        ..shown.clone()
    };
    f.has("L1", std::slice::from_ref(&next));
    let again = f.completes(&shown).await;
    assert!(again.own_failure.is_none(), "{:?}", again.own_failure);
    assert_eq!(became(&f.sent()), ["water Completed"]);
    f.completes(&next).await;
    assert_eq!(f.sent()[1].scheduled_date, next.scheduled_date);
    // Somebody else took it further.
    let f = Fixture::new();
    f.has("L1", &[next]);
    let own = f.completes(&shown).await.own_failure.unwrap();
    assert_eq!(own.class, ErrorClass::Conflict);
    assert!(f.sent().is_empty());
}

/// By a repeat nobody can read the next one may come the same day.
#[tokio::test]
async fn a_second_press_does_not_complete_the_next_hour() {
    let f = Fixture::new();
    let at = |hour| Task {
        scheduled_date: Some(today()),
        scheduled_time: chrono::NaiveTime::from_hms_opt(hour, 0, 0),
        unread_repeat: Some(cal_core::UnreadRepeat::Unsaid),
        ..open("water", None)
    };
    f.has("L1", &[at(9)]);
    f.completes(&at(9)).await;
    f.has("L1", &[at(10)]);
    let again = f.completes(&at(9)).await;
    assert!(again.own_failure.is_none(), "{:?}", again.own_failure);
    assert_eq!(became(&f.sent()), ["water Completed"]);
    f.completes(&at(10)).await;
    assert_eq!(f.sent()[1].scheduled_time, at(10).scheduled_time);
}

#[tokio::test]
async fn a_press_on_the_check_box_leads_where_the_settings_say() {
    let f = Fixture::new();
    let trip = open("trip", None);
    f.has("L1", std::slice::from_ref(&trip));
    assert_eq!(f.press(&trip, None).await.status, TaskStatus::Completed);
    f.says("tasks.checkoffMode", "cycle");
    assert_eq!(f.press(&trip, None).await.status, TaskStatus::InProgress);
}

/// The phone hands a tick on the widget over once more where Aperio ended before its file was
/// gone. The task has gone on by then.
#[tokio::test]
async fn a_tick_handed_over_once_more_counts_once() {
    let f = Fixture::new();
    f.says("tasks.checkoffMode", "cycle");
    let trip = open("trip", None);
    f.has("L1", std::slice::from_ref(&trip));
    let begun = f.ticks(&trip, "tick-1").await;
    assert_eq!(became(&begun.written.saved), ["trip InProgress"]);
    let trip = begun.written.saved[0].clone();
    let again = f.ticks(&trip, "tick-1").await;
    assert_eq!(again.status, TaskStatus::InProgress);
    assert!(again.written.saved.is_empty() && again.written.own_failure.is_none());
    assert_eq!(became(&f.sent()), ["trip InProgress"]);
    let next = f.ticks(&trip, "tick-2").await;
    assert_eq!(became(&next.written.saved), ["trip Completed"]);
}

/// The same with the next turn of a repeating task: it is that one's row by then.
#[tokio::test]
async fn a_tick_handed_over_once_more_leaves_the_next_turn() {
    let f = Fixture::new();
    let daily = serde_json::json!({"frequency": "daily", "interval": 1});
    let shown = Task {
        scheduled_date: Some(today()),
        recurrence: Some(serde_json::from_value(daily).unwrap()),
        ..open("water", None)
    };
    f.has("L1", std::slice::from_ref(&shown));
    f.ticks(&shown, "tick-1").await;
    let next = Task {
        scheduled_date: today().succ_opt(),
        ..shown
    };
    f.has("L1", std::slice::from_ref(&next));
    assert_eq!(f.ticks(&next, "tick-1").await.status, TaskStatus::Open);
    assert_eq!(f.sent().len(), 1);
    f.ticks(&next, "tick-2").await;
    assert_eq!(f.sent()[1].scheduled_date, next.scheduled_date);
}

/// Nor does it count twice where the first is still to go out, or Aperio ended while it was
/// on its way.
#[tokio::test]
async fn a_tick_counts_once_while_the_first_is_not_through() {
    let f = Fixture::new();
    f.says("tasks.checkoffMode", "cycle");
    let trip = open("trip", None);
    f.has("L1", std::slice::from_ref(&trip));
    f.is_offline(true);
    let waits = f.ticks(&trip, "tick-1").await;
    assert_eq!(became(&waits.written.saved), ["trip InProgress waits"]);
    let trip = waits.written.saved[0].clone();
    assert!(f.ticks(&trip, "tick-1").await.written.saved.is_empty());

    let f = Fixture::new();
    f.says("tasks.checkoffMode", "cycle");
    let pack = open("pack", None);
    f.has("L1", std::slice::from_ref(&pack));
    {
        let mut tick = std::pin::pin!(f.ticks(&pack, "tick-1"));
        // As far as to its request.
        assert!(futures::poll!(&mut tick).is_pending());
    }
    // Its id was kept before that went out.
    let again = f.ticks(&pack, "tick-1").await;
    assert_eq!(became(&again.written.saved), [""; 0]);
    assert!(f.sent().is_empty(), "{:?}", f.sent());
}

#[tokio::test]
async fn a_tick_in_a_list_of_this_device_counts_once() {
    let f = Fixture::new();
    f.says("tasks.checkoffMode", "cycle");
    let trip = f.keeps(&f.local_list("Home"), "Trip", None);
    let begun = f.ticks(&trip, "tick-1").await;
    assert_eq!(became(&begun.written.saved), ["Trip InProgress"]);
    let trip = begun.written.saved[0].clone();
    assert!(f.ticks(&trip, "tick-1").await.written.saved.is_empty());
    let next = f.ticks(&trip, "tick-2").await;
    assert_eq!(became(&next.written.saved), ["Trip Completed"]);
}

/// One that came to nothing may be handed over once more.
#[tokio::test]
async fn a_tick_that_changed_nothing_is_not_used_up() {
    let f = Fixture::new();
    let done = row("trip", None, TaskStatus::Completed);
    f.has("L1", std::slice::from_ref(&done));
    let host = f.host();
    let asked = || Asked {
        by: SavedBy::Widget,
        request: Some("tick-1".into()),
    };
    f.asks(&done, Some(TaskStatus::Completed), asked()).await;
    assert!(!host.operations.is_heeded("tick-1"));
    f.asks(&done, Some(TaskStatus::Open), asked()).await;
    assert!(host.operations.is_heeded("tick-1"));
}

/// One that is begun is on today, where its list says so and its account keeps that it was
/// begun.
#[tokio::test]
async fn a_task_that_is_begun_is_on_today() {
    let f = Fixture::new();
    let [trip, pack, ..] = trip(&f);
    let begun = Some(TaskStatus::InProgress);
    let written = f.press(&pack, begun).await.written;
    let days: Vec<_> = written
        .saved
        .iter()
        .map(|task| task.scheduled_date)
        .collect();
    assert_eq!(days, [Some(today()), Some(today())]);

    let host = f.host();
    let family = || Family::read(&host, "L1", today(), SavedBy::You);
    let mut other = family().await.unwrap();
    other.keeps_in_progress = false;
    assert_eq!(other.options("L1").today, None);
    f.says(
        "tasks.listOverrides",
        r#"{"L1": {"autoDate": false, "cascade": false}}"#,
    );
    let options = family().await.unwrap().options("L1");
    assert!(options.today.is_none() && !options.cascade_enabled);
    f.has("L1", std::slice::from_ref(&trip));
    let written = f.press(&trip, begun).await.written;
    assert_eq!(written.saved[0].scheduled_date, None);
}

/// Whoever begins or finishes a task nobody has takes it, and those that go with it. The
/// account is asked once who that is.
#[tokio::test]
async fn a_task_of_nobody_becomes_yours() {
    let f = Fixture::new();
    f.you_are("7");
    let [trip, ..] = trip(&f);
    let written = f.completes(&trip).await;
    // The views show then whose tasks they are.
    assert_eq!(f.store.views.take(), ["L1"]);
    assert_eq!(written.saved.len(), 4);
    for task in f.sent() {
        assert_eq!(task.assignees, [person("7")], "{}", task.title);
    }
    assert_eq!(f.provider.me.lock().unwrap().1, 1);
    // Reopened you step back, the others stay.
    let shared = Task {
        assignees: ["7", "8"].map(person).to_vec(),
        ..row("shared", None, TaskStatus::Completed)
    };
    f.has("L1", std::slice::from_ref(&shared));
    let written = f.press(&shared, Some(TaskStatus::Open)).await.written;
    assert_eq!(written.saved[0].assignees, [person("8")]);
    assert!(f.store.views.take().is_empty());
    assert_eq!(f.provider.me.lock().unwrap().1, 1);

    f.says("tasks.autoSelfAssign", "false");
    f.has("L1", &[open("later", None)]);
    let written = f.completes(&open("later", None)).await;
    assert!(written.saved[0].assignees.is_empty());
}

#[tokio::test]
async fn a_family_waits_together() {
    let f = Fixture::new();
    let [_, pack, ..] = trip(&f);
    f.is_offline(true);
    let written = f.completes(&pack).await;
    assert_eq!(written.saved.len(), 4);
    let waits = |task: &Task| task.pending == Some(PendingMark::NotSent);
    assert!(
        written.saved.iter().all(waits),
        "{:?}",
        became(&written.saved)
    );
}

/// Its family is tried all the same, and none of it waits for a status that came from it.
#[tokio::test]
async fn nothing_waits_once_the_pressed_task_did_not_change() {
    let f = Fixture::new();
    let [_, pack, ..] = trip(&f);
    f.provider.stops_at("pack", REFUSES);
    f.provider.stops_at("trip", UNREACHED);
    let written = f.completes(&pack).await;
    let own = written.own_failure.unwrap();
    assert_eq!(own.class, ErrorClass::InvalidInput);
    assert_eq!(written.failures.len(), 1, "{:?}", written.failures);
    let mut told = became(&written.saved);
    told.sort();
    assert_eq!(told, ["book Completed", "shoes Completed"]);
}

/// The parent of a subtask that did not change does not wait: it would be done while that
/// is open.
#[tokio::test]
async fn nothing_waits_above_a_subtask_that_did_not_change() {
    let f = Fixture::new();
    let family = [
        open("trip", None),
        open("pack", Some("trip")),
        open("shoes", Some("pack")),
        // A provider may deliver a circle.
        open("a", Some("b")),
        open("b", Some("a")),
    ];
    f.has("L1", &family);
    let host = f.host();
    let family = Family::read(&host, "L1", today(), SavedBy::You).await;
    let family = family.unwrap();
    let mut waiting = Waiting::of(&family, Some("trip"));
    waiting.failed("shoes", &REFUSES());
    let may = |waiting: &Waiting| ["trip", "pack", "shoes", "a"].map(|id| waiting.may(id));
    assert_eq!(may(&waiting), [false, false, true, true]);
    waiting.failed("a", &REFUSES());
    assert_eq!(may(&waiting), [false, false, true, false]);
    let assigned = Error::Network("cut off".into()).after_landed("assignees");
    let mut waiting = Waiting::of(&family, Some("trip"));
    waiting.failed("trip", &assigned);
    assert_eq!(may(&waiting), [true; 4]);
    waiting.failed("trip", &REFUSES());
    assert_eq!(may(&waiting), [false; 4]);
}

#[tokio::test]
async fn a_new_subtask_reopens_what_was_done() {
    let f = Fixture::new();
    let done = TaskStatus::Completed;
    let family = [row("trip", None, done), row("pack", Some("trip"), done)];
    f.has("L1", &family);
    let there = f.adds("shoes", "pack").await.unwrap();
    assert_eq!(there.task.id, "new-shoes");
    assert_eq!(became(&there.above.saved), ["pack Open", "trip Open"]);
    f.is_offline(true);
    let there = f.adds("book", "pack").await.unwrap();
    assert_eq!(
        became(std::slice::from_ref(&there.task)),
        ["book Open waits"]
    );
}

/// Without its last open subtask a task is done. That does not wait, or it would be done
/// while the subtask still stands.
#[tokio::test]
async fn a_deleted_subtask_waits_unless_its_parent_is_done_with_it() {
    let f = Fixture::new();
    let family = [
        open("trip", None),
        open("pack", Some("trip")),
        row("shoes", Some("trip"), TaskStatus::Completed),
        open("book", Some("trip")),
    ];
    f.has("L1", &family);
    let [_, pack, _, book] = &family;
    f.is_offline(true);
    let gone = f.deletes(book).await.unwrap();
    assert_eq!(gone.waits.unwrap().pending, Some(PendingMark::Deleting));
    let refused = f.deletes(pack).await.unwrap_err();
    assert!(refused.never_landed());
    f.is_offline(false);
    let gone = f.deletes(pack).await.unwrap();
    assert!(gone.waits.is_none());
    // Behind the other deletion, which still does.
    assert_eq!(became(&gone.above.saved), ["trip Completed waits"]);
    assert_eq!(*f.provider.deleted.lock().unwrap(), ["pack"]);
}

#[tokio::test]
async fn a_task_below_nothing_changes_no_other() {
    let f = Fixture::new();
    f.has("L1", &[open("trip", None), open("other", None)]);
    let gone = f.deletes(&open("trip", None)).await.unwrap();
    assert!(gone.waits.is_none() && gone.above.saved.is_empty());
    assert_eq!(f.host().account_of("L1"), ACC);
}
