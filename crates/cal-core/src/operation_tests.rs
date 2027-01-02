use super::*;
use crate::task_diff::tests::{at, day, person, task, weekly};
use crate::{
    BusyDetail, BusyReach, RecurrenceAnchor, RecurrenceEnd, RecurrenceFrequency, TaskPriority,
    TaskRecurrence, TaskStatus, WriteRefusal, ASSIGNEES_STEP,
};

fn busy() -> Error {
    Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account)
}

fn edited(base: &Task, change: impl FnOnce(&mut Task)) -> TaskChange {
    let mut target = base.clone();
    change(&mut target);
    TaskChange::edit(base.clone(), target).expect("the edit changes something")
}

#[test]
fn each_word_names_its_kind_and_its_state() {
    for kind in OperationKind::ALL {
        assert_eq!(OperationKind::from_word(kind.word()), Some(kind));
    }
    for state in OperationState::ALL {
        assert_eq!(OperationState::from_word(state.word()), Some(state));
    }
    assert_eq!(OperationKind::from_word("task.archive"), None);
    assert_eq!(OperationState::from_word("paused"), None);
}

#[test]
fn a_task_says_what_its_change_waits_for() {
    use OperationKind::{DeleteTask, EditTask};
    use OperationState::*;
    let said = [
        (EditTask, Waiting, Some(PendingMark::NotSent)),
        (EditTask, Sending, Some(PendingMark::Unconfirmed)),
        (DeleteTask, Waiting, Some(PendingMark::Deleting)),
        (DeleteTask, Sending, Some(PendingMark::Deleting)),
        (EditTask, Question, Some(PendingMark::Question)),
        (DeleteTask, Question, Some(PendingMark::DeletionQuestion)),
        (EditTask, Refused, Some(PendingMark::NotSaved)),
        (DeleteTask, Refused, Some(PendingMark::NotSaved)),
        (EditTask, GivenUp, None),
        (EditTask, Landed, None),
    ];
    for (kind, state, mark) in said {
        assert_eq!(
            pending_mark(kind, false, state, false),
            mark,
            "{kind:?} {state:?}"
        );
    }
    // A task beside it is to be created: this one was saved. One you created yourself
    // is shown as one you changed.
    for state in OperationState::ALL {
        for unsure in [false, true] {
            let mark = |kind| pending_mark(kind, false, state, unsure);
            assert_eq!(mark(OperationKind::CreateTask), mark(EditTask), "{state:?}");
        }
    }
    for kind in [OperationKind::NextTurn, OperationKind::TurnRecord] {
        for state in OperationState::ALL {
            assert_eq!(
                pending_mark(kind, false, state, true),
                None,
                "{kind:?} {state:?}"
            );
        }
    }
    // A request that may have arrived: "not sent" would not be true.
    let unsure = |kind| pending_mark(kind, false, Waiting, true);
    assert_eq!(unsure(EditTask), Some(PendingMark::Unconfirmed));
    assert_eq!(unsure(DeleteTask), Some(PendingMark::Deleting));
    // One you do not want any more deletes nothing.
    let taken_back = |state| pending_mark(DeleteTask, true, state, true);
    assert_eq!(taken_back(Waiting), Some(PendingMark::Unconfirmed));
    assert_eq!(taken_back(Sending), Some(PendingMark::Unconfirmed));
}

/// A contact is changed and deleted as a task is.
#[test]
fn a_contact_waits_as_a_task_does() {
    use OperationKind::*;
    for (contact, task) in [(EditContact, EditTask), (DeleteContact, DeleteTask)] {
        assert_eq!(
            (contact.subject(), task.subject()),
            (Subject::Contact, Subject::Task)
        );
        for state in OperationState::ALL {
            for (taken_back, unsure) in [(false, false), (false, true), (true, true)] {
                assert_eq!(
                    pending_mark(contact, taken_back, state, unsure),
                    pending_mark(task, taken_back, state, unsure)
                );
            }
        }
        let gone = Error::NotFound("gone".into());
        for err in [busy(), gone, Error::Conflict("412".into())] {
            assert_eq!(step_outcome(contact, &err), step_outcome(task, &err));
        }
    }
}

/// A change of a meeting, and its deletion, wait as those of a contact do.
#[test]
fn a_meeting_waits_as_a_contact_does() {
    use OperationKind::{DeleteContact, DeleteMeeting, EditContact, EditMeeting};
    let gone = Error::NotFound("gone".into());
    let not_yours = Error::server_refused(403, "not yours");
    for (meeting, contact) in [(EditMeeting, EditContact), (DeleteMeeting, DeleteContact)] {
        assert_eq!(meeting.subject(), Subject::Meeting);
        assert_eq!(meeting.is_deletion(), contact.is_deletion());
        for state in OperationState::ALL {
            for (taken_back, unsure) in [(false, false), (false, true), (true, true)] {
                let mark = |kind| pending_mark(kind, taken_back, state, unsure);
                assert_eq!(mark(meeting), mark(contact));
            }
        }
        for err in [&gone, &not_yours] {
            let outcome = |kind| step_outcome(kind, err);
            assert_eq!(outcome(meeting), outcome(contact));
        }
    }
    let outcome = |kind| step_outcome(kind, &gone);
    assert_eq!(outcome(EditMeeting), StepOutcome::Refused);
    assert_eq!(outcome(DeleteMeeting), StepOutcome::Landed);
}

#[test]
fn an_answer_says_what_becomes_of_the_change() {
    use OperationKind::{DeleteTask, EditTask};
    let partly = |cause: Error| cause.after_landed(ASSIGNEES_STEP);
    let answers = [
        (busy(), StepOutcome::Held(Hold::Busy)),
        (
            Error::unreached("no route"),
            StepOutcome::Held(Hold::Offline),
        ),
        (
            Error::Authentication("401".into()),
            StepOutcome::Held(Hold::SignIn),
        ),
        (Error::Network("timed out".into()), StepOutcome::Unsure),
        (Error::Protocol("HTTP 502".into()), StepOutcome::Unsure),
        (Error::Conflict("412".into()), StepOutcome::Outdated),
        (
            Error::server_refused(403, "read only"),
            StepOutcome::Refused,
        ),
        (
            Error::refused(ErrorClass::Conflict, WriteRefusal::UidTaken, "no"),
            StepOutcome::Refused,
        ),
        // Part of it stands: what stopped the rest decides, but the task is
        // looked up before anything goes out again.
        (partly(busy()), StepOutcome::Unsure),
        (partly(Error::Network("lost".into())), StepOutcome::Unsure),
        (
            partly(Error::Authentication("401".into())),
            StepOutcome::Unsure,
        ),
        (
            partly(Error::server_refused(403, "no")),
            StepOutcome::Refused,
        ),
    ];
    for (err, outcome) in answers {
        for kind in [EditTask, DeleteTask] {
            assert_eq!(step_outcome(kind, &err), outcome, "{err}");
        }
        let waits = matches!(outcome, StepOutcome::Held(_) | StepOutcome::Unsure);
        assert_eq!(can_wait(EditTask, &err), waits, "{err}");
    }
    let gone = Error::NotFound("gone".into());
    assert_eq!(step_outcome(DeleteTask, &gone), StepOutcome::Landed);
    assert_eq!(step_outcome(EditTask, &gone), StepOutcome::Refused);
    // What is to be created has no other version, and its list may be gone.
    let creates = OperationKind::ALL.into_iter().filter(|kind| kind.creates());
    for kind in creates {
        let conflict = Error::Conflict("409".into());
        assert_eq!(step_outcome(kind, &conflict), StepOutcome::Refused);
        assert_eq!(step_outcome(kind, &gone), StepOutcome::Refused);
        let held = StepOutcome::Held(Hold::Busy);
        assert_eq!(step_outcome(kind, &busy()), held);
        // One that stands in part is looked for: tried anew it would stand twice. You
        // hear of the part that was turned away at once.
        let refused = partly(Error::server_refused(403, "no"));
        if kind.is_new() {
            assert_eq!(step_outcome(kind, &refused), StepOutcome::Unsure);
            // Unless it had been found, and this was to finish it.
            let refused = Error::left_unfinished(Error::server_refused(403, "no"));
            assert_eq!(step_outcome(kind, &refused), StepOutcome::Refused);
        }
        assert!(!can_wait(kind, &refused));
        assert!(can_wait(kind, &Error::Network("lost".into())));
    }
}

