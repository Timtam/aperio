//! Tasks that wait to stand in another list: until each copy stands, its original is only not
//! shown.

use std::sync::Arc;

use adapter_local::SearchFilters;
use cal_core::operation::{is_own_name, OperationState, PendingMark, SavedBy};
use cal_core::task_diff::TaskField;
use cal_core::{OriginalDeletion, TaskPriority, TaskStatus, WriteRefusal};
use chrono::NaiveDate;

use super::tests::{left_behind, placed, stands, target, task, Fixture, Provider, ACC};
use super::*;
use crate::cache::tests::task_list;
use crate::operations::{Along, ItemBegun, Meant, PendingOrigin, PendingWhat, Replaces, Run};
use crate::task_write::{create_task, delete_task, update_task, TaskSave};

impl Fixture {
    /// Three that stand below one another in `L1`, at the provider as in the cache.
    fn trip(&self) -> Task {
        let trip = task("trip", "L1", None);
        let pack = task("pack", "L1", Some("trip"));
        let shoes = task("shoes", "L1", Some("pack"));
        let family = [trip.clone(), pack, shoes];
        self.has("L1", &family);
        *self.provider.has.lock().unwrap() = family.to_vec();
        trip
    }

    /// `task`, which is called "bins", was to move to `L2`, where it was turned away. The change that waits for you.
    async fn is_turned_away(&self, task: &Task) -> String {
        self.is_offline(true);
        self.moves(task, "L2").await.unwrap();
        self.is_offline(false);
        self.provider
            .stops_at("bins", || Error::Forbidden("no".into()));
        self.runs().await;
        self.provider.fails_at.lock().unwrap().clear();
        self.waits_of("bins")
    }

    /// `task` gets a description, which waits.
    async fn describes(&self, before: Task) -> Task {
        let save = TaskSave {
            task: Task {
                description: Some("In May".into()),
                ..before.clone()
            },
            before,
            may_wait: true,
            by: SavedBy::You,
        };
        update_task(&self.host(), save).await.unwrap()
    }

    /// What the account's `list` shows: each title, `?` behind what waits and `!` behind what
    /// was turned away.
    fn shows(&self, list: &str) -> Vec<String> {
        let cache = &self.store.cache;
        let tasks = cache.shown_over(ACC, list, cache.read_tasks(ACC, list).unwrap());
        let said = tasks.into_iter().map(|task| match task.pending {
            None => task.title,
            Some(PendingMark::NotSaved) => format!("{}!", task.title),
            Some(_) => format!("{}?", task.title),
        });
        let mut said: Vec<_> = said.collect();
        said.sort();
        said
    }

    /// The titles of what the provider was told to create, each with what it is below.
    fn made(&self) -> Vec<String> {
        placed(&self.provider.created.lock().unwrap())
    }

    fn gone(&self) -> Vec<String> {
        self.provider.deleted.lock().unwrap().clone()
    }

    /// The titles of the changes that are `state`.
    fn listed(&self, state: OperationState) -> Vec<String> {
        let listed = self.store.operations.list().unwrap().changes;
        let of = listed.into_iter().filter(|change| change.state == state);
        of.map(|change| change.title).collect()
    }

    async fn runs(&self) {
        self.store.operations.run(Run::Everything).await;
    }

    /// `bins` waits to stand in `L2` as `title`, and meanwhile somebody else makes `theirs`
    /// of it in `L1`.
    async fn is_changed_as_it_moves(&self, title: &str, theirs: impl FnOnce(&mut Task)) {
        let mut bins = task("bins", "L1", None);
        self.has("L1", std::slice::from_ref(&bins));
        self.is_offline(true);
        let family = FamilyMove {
            task: bins.clone(),
            target: target("L2"),
            edited: Some(Task {
                title: title.into(),
                list_id: "L2".into(),
                ..bins.clone()
            }),
        };
        move_family(&self.host(), family).await.unwrap();
        theirs(&mut bins);
        self.is_now(bins);
        self.is_offline(false);
    }

    /// Somebody else made `task` of it.
    fn is_now(&self, mut task: Task) {
        task.etag = Some("2".into());
        let cache = &self.store.cache;
        let mut rows = cache.read_tasks(ACC, &task.list_id).unwrap();
        rows.retain(|row| row.id != task.id);
        rows.push(task.clone());
        self.has(&task.list_id, &rows);
        let mut has = self.provider.has.lock().unwrap();
        has.retain(|row| row.id != task.id);
        has.push(task);
    }

    /// Yours counts where the change of `title` is a question.
    async fn answers_mine(&self, title: &str) {
        let id = self.waits_of(title);
        assert!(self.store.operations.decide(&id, true).unwrap());
        self.runs().await;
    }

    /// What somebody else changed of each original you are asked about.
    fn asks_about(&self) -> Vec<Vec<TaskField>> {
        let listed = self.store.operations.list().unwrap().changes;
        let asks = listed
            .into_iter()
            .filter(|change| change.state == OperationState::Question);
        let what = asks.map(|change| match change.what {
            Some(PendingWhat::Task(what)) => what.their_fields,
            other => panic!("{other:?}"),
        });
        what.collect()
    }

    /// The new item as `list` shows it.
    fn copy_in(&self, list: &str, title: &str) -> Task {
        let cache = &self.store.cache;
        let shown = cache.shown_over(ACC, list, cache.read_tasks(ACC, list).unwrap());
        shown.into_iter().find(|task| task.title == title).unwrap()
    }
}

const NONE: [&str; 0] = [];

/// Your move of `task` into `L2`.
fn to_l2(task: &Task, may_wait: bool) -> TaskSave {
    TaskSave {
        task: Task {
            list_id: "L2".into(),
            ..task.clone()
        },
        before: task.clone(),
        may_wait,
        by: SavedBy::You,
    }
}

/// The provider may have done it.
fn unanswered() -> Error {
    Error::Network("reset".into())
}

