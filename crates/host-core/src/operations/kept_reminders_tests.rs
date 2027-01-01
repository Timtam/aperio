//! Reminders a list does not store ([`crate::task_reminders`]), through the write path both
//! apps share and through the waiting changes. The provider of these tests stores none.

use cal_core::{Reminder, ReminderKind, TaskLocalReminders, TaskRecurrence};

use super::*;

fn before(minutes_before: i64) -> Reminder {
    Reminder {
        kind: ReminderKind::Relative { minutes_before },
        sound: None,
    }
}

fn ringing(title: &str) -> NewTask {
    NewTask {
        reminders: vec![before(10)],
        ..new(title)
    }
}

/// What Aperio keeps in all: list, task and how many reminders.
fn kept(s: &Surface) -> Vec<(String, String, usize)> {
    let sql = "SELECT list_id, task_id, json_array_length(reminders) FROM task_local_reminders
                ORDER BY list_id, task_id";
    s.db.with_conn(|c| {
        let mut stmt = c.prepare(sql).unwrap();
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
        rows.unwrap().map(Result::unwrap).collect()
    })
}

fn one(list: &str, task: &str, reminders: usize) -> Vec<(String, String, usize)> {
    vec![(list.into(), task.into(), reminders)]
}

/// Another device kept `reminders` for the task `id` last.
fn came(s: &Surface, id: &str, reminders: &[Reminder]) {
    came_at(s, id, reminders, "2026-08-01T00:00:00Z");
}

fn came_at(s: &Surface, id: &str, reminders: &[Reminder], at: &str) {
    let row = TaskLocalReminders {
        list_id: LIST.into(),
        task_id: id.into(),
        reminders: reminders.to_vec(),
        updated_at: at.into(),
    };
    s.db.with_conn(|c| crate::task_reminders::put(c, &row))
        .unwrap();
}

/// A reminder is shown with its task, and the provider hears nothing of it: neither as it is
/// set, nor with another change, nor as it is taken away.
#[tokio::test]
async fn a_reminder_the_list_does_not_store_stays_in_aperio() {
    let s = Surface::new().await;
    let task = s.shown("t1");
    let saved = s.saves(&task, |t| t.reminders = vec![before(10)]);
    let saved = saved.await.unwrap();
    assert_eq!(saved.reminders, [before(10)]);
    assert_eq!(s.board.asked(), [""; 0]);
    assert_eq!(s.heard.take(), ["written list-1", "changed"]);
    assert_eq!(s.shown("t1").reminders, [before(10)]);
    assert_eq!(s.shown("t2").reminders, []);

    let task = s.shown("t1");
    let saved = s.saves(&task, |t| t.title = "Two".into());
    assert_eq!(saved.await.unwrap().reminders, [before(10)]);
    assert_eq!(s.board.asked(), ["save Two"]);
    assert_eq!(s.board.row("t1").reminders, []);
    s.refresh().await;
    assert_eq!(s.shown("t1").reminders, [before(10)]);

    s.saves(&s.shown("t1"), |t| t.reminders.clear())
        .await
        .unwrap();
    assert_eq!(s.board.asked(), [""; 0]);
    assert_eq!(s.shown("t1").reminders, []);
    // That there is none any more is what the other devices are told.
    assert_eq!(kept(&s), one(LIST, "t1", 0));
}

/// A save changes what it changed itself: what came from another device while the editor was
/// open stays.
#[tokio::test]
async fn a_reminder_that_came_meanwhile_stays() {
    let s = Surface::new().await;
    let opened = s.shown("t1");
    came(&s, "t1", &[before(5)]);
    let saved = s.saves(&opened, |t| t.reminders = vec![before(10)]);
    assert_eq!(saved.await.unwrap().reminders, [before(5), before(10)]);
    let opened = s.shown("t1");
    came(&s, "t1", &[before(10)]);
    let saved = s.saves(&opened, |t| t.title = "Two".into());
    assert_eq!(saved.await.unwrap().reminders, [before(10)]);
    assert_eq!(s.board.row("t1").reminders, []);
}

/// It goes along to another list as well.
#[tokio::test]
async fn a_reminder_that_came_meanwhile_moves_along() {
    let s = Surface::new().await;
    came(&s, "t1", &[before(10)]);
    let opened = s.shown("t1");
    came(&s, "t1", &[before(10), before(5)]);
    let moved = s.saves(&opened, |t| t.list_id = OTHER.into()).await;
    assert_eq!(moved.unwrap().reminders, [before(10), before(5)]);

    came(&s, "t2", &[before(10)]);
    let opened = s.shown("t2");
    came(&s, "t2", &[before(10), before(5)]);
    let moved = s.saves(&opened, |t| {
        t.list_id = OTHER.into();
        t.reminders.clear();
    });
    assert_eq!(moved.await.unwrap().reminders, [before(5)]);
}