/// A turn that is over leaves the next one to create, or a record of itself.
/// Either is told from an edit, and yours to keep without a copy to compare with.
#[test]
fn a_change_may_create_another_task() {
    let open = weekly_task();
    let check_off = edited(&open, |t| t.status = TaskStatus::Completed);
    let over = check_off.completed_turn().unwrap();
    assert_eq!((over.status, &over.id), (TaskStatus::Completed, &open.id));
    let kinds = [
        (TaskStatus::Open, OperationKind::NextTurn),
        (TaskStatus::Completed, OperationKind::TurnRecord),
    ];
    for (status, kind) in kinds {
        let created = Task { status, ..task("") };
        let change = TaskChange::creation(over.clone(), created);
        assert_eq!(change.kind(), kind);
        assert!(change.kind().creates());
        assert_eq!(change.insisted(None), Some(change.clone()));
        assert_eq!(change.completed_turn(), None);
        assert!(!change.reopens());
    }
    let renamed = edited(&open, |t| t.title = "Bins in".into());
    assert_eq!(renamed.completed_turn(), None);
    assert!(!renamed.kind().creates());
    // An edit or a deletion of a task that is gone has nothing to change.
    assert_eq!(renamed.insisted(None), None);
    assert_eq!(TaskChange::deletion(open).insisted(None), None);
}

/// A task is opened again by an edit that says so, whatever else it says.
#[test]
fn a_change_may_open_a_task_again() {
    let mut over = weekly_task();
    over.status = TaskStatus::Completed;
    for status in [TaskStatus::Open, TaskStatus::InProgress] {
        let opened = edited(&over, |t| {
            t.status = status;
            t.title = "Bins in".into();
        });
        assert!(opened.reopens(), "{status:?}");
    }
    let renamed = edited(&over, |t| t.title = "Bins in".into());
    let begun = edited(&weekly_task(), |t| t.status = TaskStatus::InProgress);
    for other in [renamed, begun, TaskChange::deletion(over)] {
        assert!(!other.reopens(), "{other:?}");
    }
}

fn weekly_task() -> Task {
    let mut repeats = task("t");
    repeats.recurrence = Some(weekly());
    repeats
}

fn planned_weekly() -> Task {
    Task {
        scheduled_date: day(7),
        ..weekly_task()
    }
}

#[test]
fn a_pause_doubles_up_to_an_hour() {
    let secs = |failures| pause_after(failures).as_secs();
    assert_eq!([secs(0), secs(1), secs(2), secs(3)], [30, 30, 60, 120]);
    assert_eq!([secs(7), secs(8), secs(9)], [1920, 3600, 3600]);
    assert_eq!([secs(33), secs(u32::MAX)], [3600, 3600]);
}

/// Nothing of an address or an answer is kept, however deep it sits.
#[test]
fn a_kept_error_has_its_facts_and_no_text() {
    let cause = Error::Network("https://example.org/?token=secret".into());
    let kept = kept_error(&cause.after_landed(ASSIGNEES_STEP));
    let json = serde_json::to_string(&kept).unwrap();
    assert!(!json.contains("example.org"), "{json}");
    assert_eq!(kept.step.as_deref(), Some(ASSIGNEES_STEP));
    assert_eq!(kept.cause.unwrap().class, ErrorClass::Network);
    let kept = kept_error(&Error::Protocol("body".into()));
    assert_eq!(
        (kept.class, kept.detail.as_str()),
        (ErrorClass::Protocol, "")
    );
}

#[test]
fn an_edit_that_changes_nothing_is_no_change() {
    let mut base = task("t");
    base.title = "Bins out ".into();
    assert_eq!(TaskChange::edit(base, task("t")), None);
}

/// The change goes over the provider's copy as it is now: its id, its version
/// tag and what somebody else changed stay.
#[test]
fn a_change_is_laid_over_what_somebody_else_changed() {
    let change = edited(&task("t|1"), |t| {
        t.title = "Bins in".into();
        t.status = TaskStatus::InProgress;
    });
    let mut row = task("t|2");
    row.etag = Some("2".into());
    row.priority = TaskPriority::High;
    let mut sent = row.clone();
    sent.title = "Bins in".into();
    sent.status = TaskStatus::InProgress;
    assert_eq!(change.over(&row), sent);
    assert_eq!(
        change.remaining(Some(&row)),
        Remaining::Send(Box::new(sent))
    );
}

#[test]
fn a_change_ends_once_the_provider_holds_it() {
    let change = edited(&task("t"), |t| {
        t.title = "Bins in".into();
        t.priority = TaskPriority::High;
    });
    let mut row = task("t");
    row.title = "Bins in".into();
    // One of two fields: a provider that cannot keep the other, or a write that
    // arrived in part. It is sent once more.
    assert!(matches!(change.remaining(Some(&row)), Remaining::Send(_)));
    row.priority = TaskPriority::High;
    row.description = Some("theirs".into());
    assert_eq!(change.remaining(Some(&row)), Remaining::Nothing);
}

#[test]
fn the_same_field_on_both_sides_asks() {
    let change = edited(&task("t"), |t| {
        t.title = "Mine".into();
        t.scheduled_date = day(3);
    });
    let mut row = task("t");
    row.title = "Theirs".into();
    row.priority = TaskPriority::High;
    assert_eq!(
        change.remaining(Some(&row)),
        Remaining::Ask(vec![TaskField::Title])
    );
}

#[test]
fn two_halves_that_do_not_fit_ask() {
    let mut planned = task("t");
    planned.scheduled_date = day(3);
    let change = edited(&planned, |t| t.scheduled_time = at(9));
    let row = task("t");
    assert_eq!(
        change.remaining(Some(&row)),
        Remaining::Ask(vec![TaskField::ScheduledTime]),
        "the day went at the provider"
    );
}

/// A task taken off its day keeps its time, which the provider drops, and a
/// provider's own copy may hold times that do not fit. Neither is a clash.
#[test]
fn times_that_fit_on_no_side_are_not_asked_about() {
    let mut planned = task("t");
    planned.scheduled_date = day(3);
    planned.scheduled_time = at(9);
    let off = edited(&planned, |t| t.scheduled_date = None);
    assert!(matches!(off.remaining(Some(&planned)), Remaining::Send(_)));
    let mut odd = task("t");
    odd.scheduled_time = at(9);
    let renamed = edited(&task("t"), |t| t.title = "Mine".into());
    assert!(matches!(renamed.remaining(Some(&odd)), Remaining::Send(_)));
}

#[test]
fn your_version_goes_over_theirs_where_you_insist() {
    let change = edited(&task("t|1"), |t| t.title = "Mine".into());
    let mut row = task("t|2");
    row.title = "Theirs".into();
    row.priority = TaskPriority::High;
    assert!(matches!(change.remaining(Some(&row)), Remaining::Ask(_)));
    let mine = change.insisted(Some(row.clone())).unwrap();
    let Remaining::Send(sent) = mine.remaining(Some(&row)) else {
        panic!("you decided");
    };
    assert_eq!(sent.title, "Mine");
    assert_eq!(sent.priority, TaskPriority::High, "you never touched it");
    assert_eq!(sent.id, "t|2");
    row.title = "Theirs again".into();
    assert!(
        matches!(mine.remaining(Some(&row)), Remaining::Ask(_)),
        "that one you have not seen"
    );
    let delete = TaskChange::deletion(task("t|1"));
    let delete = delete.insisted(Some(row.clone())).unwrap();
    assert_eq!(delete.remaining(Some(&row)), Remaining::Send(Box::new(row)));
}

