//! What an editor saves, into lists of this device and into those of a provider.

use cal_core::{Error, ErrorClass, TasksFeature};

use super::*;
use crate::task_family::tests::{Fixture, ACC};
use crate::task_status::tests::{became, open, person, row, today, trip};

const REFUSES: fn() -> Error = || Error::InvalidInput("no".into());

/// `task` saved as `edited`, with nothing else asked for.
fn edit(task: &Task, edited: Task) -> TaskEdit {
    TaskEdit {
        task: task.clone(),
        edited,
        status_chosen: false,
        without_times: false,
        days_only_moved: false,
        subtasks: Vec::new(),
        today: today(),
    }
}

/// `task` saved with `status`, chosen in the form.
fn chosen(task: &Task, status: TaskStatus) -> TaskEdit {
    let edited = Task {
        status,
        ..task.clone()
    };
    TaskEdit {
        status_chosen: true,
        ..edit(task, edited)
    }
}

fn titles(titles: &[&str]) -> Vec<String> {
    titles.iter().map(|title| (*title).to_owned()).collect()
}

fn new(title: &str) -> NewTask {
    NewTask::copy_of(&Task {
        title: title.into(),
        ..open(title, None)
    })
}

impl Fixture {
    async fn saves(&self, edit: TaskEdit) -> cal_core::Result<TaskSaved> {
        save_task(&self.host(), edit).await
    }

    async fn creates(&self, task: NewTask, subtasks: &[&str]) -> cal_core::Result<TaskSaved> {
        let new = TaskToCreate {
            list_id: "L1".into(),
            task,
            subtasks: titles(subtasks),
            today: today(),
        };
        create_with_subtasks(&self.host(), new).await
    }
}

fn stand(there: &FamilyThere) -> Vec<Task> {
    there.rows.iter().map(|row| row.task.clone()).collect()
}

/// A subtask done under the open editor changes the task's status. The editor saves what
/// was changed in it, not the status it was opened with.
#[tokio::test]
async fn a_status_nobody_chose_stays_as_it_is_by_now() {
    let f = Fixture::new();
    let opened = open("trip", None);
    f.has("L1", &[row("trip", None, TaskStatus::InProgress)]);
    let renamed = |task: &Task| Task {
        title: "Journey".into(),
        ..task.clone()
    };
    let saved = f.saves(edit(&opened, renamed(&opened))).await.unwrap();
    assert_eq!(became(&stand(&saved.there)), ["Journey InProgress"]);
    assert_eq!(became(&f.sent()), ["Journey InProgress"]);
    assert_eq!(saved.others, 0);

    let list = f.local_list("Home");
    let opened = f.keeps(&list, "trip", None);
    let mut done = chosen(&opened, TaskStatus::Completed);
    done.edited.description = Some("by train".into());
    let done = f.saves(done).await.unwrap().there.rows.remove(0).task;
    let saved = f.saves(edit(&opened, renamed(&opened))).await.unwrap();
    let saved = &saved.there.rows[0].task;
    assert_eq!(became(std::slice::from_ref(saved)), ["Journey Completed"]);
    let moment = |task: &Task| task.completed_at.unwrap().timestamp_micros();
    assert_eq!(moment(saved), moment(&done));
}

/// One that was chosen is saved over the one it has by now, though it is the one the editor
/// was opened with.
#[tokio::test]
async fn a_chosen_status_is_saved_over_a_newer_one() {
    let f = Fixture::new();
    let opened = open("trip", None);
    f.has("L1", &[row("trip", None, TaskStatus::Completed)]);
    let saved = f.saves(chosen(&opened, TaskStatus::Open)).await.unwrap();
    assert_eq!(became(&stand(&saved.there)), ["trip Open"]);
    assert_eq!(f.sent()[0].completed_at, None);
}

/// Its family goes with it, as on a press, and it is saved once.
#[tokio::test]
async fn a_chosen_status_takes_the_family_along() {
    let f = Fixture::new();
    let [_, pack, ..] = trip(&f);
    let mut done = chosen(&pack, TaskStatus::Completed);
    done.edited.title = "bags".into();
    let saved = f.saves(done).await.unwrap();
    assert_eq!(became(&stand(&saved.there)), ["bags Completed"]);
    assert_eq!(saved.others, 3);
    let mut followed = became(&saved.followed.saved);
    assert_eq!(followed.pop().unwrap(), "trip Completed");
    followed.sort();
    assert_eq!(followed, ["book Completed", "shoes Completed"]);
    assert_eq!(f.sent().len(), 4);
}

