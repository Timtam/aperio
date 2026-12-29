//! What is said of the tasks you pressed, saved, moved or deleted: one that did not fully
//! work is never silent, never says that nothing changed where something may have, and
//! says nothing as done that is not.

use cal_core::message::spoken::say;
use cal_core::operation::PendingMark;
use cal_core::{BusyDetail, BusyReach, ErrorClass, ASSIGNEES_STEP, STATUS_STEP};

use super::*;
use crate::task_family::{FamilyRow, FamilyStopped};
use crate::task_status::tests::open;

const FAMILY_NOT_ALL: &str = "Nicht jede Aufgabe darüber oder darunter";
const NOT_CHANGED: &str = "„Umzug\" konnte nicht geändert werden: ";

fn root() -> Task {
    open("Umzug", None)
}

fn kid() -> Task {
    Task {
        status: TaskStatus::Completed,
        ..open("Kartons", Some("Umzug"))
    }
}

fn waits(task: Task) -> Task {
    Task {
        pending: Some(PendingMark::NotSent),
        ..task
    }
}

fn busy() -> WriteError {
    Error::provider_busy(BusyDetail::ServerBusy, BusyReach::Account).to_write_error()
}

fn lost() -> WriteError {
    WriteError::new(ErrorClass::Network, "connection reset")
}

fn forbidden() -> WriteError {
    WriteError::new(ErrorClass::Forbidden, "no access")
}

/// Saved in part: the step after `cause` did not land.
fn partly(step: &str, cause: WriteError) -> WriteError {
    Error::from(cause).after_landed(step).to_write_error()
}

fn written(saved: Vec<Task>, failures: Vec<WriteError>) -> StatusesWritten {
    StatusesWritten {
        saved,
        failures,
        ..StatusesWritten::default()
    }
}

/// How much stands, and what is said in German.
fn told(done: &TaskDone) -> (Stands, String) {
    (done.outcome.stands, say("de", &done.outcome.said))
}

/// A press that makes `Umzug` done.
fn press(others: usize, written: StatusesWritten) -> TaskDone {
    let changed = StatusChanged {
        status: TaskStatus::Completed,
        others,
        written,
    };
    pressed(root(), changed, &WaitingFacts::default())
}

/// A press that `Umzug` itself did not take.
fn not_taken(own: WriteError, saved: Vec<Task>, failures: Vec<WriteError>) -> TaskDone {
    let own_failure = Some(Box::new(own));
    let others = saved.len() + failures.len();
    press(
        others,
        StatusesWritten {
            own_failure,
            ..written(saved, failures)
        },
    )
}

#[test]
fn a_press_names_the_task_and_how_many_went_along() {
    let done = Task {
        status: TaskStatus::Completed,
        ..root()
    };
    let alone = press(0, written(vec![done.clone()], vec![]));
    assert_eq!(told(&alone), (Stands::Whole, "Umzug erledigt.".into()));
    assert_eq!(alone.task, Some(done.clone()));
    let with = "Umzug erledigt. Eine weitere Aufgabe wurde mit aktualisiert.";
    let both = press(1, written(vec![done, kid()], vec![]));
    assert_eq!(told(&both), (Stands::Whole, with.into()));
    // It had the status already itself.
    let already = press(1, written(vec![kid()], vec![]));
    assert_eq!(told(&already), (Stands::Whole, with.into()));
    let task = already.task.expect("it stands");
    assert_eq!((&*task.id, task.status), ("Umzug", TaskStatus::Completed));
    let nothing = press(0, written(vec![], vec![]));
    assert_eq!(told(&nothing), (Stands::Whole, "Umzug erledigt.".into()));
}

#[test]
fn a_press_says_what_of_it_waits() {
    let (stands, said) = told(&press(0, written(vec![waits(root())], vec![])));
    assert_eq!(stands, Stands::Whole);
    assert!(said.starts_with("Umzug erledigt. "), "{said}");
}