/// Your time without its day is no time: with it goes the day you saw.
#[test]
fn insisting_on_half_of_a_day_and_its_times_takes_both() {
    let mut planned = task("t");
    planned.scheduled_date = day(3);
    planned.deadline_date = day(9);
    let change = edited(&planned, |t| t.scheduled_time = at(9));
    let row = task("t");
    let mine = change.insisted(Some(row.clone())).unwrap();
    let Remaining::Send(sent) = mine.remaining(Some(&row)) else {
        panic!("you decided");
    };
    assert_eq!((sent.scheduled_date, sent.scheduled_time), (day(3), at(9)));
    assert_eq!(sent.deadline_date, None, "of that you said nothing");
    let due = edited(&planned, |t| t.deadline_time = at(18));
    let mine = due.insisted(Some(row.clone())).unwrap().over(&row);
    assert_eq!((mine.deadline_date, mine.deadline_time), (day(9), at(18)));
    assert_eq!(mine.scheduled_date, None);
    let mut moved = planned;
    moved.scheduled_date = day(5);
    moved.deadline_date = None;
    let mine = change.insisted(Some(moved.clone())).unwrap();
    assert_eq!(mine.fields, [TaskField::ScheduledTime], "it fits their day");
    assert_eq!(mine.over(&moved).deadline_date, None);
}

/// What it is planned for not fitting by itself hides nothing about when it is
/// due.
#[test]
fn a_day_and_its_times_are_torn_each_by_themselves() {
    let mut planned = task("t");
    planned.scheduled_date = day(3);
    planned.scheduled_time = at(9);
    planned.scheduled_end_time = at(10);
    planned.deadline_date = day(9);
    let change = edited(&planned, |t| {
        t.scheduled_date = None;
        t.scheduled_time = None;
        t.deadline_time = at(18);
    });
    let mut row = planned.clone();
    row.deadline_date = None;
    let Remaining::Ask(_) = change.remaining(Some(&row)) else {
        panic!("a time without its day would go out");
    };
    let mine = change.insisted(Some(row.clone())).unwrap();
    let Remaining::Send(sent) = mine.remaining(Some(&row)) else {
        panic!("you decided");
    };
    assert_eq!((sent.deadline_date, sent.deadline_time), (day(9), at(18)));
    assert_eq!((sent.scheduled_date, sent.scheduled_time), (None, None));
}

/// A check-off is asked about where the task is on a day it cannot place. Yours
/// completes the turn the task is on by then.
#[test]
fn insisting_completes_the_turn_the_task_is_on() {
    let open = planned_weekly();
    let done = edited(&open, |t| t.status = TaskStatus::Completed);
    let moved = Task {
        scheduled_date: day(12),
        ..open
    };
    let asks = Remaining::Ask(vec![TaskField::Status]);
    assert_eq!(done.remaining(Some(&moved)), asks);
    let mine = done.insisted(Some(moved.clone())).unwrap();
    assert_eq!(mine.completed_turn().unwrap().scheduled_date, day(12));
    let Remaining::Send(sent) = mine.remaining(Some(&moved)) else {
        panic!("it is sent");
    };
    assert_eq!(sent.status, TaskStatus::Completed);
    assert_eq!(sent.scheduled_date, day(12));
}

/// A provider that keeps the rule moves a completed task on to its next turn.
/// There it is open, and what was sent, or somebody else did, is over.
#[test]
fn a_turn_is_over_once_the_task_is_on_a_later_one() {
    let open = planned_weekly();
    let on = |date| Task {
        scheduled_date: date,
        ..open.clone()
    };
    let done = edited(&open, |t| t.status = TaskStatus::Completed);
    let cases = [
        // (its day by now, a request went out, what became of the turn)
        (day(7), false, Turn::Same),
        (day(7), true, Turn::Same),
        (day(14), false, Turn::Over),
        (day(28), false, Turn::Over),
        // Off the days of the rule: moved by hand, or by a provider that counts in
        // another way.
        (day(12), false, Turn::Unknown),
        (day(12), true, Turn::Over),
        (day(6), true, Turn::Unknown),
        (None, true, Turn::Unknown),
    ];
    for (date, sent, turn) in cases {
        let row = on(date);
        assert_eq!(done.turn(&row, sent), turn, "{date:?} {sent}");
        assert_eq!(done.is_past(&row, sent), turn == Turn::Over);
        let asks = matches!(done.remaining(Some(&row)), Remaining::Ask(_));
        assert_eq!(asks, date != day(7), "{date:?}");
    }
    // Moved and completed in one, it may stand on the new day already.
    let moved = edited(&open, |t| {
        t.scheduled_date = day(8);
        t.status = TaskStatus::Completed;
    });
    assert_eq!(moved.turn(&on(day(8)), true), Turn::Same);
    assert_eq!(moved.turn(&on(day(15)), false), Turn::Over);
    // A deadline is as good a day.
    let due = |date| Task {
        deadline_date: date,
        ..on(None)
    };
    let done = edited(&due(day(7)), |t| t.status = TaskStatus::Completed);
    assert_eq!(done.turn(&due(day(14)), false), Turn::Over);
    // A change that completes nothing has no turn that could be over.
    let named = edited(&open, |t| t.title = "Mine".into());
    assert_eq!(named.turn(&on(day(14)), false), Turn::Unknown);
    assert!(!named.is_past(&on(day(14)), true));
}

/// Which turn comes next of a repeat nobody can read is not known: on another day it is asked
/// about, and another time of the same day is another turn as well.
#[test]
fn a_repeat_nobody_can_read_has_turns_too() {
    let at = |date, hour| Task {
        scheduled_date: date,
        scheduled_time: chrono::NaiveTime::from_hms_opt(hour, 0, 0),
        unread_repeat: Some(crate::UnreadRepeat::Unsaid),
        ..task("t")
    };
    let open = at(day(7), 9);
    let done = edited(&open, |t| t.status = TaskStatus::Completed);
    assert!(done.completes_a_turn());
    let cases = [
        (at(day(7), 9), false, Turn::Same),
        (at(day(7), 9), true, Turn::Same),
        (at(day(7), 10), false, Turn::Unknown),
        (at(day(7), 10), true, Turn::Over),
        (at(day(8), 9), false, Turn::Unknown),
        (at(day(8), 9), true, Turn::Over),
        (at(day(7), 8), true, Turn::Unknown),
        (at(None, 9), true, Turn::Unknown),
    ];
    for (row, sent, turn) in cases {
        let on = (row.scheduled_date, row.scheduled_time);
        assert_eq!(done.turn(&row, sent), turn, "{on:?} {sent}");
    }
    // Planned for a day without a time, it is on the turn of its deadline.
    let due = |planned, hour| Task {
        scheduled_date: planned,
        deadline_date: day(7),
        deadline_time: chrono::NaiveTime::from_hms_opt(hour, 0, 0),
        scheduled_time: None,
        ..open.clone()
    };
    let done_by = |due: Task| edited(&due, |t| t.status = TaskStatus::Completed);
    let turn = |from, row: &Task| done_by(from).turn(row, true);
    assert_eq!(turn(due(day(7), 8), &due(day(7), 12)), Turn::Over);
    assert_eq!(turn(due(day(7), 8), &due(day(8), 8)), Turn::Over);
    // To plan it is not to complete it, nor is to put its deadline off.
    let timed = |task: Task| Task {
        scheduled_time: open.scheduled_time,
        ..task
    };
    let later = timed(due(day(7), 20));
    assert_eq!(turn(timed(due(day(7), 12)), &later), Turn::Unknown);
    assert_eq!(turn(due(None, 8), &due(day(7), 8)), Turn::Unknown);
    // What Aperio itself did to it is known as with any other.
    let made = MadeFrom::new(open.clone(), &open, []);
    let (before, mut over) = (Turns::default(), Turns::default());
    over.arrived(&done, &at(day(7), 10));
    let next = at(day(7), 10);
    assert_eq!(made.turn(&open, &next, &before, &over), Turn::Over);
    assert_eq!(made.turn(&open, &next, &before, &before), Turn::Unknown);
}