/// With nobody to reach, the whole family stands in the new list already, and the old one
/// shows none of it. Later the copies are created, a parent before what is below it, and only
/// then do the originals go, the other way round.
#[tokio::test]
async fn a_family_waits_to_be_moved() {
    let f = Fixture::new();
    let trip = f.trip();
    f.is_offline(true);
    let there = f.moves(&trip, "L2").await.unwrap();
    assert!(there.stopped.is_none());
    assert_eq!(left_behind(&there), []);
    let rows = stands(&there);
    assert!(rows.iter().all(|task| is_own_name(&task.id)));
    assert!(rows.iter().all(|t| t.pending == Some(PendingMark::NotSent)));
    assert_eq!(f.shows("L1"), NONE);
    assert_eq!(f.shows("L2"), ["pack?", "shoes?", "trip?"]);
    assert_eq!(f.listed(OperationState::Waiting), ["trip", "pack", "shoes"]);
    let from = Some(PendingOrigin {
        list_id: "L1".into(),
        of_series: false,
    });
    let listed = f.store.operations.list().unwrap().changes;
    assert!(listed.iter().all(|change| change.origin == from));

    f.is_offline(false);
    f.runs().await;
    // They are told as what was moved, though nothing is left to delete.
    let told = f.store.operations.news().unwrap();
    let new: Vec<_> = told.iter().filter(|news| !news.of_a_move).collect();
    assert_eq!(new.len(), 3);
    assert!(new.iter().all(|news| news.origin == from));
    assert_eq!(f.made(), ["trip -", "pack new-trip", "shoes new-pack"]);
    assert_eq!(f.gone(), ["shoes", "pack", "trip"]);
    assert_eq!(f.shows("L1"), NONE);
    assert_eq!(f.listed(OperationState::Waiting), NONE);
}

/// Out of a list of this device they are not deleted before the copies stand either: nothing
/// there shows them, finds them or reminds of them.
#[tokio::test]
async fn a_family_of_this_device_waits_to_be_moved() {
    let f = Fixture::new();
    let (home, trip) = f.local_trip();
    let local = &f.store.local;
    let soon = (chrono::Utc::now() + chrono::Duration::hours(2)).with_timezone(&chrono::Local);
    let rings = Task {
        scheduled_date: Some(soon.date_naive()),
        scheduled_time: Some(soon.time()),
        reminders: vec![cal_core::Reminder {
            kind: cal_core::ReminderKind::Relative { minutes_before: 60 },
            sound: None,
        }],
        ..trip.clone()
    };
    local.update_task_with_spawn(rings.clone()).unwrap();
    let is_reminded = || {
        let now = chrono::Utc::now();
        let until = now + chrono::Duration::days(1);
        let due = crate::reminders::enumerate_local_triggers(&f.store.db.shared(), now, until);
        due.iter().any(|due| due.item_id == trip.id)
    };
    let is_found = || {
        let found = local.search("Trip", &SearchFilters::default()).unwrap();
        !found.tasks.is_empty()
    };
    assert!(is_reminded() && is_found());

    f.is_offline(true);
    let there = f.moves(&rings, "L1").await.unwrap();
    assert!(there.stopped.is_none());
    assert_eq!(f.left(&home).await, NONE);
    assert!(!is_reminded() && !is_found());
    assert!(local.get_task_by_id(&trip.id).unwrap().is_some());
    assert_eq!(f.shows("L1"), ["Book?", "Pack?", "Shoes?", "Trip?"]);

    f.is_offline(false);
    f.runs().await;
    assert_eq!(
        f.made(),
        ["Trip -", "Pack new-Trip", "Book new-Trip", "Shoes new-Pack"]
    );
    assert!(local.get_task_by_id(&trip.id).unwrap().is_none());
    let told = f.store.log_text().await;
    assert_eq!(told.matches("task.deleted").count(), 4);
    // What is below goes first: nothing is left without the task above it on the way.
    assert_eq!(told.matches("task.updated").count(), 0);
}

/// A copy that is turned away leaves its original where it was, and the ones above that: a
/// provider may delete with a task what is below it. Tried again, all of it goes.
#[tokio::test]
async fn a_copy_that_is_refused_keeps_the_originals_above_it() {
    for retried in [true, false] {
        let f = Fixture::new();
        let trip = f.trip();
        f.is_offline(true);
        f.moves(&trip, "L2").await.unwrap();
        f.is_offline(false);
        f.provider
            .stops_at("shoes", || Error::Forbidden("no".into()));
        f.runs().await;
        assert_eq!(f.made(), ["trip -", "pack new-trip"]);
        assert_eq!(f.gone(), NONE);
        assert_eq!(f.shows("L1"), ["pack", "shoes", "trip"]);
        assert_eq!(f.listed(OperationState::Refused), ["shoes"]);

        let id = f.waits_of("shoes");
        if retried {
            f.provider.fails_at.lock().unwrap().clear();
            f.store.operations.retry(&id).await.unwrap();
            f.runs().await;
            assert_eq!(f.gone(), ["shoes", "pack", "trip"]);
            assert_eq!(f.shows("L1"), NONE);
        } else {
            assert!(f.store.operations.discard(&id).unwrap());
            f.runs().await;
            assert_eq!(f.gone(), NONE);
            assert_eq!(f.shows("L1"), ["pack", "shoes", "trip"]);
        }
    }
}

/// Taken back, a move leaves the task where it was.
#[tokio::test]
async fn a_move_that_is_taken_back_leaves_the_task() {
    let f = Fixture::new();
    f.is_offline(true);
    let bins = task("bins", "L1", None);
    f.has("L1", std::slice::from_ref(&bins));
    f.moves(&bins, "L2").await.unwrap();
    assert_eq!(
        (f.shows("L1"), f.shows("L2")),
        (vec![], vec!["bins?".into()])
    );
    let id = f.waits_of("bins");
    assert!(f.store.operations.discard(&id).unwrap());
    assert_eq!(
        (f.shows("L1"), f.shows("L2")),
        (vec!["bins".into()], vec![])
    );
    f.is_offline(false);
    f.runs().await;
    assert_eq!((f.made(), f.gone()), (vec![], vec![]));
}