/// Two devices can have kept something of one task under another id each: what was decided
/// last counts, whichever id that is.
#[tokio::test]
async fn what_was_decided_last_counts() {
    let s = Surface::new().await;
    s.board
        .elsewhere("t1", |row| row.series_id = Some("s-1".into()));
    s.refresh().await;
    came_at(&s, "s-1", &[before(5)], "2026-08-02T01:00:00+02:00");
    came_at(&s, "t1", &[before(10)], "2026-08-02T00:00:00Z");
    assert_eq!(s.shown("t1").reminders, [before(10)]);
    came_at(&s, "s-1", &[], "2026-08-02T00:00:01Z");
    assert_eq!(s.shown("t1").reminders, []);
}

/// An editor that was opened before its task stood saves over what is kept of it since.
#[tokio::test]
async fn an_editor_opened_before_its_task_stood_changes_what_is_kept() {
    let s = Surface::new().await;
    let opened = s.creates_later(ringing("Buy")).await;
    s.goes_out().await;
    s.refresh().await;
    s.board.asked();
    let saved = s.saves(&opened, |t| t.reminders = vec![before(5)]).await;
    assert_eq!(saved.unwrap().reminders, [before(5)]);
    assert_eq!(s.board.asked(), [""; 0]);
    assert_eq!(s.titled("Buy").reminders, [before(5)]);
    let saved = s.saves(&s.titled("Buy"), |t| t.reminders.clear()).await;
    assert_eq!(saved.unwrap().reminders, []);
    assert_eq!(s.titled("Buy").reminders, []);
}

/// A task that stands without a part of it keeps its reminder, and you are told of the part.
#[tokio::test]
async fn a_task_that_stands_in_part_keeps_its_reminder() {
    let asked_for = |title: &str| NewTask {
        keep_what_landed: false,
        ..ringing(title)
    };
    let without = |s: &Surface, part, why| {
        *s.board.without.lock().unwrap() = Some((part, why));
    };
    let s = Surface::new().await;
    without(&s, TaskPart::Assignees, read_only());
    let err = s.creates(asked_for("Buy")).await.unwrap_err();
    assert_eq!(err.partly_saved_step(), Some("assignees"));
    s.refresh().await;
    assert_eq!(s.titled("Buy").reminders, [before(10)]);
    // One without its section stands as it does without a reminder.
    without(&s, TaskPart::Section, read_only());
    let made = s.creates(asked_for("Bake")).await.unwrap();
    assert_eq!((made.left_out, made.reminders), (vec![], vec![before(10)]));

    // An edit too. One of which nothing arrived leaves all as it was.
    let partly = read_only().after_landed("assignees");
    for (id, answer, kept) in [
        ("t1", Answer::Lost(partly), vec![before(10)]),
        ("t2", Answer::Fails(read_only()), vec![]),
    ] {
        s.board.answers(answer);
        let opened = s.shown(id);
        let saved = s.saves(&opened, |t| {
            t.title = "Changed".into();
            t.reminders = vec![before(10)];
        });
        saved.await.unwrap_err();
        s.refresh().await;
        assert_eq!(s.shown(id).reminders, kept, "{id}");
    }

    // A busy provider takes the rest later.
    let s = Surface::new().await;
    without(&s, TaskPart::Assignees, busy());
    let made = s.creates(asked_for("Buy")).await.unwrap();
    assert_eq!(made.reminders, [before(10)]);
    s.goes_out().await;
    s.refresh().await;
    assert_eq!(s.titles(), ["Buy"]);
    assert_eq!(s.titled("Buy").reminders, [before(10)]);
}