/// Its times are those of the turn as well: they go when that is over, and come back when it
/// is opened again.
#[test]
fn the_times_of_a_turn_nobody_can_read_are_its_own() {
    use TaskField::{ScheduledTime, Status, Title};
    let at = |hour| Task {
        scheduled_date: day(7),
        scheduled_time: chrono::NaiveTime::from_hms_opt(hour, 0, 0),
        unread_repeat: Some(crate::UnreadRepeat::Unsaid),
        ..task("t")
    };
    let (open, next) = (at(8), at(12));
    let done = edited(&open, |t| t.status = TaskStatus::Completed);
    let again = edited(&done.over(&open), |t| t.status = TaskStatus::Open);
    let again = again.once_landed(&done, &next);
    assert_eq!(again.fields, [Status, ScheduledTime]);
    let Remaining::Send(sent) = again.remaining(Some(&next)) else {
        panic!("it goes back");
    };
    assert_eq!(sent.scheduled_time, open.scheduled_time);

    let gone = TaskChange::deletion(done.over(&open)).once_landed(&done, &next);
    assert!(matches!(gone.remaining(Some(&next)), Remaining::Send(_)));

    let more = edited(&open, |t| {
        t.status = TaskStatus::Completed;
        t.scheduled_time = chrono::NaiveTime::from_hms_opt(8, 30, 0);
        t.title = "Mine".into();
    });
    let left = more.clone().past_its_turn(&next).unwrap();
    assert_eq!(left.fields, [Title]);
    // The time it was before is still to be changed.
    let tomorrow = Task {
        scheduled_date: day(8),
        ..open.clone()
    };
    let left = more.past_its_turn(&tomorrow).unwrap();
    assert_eq!(left.fields, [Title, ScheduledTime]);

    // A change from before its provider's task was read again does not say that it repeats.
    let unaware = |task: Task| Task {
        unread_repeat: None,
        recurrence: None,
        ..task
    };
    let done = edited(&unaware(open.clone()), |t| t.status = TaskStatus::Completed);
    assert_eq!(done.turn(&open, false), Turn::Same);
    assert!(matches!(done.remaining(Some(&open)), Remaining::Send(_)));
}

/// Where Aperio creates the next turn itself, the task stays where it is: another
/// day is somebody's doing, and it is the same turn.
#[test]
fn a_task_nobody_moves_on_stays_on_its_turn() {
    let mut open = planned_weekly();
    open.recurrence.as_mut().unwrap().anchor = RecurrenceAnchor::FromCompletion;
    let done = edited(&open, |t| t.status = TaskStatus::Completed);
    let moved = Task {
        scheduled_date: day(14),
        ..open
    };
    assert_eq!(done.turn(&moved, true), Turn::Same);
    assert!(matches!(done.remaining(Some(&moved)), Remaining::Send(_)));

    // One that repeats only since then is completed for the turn it is on.
    let done = edited(&task("t"), |t| t.status = TaskStatus::Completed);
    let mut repeats = task("t");
    repeats.recurrence = Some(weekly());
    assert!(matches!(done.remaining(Some(&repeats)), Remaining::Send(_)));
    repeats.scheduled_date = day(14);
    assert_eq!(done.turn(&repeats, false), Turn::Unknown);
}

/// What a check-off says besides the turn it completes is wanted all the same once
/// that turn is over.
#[test]
fn what_is_not_of_the_turn_outlives_it() {
    let open = planned_weekly();
    let done = |t: &mut Task| {
        t.status = TaskStatus::Completed;
        t.scheduled_date = day(8);
        t.deadline_date = day(9);
    };
    assert_eq!(edited(&open, done).past_its_turn(&open), None);
    let more = edited(&open, |t| {
        done(t);
        t.title = "Mine".into();
    });
    let left = more.past_its_turn(&open).unwrap();
    assert_eq!(left.fields, [TaskField::Title]);
    assert!(!left.completes_a_turn());
}

/// `rule`, ending after `turns`.
fn ending_after(turns: u32, rule: TaskRecurrence) -> Option<TaskRecurrence> {
    let end = Some(RecurrenceEnd::After { occurrences: turns });
    Some(TaskRecurrence { end, ..rule })
}

/// A rule saved with the check-off stands at the provider once the turn is over,
/// with one turn less: nobody else changed it. Another rule there is another one.
#[test]
fn a_rule_that_was_counted_down_arrived() {
    let open = planned_weekly();
    let done = edited(&open, |t| {
        t.status = TaskStatus::Completed;
        t.recurrence = ending_after(5, weekly());
    });
    let left = |rule: Option<TaskRecurrence>| {
        let row = Task {
            recurrence: rule,
            scheduled_date: day(14),
            ..open.clone()
        };
        let left = done.clone().past_its_turn(&row);
        left.map(|left| left.fields)
    };
    let mut daily = weekly();
    daily.frequency = RecurrenceFrequency::Daily;
    assert_eq!(left(ending_after(4, weekly())), None);
    let rule = Some(vec![TaskField::Recurrence]);
    for other in [
        ending_after(6, weekly()),
        ending_after(4, daily),
        Some(weekly()),
        None,
    ] {
        assert_eq!(left(other), rule);
    }

    // Of a number you changed only what is left of that one arrived, not the one from
    // before, counted down or not.
    let open = Task {
        recurrence: ending_after(5, weekly()),
        ..planned_weekly()
    };
    let done = edited(&open, |t| {
        t.status = TaskStatus::Completed;
        t.recurrence = ending_after(10, weekly());
    });
    for (turns, fields) in [(4, rule.clone()), (5, rule.clone()), (9, None)] {
        let row = Task {
            recurrence: ending_after(turns, weekly()),
            scheduled_date: day(14),
            ..open.clone()
        };
        let left = done.clone().past_its_turn(&row);
        assert_eq!(left.map(|left| left.fields), fields, "{turns} left");
    }
}

/// Opened again while its check-off was on its way: the task goes back to the turn
/// it was on, wherever its provider moved it.
#[test]
fn a_task_opened_again_goes_back_to_its_turn() {
    let open = planned_weekly();
    let done = edited(&open, |t| t.status = TaskStatus::Completed);
    let shown = done.over(&open);
    let again = edited(&shown, |t| t.status = TaskStatus::Open);
    let next = Task {
        scheduled_date: day(14),
        ..open.clone()
    };
    let after = again.clone().once_landed(&done, &next);
    let days = [TaskField::Status, TaskField::ScheduledDate];
    assert_eq!(after.fields, days);
    let Remaining::Send(sent) = after.remaining(Some(&next)) else {
        panic!("it goes back");
    };
    assert_eq!((sent.status, sent.scheduled_date), (open.status, day(7)));
    // It has as many turns left again as it had. A rule somebody changed stays.
    for (there, back) in [(4, true), (6, false)] {
        let ending = Task {
            recurrence: ending_after(5, weekly()),
            ..open.clone()
        };
        let done = edited(&ending, |t| t.status = TaskStatus::Completed);
        let again = edited(&done.over(&ending), |t| t.status = TaskStatus::Open);
        let next = Task {
            recurrence: ending_after(there, weekly()),
            ..next.clone()
        };
        let after = again.once_landed(&done, &next);
        assert_eq!(after.fields.contains(&TaskField::Recurrence), back);
        let Remaining::Send(sent) = after.remaining(Some(&next)) else {
            panic!("it goes back");
        };
        let left = if back { 5 } else { there };
        assert_eq!(sent.recurrence, ending_after(left, weekly()));
    }
    // Where the task stayed, it is only opened, whatever day it is on by now.
    let mut moved = shown;
    moved.scheduled_date = day(9);
    let after = again.once_landed(&done, &moved);
    assert_eq!(after.fields, [TaskField::Status]);
    assert!(after.reopens());
}

#[test]
fn what_you_are_told_and_can_discard() {
    use OperationState::{GivenUp, Landed, Question, Refused, Sending, Waiting};
    let which = |wanted: fn(OperationState) -> bool| -> Vec<_> {
        let all = OperationState::ALL.into_iter();
        all.filter(|state| wanted(*state)).collect()
    };
    assert_eq!(
        which(OperationState::is_news),
        [Question, Refused, GivenUp, Landed]
    );
    assert_eq!(
        which(OperationState::can_discard),
        [Waiting, Question, Refused, GivenUp]
    );
    assert_eq!(which(OperationState::is_open), [Waiting, Sending, Question]);
}

#[test]
fn a_task_that_is_gone() {
    let edit = edited(&task("t"), |t| t.title = "Mine".into());
    assert_eq!(edit.remaining(None), Remaining::Gone);
    assert_eq!(
        TaskChange::deletion(task("t")).remaining(None),
        Remaining::Nothing
    );
}