/// Taken back for a parent, a move leaves what is still to be moved below it where it was as
/// well. What you created below it in the new list was never anywhere else: it goes on.
#[tokio::test]
async fn what_waits_below_a_move_you_take_back_stays_as_well() {
    let f = Fixture::new();
    let trip = f.trip();
    f.is_offline(true);
    f.moves(&trip, "L2").await.unwrap();
    let copy = f.copy_in("L2", "trip");
    let new = NewTask::copy_of(&task("tent", "L2", Some(&copy.id)));
    let made = create_task(&f.host(), "L2", new, true, Asked::default()).await;
    assert!(made.unwrap().pending.is_some());
    f.store.views.take();
    assert!(f.store.operations.discard(&f.waits_of("trip")).unwrap());
    assert_eq!(f.store.views.take(), ["L1", "L2"]);
    assert_eq!(f.shows("L1"), ["pack", "shoes", "trip"]);
    assert_eq!(f.shows("L2"), ["tent?"]);
    assert_eq!(f.listed(OperationState::Waiting), ["tent"]);
    f.is_offline(false);
    f.runs().await;
    assert_eq!((f.made(), f.gone()), (vec!["tent -".into()], vec![]));
}

/// The new list cannot be read any more: all that was to be moved there is refused, and each
/// of the old lists shows its own again.
#[tokio::test]
async fn a_new_list_that_is_gone_shows_the_originals_again() {
    let f = Fixture::new();
    let home = f.local_list("Home");
    let milk = f.keeps(&home, "Milk", None);
    let bins = task("bins", "L1", None);
    f.has("L1", std::slice::from_ref(&bins));
    f.is_offline(true);
    f.moves(&bins, "L2").await.unwrap();
    f.moves(&milk, "L2").await.unwrap();
    f.is_offline(false);
    let gone = || Error::NotFound("404".into());
    f.provider.stops_at("read L2", gone);
    f.store.views.take();
    f.runs().await;
    let told = f.store.views.take();
    for list in ["L1", "L2", &home] {
        assert!(told.contains(&list.to_string()), "{list}: {told:?}");
    }
    assert_eq!(f.listed(OperationState::Refused), ["bins", "Milk"]);
    assert_eq!(f.shows("L1"), ["bins"]);
    assert_eq!(f.left(&home).await, ["Milk"]);
}

/// An original stands there again as long as the one below it cannot come. What you make of it
/// meanwhile its copy does not have: on this device it stays then, and at a provider you are
/// asked before it goes.
#[tokio::test]
async fn an_original_that_was_changed_while_it_was_shown_again_stays() {
    let no = || Error::Forbidden("no".into());

    let f = Fixture::new();
    let (home, trip) = f.local_trip();
    f.is_offline(true);
    f.moves(&trip, "L2").await.unwrap();
    f.is_offline(false);
    f.provider.stops_at("Shoes", no);
    f.runs().await;
    assert_eq!(f.left(&home).await.len(), 3);
    let save = TaskSave {
        task: Task {
            description: Some("In May".into()),
            ..trip.clone()
        },
        before: trip,
        may_wait: true,
        by: SavedBy::You,
    };
    update_task(&f.host(), save).await.unwrap();
    f.provider.fails_at.lock().unwrap().clear();
    let shoes = f.waits_of("Shoes");
    f.store.operations.retry(&shoes).await.unwrap();
    f.runs().await;
    assert_eq!(f.left(&home).await, ["Trip"]);

    let f = Fixture::new();
    let trip = f.trip();
    f.is_offline(true);
    f.moves(&trip, "L2").await.unwrap();
    f.is_offline(false);
    f.provider.stops_at("shoes", no);
    f.runs().await;
    f.is_now(Task {
        description: Some("In May".into()),
        ..trip
    });
    f.provider.fails_at.lock().unwrap().clear();
    let shoes = f.waits_of("shoes");
    f.store.operations.retry(&shoes).await.unwrap();
    f.runs().await;
    assert_eq!(f.gone(), ["shoes", "pack"]);
    assert_eq!(f.listed(OperationState::Question), ["trip"]);
}

/// What you change in Aperio of an original that is shown again, as its move was turned away,
/// goes along once that is tried again.
#[tokio::test]
async fn an_edit_after_the_move_was_turned_away_goes_along() {
    let f = Fixture::new();
    let bins = task("bins", "L1", None);
    f.has("L1", std::slice::from_ref(&bins));
    *f.provider.has.lock().unwrap() = vec![bins.clone()];
    let refused = f.is_turned_away(&bins).await;
    let edited = Task {
        description: Some("In May".into()),
        ..bins.clone()
    };
    let save = TaskSave {
        task: edited.clone(),
        before: bins,
        may_wait: true,
        by: SavedBy::You,
    };
    update_task(&f.host(), save).await.unwrap();
    f.is_now(edited);
    f.store.operations.retry(&refused).await.unwrap();
    f.runs().await;
    let created = f.provider.created.lock().unwrap().clone();
    let created = created.iter().map(|row| row.description.as_deref());
    assert_eq!(created.collect::<Vec<_>>(), [Some("In May")]);
    assert_eq!(f.gone(), ["bins"]);
}

/// So does a turn you complete there, whose provider moves the task on to its next day.
#[tokio::test]
async fn a_turn_done_after_the_move_was_turned_away_is_done() {
    let f = Fixture::new();
    let day = |day| chrono::NaiveDate::from_ymd_opt(2026, 9, day);
    let bins = Task {
        scheduled_date: day(7),
        recurrence: cal_core::recurrence::rrule_to_task_recurrence("FREQ=WEEKLY"),
        ..task("bins", "L1", None)
    };
    f.has("L1", std::slice::from_ref(&bins));
    *f.provider.has.lock().unwrap() = vec![bins.clone()];
    let refused = f.is_turned_away(&bins).await;
    let next = Task {
        scheduled_date: day(14),
        ..bins.clone()
    };
    *f.provider.comes_back.lock().unwrap() = Some(next.clone());
    let save = TaskSave {
        task: Task {
            status: TaskStatus::Completed,
            ..bins.clone()
        },
        before: bins,
        may_wait: true,
        by: SavedBy::You,
    };
    update_task(&f.host(), save).await.unwrap();
    f.is_now(next);
    f.store.operations.retry(&refused).await.unwrap();
    f.runs().await;
    let created = f.provider.created.lock().unwrap().clone();
    let open = created.iter().filter(|row| row.status == TaskStatus::Open);
    let days: Vec<_> = open.map(|row| row.scheduled_date).collect();
    assert_eq!(days, [day(14)]);
    assert_eq!(f.gone(), ["bins"]);
}