/// The copy of a turn that is completed with the move keeps it where the completion fails.
#[tokio::test]
async fn a_copy_whose_turn_stays_open_keeps_its_reminder() {
    let s = Surface::new().await;
    let on_demand = TaskRecurrence {
        anchor: cal_core::RecurrenceAnchor::FromCompletion,
        ..weekly("").recurrence.unwrap()
    };
    let water = NewTask {
        recurrence: Some(on_demand),
        ..ringing("Water")
    };
    s.creates(water).await.unwrap();
    s.refresh().await;
    s.board.answers(Answer::Meanwhile(Box::new(|_| ())));
    s.board.answers(Answer::Fails(read_only()));
    let opened = s.titled("Water");
    let moved = s.saves(&opened, |t| {
        t.list_id = OTHER.into();
        t.status = TaskStatus::Completed;
    });
    moved.await.unwrap_err();
    crate::cache::refresh_tasks(&s.cache, &*s.board, ACC, OTHER)
        .await
        .unwrap();
    let there = s.cache.shown_tasks(ACC, OTHER).unwrap();
    assert_eq!(there.len(), 1);
    assert_eq!(there[0].status, TaskStatus::Open);
    assert_eq!(there[0].reminders, [before(10)]);
}

/// A new task keeps its reminder: where it stands at once, where its provider names it by its
/// address as well once it is read, and where it waits, under the name Aperio gave it.
#[tokio::test]
async fn a_new_task_keeps_its_reminder() {
    for (waits, addressed) in [(false, false), (false, true), (true, false), (true, true)] {
        let s = Surface::new().await;
        s.board.addressed.store(addressed, Ordering::SeqCst);
        if waits {
            let made = s.creates_later(ringing("Buy")).await;
            assert_eq!(made.reminders, [before(10)]);
            assert_eq!(s.titled("Buy").reminders, [before(10)]);
            assert_eq!(kept(&s), one(LIST, &made.id, 1));
            s.goes_out().await;
        } else {
            let made = s.creates(ringing("Buy")).await.unwrap();
            assert_eq!(made.reminders, [before(10)]);
        }
        s.refresh().await;
        assert_eq!(
            s.titled("Buy").reminders,
            [before(10)],
            "{waits} {addressed}"
        );
        assert_eq!(kept(&s).len(), 1);
        assert!(!is_own_name(&kept(&s)[0].1));
        assert!(s
            .board
            .rows
            .lock()
            .unwrap()
            .iter()
            .all(|t| t.reminders.is_empty()));
    }
}

/// A task that is not to come any more, or that is deleted, leaves no reminder.
#[tokio::test]
async fn a_deleted_task_leaves_no_reminder() {
    let s = Surface::new().await;
    let made = s.creates_later(ringing("Buy")).await;
    s.deletes(&made).await.unwrap();
    assert_eq!(kept(&s), []);

    for waits in [false, true] {
        let s = Surface::new().await;
        came(&s, "t1", &[before(10)]);
        if waits {
            s.hold();
            let shown = s.deletes(&s.shown("t1")).await.unwrap().unwrap();
            assert_eq!(shown.reminders, [before(10)]);
            assert_eq!(kept(&s), one(LIST, "t1", 1));
            s.goes_out().await;
        } else {
            s.deletes(&s.shown("t1")).await.unwrap();
        }
        assert_eq!(kept(&s), one(LIST, "t1", 0), "{waits}");
    }
}

/// A moved task takes its reminder along, whether its copy stands at once or waits.
#[tokio::test]
async fn a_reminder_moves_along() {
    for waits in [false, true] {
        let s = Surface::new().await;
        came(&s, "t1", &[before(10)]);
        if waits {
            s.hold();
        }
        let task = s.shown("t1");
        let moved = s.saves(&task, |t| t.list_id = OTHER.into());
        assert_eq!(moved.await.unwrap().reminders, [before(10)]);
        if waits {
            s.goes_out().await;
        }
        crate::cache::refresh_tasks(&s.cache, &*s.board, ACC, OTHER)
            .await
            .unwrap();
        let there = s.cache.shown_tasks(ACC, OTHER).unwrap();
        assert_eq!(there.len(), 1);
        assert_eq!(there[0].reminders, [before(10)], "{waits}");
        // What is left of it where it was: that there is none.
        let was = one(LIST, "t1", 0).remove(0);
        assert!(kept(&s).contains(&was), "{waits}: {:?}", kept(&s));
        assert_eq!(kept(&s).len(), 2);
    }
}