#[test]
fn a_deletion_asks_where_somebody_else_changed_the_task() {
    let delete = TaskChange::deletion(task("t|1"));
    let mut row = task("t|2");
    row.etag = Some("2".into());
    assert_eq!(
        delete.remaining(Some(&row)),
        Remaining::Send(Box::new(row.clone())),
        "another version of the same content"
    );
    assert_eq!(delete.over(&row), row);
    row.assignees = vec![person("a")];
    assert_eq!(
        delete.remaining(Some(&row)),
        Remaining::Ask(vec![TaskField::Assignees])
    );
}

#[test]
fn a_later_edit_joins_the_waiting_one() {
    let first = edited(&task("t|1"), |t| t.title = "Mine".into());
    // Meanwhile somebody else changed the priority, which you were shown.
    let mut row = task("t|2");
    row.priority = TaskPriority::High;
    let mut again = first.over(&row);
    again.scheduled_date = day(3);
    let joined = first
        .joined(&row, Next::Edit(Box::new(again.clone())))
        .unwrap();
    assert_eq!(joined.fields, [TaskField::Title, TaskField::ScheduledDate]);
    assert_eq!(joined.base.title, "Bins out");
    assert_eq!(joined.base.priority, TaskPriority::High);
    assert_eq!(joined.over(&row), again);
    // The title is still compared with the copy the first edit was made from.
    row.title = "Theirs".into();
    let asks = Remaining::Ask(vec![TaskField::Title]);
    assert_eq!(joined.remaining(Some(&row)), asks);
    // So it is where it had changed before the second edit already.
    again.scheduled_date = day(4);
    let joined = joined.joined(&row, Next::Edit(Box::new(again))).unwrap();
    assert_eq!(joined.remaining(Some(&row)), asks);
}

#[test]
fn an_edit_taken_back_leaves_nothing_to_send() {
    let first = edited(&task("t"), |t| t.title = "Mine".into());
    let row = task("t");
    assert_eq!(first.joined(&row, Next::Edit(Box::new(task("t")))), None);
}

#[test]
fn a_deletion_replaces_the_edit_and_an_edit_the_deletion() {
    let first = edited(&task("t"), |t| t.title = "Mine".into());
    let row = task("t");
    let delete = first.joined(&row, Next::Delete).unwrap();
    assert_eq!(delete, TaskChange::deletion(task("t")));
    assert_eq!(delete.kind(), OperationKind::DeleteTask);
    let mut kept = task("t");
    kept.title = "Kept".into();
    let edit = delete.joined(&row, Next::Edit(Box::new(kept))).unwrap();
    assert_eq!(edit.kind(), OperationKind::EditTask);
    assert_eq!(edit.fields, [TaskField::Title]);
    // Saved as it is: the deletion is taken back.
    assert_eq!(delete.joined(&row, Next::Edit(Box::new(task("t")))), None);
}

/// The next change starts from what the one before it left at the provider.
#[test]
fn a_later_change_starts_from_the_landed_row() {
    let first = edited(&task("t|1"), |t| t.title = "First".into());
    let mut landed = first.target.clone().unwrap();
    let second = edited(&landed, |t| t.title = "Second".into());
    landed.id = "t|2".into();
    landed.title = "First, as kept there".into();
    landed.priority = TaskPriority::High;
    let second = second.once_landed(&first, &landed);
    let Remaining::Send(row) = second.remaining(Some(&landed)) else {
        panic!("the second change is still to be sent");
    };
    assert_eq!((row.id.as_str(), row.title.as_str()), ("t|2", "Second"));
    assert_eq!(row.priority, TaskPriority::High);
}

/// The one before it never arrived: what only that one wanted goes with it, and
/// what both touched is compared with what the provider held before either.
#[test]
fn a_later_change_goes_on_without_one_that_was_given_up() {
    let first = edited(&task("t"), |t| {
        t.title = "First".into();
        t.priority = TaskPriority::High;
    });
    let second = edited(first.target.as_ref().unwrap(), |t| {
        t.title = "Second".into()
    });
    let second = second.without(&first);
    let Remaining::Send(row) = second.remaining(Some(&task("t"))) else {
        panic!("the title is as it was before both");
    };
    assert_eq!(row.title, "Second");
    assert_eq!(row.priority, task("t").priority);
}

/// Tried anew, a change that was turned away stands before one that was made
/// without it. Given up, it takes nothing of that back.
#[test]
fn giving_up_a_change_leaves_one_not_made_over_it() {
    let first = edited(&task("t"), |t| {
        t.title = "First".into();
        t.priority = TaskPriority::High;
    });
    let mut row = task("t");
    row.title = "Theirs".into();
    row.priority = TaskPriority::High;
    let second = edited(&row, |t| t.title = "Second".into());
    let left = second.clone().without(&first);
    assert_eq!(left.base.title, "Theirs");
    assert!(matches!(left.remaining(Some(&row)), Remaining::Send(_)));
    let gone = TaskChange::deletion(task("t"));
    assert_eq!(second.clone().without(&gone), second);
}

/// What somebody else changed before the first one arrived is not the second
/// one's to overwrite.
#[test]
fn a_later_change_still_sees_what_somebody_else_changed() {
    let first = edited(&task("t|1"), |t| t.title = "First".into());
    let shown = first.target.clone().unwrap();
    let second = edited(&shown, |t| t.description = Some("mine".into()));
    let deletion = TaskChange::deletion(shown);
    let mut row = task("t|2");
    row.title = "First".into();
    assert!(matches!(
        deletion
            .clone()
            .once_landed(&first, &row)
            .remaining(Some(&row)),
        Remaining::Send(_)
    ));
    row.description = Some("theirs".into());
    let second = second.once_landed(&first, &row);
    assert_eq!(second.base.id, "t|2");
    assert_eq!(second.base.title, "First");
    let asks = Remaining::Ask(vec![TaskField::Description]);
    assert_eq!(second.remaining(Some(&row)), asks);
    let deletion = deletion.once_landed(&first, &row);
    assert_eq!(deletion.remaining(Some(&row)), asks);
}

#[test]
fn a_later_change_covers_an_earlier_one() {
    let title = edited(&task("t"), |t| t.title = "Mine".into());
    let both = edited(&task("t"), |t| {
        t.title = "Better".into();
        t.priority = TaskPriority::High;
    });
    let deletion = TaskChange::deletion(task("t"));
    assert!(both.covers(&title));
    assert!(!title.covers(&both));
    assert!(!both.covers(&deletion));
    assert!(deletion.covers(&both) && deletion.covers(&deletion));
}

/// Two changes want the same where they change the same fields to the same.
#[test]
fn changes_that_want_the_same() {
    let named = |title: &str| edited(&task("t"), |t| t.title = title.into());
    let mine = named("Mine");
    let mut later = named("Mine");
    later.base.description = Some("theirs".into());
    later.target.as_mut().unwrap().description = Some("theirs".into());
    assert!(mine.wants_the_same(&later));
    let both = edited(&task("t"), |t| {
        t.title = "Mine".into();
        t.priority = TaskPriority::High;
    });
    let deletion = TaskChange::deletion(task("t"));
    for other in [&named("Better"), &both, &deletion] {
        assert!(!mine.wants_the_same(other) && !other.wants_the_same(&mine));
    }
    assert!(deletion.wants_the_same(&deletion));
}

/// Sent over a newer copy, a change is compared with that one from then on.
#[test]
fn a_change_is_made_from_the_copy_it_is_sent_over() {
    let change = edited(&task("t|1"), |t| t.title = "Mine".into());
    let mut row = task("t|2");
    row.etag = Some("2".into());
    row.priority = TaskPriority::High;
    let sent = change.made_from(row.clone());
    assert!(matches!(sent.remaining(Some(&row)), Remaining::Send(_)));
    let delete = TaskChange::deletion(task("t|1"));
    assert!(matches!(delete.remaining(Some(&row)), Remaining::Ask(_)));
    let delete = delete.made_from(row.clone());
    assert!(matches!(delete.remaining(Some(&row)), Remaining::Send(_)));
    row.title = "Theirs".into();
    assert!(matches!(sent.remaining(Some(&row)), Remaining::Ask(_)));
    assert!(matches!(delete.remaining(Some(&row)), Remaining::Ask(_)));
}