/// The task above one that was turned away is shown again too. What you change of it is not
/// lost with it, though it still waits when you try the other one again.
#[tokio::test]
async fn an_edit_above_one_that_was_turned_away_is_not_lost() {
    let f = Fixture::new();
    let trip = f.trip();
    f.is_offline(true);
    f.moves(&trip, "L2").await.unwrap();
    f.is_offline(false);
    f.provider
        .stops_at("shoes", || Error::Forbidden("no".into()));
    f.runs().await;
    let refused = f.waits_of("shoes");
    f.provider.fails_at.lock().unwrap().clear();
    f.is_offline(true);
    let edited = f.describes(trip).await;
    f.store.operations.retry(&refused).await.unwrap();
    assert_eq!(f.listed(OperationState::Refused), ["shoes"]);
    f.is_offline(false);
    f.runs().await;
    f.is_now(Task {
        pending: None,
        ..edited
    });
    f.store.operations.retry(&refused).await.unwrap();
    f.runs().await;
    assert!(!f.gone().contains(&"trip".into()), "{:?}", f.gone());
    assert_eq!(f.listed(OperationState::Question), ["trip"]);
}

/// Whatever you changed above it goes out first when you try it again, all of it at once.
#[tokio::test]
async fn all_edits_above_one_that_was_turned_away_go_first() {
    let f = Fixture::new();
    let trip = f.trip();
    let pack = task("pack", "L1", Some("trip"));
    f.is_offline(true);
    f.moves(&trip, "L2").await.unwrap();
    f.is_offline(false);
    f.provider
        .stops_at("shoes", || Error::Forbidden("no".into()));
    f.runs().await;
    let refused = f.waits_of("shoes");
    f.provider.fails_at.lock().unwrap().clear();
    f.is_offline(true);
    for task in [trip, pack] {
        f.describes(task).await;
    }
    f.is_offline(false);
    f.store.operations.retry(&refused).await.unwrap();
    assert_eq!(f.listed(OperationState::Refused), NONE);
}

/// What you changed above it before you moved them is in the copy that stands already. It is
/// no question, though it arrives only after the other one was turned away.
#[tokio::test]
async fn an_edit_from_before_the_move_is_no_question() {
    let f = Fixture::new();
    let trip = f.trip();
    let there = Arc::new(Provider::default());
    f.store
        .task_account("acc-b", "caldav", there.clone(), &["M1"]);
    let lists = [task_list("M1")];
    f.store.cache.replace_task_lists("acc-b", &lists).unwrap();
    f.store.operations.pause(ACC, true).unwrap();
    let edited = f.describes(trip).await;
    *there.offline.lock().unwrap() = true;
    f.moves(&edited, "M1").await.unwrap();
    *there.offline.lock().unwrap() = false;
    there.stops_at("shoes", || Error::Forbidden("no".into()));
    f.runs().await;
    assert_eq!(f.listed(OperationState::Refused), ["shoes"]);
    let refused = f.waits_of("shoes");
    there.fails_at.lock().unwrap().clear();
    f.store.operations.pause(ACC, false).unwrap();
    f.runs().await;
    f.is_now(Task {
        pending: None,
        ..edited
    });
    f.store.operations.retry(&refused).await.unwrap();
    for _ in 0..3 {
        f.runs().await;
    }
    assert_eq!(f.listed(OperationState::Question), NONE);
    assert!(f.gone().contains(&"trip".into()), "{:?}", f.gone());
}

/// Deleted in the new list, a task that waits to stand there is meant to be gone from the old
/// one as well.
#[tokio::test]
async fn a_copy_you_delete_takes_its_original_along() {
    let f = Fixture::new();
    let bins = task("bins", "L1", None);
    f.has("L1", std::slice::from_ref(&bins));
    *f.provider.has.lock().unwrap() = vec![bins.clone()];
    f.is_offline(true);
    f.moves(&bins, "L2").await.unwrap();
    let copy = f.copy_in("L2", "bins");
    let left = delete_task(&f.host(), copy.id, "L2".into(), true).await;
    assert!(left.unwrap().is_none());
    assert_eq!(f.shows("L2"), NONE);
    f.is_offline(false);
    f.runs().await;
    assert_eq!((f.made(), f.gone()), (vec![], vec!["bins".into()]));
}

/// What somebody else changes of the original while the copy waits goes along, and nobody asks
/// about it when the original goes. What counts in the old list only does not go along.
#[tokio::test]
async fn a_copy_takes_along_what_others_changed_meanwhile() {
    let f = Fixture::new();
    let theirs = |bins: &mut Task| {
        bins.description = Some("Both of them".into());
        bins.section_id = Some("Kitchen".into());
        bins.parent_id = Some("trip".into());
        bins.assignees = vec![crate::task_status::tests::person("ben")];
    };
    f.is_changed_as_it_moves("Bins out", theirs).await;
    f.runs().await;
    let made = f.provider.created.lock().unwrap().clone();
    let [made] = &made[..] else {
        panic!("one is made: {made:?}");
    };
    assert_eq!(made.title, "Bins out");
    assert_eq!(made.description.as_deref(), Some("Both of them"));
    assert_eq!((&made.section_id, &made.parent_id), (&None, &None));
    assert!(made.assignees.iter().all(|one| one.id != "ben"));
    assert_eq!(f.gone(), ["bins"]);
    assert_eq!(f.listed(OperationState::Question), NONE);
}