/// Aperio's own lists store every reminder: one that comes from there is split as the list it
/// goes to has it, and one that goes there takes all along.
#[tokio::test]
async fn a_reminder_moves_from_and_to_an_own_list() {
    let s = Surface::new().await;
    let own = s.local.create_task_list("Own", None, None, None, None);
    let own = own.unwrap().id;
    let made = create_task(&s.host(), &own, ringing("Buy"), Asked::default()).await;
    let made = made.unwrap();
    assert_eq!(made.reminders, [before(10)]);
    assert_eq!(kept(&s), []);

    let there = s.saves_in(&own, &made, |t| t.list_id = LIST.into());
    let there = there.await.unwrap();
    assert_eq!(there.reminders, [before(10)]);
    assert_eq!(s.board.row(&there.id).reminders, []);
    assert_eq!(kept(&s), one(LIST, &there.id, 1));

    let back = s.saves(&there, |t| t.list_id.clone_from(&own)).await;
    let back = back.unwrap();
    let stored = s.local.get_task_by_id(&back.id).unwrap().unwrap();
    assert_eq!(stored.reminders, [before(10)]);
    assert_eq!(kept(&s), one(LIST, &there.id, 0));
}

/// The next turn of a task Aperio repeats by itself rings as the one before did, and the
/// reminder stays as a turn is deleted.
#[tokio::test]
async fn the_next_turn_keeps_the_reminder() {
    let s = Surface::new().await;
    let on_demand = TaskRecurrence {
        anchor: cal_core::RecurrenceAnchor::FromCompletion,
        ..weekly("").recurrence.unwrap()
    };
    let water = NewTask {
        recurrence: Some(on_demand),
        ..ringing("Water")
    };
    s.creates(water).await.unwrap();
    s.refresh().await;
    let first = s.titled("Water");
    let series = first.series_id.clone().unwrap();
    assert_eq!(kept(&s), one(LIST, &series, 1));
    s.saves(&first, |t| t.status = TaskStatus::Completed)
        .await
        .unwrap();
    s.refresh().await;
    let rows = s.cache.shown_tasks(ACC, LIST).unwrap();
    let next = rows.iter().find(|t| t.title == "Water" && t.id != first.id);
    let next = next.expect("a next turn").clone();
    assert_eq!(next.reminders, [before(10)]);

    s.deletes(&first).await.unwrap();
    assert_eq!(s.shown(&next.id).reminders, [before(10)]);
    assert_eq!(kept(&s), one(LIST, &series, 1));
}

/// An old turn that is moved after the one still to do leaves that its reminder.
#[tokio::test]
async fn an_old_turn_says_nothing_of_the_one_still_to_do() {
    let s = Surface::new().await;
    for id in ["t1", "t2"] {
        s.board.elsewhere(id, |row| {
            row.series_id = Some("s-1".into());
            if id == "t2" {
                done(row);
            }
        });
    }
    s.refresh().await;
    came(&s, "s-1", &[before(10)]);
    let there = (OTHER.to_owned(), "s-1".to_owned(), 1);
    for id in ["t1", "t2"] {
        let opened = s.shown(id);
        let moved = s.saves(&opened, |t| {
            t.list_id = OTHER.into();
            if id == "t2" {
                t.reminders.clear();
            }
        });
        moved.await.unwrap();
        assert!(kept(&s).contains(&there), "{id}: {:?}", kept(&s));
    }
}

/// What only Aperio has does not go to a list that gets room for it: where that save is turned
/// away in the end, it would be gone here and not be there.
#[tokio::test]
async fn what_aperio_keeps_stays_with_it() {
    let s = Surface::new().await;
    came(&s, "t1", &[before(5)]);
    let reminders = crate::task_reminders::TaskReminders {
        db: &s.db,
        event_log: &s.log,
    };
    let keeps = cal_core::ReminderCapabilities {
        only_one: true,
        ..Default::default()
    };
    let mut opened = s.shown("t1");
    opened.reminders.insert(0, before(10));
    let taken_off = |now: &[Reminder]| {
        let mut task = opened.clone();
        task.reminders = now.to_vec();
        let mut stood = opened.clone();
        reminders.taken_off((&mut task, &mut stood), keeps);
        assert_eq!(stood.reminders, [before(10)]);
        task.reminders
    };
    assert_eq!(taken_off(&[before(5)]), []);
    assert_eq!(taken_off(&[before(5), before(15)]), [before(15)]);
}

/// A search finds a task with its reminder: an editor may open on what it found.
#[tokio::test]
async fn a_found_task_has_its_reminder() {
    let s = Surface::new().await;
    came(&s, "t1", &[before(10)]);
    let found = s
        .cache
        .search_tasks_fts("Task", &Default::default())
        .unwrap();
    let rings: Vec<_> = found.iter().filter(|t| !t.reminders.is_empty()).collect();
    assert_eq!(rings.len(), 1);
    assert_eq!(rings[0].id, "t1");
}