#[test]
fn a_change_that_completes_a_turn_is_told_apart() {
    let done = |task: &Task| edited(task, |t| t.status = TaskStatus::Completed);
    let mut repeats = task("t");
    repeats.recurrence = Some(weekly());
    assert!(done(&repeats).completes_a_turn());
    assert!(!done(&task("t")).completes_a_turn());
    assert!(!edited(&repeats, |t| t.title = "Mine".into()).completes_a_turn());
    assert!(!TaskChange::deletion(repeats).completes_a_turn());
}

/// A task does not show a change that still waits for its first answer, nor one
/// that began to wait after the editor opened: a save made from it wants nothing
/// in what that one changed.
#[test]
fn a_save_wants_only_what_differs_from_what_was_shown() {
    let row = task("t");
    let waits = edited(&row, |t| {
        t.priority = TaskPriority::High;
        t.title = "Mine".into();
    });
    let current = waits.over(&row);
    let made = MadeFrom::new(row.clone(), &row, [&waits]);
    let mut done = row.clone();
    done.status = TaskStatus::Completed;
    let kept = made.over(&done, &row, &current).unwrap();
    assert_eq!(changed_task_fields(&kept, &current), [TaskField::Status]);
    // Both joined, nothing of the first one is lost.
    let both = waits
        .joined(&row, Next::Edit(Box::new(kept)))
        .map(|both| both.fields);
    let fields = [TaskField::Title, TaskField::Status, TaskField::Priority];
    assert_eq!(both, Some(fields.to_vec()));
    // Shown with the first one, the old title is a wish.
    let made = MadeFrom::new(current.clone(), &row, [&waits]);
    assert_eq!(made.over(&row, &row, &current), Some(row.clone()));
    // Two words about the same: the later one counts.
    let made = MadeFrom::new(row.clone(), &row, [&waits]);
    let mut other = row.clone();
    other.title = "Another".into();
    let kept = made.over(&other, &row, &current).unwrap();
    assert_eq!(
        (kept.title.as_str(), kept.priority),
        ("Another", TaskPriority::High)
    );
}

/// The editor opened before somebody else changed the task.
#[test]
fn a_save_from_an_older_copy_keeps_what_somebody_else_changed() {
    let shown = task("t");
    let mut row = task("t");
    row.title = "Theirs".into();
    let made = MadeFrom::new(shown.clone(), &row, []);
    let mut save = shown.clone();
    save.priority = TaskPriority::High;
    let kept = made.over(&save, &row, &row).unwrap();
    assert_eq!(
        (kept.title.as_str(), kept.priority),
        ("Theirs", TaskPriority::High)
    );
    let BroughtUp::Goes(sent) = made.brought_up(&save, &row, &row, false, Turn::Same) else {
        panic!("it goes out over the title");
    };
    assert_eq!(*sent, kept);
    // The same field: the provider says what became of that.
    save.title = "Mine".into();
    assert_eq!(made.over(&save, &row, &row), None);
    save.title = "Theirs".into();
    assert!(made.over(&save, &row, &row).is_some(), "both want the same");
}

/// A time whose day went meanwhile is no time.
#[test]
fn two_halves_of_a_day_are_not_put_together() {
    let mut shown = task("t");
    shown.scheduled_date = day(3);
    let row = task("t");
    let made = MadeFrom::new(shown.clone(), &row, []);
    let mut save = shown;
    save.scheduled_time = at(9);
    assert_eq!(made.over(&save, &row, &row), None);
    let up = made.brought_up(&save, &row, &row, false, Turn::Same);
    assert_eq!(up, BroughtUp::AsMade);
}

/// A task moved to another day while somebody else took it off its day goes to
/// that day at the time it was shown with.
#[test]
fn a_day_set_where_there_is_none_by_now_brings_its_times() {
    let mut shown = task("t");
    (shown.scheduled_date, shown.scheduled_time) = (day(3), at(9));
    shown.scheduled_end_time = at(10);
    (shown.deadline_date, shown.deadline_time) = (day(3), at(11));
    let made = MadeFrom::new(shown.clone(), &shown, []);
    let mut save = shown;
    (save.scheduled_date, save.deadline_date) = (day(5), day(6));
    let row = task("t");
    assert_eq!(sent(&made, &save, &row, &row), save);
}

/// A task taken off its day and planned anew behind that keeps the time it is
/// saved with, although the provider dropped it in between.
#[test]
fn a_time_saved_with_a_new_day_is_sent() {
    let mut planned = task("t");
    (planned.scheduled_date, planned.scheduled_time) = (day(3), at(9));
    let off = edited(&planned, |t| t.scheduled_date = None);
    let shown = off.over(&planned);
    assert_eq!(shown.scheduled_time, at(9));
    let again = edited(&shown, |t| t.scheduled_date = day(5));
    let row = task("t");
    let again = again.once_landed(&off, &row);
    let Remaining::Send(sent) = again.remaining(Some(&row)) else {
        panic!("nobody else changed it");
    };
    assert_eq!((sent.scheduled_date, sent.scheduled_time), (day(5), at(9)));
}

/// The provider may take a done task out of its section by itself.
#[test]
fn a_done_task_that_left_its_section_is_deleted_without_a_question() {
    let mut base = task("t");
    base.section_id = Some("5".into());
    let deletion = |base: &Task| TaskChange::deletion(base.clone());
    let mut row = task("t");
    let asks = Remaining::Ask(vec![TaskField::Section]);
    assert_eq!(deletion(&base).remaining(Some(&row)), asks, "still open");
    base.status = TaskStatus::Completed;
    row.status = TaskStatus::Completed;
    assert!(matches!(
        deletion(&base).remaining(Some(&row)),
        Remaining::Send(_)
    ));
    row.section_id = Some("6".into());
    assert_eq!(
        deletion(&base).remaining(Some(&row)),
        asks,
        "somebody moved it"
    );
}

#[test]
fn a_later_save_decides_about_its_fields() {
    let both = edited(&task("t"), |t| {
        t.title = "Mine".into();
        t.priority = TaskPriority::High;
    });
    let left = both.clone().less(&[TaskField::Title]).unwrap();
    assert_eq!(left.fields, [TaskField::Priority]);
    assert_eq!(both.clone().less(&[TaskField::Color]), Some(both.clone()));
    assert_eq!(both.less(&[TaskField::Priority, TaskField::Title]), None);
    let deletion = TaskChange::deletion(task("t"));
    assert_eq!(deletion.clone().less(&TaskField::ALL), Some(deletion));
}

/// What `save`, made from `made`, sends over `row`, as it stands by now with
/// `current`.
fn sent(made: &MadeFrom, save: &Task, row: &Task, current: &Task) -> Task {
    match made.brought_up(save, row, current, false, Turn::Same) {
        BroughtUp::Goes(task) => *task,
        up => panic!("it goes out: {up:?}"),
    }
}

/// A save that waited for its turn goes over what arrived meanwhile.
#[test]
fn a_save_by_hand_is_brought_up() {
    let made = MadeFrom::new(task("t|1"), &task("t|1"), []);
    let mut save = task("t|1");
    save.status = TaskStatus::InProgress;
    save.list_id = "another".into();
    assert_eq!(made.own_fields(&save), [TaskField::Status]);
    // Nothing happened: it goes out as it is, whatever way it is written.
    save.title = " Bins out".into();
    assert_eq!(sent(&made, &save, &task("t|1"), &task("t|1")), save);
    let mut row = task("t|2");
    row.etag = Some("2".into());
    row.priority = TaskPriority::High;
    let up = sent(&made, &save, &row, &row);
    assert_eq!((up.id.as_str(), up.etag.as_deref()), ("t|2", Some("2")));
    assert_eq!(up.priority, TaskPriority::High);
    assert_eq!(up.status, TaskStatus::InProgress);
    assert_eq!(up.list_id, "another");
    // The same field on both sides: the provider sees that it is an old one.
    row.status = TaskStatus::Cancelled;
    let up = sent(&made, &save, &row, &row);
    assert_eq!((up.id.as_str(), up.etag.as_deref()), ("t|1", Some("1")));
    assert_eq!(up.status, TaskStatus::InProgress);
    row.status = TaskStatus::InProgress;
    let up = sent(&made, &save, &row, &row);
    assert_eq!(up.etag.as_deref(), Some("2"), "both want the same");
}