/// Where both of you changed the same, yours counts in the new list, and theirs is not gone
/// with the original before you were asked. What they changed besides goes along. Both of you
/// made the same of it: there is nothing to ask.
#[tokio::test]
async fn what_both_changed_is_asked_about_before_the_original_goes() {
    for (title, is_asked) in [("The bins", true), ("Bins out", false)] {
        let f = Fixture::new();
        let theirs = |bins: &mut Task| {
            bins.title = title.into();
            bins.description = Some("Both of them".into());
        };
        f.is_changed_as_it_moves("Bins out", theirs).await;
        f.runs().await;
        let made = f.provider.created.lock().unwrap().clone();
        let made = made
            .iter()
            .map(|it| (&*it.title, it.description.as_deref()));
        let made: Vec<_> = made.collect();
        assert_eq!(made, [("Bins out", Some("Both of them"))]);
        if is_asked {
            assert_eq!(f.gone(), NONE);
            assert_eq!(f.listed(OperationState::Question), ["bins"]);
            f.answers_mine("bins").await;
        }
        assert_eq!(f.gone(), ["bins"]);
        assert_eq!(f.listed(OperationState::Question), NONE);
    }
}

/// An original of this device goes without a question: what another device of yours made of it
/// is your own.
#[tokio::test]
async fn an_original_of_this_device_is_not_asked_about() {
    let f = Fixture::new();
    let home = f.local_list("Home");
    let bins = f.keeps(&home, "Bins", None);
    f.is_offline(true);
    let family = FamilyMove {
        task: bins.clone(),
        target: target("L2"),
        edited: Some(Task {
            title: "Bins out".into(),
            list_id: "L2".into(),
            ..bins.clone()
        }),
    };
    move_family(&f.host(), family).await.unwrap();
    let theirs = Task {
        title: "The bins".into(),
        description: Some("Both of them".into()),
        ..bins.clone()
    };
    f.store.local.update_task_sync(theirs).unwrap();
    f.is_offline(false);
    f.runs().await;
    let made = f.provider.created.lock().unwrap().clone();
    let made = made
        .iter()
        .map(|it| (&*it.title, it.description.as_deref()));
    let made: Vec<_> = made.collect();
    assert_eq!(made, [("Bins out", Some("Both of them"))]);
    assert!(f.store.local.get_task_by_id(&bins.id).unwrap().is_none());
    assert_eq!(f.listed(OperationState::Question), NONE);
}

/// What goes out is what others made of the original by then. Where no answer comes, that is
/// what is looked for, so the copy is not made twice, and nothing of it is set back.
#[tokio::test]
async fn a_copy_is_looked_for_as_it_went_out() {
    let f = Fixture::new();
    let theirs = |bins: &mut Task| {
        bins.title = "The bins".into();
        bins.status = TaskStatus::Completed;
        bins.completed_at = Some(chrono::Utc::now());
    };
    f.is_changed_as_it_moves("bins", theirs).await;
    f.provider.stops_at("The bins", unanswered);
    f.runs().await;
    assert_eq!(f.listed(OperationState::Waiting), ["The bins"]);
    let copy = f.copy_in("L2", "The bins");
    assert_eq!(copy.status, TaskStatus::Completed);
    f.is_now(Task {
        id: "arrived".into(),
        pending: None,
        ..copy
    });
    f.provider.fails_at.lock().unwrap().clear();
    f.runs().await;
    assert_eq!((f.made(), f.gone()), (vec![], vec!["bins".into()]));
    assert!(f.provider.updated.lock().unwrap().is_empty());
    assert_eq!(f.shows("L2"), ["The bins"]);
}

/// The copy went out, and only then did another device of yours change the original of this
/// one. The copy does not have that, so the original stays.
#[tokio::test]
async fn an_original_of_this_device_that_is_changed_too_late_stays() {
    for is_late in [true, false] {
        let f = Fixture::new();
        let home = f.local_list("Home");
        let bins = f.keeps(&home, "Bins", None);
        f.is_offline(true);
        f.moves(&bins, "L2").await.unwrap();
        f.is_offline(false);
        f.provider.stops_at("Bins", unanswered);
        f.runs().await;
        let arrived = Task {
            id: "arrived".into(),
            pending: None,
            ..f.copy_in("L2", "Bins")
        };
        f.is_now(arrived);
        if is_late {
            let late = Task {
                description: Some("Both of them".into()),
                ..bins
            };
            f.store.local.update_task_sync(late).unwrap();
        }
        f.runs().await;
        assert_eq!(f.made(), NONE);
        assert_eq!(f.left(&home).await.len(), usize::from(is_late));
    }
}

/// An account that keeps one date takes the day a task is due for it. Moved there, that is what
/// your change and theirs are compared by.
#[tokio::test]
async fn what_both_changed_is_told_by_what_the_new_account_keeps() {
    for yours in [None, NaiveDate::from_ymd_opt(2026, 12, 24)] {
        let f = Fixture::new();
        let (account, list) = ("acc-g", "G1");
        let provider = f.provider.clone();
        f.store.task_account(account, "google", provider, &[list]);
        let cache = &f.store.cache;
        let lists = [task_list(list)];
        cache.replace_task_lists(account, &lists).unwrap();
        let mut bins = Task {
            scheduled_date: None,
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_time: None,
            ..task("bins", "L1", None)
        };
        f.has("L1", std::slice::from_ref(&bins));
        f.is_offline(true);
        let edited = yours.map(|day| Task {
            list_id: list.into(),
            scheduled_date: Some(day),
            deadline_date: None,
            ..bins.clone()
        });
        let family = FamilyMove {
            task: bins.clone(),
            target: target(list),
            edited,
        };
        move_family(&f.host(), family).await.unwrap();
        let theirs = NaiveDate::from_ymd_opt(2026, 12, 22);
        bins.deadline_date = theirs;
        bins.description = Some("Both of them".into());
        bins.priority = TaskPriority::High;
        f.is_now(bins);
        f.is_offline(false);
        // The original is in another account, whose turn comes with the next look.
        f.runs().await;
        f.runs().await;
        let made = f.provider.created.lock().unwrap().clone();
        let made: Vec<_> = made
            .iter()
            .map(|it| (it.scheduled_date, it.description.as_deref()))
            .collect();
        assert_eq!(made, [(yours.or(theirs), Some("Both of them"))]);
        // You are asked about the day alone: what else they changed went along.
        assert_eq!(
            f.asks_about(),
            Vec::from_iter(yours.map(|_| [TaskField::DeadlineDate]))
        );
        assert_eq!(f.gone().len(), usize::from(yours.is_none()));
    }
}