#[test]
fn a_press_that_was_turned_away_says_why_and_nothing_as_done() {
    let refused = not_taken(busy(), vec![], vec![]);
    let (stands, said) = told(&refused);
    assert_eq!((stands, &refused.task), (Stands::Nothing, &None));
    assert!(said.starts_with(NOT_CHANGED), "{said}");
    assert!(said.contains("ausgelastet"), "{said}");
    assert!(!said.contains("erledigt."), "{said}");
}

#[test]
fn a_press_never_says_that_nothing_changed_where_its_family_did_or_may_have() {
    let said = |saved, failures| told(&not_taken(busy(), saved, failures)).1;
    let alone = said(vec![], vec![]);
    for other in [said(vec![kid()], vec![]), said(vec![], vec![lost()])] {
        assert!(other.starts_with(NOT_CHANGED), "{other}");
        assert_ne!(other, alone);
    }
    assert_eq!(
        told(&not_taken(forbidden(), vec![], vec![lost()])).1,
        "„Umzug\" konnte nicht geändert werden: Diese Änderung ist nicht angekommen, denn der \
         Anbieter erlaubt es nicht (no access). Ob eine andere Aufgabe darüber oder darunter den \
         neuen Status übernommen hat, ist unklar, denn die Verbindung zum Anbieter ist \
         gescheitert (connection reset). Prüfe, was angekommen ist."
    );
}

#[test]
fn a_press_counts_what_did_not_follow_and_says_why() {
    let (stands, said) = told(&press(1, written(vec![root()], vec![busy()])));
    assert_eq!(stands, Stands::Partly);
    let counts = "Umzug erledigt. 0 von 1 weiteren Aufgaben mit aktualisiert, eine fehlgeschlagen.";
    assert!(said.starts_with(counts), "{said}");
    assert!(said.contains("ausgelastet"), "{said}");
    assert!(said.contains("später noch einmal"), "{said}");
}

#[test]
fn a_task_saved_in_part_with_its_status_took_it() {
    let took = |step: &str, failures| not_taken(partly(step, busy()), vec![kid()], failures);
    let (stands, said) = told(&took(ASSIGNEES_STEP, vec![]));
    assert_eq!(stands, Stands::Partly);
    assert!(
        !said.contains(NOT_CHANGED) && !said.contains(FAMILY_NOT_ALL),
        "{said}"
    );
    // Not where it was the status that was turned away.
    let (stands, said) = told(&took(STATUS_STEP, vec![]));
    assert_eq!(stands, Stands::Nothing);
    assert!(said.contains(NOT_CHANGED), "{said}");
    // What did not follow is said, and not one that has the status.
    let behind = told(&took(ASSIGNEES_STEP, vec![busy()])).1;
    assert!(behind.contains(FAMILY_NOT_ALL), "{behind}");
    let behind = told(&took(ASSIGNEES_STEP, vec![partly(ASSIGNEES_STEP, busy())])).1;
    assert!(!behind.contains(FAMILY_NOT_ALL), "{behind}");
}

#[test]
fn a_new_subtask_says_that_it_stands_and_who_above_did_not_follow() {
    let added = |task, above| {
        let created = SubtaskCreated { task, above };
        told(&subtask_added(created, &WaitingFacts::default()))
    };
    let plain = added(kid(), written(vec![], vec![]));
    assert_eq!(plain, (Stands::Whole, "Kartons hinzugefügt.".into()));
    let (stands, said) = added(kid(), written(vec![], vec![busy()]));
    assert_eq!(stands, Stands::Partly);
    assert!(
        said.starts_with(&plain.1) && said.contains(FAMILY_NOT_ALL),
        "{said}"
    );
    let (_, one) = added(waits(kid()), written(vec![], vec![]));
    let (_, both) = added(waits(kid()), written(vec![waits(root())], vec![]));
    assert_ne!(one, both);
    assert!(both.contains('2'), "{both}");
}