/// What still waits is laid over the provider's copy, and was shown.
#[test]
fn a_save_by_hand_takes_what_waits_with_it() {
    let waits = edited(&task("t"), |t| t.title = "Mine".into());
    let shown = waits.over(&task("t"));
    let made = MadeFrom::new(shown.clone(), &task("t"), [&waits]);
    let mut save = shown;
    save.priority = TaskPriority::High;
    let mut row = task("t");
    row.description = Some("theirs".into());
    let current = waits.over(&row);
    let up = sent(&made, &save, &row, &current);
    assert_eq!(up.title, "Mine");
    assert_eq!(up.description.as_deref(), Some("theirs"));
    // One that is a question by now does not go with it.
    row.title = "Theirs".into();
    let up = sent(&made, &save, &row, &row);
    assert_eq!(
        (up.title.as_str(), up.priority),
        ("Theirs", TaskPriority::High)
    );
}

/// The section and the people a move names are those of the list it goes to.
#[test]
fn a_move_says_itself_what_belongs_to_the_list() {
    let made = MadeFrom::new(task("t"), &task("t"), []);
    let save = task("t");
    let mut row = task("t");
    row.etag = Some("2".into());
    row.section_id = Some("5".into());
    row.parent_id = Some("another".into());
    row.assignees = vec![person("a")];
    row.title = "Theirs".into();
    let BroughtUp::Goes(up) = made.brought_up(&save, &row, &row, true, Turn::Same) else {
        panic!("it goes");
    };
    assert_eq!((up.section_id, up.parent_id), (None, None));
    assert_eq!(up.assignees, []);
    assert_eq!(
        (up.title.as_str(), up.etag.as_deref()),
        ("Theirs", Some("2"))
    );
    // Within the list they are nobody's wish.
    assert_eq!(
        sent(&made, &save, &row, &row).section_id,
        Some("5".to_owned())
    );
}

/// Two presses on the same box complete one turn, not two.
#[test]
fn a_turn_that_moved_meanwhile_is_not_completed_again() {
    let mut turn = task("t");
    turn.recurrence = Some(weekly());
    turn.scheduled_date = day(3);
    let made = MadeFrom::new(turn.clone(), &turn, []);
    let mut done = turn.clone();
    done.status = TaskStatus::Completed;
    let mut row = turn.clone();
    row.priority = TaskPriority::High;
    assert_eq!(sent(&made, &done, &row, &row).priority, TaskPriority::High);
    row.scheduled_date = day(10);
    for (turn, up) in [
        (Turn::Over, BroughtUp::TurnOver),
        (Turn::Unknown, BroughtUp::TurnUnknown),
    ] {
        assert_eq!(made.brought_up(&done, &row, &row, false, turn), up);
    }
    // It is the same turn, on another day: that one is completed.
    let up = sent(&made, &done, &row, &row);
    assert_eq!((up.status, up.scheduled_date), (done.status, day(10)));
    // Done already, it is not completed once more, whoever did it.
    row.status = TaskStatus::Completed;
    let up = made.brought_up(&done, &row, &row, false, Turn::Same);
    assert_eq!(up, BroughtUp::TurnOver);
    row.status = TaskStatus::Open;
    // Without a repeat there is no next turn to complete by mistake.
    row.recurrence = None;
    let up = made.brought_up(&done, &row, &row, false, Turn::Unknown);
    let BroughtUp::Goes(up) = up else {
        panic!("it goes: {up:?}");
    };
    assert_eq!((up.status, up.recurrence), (done.status, None));
    row.recurrence = turn.recurrence.clone();
    // A repeat that came meanwhile has turns too.
    let plain = Task {
        recurrence: None,
        ..turn.clone()
    };
    let once = MadeFrom::new(plain.clone(), &plain, []);
    let mut checked = plain;
    checked.status = TaskStatus::Completed;
    let up = once.brought_up(&checked, &row, &row, false, Turn::Unknown);
    assert_eq!(up, BroughtUp::TurnUnknown);
    // A day that waited and arrived is the turn the save was made from.
    let waits = edited(&turn, |t| t.scheduled_date = day(10));
    let moved = MadeFrom::new(waits.over(&turn), &turn, [&waits]);
    done.scheduled_date = day(10);
    assert_eq!(sent(&moved, &done, &row, &row).scheduled_date, day(10));
    assert_eq!(sent(&moved, &done, &turn, &row).scheduled_date, day(10));
}

/// Aperio knows of its own saves whether a task is on its next turn, or on the
/// same one on another day.
#[test]
fn the_saves_say_what_became_of_a_turn() {
    let on = |d| {
        let mut turn = task("t");
        turn.recurrence = Some(weekly());
        turn.scheduled_date = day(d);
        turn
    };
    let made = |shown: Task| MadeFrom::new(shown.clone(), &shown, []);
    let moves = |from: u32, to: u32| edited(&on(from), |t| t.scheduled_date = day(to));
    let done = |d| edited(&on(d), |t| t.status = TaskStatus::Completed);
    // The save has the days it was shown with.
    let became = |made: &MadeFrom, row: &Task, then: &Turns, now: &Turns| {
        made.turn(&made.shown, row, then, now)
    };
    let before = Turns::default();
    let third = made(on(3));
    assert_eq!(became(&third, &on(3), &before, &before), Turn::Same);
    // Another device may have moved it, or completed it.
    assert_eq!(became(&third, &on(5), &before, &before), Turn::Unknown);
    // Shown on the day it waits to go to, it is on its own in the store.
    let waits = MadeFrom::new(on(4), &on(3), [&moves(3, 4)]);
    assert_eq!(became(&waits, &on(3), &before, &before), Turn::Same);
    // A title says nothing about it.
    let mut titled = before.clone();
    titled.arrived(&edited(&on(3), |t| t.title = "Mine".into()), &on(3));
    assert_eq!(titled, before);

    let mut moved = before.clone();
    moved.arrived(&moves(3, 5), &on(5));
    moved.arrived(&moves(5, 6), &on(6));
    for shown in [3, 5, 6] {
        let turn = became(&made(on(shown)), &on(6), &before, &moved);
        assert_eq!(turn, Turn::Same, "{shown}");
    }
    assert_eq!(became(&made(on(4)), &on(6), &before, &moved), Turn::Unknown);
    // Somebody else moved it on since.
    assert_eq!(became(&third, &on(13), &before, &moved), Turn::Unknown);
    // Moved from a day it was not known to be on, it is another story.
    let mut anew = moved.clone();
    anew.arrived(&moves(13, 14), &on(14));
    assert_eq!(became(&third, &on(14), &before, &anew), Turn::Unknown);

    let mut over = moved.clone();
    over.arrived(&done(6), &on(13));
    // Whoever saved before that meant the turn that is over, whatever its days.
    assert_eq!(became(&third, &on(3), &moved, &over), Turn::Over);
    // The next turn was read before the save that completed this one was through.
    assert_eq!(became(&made(on(13)), &on(13), &moved, &over), Turn::Same);
    // Unless the save itself comes from a view that still shows this one.
    let old = made(on(13)).turn(&on(6), &on(13), &moved, &over);
    assert_eq!(old, Turn::Over);
    // Whoever did after it, from a view that was not read again, too.
    assert_eq!(became(&third, &on(13), &over, &over), Turn::Over);
    assert_eq!(became(&made(on(6)), &on(13), &over, &over), Turn::Over);
    assert_eq!(became(&made(on(13)), &on(13), &over, &over), Turn::Same);
    // Put back on a day it had, it is the turn it is on.
    over.arrived(&moves(13, 3), &on(3));
    assert_eq!(became(&third, &on(3), &over, &over), Turn::Same);

    let mut lost = over.clone();
    assert!(!lost.lost_since(&over));
    lost.lost();
    assert!(lost.lost_since(&over));
}