/// Both of you gave the task another day, they by clearing the one it was planned for. Each of
/// their two changes alone says the same day as before in an account that keeps one.
#[tokio::test]
async fn a_day_both_changed_is_asked_about_though_no_single_change_says_so() {
    let f = Fixture::new();
    let (account, list) = ("acc-g", "G1");
    f.store
        .task_account(account, "google", f.provider.clone(), &[list]);
    let lists = [task_list(list)];
    f.store.cache.replace_task_lists(account, &lists).unwrap();
    let day = |day| NaiveDate::from_ymd_opt(2026, 12, day);
    let mut bins = Task {
        scheduled_date: day(22),
        scheduled_time: None,
        scheduled_end_time: None,
        deadline_date: day(22),
        deadline_time: None,
        ..task("bins", "L1", None)
    };
    f.has("L1", std::slice::from_ref(&bins));
    f.is_offline(true);
    let family = FamilyMove {
        task: bins.clone(),
        target: target(list),
        edited: Some(Task {
            list_id: list.into(),
            scheduled_date: day(24),
            deadline_date: None,
            ..bins.clone()
        }),
    };
    move_family(&f.host(), family).await.unwrap();
    (bins.scheduled_date, bins.deadline_date) = (None, day(26));
    f.is_now(bins);
    f.is_offline(false);
    f.runs().await;
    f.runs().await;
    let made = f.provider.created.lock().unwrap().clone();
    let made: Vec<_> = made.iter().map(|it| it.scheduled_date).collect();
    assert_eq!(made, [day(24)]);
    assert_eq!(f.gone(), NONE);
    assert_eq!(f.listed(OperationState::Question), ["bins"]);
}

/// The answer about the copy got lost, and you go on writing in it. What you save then counts
/// like what you moved it with: theirs is asked about, unless it is what you wrote yourself.
#[tokio::test]
async fn what_you_save_over_the_copy_since_is_yours_as_well() {
    for (theirs, is_asked) in [("Theirs", true), ("Mine", false), ("Moved", false)] {
        let f = Fixture::new();
        f.is_changed_as_it_moves("Moved", |_| ()).await;
        f.provider.stops_at("Moved", unanswered);
        f.runs().await;
        let copy = f.copy_in("L2", "Moved");
        let mine = Task {
            title: "Mine".into(),
            ..copy.clone()
        };
        let save = TaskSave {
            task: mine,
            before: copy,
            may_wait: true,
            by: SavedBy::You,
        };
        update_task(&f.host(), save).await.unwrap();
        f.is_now(Task {
            title: theirs.into(),
            ..task("bins", "L1", None)
        });
        f.provider.fails_at.lock().unwrap().clear();
        f.runs().await;
        f.runs().await;
        assert_eq!(f.provider.created.lock().unwrap().len(), 1, "{theirs}");
        assert_eq!(f.gone().is_empty(), is_asked, "{theirs}");
        let asks = f.listed(OperationState::Question);
        assert_eq!(asks.len(), usize::from(is_asked), "{theirs}");
    }
}

/// What waits to be moved is found once, where it is to stand.
#[tokio::test]
async fn what_waits_to_be_moved_is_found_in_its_new_list_only() {
    // Some providers name the version with the task.
    for id in ["bins", "bins|v1"] {
        let f = Fixture::new();
        let bins = Task {
            title: "Bins".into(),
            ..task(id, "L1", None)
        };
        f.has("L1", std::slice::from_ref(&bins));
        let found = || {
            let cache = &f.store.cache;
            let found = cache.search_tasks_fts("bins", &SearchFilters::default());
            let lists = found.unwrap().into_iter().map(|task| task.list_id);
            lists.collect::<Vec<_>>()
        };
        assert_eq!(found(), ["L1"]);
        f.is_offline(true);
        f.moves(&bins, "L2").await.unwrap();
        assert_eq!(found(), ["L2"], "{id}");
        assert!(f.store.operations.discard(&f.waits_of("Bins")).unwrap());
        assert_eq!(found(), ["L1"]);
    }
}

/// A change of the task that was turned away before does not bring it back in its old list.
#[tokio::test]
async fn a_task_whose_change_was_turned_away_is_found_in_its_new_list_only() {
    let f = Fixture::new();
    let bins = task("bins", "L1", None);
    f.has("L1", std::slice::from_ref(&bins));
    f.is_offline(true);
    let full = TaskSave {
        task: Task {
            title: "bins full".into(),
            ..bins.clone()
        },
        before: bins.clone(),
        may_wait: true,
        by: SavedBy::You,
    };
    update_task(&f.host(), full).await.unwrap();
    f.is_offline(false);
    (f.provider).stops_at("bins full", || Error::Forbidden("no".into()));
    f.runs().await;
    assert_eq!(f.listed(OperationState::Refused), ["bins full"]);
    f.is_offline(true);
    f.moves(&bins, "L2").await.unwrap();
    let cache = &f.store.cache;
    let found = cache.search_tasks_fts("bins", &SearchFilters::default());
    let lists = found.unwrap().into_iter().map(|task| task.list_id);
    assert_eq!(lists.collect::<Vec<_>>(), ["L2"]);
}

/// The title others gave the original goes along. A task that has that one in the new list
/// already is not taken for the copy where the first try gets no answer.
#[tokio::test]
async fn what_already_has_the_title_that_goes_along_is_not_the_copy() {
    let f = Fixture::new();
    let named = |bins: &mut Task| bins.title = "The bins".into();
    let mut other = task("other", "L2", None);
    named(&mut other);
    f.is_changed_as_it_moves("bins", named).await;
    f.is_now(other);
    f.provider.stops_at("The bins", unanswered);
    f.runs().await;
    assert_eq!((f.made(), f.gone()), (vec![], vec![]));
    f.provider.fails_at.lock().unwrap().clear();
    f.runs().await;
    assert_eq!(f.made(), ["The bins -"]);
    assert_eq!(f.gone(), ["bins"]);
}