#[test]
fn a_deletion_says_that_the_task_is_gone_or_waits_to_be() {
    let gone = |waits, above| {
        let gone = key("actions.deleted").with("title", "Kartons");
        removed(gone, TaskDeleted { waits, above }, &WaitingFacts::default())
    };
    let plain = gone(None, written(vec![], vec![]));
    assert_eq!(told(&plain), (Stands::Whole, "Kartons gelöscht.".into()));
    assert_eq!(plain.task, None);
    let (stands, behind) = told(&gone(None, written(vec![], vec![busy()])));
    assert_eq!(stands, Stands::Partly);
    assert!(
        behind.contains(&format!("Kartons gelöscht. {FAMILY_NOT_ALL}")),
        "{behind}"
    );
    let shown = Task {
        pending: Some(PendingMark::Deleting),
        ..kid()
    };
    let waits = gone(Some(shown.clone()), written(vec![], vec![]));
    assert_eq!(waits.task, Some(shown));
    let said = told(&waits).1;
    assert!(
        said.contains("Kartons") && !said.contains("gelöscht."),
        "{said}"
    );
}

/// `Umzug` as it stands once its editor saved it, as `more` makes of it.
fn stands(more: impl FnOnce(&mut TaskSaved)) -> TaskSaved {
    let mut saved = TaskSaved {
        there: FamilyThere {
            rows: vec![FamilyRow {
                from: "Umzug".into(),
                task: root(),
            }],
            stopped: None,
        },
        own_failure: None,
        others: 0,
        followed: StatusesWritten::default(),
        subtasks: Vec::new(),
        subtasks_stopped: None,
    };
    more(&mut saved);
    saved
}

/// What an editor says of it that was left with the subtasks `new`.
fn saves(saved: TaskSaved, new: &[&str]) -> TaskDone {
    let new: Vec<String> = new.iter().map(|title| (*title).to_owned()).collect();
    let done = Message::from(key("actions.saved").with("title", "Umzug"));
    edited(
        saved,
        Message::default(),
        done,
        &new,
        &WaitingFacts::default(),
    )
}

#[test]
fn an_editor_closes_with_one_word_where_all_of_it_came_through() {
    assert_eq!(
        told(&saves(stands(|_| {}), &[])),
        (Stands::Whole, "Umzug gespeichert.".into())
    );
    let all = stands(|saved| {
        saved.followed.saved = vec![kid()];
        saved.subtasks = vec![kid()];
    });
    let done = saves(all, &["Kartons"]);
    assert_eq!(told(&done), (Stands::Whole, "Umzug gespeichert.".into()));
    assert!(done.to_create.is_empty());
}

#[test]
fn an_editor_says_whether_the_task_waits_or_how_many_do() {
    let waiting = |subtasks| {
        let saved = stands(|saved| {
            saved.there.rows[0].task = waits(root());
            saved.subtasks = subtasks;
        });
        told(&saves(saved, &[]))
    };
    let (stands_so, alone) = waiting(vec![]);
    let (_, both) = waiting(vec![waits(kid())]);
    assert_eq!(stands_so, Stands::Whole);
    assert!(alone.starts_with("Umzug gespeichert. "), "{alone}");
    assert_ne!(alone, both);
    assert!(both.contains('2'), "{both}");
}

#[test]
fn an_editor_that_saved_nothing_stays_open_and_one_that_did_names_what_is_missing() {
    let new = ["Kartons".to_owned(), "Farbe".to_owned()];
    let (stands_so, said) = told(&not_edited(&Error::from(busy()), &new));
    assert_eq!(stands_so, Stands::Nothing);
    // The form keeps them, and saving again creates them.
    assert!(
        said.contains("ausgelastet") && !said.contains("Kartons"),
        "{said}"
    );
    let half = Error::from(partly(ASSIGNEES_STEP, forbidden()));
    let (stands_so, said) = told(&not_edited(&half, &new));
    assert_eq!(stands_so, Stands::Partly);
    assert!(
        said.contains("Diese 2 Unteraufgaben wurden nicht angelegt: „Kartons"),
        "{said}"
    );
}