/// A time that stayed as the day went is not the time of the next day.
#[test]
fn a_time_without_its_day_does_not_come_back() {
    let nine = at(9);
    let mut off = task("t");
    off.scheduled_time = nine;
    let mut planned = task("t");
    planned.scheduled_date = day(5);
    let mut row = task("t");
    row.scheduled_date = day(3);
    row.scheduled_time = nine;
    // Taken off its day, which waits, and planned anew without a time.
    let waits = TaskChange::edit(row.clone(), off.clone()).unwrap();
    let made = MadeFrom::new(waits.over(&row), &row, [&waits]);
    let next = made.over(&planned, &row, &waits.over(&row)).unwrap();
    assert_eq!((next.scheduled_date, next.scheduled_time), (day(5), None));
    let joined = waits.joined(&row, Next::Edit(Box::new(next))).unwrap();
    let Remaining::Send(sent) = joined.remaining(Some(&row)) else {
        panic!("it goes");
    };
    assert_eq!((sent.scheduled_date, sent.scheduled_time), (day(5), None));
    // The day somebody else gave it meanwhile comes without a time as well.
    let made = MadeFrom::new(off.clone(), &off, []);
    let mut titled = off.clone();
    titled.title = "Mine".into();
    let up = self::sent(&made, &titled, &planned, &planned);
    assert_eq!((up.scheduled_date, up.scheduled_time), (day(5), None));
}

/// Checked off and deleted at once: the next turn is no change of somebody
/// else's.
#[test]
fn a_deletion_starts_from_the_turn_the_change_before_it_brought() {
    let mut turn = task("t");
    turn.recurrence = Some(weekly());
    turn.scheduled_date = day(3);
    let deletion = TaskChange::deletion(turn.clone());
    let done = edited(&turn, |t| t.status = TaskStatus::Completed);
    let mut row = turn.clone();
    row.scheduled_date = day(10);
    let after = |landed: &TaskChange, row: &Task| {
        deletion
            .clone()
            .once_landed(landed, row)
            .remaining(Some(row))
    };
    assert!(matches!(after(&done, &row), Remaining::Send(_)));
    let title = edited(&turn, |t| t.title = "Mine".into());
    let asks = Remaining::Ask(vec![TaskField::ScheduledDate]);
    assert_eq!(after(&title, &row), asks, "somebody else moved it");
    // What you moved in it meanwhile is a question all the same.
    let moves = edited(&turn, |t| t.scheduled_date = day(4));
    let moves = moves.once_landed(&done, &row);
    assert_eq!(moves.remaining(Some(&row)), asks);
}

/// The journal's words for the consent to mail; one another build wrote is none, so
/// you are asked again.
#[test]
fn a_consent_is_known_by_its_word() {
    for consent in [MailConsent::Asked, MailConsent::Given] {
        assert_eq!(MailConsent::from_word(consent.word()), Some(consent));
    }
    assert_eq!(MailConsent::from_word("someday"), None);
}

/// A new task Aperio named itself, with all a provider might not keep.
fn new_task() -> TaskChange {
    TaskChange::new_item(Task {
        id: own_name("1"),
        priority: TaskPriority::High,
        scheduled_date: day(3),
        section_id: Some("s".into()),
        parent_id: Some("p".into()),
        ..task("")
    })
}

/// `new` as its provider has it.
fn created(new: &TaskChange, change: impl FnOnce(&mut Task)) -> Task {
    let mut row = Task {
        id: "t".into(),
        ..new.base.clone()
    };
    change(&mut row);
    row
}

/// What you change of a new task before it goes out is part of it; deleted, it is over.
#[test]
fn a_new_task_takes_in_what_you_change() {
    let new = new_task();
    assert_eq!(new.kind(), OperationKind::CreateTask);
    assert!(new.changes_something());
    let row = &new.base;
    let renamed = Task {
        title: "Bins in".into(),
        ..row.clone()
    };
    let next = Next::Edit(Box::new(renamed.clone()));
    let joined = new.joined(row, next).unwrap();
    assert_eq!(joined, TaskChange::new_item(renamed));
    assert_eq!(joined.kind(), OperationKind::CreateTask);
    assert_eq!(new.joined(row, Next::Delete), None);
}

/// Without an answer, a new task is told by all it says. A provider that kept none of a
/// field, or filed the task somewhere else, made it all the same; whatever says something
/// else may be another one of that name.
#[test]
fn a_new_task_is_known_by_what_it_says() {
    let new = new_task();
    let exact = created(&new, |_| {});
    let less = created(&new, |t| {
        t.priority = TaskPriority::Medium;
        t.section_id = None;
    });
    for row in [&exact, &less] {
        assert_eq!(new.found([row]), Found::Is(row));
    }
    let other = created(&new, |t| t.description = Some("theirs".into()));
    assert_eq!(new.found([&other]), Found::Maybe);
    let elsewhere = created(&new, |t| t.section_id = Some("s2".into()));
    assert_eq!(new.found([&elsewhere]), Found::Is(&elsewhere));
    for row in [&other, &elsewhere] {
        assert_eq!(new.found([row, &exact]), Found::Is(&exact));
    }
    assert_eq!(new.found([]), Found::No);

    // The name alone never says so, nor where two say less than all of it.
    let named = created(&new, |t| {
        t.priority = TaskPriority::Medium;
        t.scheduled_date = None;
        t.section_id = None;
        t.parent_id = None;
        t.description = None;
    });
    assert_eq!(new.found([&named]), Found::Maybe);
    assert_eq!(new.found([&named, &less]), Found::Maybe);
    assert_eq!(new.found([&named, &less, &exact]), Found::Is(&exact));
    // Of one that says no more itself it is enough.
    let says_no_more = TaskChange::new_item(Task {
        id: new.base.id.clone(),
        ..named.clone()
    });
    assert_eq!(says_no_more.found([&named]), Found::Is(&named));
    let nowhere = TaskChange::new_item(Task {
        section_id: None,
        ..new.base.clone()
    });
    assert_eq!(nowhere.found([&elsewhere]), Found::Is(&elsewhere));

    assert!(new.is_called_as(&other));
    assert!(!new.is_called_as(&created(&new, |t| t.title = "Other".into())));
}

/// Once it stands, what its provider writes in a request of its own is all that may still
/// be sent. What it kept none of is not, but where nobody knows whether that is so.
#[test]
fn what_is_missing_of_a_new_task_is_told_afterwards() {
    let new = new_task();
    for named in [true, false] {
        assert_eq!(new.left_of_new(&created(&new, |_| {}), named), None);
    }
    // It may stand in no section, or where its provider files what names none.
    for section in [None, Some("inbox")] {
        let row = created(&new, |t| {
            t.priority = TaskPriority::Medium;
            t.section_id = section.map(str::to_owned);
        });
        let left = new.left_of_new(&row, true).unwrap();
        assert_eq!(left.kind(), OperationKind::EditTask);
        assert_eq!(left.fields, [TaskField::Section]);
        assert_eq!(
            (&left.base, &left.over(&row).section_id),
            (&row, &new.base.section_id)
        );
        let left = new.left_of_new(&row, false).unwrap();
        assert_eq!(left.fields, [TaskField::Priority, TaskField::Section]);
    }
    // You named none: it stays where it was filed.
    let nowhere = TaskChange::new_item(Task {
        section_id: None,
        ..new.base.clone()
    });
    let filed = created(&nowhere, |t| t.section_id = Some("inbox".into()));
    assert_eq!(nowhere.left_of_new(&filed, true), None);
}

/// What you saved over a new task while it was on its way is a change of the one that
/// stands by then, made from what its provider has.
#[test]
fn a_change_of_a_new_task_goes_on_with_the_one_that_stands() {
    let new = new_task();
    let renamed = edited(&new.base, |t| t.title = "Bins in".into());
    let row = created(&new, |t| t.priority = TaskPriority::Medium);
    let renamed = renamed.once_landed(&new, &row);
    assert_eq!(renamed.base, row);
    assert_eq!(renamed.fields, [TaskField::Title]);
    assert_eq!(renamed.target.as_ref().unwrap().id, row.id);
    let sent = Task {
        title: "Bins in".into(),
        ..row.clone()
    };
    assert_eq!(
        renamed.remaining(Some(&row)),
        Remaining::Send(Box::new(sent))
    );
}