/// A copy of the old list that is still open somewhere changes nothing any more: what you save
/// there would be lost with the original, and deleting it would not stop the copy.
#[tokio::test]
async fn an_original_that_waits_to_go_is_not_written() {
    let f = Fixture::new();
    let (home, trip) = f.local_trip();
    let bins = task("bins", "L1", None);
    f.has("L1", std::slice::from_ref(&bins));
    f.is_offline(true);
    f.moves(&bins, "L2").await.unwrap();
    f.moves(&trip, "L2").await.unwrap();
    for (old, list) in [(bins, "L1"), (trip, &*home)] {
        let save = TaskSave {
            task: Task {
                title: "Later".into(),
                ..old.clone()
            },
            before: old.clone(),
            may_wait: true,
            by: SavedBy::You,
        };
        let saved = update_task(&f.host(), save).await;
        assert!(matches!(saved, Err(Error::NotFound(_))), "{saved:?}");
        let deleted = delete_task(&f.host(), old.id, list.into(), true).await;
        assert!(matches!(deleted, Err(Error::NotFound(_))), "{deleted:?}");
    }
    assert_eq!(f.shows("L2").len(), 5);
}

/// The provider answers for the task and not for its subtask: the task's original goes once the
/// subtask stands there too, and is not shown until then.
#[tokio::test]
async fn an_original_goes_with_the_one_below_it_that_waits() {
    let f = Fixture::new();
    let trip = f.trip();
    f.provider.stops_at("pack", || Error::unreached("no route"));
    let there = f.moves(&trip, "L2").await.unwrap();
    assert!(there.stopped.is_none());
    let waits = OriginalDeletion::Waits;
    assert_eq!(left_behind(&there), [("trip", waits)]);
    assert_eq!(f.shows("L1"), NONE);
    assert_eq!(f.gone(), NONE);
    f.provider.fails_at.lock().unwrap().clear();
    f.runs().await;
    assert_eq!(f.gone(), ["shoes", "pack", "trip"]);
}

/// The same out of a list of this device, where nothing asks about what is below a task that
/// is deleted.
#[tokio::test]
async fn an_original_of_this_device_goes_with_the_one_below_it_that_waits() {
    let f = Fixture::new();
    let (home, trip) = f.local_trip();
    f.provider.stops_at("Pack", || Error::unreached("no route"));
    let there = f.moves(&trip, "L1").await.unwrap();
    let waits = OriginalDeletion::Waits;
    assert_eq!(left_behind(&there), [(&*trip.id, waits)]);
    assert_eq!(f.left(&home).await, NONE);
    let stands = || f.store.local.get_task_by_id(&trip.id).unwrap().is_some();
    assert!(stands());
    f.provider.fails_at.lock().unwrap().clear();
    f.runs().await;
    assert!(!stands());
}

/// The subtask that waits is deleted before it is sent: nothing keeps the task's original any
/// longer.
#[tokio::test]
async fn an_original_goes_when_the_one_below_it_is_deleted() {
    let f = Fixture::new();
    let trip = f.trip();
    f.provider.stops_at("pack", || Error::unreached("no route"));
    f.moves(&trip, "L2").await.unwrap();
    f.provider.fails_at.lock().unwrap().clear();
    let pack = f.copy_in("L2", "pack");
    delete_task(&f.host(), pack.id, "L2".into(), true)
        .await
        .unwrap();
    f.runs().await;
    assert_eq!(f.gone(), ["shoes", "pack", "trip"]);
    assert_eq!(f.made(), ["trip -"]);
}

/// The one below is on its way for somebody who waits for the answer. It is shown until it
/// stands, and the original above it goes only then.
#[tokio::test]
async fn an_original_goes_with_the_one_below_it_that_is_on_its_way() {
    let f = Fixture::new();
    let trip = f.trip();
    let pack = task("pack", "L1", Some("trip"));
    let operations = &f.store.operations;
    let copy = crate::moves::moved_task(&pack);
    let copy = operations.new_task(ACC, "L2", copy, None);
    let along = Along {
        replaces: Some(Replaces {
            account: ACC,
            list: "L1",
            item: &pack,
            apart: &[],
            yours: &[],
            unread: false,
        }),
        ..Along::default()
    };
    let meant = Meant {
        by: SavedBy::You,
        tells: false,
    };
    let begun = operations.begin_new(ACC, "L2", copy, along, meant);
    let ItemBegun::Goes { sent, .. } = begun.unwrap() else {
        panic!("it waits");
    };
    assert_eq!(f.shows("L1"), ["pack", "shoes", "trip"]);
    update_task(&f.host(), to_l2(&trip, true)).await.unwrap();
    f.runs().await;
    assert_eq!((f.made(), f.gone()), (vec!["trip -".into()], vec![]));
    // Only the task above it is left in the old list.
    f.has("L1", std::slice::from_ref(&trip));
    *f.provider.has.lock().unwrap() = vec![trip];
    let stands = Task {
        id: "new-pack".into(),
        list_id: "L2".into(),
        ..pack
    };
    operations.copy_saved(&sent, &stands);
    // Whoever waited for the answer deletes that one.
    let kept = f.store.db.with_read_conn(|c| {
        let count = "SELECT COUNT(*) FROM write_operations WHERE item_id = 'pack'";
        let kept = c.query_row(count, [], |r| r.get::<_, i64>(0));
        kept.map_err(crate::db::DbError::from)
    });
    assert_eq!(kept.unwrap(), 0);
    f.runs().await;
    assert_eq!(f.gone(), ["trip"]);
}