/// Begun, it is on today and yours, unless the form says otherwise.
#[tokio::test]
async fn a_task_begun_in_the_editor_is_on_today_and_yours() {
    let f = Fixture::new();
    f.you_are("7");
    let task = open("trip", None);
    f.has("L1", std::slice::from_ref(&task));
    let saved = f.saves(chosen(&task, TaskStatus::InProgress)).await;
    let saved = saved.unwrap();
    assert_eq!(f.store.views.take(), ["L1"]);
    let begun = &saved.there.rows[0].task;
    assert_eq!(begun.scheduled_date, Some(today()));
    assert_eq!(begun.assignees, [person("7")]);

    let mut later = chosen(&task, TaskStatus::InProgress);
    later.edited.scheduled_date = today().succ_opt();
    later.edited.assignees = vec![person("8")];
    let begun = f.saves(later).await.unwrap().there.rows.remove(0).task;
    assert_eq!(begun.scheduled_date, today().succ_opt());
    assert_eq!(begun.assignees, [person("8")]);

    let created = NewTask {
        status: TaskStatus::InProgress,
        ..new("pack")
    };
    let created = f.creates(created, &[]).await.unwrap().there.rows.remove(0);
    assert_eq!(created.task.scheduled_date, Some(today()));
}

/// In another list its subtasks take their status there, under the ids they have there.
#[tokio::test]
async fn a_family_takes_its_status_where_it_went() {
    let f = Fixture::new();
    let [trip, ..] = trip(&f);
    let home = f.local_list("Home");
    let mut done = chosen(&trip, TaskStatus::Completed);
    done.edited.list_id = home.clone();
    done.subtasks = titles(&["tickets"]);
    let saved = f.saves(done).await.unwrap();
    assert_eq!(saved.there.rows.len(), 4);
    assert_eq!((saved.others, saved.followed.saved.len()), (3, 3));
    assert_eq!(became(&saved.subtasks), ["tickets Completed"]);
    let host = f.host();
    let there = host.local.get_tasks(&home).await.unwrap();
    assert_eq!(there.len(), 5);
    for task in &there {
        assert_eq!(task.status, TaskStatus::Completed, "{}", task.title);
    }
    // Nothing was written into the list it left.
    assert!(f.sent().is_empty());
}

/// A family that stops on its way takes no new status, and nothing is created.
#[tokio::test]
async fn a_family_that_stops_keeps_its_status() {
    let f = Fixture::new();
    let [trip, ..] = trip(&f);
    f.provider.stops_at("pack", REFUSES);
    let mut done = chosen(&trip, TaskStatus::Completed);
    done.edited.list_id = "L2".into();
    done.subtasks = titles(&["tickets"]);
    let saved = f.saves(done).await.unwrap();
    assert_eq!(became(&stand(&saved.there)), ["trip Completed"]);
    assert_eq!(saved.there.stopped.unwrap().missing.len(), 3);
    assert_eq!(saved.others, 3);
    assert!(saved.followed.saved.is_empty() && saved.followed.failures.is_empty());
    assert!(saved.subtasks.is_empty() && saved.subtasks_stopped.is_none());
    assert!(f.sent().is_empty());
}

/// The status stands and a later step of the save does not: the family follows.
#[tokio::test]
async fn a_save_in_part_with_its_status_takes_the_family_along() {
    let f = Fixture::new();
    let [trip, ..] = trip(&f);
    f.provider
        .stops_at("trip", || REFUSES().after_landed("assignees"));
    let mut done = chosen(&trip, TaskStatus::Completed);
    done.subtasks = titles(&["tickets"]);
    let saved = f.saves(done).await.unwrap();
    assert!(saved.own_failure.is_some() && saved.there.rows.is_empty());
    assert_eq!(saved.followed.saved.len(), 3);
    assert!(saved.subtasks.is_empty());
    // Without a family there is nothing more to say than why.
    let alone = f.saves(edit(&trip, trip.clone())).await;
    assert!(alone.unwrap_err().status_landed());
}

#[tokio::test]
async fn a_save_that_is_turned_down_changes_nothing_else() {
    let f = Fixture::new();
    let [trip, ..] = trip(&f);
    f.provider.stops_at("trip", REFUSES);
    let mut done = chosen(&trip, TaskStatus::Completed);
    done.subtasks = titles(&["tickets"]);
    let err = f.saves(done).await.unwrap_err();
    assert_eq!(err.class(), ErrorClass::InvalidInput);
    assert!(f.sent().is_empty());
    assert!(f.provider.created.lock().unwrap().is_empty());
}

/// The staged subtasks are created under the new task, up to the one that fails. The task
/// keeps the status chosen for it.
#[tokio::test]
async fn staged_subtasks_are_created_under_their_task() {
    let f = Fixture::new();
    let begun = |title| NewTask {
        status: TaskStatus::InProgress,
        section_id: Some("S".into()),
        ..new(title)
    };
    let saved = f.creates(begun("trip"), &["shoes", "book"]).await.unwrap();
    assert_eq!(became(&stand(&saved.there)), ["trip InProgress"]);
    assert_eq!(became(&saved.subtasks), ["shoes Open", "book Open"]);
    for task in &saved.subtasks {
        assert_eq!(task.parent_id.as_deref(), Some("new-trip"));
        assert_eq!(task.section_id.as_deref(), Some("S"));
    }
    assert!(f.sent().is_empty());

    f.provider.stops_at("shoes", REFUSES);
    let staged = ["socks", "shoes", "book"];
    let saved = f.creates(begun("walk"), &staged).await.unwrap();
    assert_eq!(became(&saved.subtasks), ["socks Open"]);
    let stopped = saved.subtasks_stopped.unwrap();
    assert_eq!(stopped.missing, ["shoes", "book"]);
    assert_eq!(stopped.failure.class, ErrorClass::InvalidInput);
}