#[test]
fn an_editor_says_which_of_the_family_did_not_take_the_status() {
    let behind = stands(|saved| saved.followed.failures = vec![busy()]);
    let (stands_so, said) = told(&saves(behind, &[]));
    assert_eq!(stands_so, Stands::Partly);
    let both = format!("Umzug gespeichert. {FAMILY_NOT_ALL}");
    assert!(said.starts_with(&both), "{said}");
    let half = stands(|saved| {
        saved.there.rows.clear();
        saved.own_failure = Some(Box::new(partly(ASSIGNEES_STEP, forbidden())));
        saved.followed.failures = vec![lost()];
    });
    let (stands_so, said) = told(&saves(half, &["Kartons"]));
    assert_eq!(stands_so, Stands::Partly);
    assert!(
        said.contains(FAMILY_NOT_ALL) && !said.contains("gespeichert. "),
        "{said}"
    );
    assert!(said.contains("„Kartons“ wurde nicht angelegt"), "{said}");
}

/// The subtask `missing` first failed for `why`, and those after it were not created.
fn stopped_at_new(why: WriteError, missing: &[&str]) -> TaskDone {
    let titles = missing.iter().map(|title| (*title).to_owned()).collect();
    let saved = stands(|saved| {
        saved.subtasks = vec![kid()];
        saved.subtasks_stopped = Some(SubtasksStopped {
            failure: Box::new(why),
            missing: titles,
        });
    });
    saves(saved, missing)
}

#[test]
fn an_editor_goes_on_with_the_subtasks_that_are_left() {
    let done = stopped_at_new(forbidden(), &["Farbe", "Pinsel"]);
    let (stands_so, said) = told(&done);
    assert_eq!(stands_so, Stands::Partly);
    assert_eq!(done.to_create, ["Farbe", "Pinsel"]);
    assert_eq!(done.task.expect("the task").id, "Umzug");
    assert!(
        said.contains("„Umzug“ wurde angelegt, die Unteraufgaben"),
        "{said}"
    );
    let busy = stopped_at_new(busy(), &["Farbe"]);
    assert_eq!(busy.to_create, ["Farbe"]);
    assert!(told(&busy).1.contains("später"));
}

#[test]
fn an_editor_never_creates_a_subtask_again_that_may_stand() {
    for why in [partly(ASSIGNEES_STEP, forbidden()), lost()] {
        let done = stopped_at_new(why.clone(), &["Farbe", "Pinsel"]);
        assert_eq!(done.to_create, ["Pinsel"]);
        assert!(told(&done).1.contains("Farbe"));
        let last = stopped_at_new(why, &["Farbe"]);
        assert!(last.to_create.is_empty());
        let (stands_so, said) = told(&last);
        assert_eq!(stands_so, Stands::Partly);
        assert!(said.contains("rüfe"), "{said}");
    }
}

#[test]
fn a_family_that_stopped_says_so_and_nothing_as_done() {
    let there = |stopped: bool| FamilyThere {
        rows: vec![FamilyRow {
            from: "old".into(),
            task: root(),
        }],
        stopped: stopped.then(|| FamilyStopped {
            failure: Box::new(partly("subtasks", busy())),
            missing: vec!["Kartons".into()],
            deeper: false,
        }),
    };
    let done = || key("dialogs.moveCopy.moved").with("title", "Umzug");
    let facts = WaitingFacts::default();
    let whole = came(there(false), Message::default(), done(), &facts);
    assert_eq!(
        told(&whole),
        (Stands::Whole, "„Umzug\" wurde verschoben.".into())
    );
    assert_eq!(whole.task, Some(root()));
    let more = write_failed(&Failure::from(&busy()));
    let (stands_so, said) = told(&came(there(true), more, done(), &facts));
    assert_eq!(stands_so, Stands::Partly);
    assert!(!said.contains("wurde verschoben."), "{said}");
}