/// Aperio ended between a copy that stands and the deletion of its original on this device:
/// that is made up for at the next start.
#[tokio::test]
async fn an_original_of_this_device_goes_at_the_next_start() {
    let f = Fixture::new();
    let home = f.local_list("Home");
    let bins = f.keeps(&home, "Bins", None);
    let row = (&home, &bins.id, serde_json::to_string(&bins).unwrap());
    let due = |c: &rusqlite::Connection| {
        let kept = c.execute(
            "INSERT INTO replaced_items (operation_id, own, account_id, list_id, item_id, item_json)
             VALUES (NULL, 1, 'local', ?1, ?2, ?3)",
            (row.0, row.1, &row.2),
        );
        kept.map_err(crate::db::DbError::from)
    };
    f.store.db.with_conn(due).unwrap();
    assert_eq!(f.left(&home).await, NONE);
    let runner = tokio::spawn(Arc::clone(&f.store.operations).keep_running());
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    runner.abort();
    assert!(f.store.local.get_task_by_id(&bins.id).unwrap().is_none());
    assert_eq!(f.store.log_text().await.matches("task.deleted").count(), 1);
    // It was gone already, and the other devices were not told.
    f.store.db.with_conn(due).unwrap();
    f.store.operations.originals_here_go();
    assert_eq!(f.store.log_text().await.matches("task.deleted").count(), 2);
    let left = |c: &rusqlite::Connection| {
        let count = "SELECT COUNT(*) FROM replaced_items";
        c.query_row(count, [], |r| r.get::<_, i64>(0))
            .map_err(crate::db::DbError::from)
    };
    assert_eq!(f.store.db.with_read_conn(left).unwrap(), 0);
}

/// `moved_away` (migration 0072) says in words of its own which changes may still arrive.
#[tokio::test]
async fn an_original_is_shown_again_once_its_copy_cannot_come() {
    let f = Fixture::new();
    f.is_offline(true);
    let bins = task("bins", "L1", None);
    f.has("L1", std::slice::from_ref(&bins));
    f.moves(&bins, "L2").await.unwrap();
    for state in OperationState::ALL {
        // One that is on its way for somebody who waits for the answer is not in the queue.
        for queued in [true, false] {
            let is_hidden = f.store.db.with_conn(|c| {
                let set = "UPDATE write_operations SET state = ?1, queued = ?2";
                c.execute(set, (state.word(), queued))?;
                let hidden = "SELECT COUNT(*) FROM moved_away WHERE item_id = 'bins'";
                let is = c.query_row(hidden, [], |r| r.get::<_, i64>(0))? == 1;
                Ok::<_, crate::db::DbError>(is)
            });
            let hides = queued && state.is_open();
            assert_eq!(is_hidden.unwrap(), hides, "{state:?} {queued}");
            assert_eq!(f.shows("L1").is_empty(), hides, "{state:?} {queued}");
        }
    }
}

/// Two moves of one task from the same view: the first waits, and the second finds nothing to
/// move any more.
#[tokio::test]
async fn a_task_that_waits_is_moved_once() {
    let f = Fixture::new();
    f.is_offline(true);
    let bins = task("bins", "L1", None);
    f.has("L1", std::slice::from_ref(&bins));
    let host = f.host();
    let turn = f.store.operations.turn(ACC, "bins").await;
    let moving = || update_task(&host, to_l2(&bins, true));
    let (first, second, ()) = tokio::join!(moving(), moving(), async { drop(turn) });
    assert!(first.is_ok());
    assert!(second.is_err(), "{second:?}");
    assert_eq!(f.shows("L2"), ["bins?"]);
}

/// Its parent waits to be created, and the journal takes nothing more: it is not created
/// below something that nobody but Aperio knows.
#[tokio::test]
async fn a_task_is_not_created_below_one_that_waits() {
    let f = Fixture::new();
    f.is_offline(true);
    let (trip, bins) = (task("trip", "L1", None), task("bins", "L1", None));
    f.has("L1", &[trip.clone(), bins.clone()]);
    f.moves(&trip, "L2").await.unwrap();
    f.is_offline(false);
    let mut below = to_l2(&bins, true);
    below.task.parent_id = Some(f.copy_in("L2", "trip").id);
    let full = "CREATE TRIGGER full BEFORE INSERT ON write_operations
                BEGIN SELECT RAISE(ABORT, 'full'); END";
    let conn = |c: &rusqlite::Connection| c.execute_batch(full);
    f.store.db.with_conn(conn).unwrap();
    let failed = update_task(&f.host(), below).await.unwrap_err();
    assert_eq!(failed.refusal(), Some(WriteRefusal::EarlierChangeWaits));
    assert_eq!((f.made(), f.gone()), (vec![], vec![]));
}

/// The phone hides none of its own reminders, so a move out of one of its lists does not wait.
#[tokio::test]
async fn a_task_of_the_devices_own_reminders_does_not_wait_to_be_moved() {
    let f = Fixture::new();
    let (account, list) = ("acc-d", "D1");
    let kind = crate::accounts::AdapterKind::DEVICE_CALENDAR;
    let provider = f.provider.clone();
    f.store.task_account(account, kind, provider, &[list]);
    let bins = task("bins", list, None);
    let rows = std::slice::from_ref(&bins);
    f.store
        .cache
        .replace_list_tasks(account, list, rows)
        .unwrap();
    f.is_offline(true);
    assert!(update_task(&f.host(), to_l2(&bins, true)).await.is_err());
    assert_eq!(f.shows("L2"), NONE);
    assert_eq!(f.listed(OperationState::Waiting), NONE);
}

/// Whoever moved the task at once deletes its original too, and Aperio does not do so again.
#[tokio::test]
async fn an_original_of_a_move_that_went_at_once_is_deleted_once() {
    let f = Fixture::new();
    let bins = task("bins", "L1", None);
    f.has("L1", std::slice::from_ref(&bins));
    *f.provider.has.lock().unwrap() = vec![bins.clone()];
    update_task(&f.host(), to_l2(&bins, true)).await.unwrap();
    f.runs().await;
    assert_eq!(f.gone(), ["bins"]);
    assert!(f.store.operations.list().unwrap().changes.is_empty());
}

/// Where the surface cannot show what waits, a move is refused, and nothing is left behind.
#[tokio::test]
async fn a_move_that_may_not_wait_fails() {
    let f = Fixture::new();
    f.is_offline(true);
    let bins = task("bins", "L1", None);
    f.has("L1", std::slice::from_ref(&bins));
    assert!(update_task(&f.host(), to_l2(&bins, false)).await.is_err());
    assert_eq!(
        (f.shows("L1"), f.shows("L2")),
        (vec!["bins".into()], vec![])
    );
    assert_eq!(f.listed(OperationState::Waiting), NONE);
}