/// Those above a new subtask follow it. Offline all of it waits together.
#[tokio::test]
async fn a_new_subtask_opens_what_was_done_above_it() {
    let f = Fixture::new();
    f.has("L1", &[row("trip", None, TaskStatus::Completed)]);
    f.is_offline(true);
    let below = NewTask {
        parent_id: Some("trip".into()),
        ..new("pack")
    };
    let saved = f.creates(below, &["shoes"]).await.unwrap();
    assert_eq!(became(&stand(&saved.there)), ["pack Open waits"]);
    assert_eq!(became(&saved.followed.saved), ["trip Open waits"]);
    assert_eq!(became(&saved.subtasks), ["shoes Open waits"]);
    assert_eq!(saved.others, 1);
}

/// They follow it by what they are once it stands: what was done while it was created is open
/// again, too.
#[tokio::test]
async fn what_was_done_while_a_subtask_was_created_is_opened_by_it() {
    let f = Fixture::new();
    let trip = open("trip", None);
    f.has("L1", std::slice::from_ref(&trip));
    *f.provider.ends_at.lock().unwrap() = Some("create pack".into());
    let below = NewTask {
        parent_id: Some("trip".into()),
        ..new("pack")
    };
    let done = async {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        f.completes(&trip).await;
        f.provider.goes_on.notify_one();
    };
    let (saved, ()) = tokio::join!(f.creates(below, &[]), done);
    assert_eq!(became(&saved.unwrap().followed.saved), ["trip Open"]);
}

/// A save goes by what stands once another change of the family's statuses is through.
#[tokio::test]
async fn a_save_waits_for_the_statuses_of_its_family() {
    let f = Fixture::new();
    let [trip, ..] = trip(&f);
    let host = f.host();
    let turn = host.operations.family_turn(ACC, &trip.id).await;
    let mut saves = Box::pin(f.saves(chosen(&trip, TaskStatus::Completed)));
    let wait = std::time::Duration::from_millis(50);
    assert!(tokio::time::timeout(wait, &mut saves).await.is_err());
    assert!(f.sent().is_empty());
    drop(turn);
    assert_eq!(saves.await.unwrap().followed.saved.len(), 3);
}

/// The section an editor chose is that of the subtasks too, with the status they take
/// after it, on this device as at a provider.
#[tokio::test]
async fn a_section_takes_the_family_along() {
    let f = Fixture::new();
    let (home, trip) = f.local_trip();
    let section = f.store.local.create_section(&home, "Later", 0, None);
    let section = section.unwrap();
    let mut save = chosen(&trip, TaskStatus::Completed);
    save.edited.section_id = Some(section.id.clone());
    let saved = save_task(&f.host(), save).await.unwrap();
    assert_eq!(saved.there.rows.len(), 4);
    assert_eq!(saved.others, 3);
    assert!(saved.followed.failures.is_empty());
    let tasks = f.store.local.get_tasks(&home).await.unwrap();
    assert_eq!(tasks.len(), 4);
    for task in tasks {
        assert_eq!(
            task.section_id.as_ref(),
            Some(&section.id),
            "{}",
            task.title
        );
        assert_eq!(task.status, TaskStatus::Completed, "{}", task.title);
    }
}

/// One of them that is not let into the section has its status all the same, and nothing was
/// moved: each is under the id it had.
#[tokio::test]
async fn a_section_that_is_full_leaves_no_status_behind() {
    let f = Fixture::new();
    let [trip, ..] = trip(&f);
    f.provider.stops_at("file shoes", REFUSES);
    let mut save = chosen(&trip, TaskStatus::Completed);
    save.edited.section_id = Some("S".into());
    save.subtasks = titles(&["tickets"]);
    let saved = f.saves(save).await.unwrap();
    assert_eq!(saved.followed.saved.len(), 3);
    assert!(saved.followed.failures.is_empty());
    let stopped = saved.there.stopped.unwrap();
    assert!(stopped.missing.contains(&"shoes".to_string()));
    let first = &saved.there.rows[0];
    assert_eq!(first.from, first.task.id);
    let sent = f.provider.updated.lock().unwrap().clone();
    assert!(sent.iter().all(|task| task.status == TaskStatus::Completed));
    assert!(saved.subtasks.is_empty());
}
