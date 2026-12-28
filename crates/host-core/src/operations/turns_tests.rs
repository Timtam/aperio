//! What a completed turn of a repeating task leaves to create, and what becomes
//! of it where that does not go through.

use cal_core::operation::OperationKind;
use cal_core::{ItemRef, RecurrenceAnchor, STATUS_STEP};

use super::*;

impl Fixture {
    /// The task repeats on demand from now on, which no provider holds.
    async fn repeats_on_demand(&self, id: &str) {
        self.repeats(id).await;
        self.board.elsewhere(id, |t| {
            t.recurrence.as_mut().unwrap().anchor = RecurrenceAnchor::FromCompletion;
            t.series_id = Some("series-1".into());
        });
        self.refresh().await;
    }

    /// Check the task off as the shared write path does; what that leaves to create
    /// is not sent yet.
    async fn checks_off(&self, id: &str) -> Option<NextTurn> {
        let task = self.edited(id, done);
        let mut sent = self.kept(&task);
        let task = self.operations.brought_up(task, &mut sent).unwrap();
        let row = self.board.update_task(task).await.unwrap();
        self.operations.saved(ACC, LIST, id, Some(&row), sent)
    }

    /// The task repeats every week from the third of August on, at a provider that
    /// moves it on to its next turn itself, or not.
    async fn repeats_from(&self, id: &str, moves_on: bool) {
        self.board.moves_on.store(moves_on, Ordering::SeqCst);
        self.board.elsewhere(id, |t| t.scheduled_date = august(3));
        self.repeats(id).await;
    }

    /// Check the task off while its account is held, so it waits.
    fn checks_off_later(&self, id: &str) -> Task {
        self.hold();
        let shown = self.begin(&self.edited(id, done)).waits();
        shown.expect("the account is held")
    }

    /// The provider can be reached again.
    async fn goes_on(&self) {
        self.let_go();
        self.board.asked();
        self.runs_later().await;
    }

    /// What the editor saves that checks the task off and files it in a section.
    fn done_and_filed(&self) -> Task {
        self.edited("t1", |t| {
            done(t);
            t.section_id = Some("7".into());
        })
    }

    /// The provider kept all of the last save but its section, and says `err` to it.
    fn all_but_the_section(&self, err: Error) {
        self.board.half.store(true, Ordering::SeqCst);
        self.board
            .answers(Answer::Lost(err.after_landed("section")));
    }

    /// The tasks beside "t1" and "t2" at the provider.
    fn created(&self) -> Vec<Task> {
        let rows = self.board.rows.lock().unwrap();
        let new = rows.iter().filter(|row| row.id.starts_with("new"));
        new.cloned().collect()
    }

    pub(super) fn kinds(&self) -> Vec<OperationKind> {
        self.journal().into_iter().map(|op| op.kind).collect()
    }

    /// Whether the list is read again before it is shown the next time.
    fn is_stale(&self) -> bool {
        let sql = "SELECT last_refreshed_at IS NULL FROM cache_sync_state
                    WHERE scope = 'tasks' AND container_id = ?1";
        self.db
            .with_conn(|c| c.query_row(sql, [LIST], |r| r.get(0)))
            .unwrap()
    }

    /// Send what waits, once every pause is over.
    async fn runs_later(&self) {
        self.later();
        self.run().await;
    }
}

fn august(day: u32) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::from_ymd_opt(2026, 8, day)
}

/// A provider that only moves a repeating task on leaves nothing under "done", so
/// a record of the turn is created there. Nothing repeats that, and nothing
/// follows from it. Whether the save could have waited or not.
#[tokio::test]
async fn a_completed_turn_leaves_a_record() {
    for may_wait in [true, false] {
        let f = Fixture::new().await;
        f.repeats_from("t1", true).await;
        let task = f.edited("t1", done);
        let sent = match may_wait {
            true => f.kept(&task),
            false => f.outside(&task),
        };
        f.arrives(task, sent).await;
        let record = &f.created()[0];
        assert_eq!(record.title, "Task t1");
        assert_eq!(record.status, TaskStatus::Completed);
        assert_eq!(record.scheduled_date, august(3));
        assert_eq!((&record.recurrence, &record.series_id), (&None, &None));
        assert_eq!(f.board.asked(), ["save Task t1", "create Task t1"]);
        assert_eq!(f.shown("t1").scheduled_date, august(10));
        // All of it arrived, so nothing says that it waited.
        assert_eq!(f.journal(), []);
        f.runs_later().await;
        assert_eq!(f.board.asked(), [""; 0]);
    }
}

/// A turn that stands done at the provider is not written down once more: the task
/// itself after its last turn, or a task of its own the provider made of it.
#[tokio::test]
async fn a_turn_that_stands_done_leaves_no_record() {
    for its_own in [false, true] {
        for save in [Fixture::kept, Fixture::outside] {
            let f = Fixture::new().await;
            f.repeats_from("t1", false).await;
            let task = f.edited("t1", done);
            let sent = save(&f, &task);
            let mut row = f.board.update_task(task).await.unwrap();
            if its_own {
                row.id = "the-turn".into();
            }
            let next = f.operations.saved(ACC, LIST, "t1", Some(&row), sent);
            assert!(next.is_none());
            assert_eq!(f.journal(), []);
            // Where the task itself goes on, its list says when.
            assert!(f.is_stale());
        }
    }
}

/// Where the provider cannot hold the rule, the next turn is created, and the
/// list is read again to show it.
#[tokio::test]
async fn a_completed_turn_leaves_the_next_one() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    let next = f.checks_off("t1").await.unwrap();
    f.refresh().await;
    assert!(!f.is_stale());
    f.operations.create(&*f.board, next).await;
    assert!(f.is_stale());
    let next = &f.created()[0];
    assert_eq!(next.status, TaskStatus::Open);
    assert_eq!(next.series_id.as_deref(), Some("series-1"));
    assert!(next.scheduled_date.is_some());
    assert_eq!(f.journal(), []);
}

/// A task that does not repeat leaves nothing, nor does one that was done before,
/// nor one whose next turn stands already.
#[tokio::test]
async fn nothing_follows_where_nothing_is_missing() {
    let f = Fixture::new().await;
    let task = f.edited("t1", done);
    let sent = f.kept(&task);
    f.arrives(task, sent).await;
    assert_eq!(f.board.asked(), ["save Task t1"]);

    f.repeats_on_demand("t1").await;
    let title = |t: &mut Task| t.title = "Mine".into();
    let task = f.edited("t1", title);
    let sent = f.kept(&task);
    f.arrives(task, sent).await;
    assert_eq!(f.board.asked(), ["save Mine"], "done before");

    f.repeats_on_demand("t2").await;
    f.board.elsewhere("t1", |t| t.status = TaskStatus::Open);
    f.refresh().await;
    assert!(f.checks_off("t2").await.is_none(), "another device made it");
    assert_eq!(f.journal(), []);
}

/// The provider is busy as the next turn is to be created: that waits, is in the
/// list, and goes out later. The task that was completed shows nothing of it.
#[tokio::test]
async fn a_next_turn_that_fails_waits() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    let next = f.checks_off("t1").await.expect("the next turn is missing");
    assert_eq!(f.states(), [OperationState::Sending]);
    assert!(f.operations.list().unwrap().changes.is_empty(), "by hand");
    f.board.answers(Answer::Fails(busy()));
    f.told.list_changed();
    f.operations.create(&*f.board, next).await;
    assert!(f.told.list_changed());
    assert_eq!(f.kinds(), [OperationKind::NextTurn]);
    assert_eq!(f.states(), [OperationState::Waiting]);
    assert_eq!(f.shown("t1").pending, None);
    let listed = &f.operations.list().unwrap().changes[0];
    assert_eq!((listed.title.as_str(), listed.unsure), ("Task t1", false));
    f.board.asked();

    f.runs_later().await;
    assert_eq!(f.board.asked(), ["read list-1", "create Task t1"]);
    assert_eq!(f.created().len(), 1);
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.shown("t1").status, TaskStatus::Completed, "still there");
}

/// The answer to the creation gets lost. The list shows that it arrived, and
/// nothing is created twice.
#[tokio::test]
async fn a_next_turn_without_an_answer_is_looked_up() {
    for on_demand in [true, false] {
        let f = Fixture::new().await;
        match on_demand {
            true => f.repeats_on_demand("t1").await,
            false => f.repeats_from("t1", true).await,
        }
        let next = f.checks_off("t1").await.unwrap();
        f.board.answers(Answer::Lost(lost()));
        f.operations.create(&*f.board, next).await;
        assert!(f.journal()[0].unsure);
        f.board.asked();
        f.runs_later().await;
        assert_eq!(f.board.asked(), ["read list-1"], "{on_demand}");
        assert_eq!(f.states(), [OperationState::Landed]);
        assert_eq!(f.created().len(), 1);
    }
}

/// Aperio ends between the check-off and the next turn: the next start creates it.
#[tokio::test]
async fn a_next_turn_outlives_aperio() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    drop(f.checks_off("t1").await.unwrap());
    f.board.asked();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "create Task t1"]);
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// While the account waits out a time its provider named, nothing is asked.
#[tokio::test]
async fn a_next_turn_waits_with_a_held_account() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    let task = f.edited("t1", done);
    let sent = f.kept(&task);
    f.hold();
    f.told.list_changed();
    f.arrives(task, sent).await;
    assert!(f.told.list_changed());
    assert_eq!(f.board.asked(), ["save Task t1"]);
    assert_eq!(f.states(), [OperationState::Waiting]);
    f.let_go();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "create Task t1"]);
}

/// Turned away for good, it stays in the list and is said once. Tried anew it is
/// created, whatever else the task has waiting.
#[tokio::test]
async fn a_next_turn_that_is_turned_away_can_be_tried_anew() {
    for refusal in [read_only(), Error::Conflict("HTTP 409".into())] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        let next = f.checks_off("t1").await.unwrap();
        f.board.answers(Answer::Fails(refusal));
        f.operations.create(&*f.board, next).await;
        assert_eq!(f.states(), [OperationState::Refused]);
        let news = f.operations.news().unwrap();
        assert_eq!(news[0].kind, OperationKind::NextTurn);
        assert_eq!(f.shown("t1").pending, None, "the task was saved");
        f.hold();
        f.save("t1", "Mine").await.unwrap();
        f.let_go();
        f.board.asked();
        let id = f.journal()[0].id.clone();
        let after = f.operations.retry(&id).await.unwrap().unwrap();
        assert_eq!(after.state, OperationState::Landed);
        assert_eq!(f.board.asked(), ["read list-1", "create Task t1"]);
        assert_eq!(f.states()[1], OperationState::Waiting, "left alone");
    }
}

/// Discarded, it is not created.
#[tokio::test]
async fn a_next_turn_can_be_discarded() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    let next = f.checks_off("t1").await.unwrap();
    f.board.answers(Answer::Fails(busy()));
    f.operations.create(&*f.board, next).await;
    f.board.asked();
    let id = f.journal()[0].id.clone();
    assert!(f.operations.discard(&id).unwrap());
    f.runs_later().await;
    assert_eq!(f.board.asked(), [""; 0]);
}

/// Opened again before the next turn went out, the task is the one open turn. By
/// hand or from the queue; while that waits, so does the next turn.
#[tokio::test]
async fn a_task_that_is_opened_again_gets_no_next_turn() {
    for waits in [false, true] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        let next = f.checks_off("t1").await.unwrap();
        f.board.answers(Answer::Fails(busy()));
        f.operations.create(&*f.board, next).await;
        f.later();
        f.board.asked();
        let open = |t: &mut Task| t.status = TaskStatus::Open;
        let task = f.edited("t1", open);
        if waits {
            f.hold();
            assert!(f.begin(&task).waits().is_some());
            let left = f.operations.left().unwrap();
            assert_eq!(left.waiting, [f.journal()[1].id.clone()]);
            let listed = f.operations.list().unwrap().changes;
            let behind = |change: &PendingChange| change.behind_another;
            assert_eq!(listed.iter().map(behind).collect::<Vec<_>>(), [true, false]);
            f.let_go();
            // Asked to send the one, Aperio sends what decides about it.
            assert_eq!(f.operations.retry(&listed[0].id).await.unwrap(), None);
            assert_eq!(f.board.asked(), ["read list-1", "save Task t1"]);
            assert_eq!(f.kinds(), [OperationKind::EditTask]);
        } else {
            let sent = f.kept(&task);
            f.told.list_changed();
            f.arrives(task, sent).await;
            assert!(f.told.list_changed());
            assert_eq!(f.board.asked(), ["save Task t1"]);
            assert_eq!(f.journal(), []);
        }
        f.runs_later().await;
        assert_eq!(f.board.asked(), [""; 0]);
    }
}

/// Somebody opens it again elsewhere while its next turn waits: none is created, also
/// where the provider keeps no series and the days alone would tell the two apart.
#[tokio::test]
async fn a_task_somebody_else_opened_again_gets_no_next_turn() {
    for keeps_series in [true, false] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        if !keeps_series {
            f.board.elsewhere("t1", |t| t.series_id = None);
            f.refresh().await;
        }
        let next = f.checks_off("t1").await.unwrap();
        f.board.answers(Answer::Fails(busy()));
        f.operations.create(&*f.board, next).await;
        f.board.elsewhere("t1", |t| t.status = TaskStatus::Open);
        f.board.asked();
        f.runs_later().await;
        assert_eq!(f.board.asked(), ["read list-1"], "{keeps_series}");
        assert_eq!(f.created(), []);
    }
}

/// It is opened again while its check-off is on its way. The next turn is not created
/// with the answer: it waits for what opens the task again, and ends once that arrived.
#[tokio::test]
async fn a_task_opened_again_behind_its_check_off_gets_no_next_turn() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    let task = f.edited("t1", done);
    let mut sent = f.kept(&task);
    let open = Task {
        status: TaskStatus::Open,
        ..task.clone()
    };
    assert!(f.begin_from(&task, &open).waits().is_some());
    let up = f.operations.brought_up(task, &mut sent).unwrap();
    let row = f.board.update_task(up).await.unwrap();
    let next = f.operations.saved(ACC, LIST, "t1", Some(&row), sent);
    assert!(next.is_none());
    assert_eq!(
        f.kinds(),
        [OperationKind::EditTask, OperationKind::NextTurn]
    );
    f.board.asked();
    f.runs_later().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Task t1"]);
    assert_eq!(f.kinds(), [OperationKind::EditTask]);
    assert_eq!(f.board.row("t1").status, TaskStatus::Open);
}

/// The save that opens it again is turned away: the turn is over after all, and
/// the next one is created. What was turned away holds it no longer, though it
/// still stands in the list.
#[tokio::test]
async fn a_task_that_stays_done_gets_its_next_turn() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    let next = f.checks_off("t1").await.unwrap();
    f.board.answers(Answer::Fails(busy()));
    f.operations.create(&*f.board, next).await;
    f.later();
    f.hold();
    let task = f.edited("t1", |t| t.status = TaskStatus::Open);
    assert!(f.begin(&task).waits().is_some());
    f.let_go();
    f.board.asked();
    f.board.answers(Answer::Fails(read_only()));
    f.board.answers(Answer::Fails(busy()));
    f.run().await;
    let asked = f.board.asked();
    assert_eq!(
        asked[1..],
        ["save Task t1", "read list-1", "create Task t1"]
    );
    let listed = f.operations.list().unwrap().changes;
    let states = |change: &PendingChange| (change.kind, change.state, change.behind_another);
    let (created, turned_away) = (OperationState::Waiting, OperationState::Refused);
    assert_eq!(
        listed.iter().map(states).collect::<Vec<_>>(),
        [
            (OperationKind::NextTurn, created, false),
            (OperationKind::EditTask, turned_away, false)
        ]
    );
}

/// The task was opened and completed again while its next turn may have arrived. One
/// of the two that waited is created, and nobody looks for the other.
#[tokio::test]
async fn a_series_gets_one_next_turn() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    let first = f.checks_off("t1").await.unwrap();
    f.board.answers(Answer::Fails(lost()));
    f.operations.create(&*f.board, first).await;
    let task = f.edited("t1", |t| t.status = TaskStatus::Open);
    let sent = f.kept(&task);
    f.arrives(task, sent).await;
    let second = f.checks_off("t1").await.unwrap();
    f.board.answers(Answer::Fails(busy()));
    f.operations.create(&*f.board, second).await;
    f.board.asked();
    f.runs_later().await;
    let asked = f.board.asked();
    assert_eq!(asked, ["read list-1", "create Task t1"]);
    assert_eq!(f.created().len(), 1);
    assert_eq!(f.states(), [OperationState::Landed; 2]);
}

/// The account has other settings by now, so you decide. There is no copy to
/// compare with, and yours can be kept.
#[tokio::test]
async fn a_next_turn_asks_where_its_account_became_another() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    let next = f.checks_off("t1").await.unwrap();
    f.board.answers(Answer::Fails(busy()));
    f.operations.create(&*f.board, next).await;
    f.sql("UPDATE write_operations SET made_for = 'another'");
    f.board.asked();
    f.runs_later().await;
    assert_eq!(f.states(), [OperationState::Question]);
    let listed = f.operations.list().unwrap().changes.remove(0);
    let what = listed.what.unwrap().task();
    assert!(listed.account_changed && what.can_keep_mine);
    assert_eq!((what.theirs, what.their_fields), (None, vec![]));
    assert!(f.operations.decide(&listed.id, true).unwrap());
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "create Task t1"]);
}

/// A check-off whose fields arrived while a later step failed completed the turn,
/// so what follows comes all the same. One whose own status did not arrive
/// completed nothing.
#[tokio::test]
async fn a_check_off_that_arrived_in_part_leaves_its_record() {
    let saves = [Fixture::kept, Fixture::outside];
    let steps = [("parent", true), (STATUS_STEP, false)];
    for (save, (step, follows)) in saves.iter().flat_map(|save| steps.map(|step| (save, step))) {
        let f = Fixture::new().await;
        f.repeats("t1").await;
        let task = f.edited("t1", done);
        let sent = save(&f, &task);
        let err = read_only().after_landed(step);
        let next = f.operations.completed_all_the_same(&sent, &err);
        assert_eq!(next.is_some(), follows, "{step}");
        assert_eq!(f.operations.failed(sent, &err), None);
        let Some(next) = next else {
            assert_eq!(f.journal(), []);
            continue;
        };
        f.operations.create(&*f.board, next).await;
        assert_eq!(f.board.asked(), ["create Task t1"]);
    }
    // Nor did one that failed altogether.
    for save in saves {
        let f = Fixture::new().await;
        f.repeats("t1").await;
        let sent = save(&f, &f.edited("t1", done));
        let next = f.operations.completed_all_the_same(&sent, &busy());
        assert!(next.is_none());
    }
}

/// The provider got busy in the middle of the check-off: its record waits. Where
/// the check-off itself can wait, that is looked up first.
#[tokio::test]
async fn a_record_waits_where_the_check_off_met_a_busy_provider() {
    let err = busy().after_landed("parent");
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let sent = f.outside(&f.edited("t1", done));
    f.hold();
    f.told.list_changed();
    let next = f.operations.completed_all_the_same(&sent, &err);
    assert!(next.is_none());
    assert!(f.told.list_changed());
    assert_eq!(f.kinds(), [OperationKind::TurnRecord]);

    let f = Fixture::new().await;
    f.repeats_from("t1", true).await;
    let task = f.edited("t1", done);
    let sent = f.kept(&task);
    f.board.update_task(task).await.unwrap();
    assert!(f.operations.completed_all_the_same(&sent, &err).is_none());
    let shown = f.operations.failed(sent, &err).unwrap();
    assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
    assert_eq!(f.kinds(), [OperationKind::EditTask]);
    f.board.asked();
    f.runs_later().await;
    assert_eq!(f.board.asked(), ["read list-1", "create Task t1"]);
    assert_eq!(f.shown("t1").scheduled_date, august(10));
}

/// The journal takes nothing more: what follows is created all the same, though it
/// cannot wait. Where the check-off itself is kept, that is looked up once more, and
/// what follows is created then.
#[tokio::test]
async fn a_next_turn_needs_no_journal() {
    for kept in [false, true] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        f.sql(
            "CREATE TRIGGER full BEFORE INSERT ON write_operations
             WHEN NEW.kind = 'task.turn'
             BEGIN SELECT RAISE(ABORT, 'full'); END",
        );
        let next = if kept {
            f.checks_off("t1").await
        } else {
            let task = f.edited("t1", done);
            let mut sent = f.outside(&task);
            let task = f.operations.brought_up(task, &mut sent).unwrap();
            let row = f.board.update_task(task).await.unwrap();
            f.operations.saved(ACC, LIST, "t1", Some(&row), sent)
        };
        assert_eq!(next.is_none(), kept);
        if let Some(next) = next {
            assert_eq!(f.journal(), []);
            f.operations.create(&*f.board, next).await;
        } else {
            assert_eq!(f.kinds(), [OperationKind::EditTask]);
            f.sql("DROP TRIGGER full");
            f.runs_later().await;
        }
        assert_eq!(f.created().len(), 1);
        assert_eq!(f.board.row("t1").status, TaskStatus::Completed);
    }
}

/// The settings of the account changed while the check-off was on its way: what
/// follows is nothing for the server it has now.
#[tokio::test]
async fn nothing_follows_at_another_server() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    let task = f.edited("t1", done);
    let mut sent = f.kept(&task);
    let task = f.operations.brought_up(task, &mut sent).unwrap();
    let row = f.board.update_task(task).await.unwrap();
    f.sql(r#"UPDATE accounts SET config_json = '{"server":"two"}'"#);
    let next = f.operations.saved(ACC, LIST, "t1", Some(&row), sent);
    assert!(next.is_none());
    assert_eq!(f.journal(), []);
}

/// Without a connection a check-off waits, and shows it. Once it arrived what
/// follows is created with it, and you are told once.
#[tokio::test]
async fn a_check_off_waits_with_what_follows() {
    for on_demand in [true, false] {
        let f = Fixture::new().await;
        match on_demand {
            true => f.repeats_on_demand("t1").await,
            false => f.repeats_from("t1", true).await,
        }
        let shown = f.checks_off_later("t1");
        assert_eq!(shown.status, TaskStatus::Completed);
        assert_eq!(shown.pending, Some(PendingMark::NotSent));
        // A later change joins it.
        f.save("t1", "Mine").await.unwrap();
        assert_eq!(f.kinds(), [OperationKind::EditTask]);

        f.goes_on().await;
        let asked = ["read list-1", "save Mine", "create Mine"];
        assert_eq!(f.board.asked(), asked, "{on_demand}");
        assert_eq!(f.states(), [OperationState::Landed; 2]);
        let told = f.operations.news().unwrap();
        let told: Vec<_> = told.into_iter().map(|news| news.kind).collect();
        assert_eq!(told, [OperationKind::EditTask]);
        let after = f.shown("t1");
        assert_eq!(after.pending, None);
        if on_demand {
            assert_eq!(after.status, TaskStatus::Completed);
        } else {
            let next = (after.status, after.scheduled_date);
            assert_eq!(next, (TaskStatus::Open, august(10)));
        }
    }
}

/// The day the task comes back counts from the day you checked it off, not from
/// the one that arrived on.
#[tokio::test]
async fn a_next_turn_counts_from_the_check_off() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    f.hold();
    let noon = chrono::Local::now() - chrono::Duration::days(3);
    let task = f.edited("t1", |t| {
        done(t);
        t.completed_at = Some(noon.to_utc());
    });
    assert!(f.begin(&task).waits().is_some());
    f.goes_on().await;
    let next = noon.date_naive() + chrono::Days::new(7);
    assert_eq!(f.created()[0].scheduled_date, Some(next));
}

/// Its answer got lost. The task is on its next turn, so it arrived: nothing is
/// sent once more, which would complete that one too.
#[tokio::test]
async fn an_unsure_check_off_does_not_reach_the_next_turn() {
    for arrived in [true, false] {
        let f = Fixture::new().await;
        f.repeats_from("t1", true).await;
        f.checks_off_later("t1");
        f.let_go();
        f.board.answers(match arrived {
            true => Answer::Lost(lost()),
            false => Answer::Fails(lost()),
        });
        f.run().await;
        assert!(f.journal()[0].unsure);
        f.board.asked();
        f.runs_later().await;
        let asked: &[&str] = match arrived {
            true => &["read list-1", "create Task t1"],
            false => &["read list-1", "save Task t1", "create Task t1"],
        };
        assert_eq!(f.board.asked(), asked);
        assert_eq!(f.shown("t1").scheduled_date, august(10));
        assert_eq!(f.created()[0].scheduled_date, august(3));
    }
}

/// Somebody else checked the same turn off while yours waited. That one is over,
/// and the next one stays open, before yours was looked at too. What you changed
/// besides arrives.
#[tokio::test]
async fn a_turn_somebody_else_completed_is_over() {
    for renamed in [false, true] {
        let f = Fixture::new().await;
        f.repeats_from("t1", true).await;
        f.checks_off_later("t1");
        if renamed {
            f.save("t1", "Mine").await.unwrap();
        }
        f.board.elsewhere("t1", |t| {
            done(t);
            move_on(t);
        });
        f.refresh().await;
        let shown = f.shown("t1");
        let next = (TaskStatus::Open, august(10));
        assert_eq!((shown.status, shown.scheduled_date), next);
        assert_eq!(shown.pending, Some(PendingMark::NotSent));

        f.goes_on().await;
        let asked: &[&str] = match renamed {
            true => &["read list-1", "save Mine", "create Mine"],
            false => &["read list-1", "create Task t1"],
        };
        assert_eq!(f.board.asked(), asked);
        assert_eq!(f.created()[0].scheduled_date, august(3));
        let shown = f.shown("t1");
        assert_eq!((shown.status, shown.scheduled_date), next);
        assert_eq!(f.states(), [OperationState::Landed; 2]);
    }
}

/// The next turn, checked off while the last check-off still waits, is a turn of
/// its own.
#[tokio::test]
async fn the_next_turn_can_be_checked_off_too() {
    let f = Fixture::new().await;
    f.repeats_from("t1", true).await;
    f.checks_off_later("t1");
    f.board.elsewhere("t1", |t| {
        done(t);
        move_on(t);
    });
    f.refresh().await;
    f.checks_off_later("t1");
    assert_eq!(f.shown("t1").status, TaskStatus::Completed);
    f.goes_on().await;
    let days: Vec<_> = f.created().iter().map(|row| row.scheduled_date).collect();
    assert_eq!(days, [august(3), august(10)]);
    assert_eq!(f.shown("t1").scheduled_date, august(17));
}

/// Another device checked the task off and created the next turn: nothing is left
/// to do.
#[tokio::test]
async fn a_task_another_device_completed_gets_one_next_turn() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    f.checks_off_later("t1");
    let next = f.board.row("t1");
    f.board.elsewhere("t1", done);
    f.board.rows.lock().unwrap().push(Task {
        id: "t3".into(),
        ..next
    });
    f.goes_on().await;
    assert_eq!(f.board.asked(), ["read list-1"]);
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// Opened again before the check-off went out, nothing is left of it. While
/// nobody knows whether it arrived, the task goes back to the turn it was on, and
/// there is nothing to record or to create.
#[tokio::test]
async fn a_check_off_can_be_taken_back() {
    let open = |t: &mut Task| t.status = TaskStatus::Open;
    let f = Fixture::new().await;
    f.repeats_from("t1", true).await;
    f.checks_off_later("t1");
    let shown = f.begin(&f.edited("t1", open)).waits().unwrap();
    assert_eq!((shown.status, shown.pending), (TaskStatus::Open, None));
    assert_eq!(f.journal(), []);

    for on_demand in [false, true] {
        let f = Fixture::new().await;
        match on_demand {
            true => f.repeats_on_demand("t1").await,
            false => f.repeats_from("t1", true).await,
        }
        let was = f.board.row("t1").scheduled_date;
        f.checks_off_later("t1");
        f.let_go();
        f.board.answers(Answer::Lost(lost()));
        f.run().await;
        assert!(f.begin(&f.edited("t1", open)).waits().is_some());
        f.board.asked();
        f.runs_later().await;
        assert_eq!(f.board.asked(), ["read list-1", "save Task t1"]);
        let row = f.board.row("t1");
        assert_eq!((row.status, row.scheduled_date), (TaskStatus::Open, was));
        f.runs_later().await;
        assert_eq!(f.created(), [], "{on_demand}");
    }
}

/// Deleted once its check-off waits: a task that stays where it is goes after its
/// next turn came, as it would have with a connection. One the provider moves on
/// is the whole series, and the check-off need not go out.
#[tokio::test]
async fn a_deletion_after_a_check_off_leaves_the_next_turn() {
    for on_demand in [true, false] {
        let f = Fixture::new().await;
        match on_demand {
            true => f.repeats_on_demand("t1").await,
            false => f.repeats_from("t1", true).await,
        }
        f.checks_off_later("t1");
        let shown = f
            .operations
            .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
        let mark = shown.waits().unwrap().pending;
        assert_eq!(mark, Some(PendingMark::Deleting));
        f.goes_on().await;
        let asked = f.board.asked();
        if on_demand {
            assert_eq!(asked[..2], ["read list-1", "save Task t1"]);
            assert!(asked.contains(&"delete t1".to_owned()), "{asked:?}");
            assert_eq!(f.created().len(), 1);
        } else {
            assert_eq!(asked, ["read list-1", "delete t1"]);
            assert_eq!(f.created(), []);
        }
    }
}

/// Pressed in a view that shows the last turn still: nothing of it waits, and the
/// next turn is not completed.
#[tokio::test]
async fn a_press_from_an_old_view_does_not_wait() {
    let f = Fixture::new().await;
    f.repeats_from("t1", true).await;
    let old = f.shown("t1");
    let sent = f.kept(&f.edited("t1", done));
    f.arrives(f.edited("t1", done), sent).await;
    f.hold();
    let mut press = old.clone();
    done(&mut press);
    let Begun::Goes(mut sent) = f.begin_from(&old, &press) else {
        panic!("its turn is over");
    };
    let Err(Stopped::Done(shown)) = f.up(&press, &mut sent) else {
        panic!("nothing is sent");
    };
    assert_eq!(shown.scheduled_date, august(10));
    assert_eq!(f.journal(), []);
}

/// The check-off arrived, but not all that was saved with it. The turn is over, so
/// the next one is created, whatever becomes of the rest: sent once more, or asked
/// about.
#[tokio::test]
async fn a_check_off_with_something_missing_leaves_the_next_turn() {
    for theirs in [None, Some("9")] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        f.hold();
        assert!(f.begin(&f.done_and_filed()).waits().is_some());
        f.all_but_the_section(busy());
        f.goes_on().await;
        assert_eq!(f.board.asked(), ["read list-1", "save Task t1"]);
        assert_eq!(f.created(), []);
        let there = f.board.row("t1");
        assert_eq!(
            (there.status, there.section_id),
            (TaskStatus::Completed, None)
        );
        if theirs.is_some() {
            f.board
                .elsewhere("t1", |t| t.section_id = theirs.map(Into::into));
        }
        f.runs_later().await;
        let states = f.states();
        if theirs.is_some() {
            assert_eq!(states, [OperationState::Question, OperationState::Landed]);
        } else {
            assert_eq!(states, [OperationState::Landed; 2]);
            assert_eq!(f.board.row("t1").section_id.as_deref(), Some("7"));
        }
        assert_eq!(f.created().len(), 1);
        assert_eq!(f.kinds()[1], OperationKind::NextTurn);
    }
}

/// The same where the provider moves the task on, and you opened it again
/// meanwhile, or deleted it: it goes back to the turn it was on, and nobody is
/// asked about a change nobody made.
#[tokio::test]
async fn a_change_after_a_check_off_with_something_missing_knows_the_turn() {
    for deletes in [false, true] {
        // The answer was lost, or it said that the section was turned away.
        for refused in [false, true] {
            let f = Fixture::new().await;
            f.repeats_from("t1", true).await;
            f.hold();
            assert!(f.begin(&f.done_and_filed()).waits().is_some());
            f.let_go();
            if refused {
                f.board.answers(Answer::Fails(lost()));
            } else {
                f.all_but_the_section(lost());
            }
            f.run().await;
            let next = match deletes {
                true => Next::Delete,
                false => Next::Edit(Box::new(f.edited("t1", |t| t.status = TaskStatus::Open))),
            };
            let before = f.opened("t1");
            let begun = f
                .operations
                .begin(ACC, LIST, "t1", next, Some(&before), SavedBy::You);
            assert!(begun.waits().is_some());
            if refused {
                f.all_but_the_section(read_only());
                f.runs_later().await;
                f.board.answers(Answer::Fails(read_only()));
            }
            f.runs_later().await;
            assert!(!f.states().contains(&OperationState::Question));
            assert!(!f.states().contains(&OperationState::Waiting));
            if deletes {
                assert!(f.board.asked().contains(&"delete t1".to_owned()));
                continue;
            }
            let row = f.board.row("t1");
            assert_eq!(
                (row.status, row.scheduled_date),
                (TaskStatus::Open, august(3))
            );
            assert_eq!(f.created(), []);
        }
    }
}

/// The same for a check-off on its way by hand: with another change behind it, it
/// is looked up before it ends.
#[tokio::test]
async fn a_check_off_turned_away_in_part_waits_for_the_change_behind_it() {
    let f = Fixture::new().await;
    f.repeats_from("t1", true).await;
    let task = f.done_and_filed();
    let sent = f.kept(&task);
    f.all_but_the_section(read_only());
    let err = f.board.update_task(task).await.unwrap_err();
    let again = f.edited("t1", |t| t.status = TaskStatus::Open);
    let before = Task {
        status: TaskStatus::Completed,
        ..f.opened("t1")
    };
    assert!(f.begin_from(&before, &again).waits().is_some());
    assert!(f.operations.completed_all_the_same(&sent, &err).is_none());
    assert!(f.operations.failed(sent, &err).is_some());
    f.board.answers(Answer::Fails(read_only()));
    f.runs_later().await;
    assert_eq!(f.states()[0], OperationState::Refused);
    assert_eq!(f.board.row("t1").scheduled_date, august(3));
    assert_eq!(f.created(), []);
}

/// Discarded while nobody knows whether it arrived: the list says nothing of it any
/// more. Did it arrive, the task still comes back.
#[tokio::test]
async fn a_discarded_check_off_that_arrived_leaves_the_next_turn() {
    for arrived in [true, false] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        // The provider keeps no series of its own.
        f.board.elsewhere("t1", |t| t.series_id = None);
        f.refresh().await;
        f.checks_off_later("t1");
        f.let_go();
        f.board.answers(match arrived {
            true => Answer::Lost(lost()),
            false => Answer::Fails(lost()),
        });
        f.run().await;
        let id = f.journal()[0].id.clone();
        assert!(f.operations.discard(&id).unwrap());
        assert_eq!(f.operations.list().unwrap().changes, []);
        assert_eq!(f.shown("t1").pending, None);
        f.board.asked();
        f.runs_later().await;
        let asked: &[&str] = match arrived {
            true => &["read list-1", "create Task t1"],
            false => &["read list-1"],
        };
        assert_eq!(f.board.asked(), asked);
        let next: &[OperationKind] = if arrived {
            &[OperationKind::NextTurn]
        } else {
            &[]
        };
        assert_eq!(f.kinds(), next);
    }
    // One that never went out leaves nothing, nor one the provider moves on.
    for on_demand in [true, false] {
        let f = Fixture::new().await;
        match on_demand {
            true => f.repeats_on_demand("t1").await,
            false => f.repeats_from("t1", true).await,
        }
        f.checks_off_later("t1");
        if !on_demand {
            f.let_go();
            f.board.answers(Answer::Fails(lost()));
            f.run().await;
        }
        let id = f.journal()[0].id.clone();
        assert!(f.operations.discard(&id).unwrap());
        assert_eq!(f.journal(), []);
    }
}

/// What you did with the task after the check-off you discard goes out once that was
/// looked up: a task you deleted before its turn was over does not come back, and one
/// that is done comes back unless it is open again.
#[tokio::test]
async fn a_discarded_check_off_is_looked_up_before_what_came_after_it() {
    enum Then {
        Deleted,
        Opened,
        CheckedOff,
        Renamed,
        DeletedLater,
        Neither,
    }
    for arrived in [true, false] {
        for then in [
            Then::Deleted,
            Then::Opened,
            Then::CheckedOff,
            Then::Renamed,
            Then::DeletedLater,
            Then::Neither,
        ] {
            let f = Fixture::new().await;
            f.repeats_on_demand("t1").await;
            f.checks_off_later("t1");
            f.let_go();
            f.board.answers(match arrived {
                true => Answer::Lost(lost()),
                false => Answer::Fails(lost()),
            });
            f.run().await;
            let open = |t: &mut Task| t.status = TaskStatus::Open;
            let next = match then {
                Then::Deleted => Next::Delete,
                _ => Next::Edit(Box::new(f.edited("t1", open))),
            };
            let before = f.opened("t1");
            let begun = f
                .operations
                .begin(ACC, LIST, "t1", next, Some(&before), SavedBy::You);
            let mark = begun.waits().unwrap().pending;
            let ids: Vec<_> = f.journal().into_iter().map(|op| op.id).collect();
            assert!(f.operations.discard(&ids[0]).unwrap());
            let listed = f.operations.list().unwrap().changes;
            assert_eq!(listed.len(), 1);
            assert!(!listed[0].behind_another, "of nothing the list shows");
            assert_eq!(f.shown("t1").pending, mark);
            if let Then::Neither = then {
                assert!(f.operations.discard(&ids[1]).unwrap());
                assert_eq!(f.shown("t1").pending, None);
            }
            if let Then::CheckedOff = then {
                f.checks_off_later("t1");
                f.let_go();
                assert_eq!(f.shown("t1").status, TaskStatus::Completed);
            }
            if let Then::Renamed = then {
                f.save("t1", "Mine").await.unwrap();
            }
            if let Then::DeletedLater = then {
                let delete = Next::Delete;
                f.operations
                    .begin(ACC, LIST, "t1", delete, None, SavedBy::You)
                    .waits()
                    .unwrap();
            }
            f.board.asked();
            f.runs_later().await;
            let asked: &[&str] = match (&then, arrived) {
                (Then::Deleted, true) => &["read list-1", "delete t1", "create Task t1"],
                (Then::Deleted, false) => &["read list-1", "delete t1"],
                (Then::Renamed, _) => &["read list-1", "save Mine"],
                (Then::DeletedLater, true) => &["read list-1", "save Task t1", "delete t1"],
                (Then::DeletedLater, false) => &["read list-1", "delete t1"],
                (Then::Opened, true) => &["read list-1", "save Task t1"],
                (Then::Neither | Then::CheckedOff, true) => &["read list-1", "create Task t1"],
                (Then::CheckedOff, false) => &["read list-1", "save Task t1", "create Task t1"],
                (Then::Opened | Then::Neither, false) => &["read list-1"],
            };
            assert_eq!(f.board.asked(), asked);
            if let Then::Renamed = then {
                assert_eq!(f.board.row("t1").status, TaskStatus::Open);
            }
            assert!(!f.states().contains(&OperationState::Question));
            assert!(!f.states().contains(&OperationState::Waiting));
        }
    }
}

/// Where no next turn is to come, a task you opened again and then deleted is only
/// deleted. A check-off that did not arrive goes out again before that, like any
/// change.
#[tokio::test]
async fn a_task_without_a_next_turn_is_not_opened_before_it_is_deleted() {
    for arrived in [true, false] {
        let f = Fixture::new().await;
        f.checks_off_later("t1");
        f.let_go();
        f.board.answers(match arrived {
            true => Answer::Lost(lost()),
            false => Answer::Fails(lost()),
        });
        f.run().await;
        let open = f.edited("t1", |t| t.status = TaskStatus::Open);
        f.begin(&open).waits().unwrap();
        f.operations
            .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You)
            .waits()
            .unwrap();
        f.board.asked();
        f.runs_later().await;
        let asked: &[&str] = match arrived {
            true => &["read list-1", "delete t1"],
            false => &["read list-1", "save Task t1", "delete t1"],
        };
        assert_eq!(f.board.asked(), asked);
        assert!(f.states().iter().all(|state| !state.is_open()));
    }
}

/// An editor opened before you discarded the check-off shows what that wanted. Saved
/// afterwards, what you typed there is yours, not a change somebody else made.
#[tokio::test]
async fn an_editor_opened_before_the_check_off_was_discarded_saves_what_you_typed() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    f.hold();
    let named = f.edited("t1", |t| {
        done(t);
        t.title = "Mine".into();
    });
    f.begin(&named).waits().unwrap();
    f.let_go();
    f.board.answers(Answer::Fails(lost()));
    f.run().await;
    let typed = f.edited("t1", |t| t.title = "Typed".into());
    let ids: Vec<_> = f.journal().into_iter().map(|op| op.id).collect();
    assert!(f.operations.discard(&ids[0]).unwrap());
    let shown = f.begin(&typed).waits().unwrap();
    assert_eq!(
        (shown.title.as_str(), shown.status),
        ("Typed", TaskStatus::Open)
    );
}

/// What you saved after a check-off you discarded waits until that was looked up, and
/// for whatever that waits for.
#[tokio::test]
async fn what_waits_behind_a_discarded_check_off_says_what_holds_it() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    f.checks_off_later("t1");
    f.let_go();
    f.board.answers(Answer::Fails(lost()));
    f.run().await;
    f.save("t1", "Mine").await.unwrap();
    let ids: Vec<_> = f.journal().into_iter().map(|op| op.id).collect();
    assert!(f.operations.discard(&ids[0]).unwrap());
    let listed = || f.operations.list().unwrap().changes.remove(0);
    let left = || f.operations.left().unwrap();
    assert_eq!((listed().reason, listed().hold), (None, None));
    assert_eq!(left().waiting, ids[1..]);

    let expired = Error::authentication("expired");
    f.board.reads.lock().unwrap().push_back(expired);
    f.runs_later().await;
    assert_eq!(listed().id, ids[1]);
    assert_eq!(listed().hold, Some(Hold::SignIn));
    assert!(listed().next_at_ms.is_some() && listed().reason.is_some());
    assert_eq!(left().sign_in, ids[1..]);
    assert_eq!((left().waiting, left().goes_now), (vec![], false));
}

/// A new save of a task whose check-off you discarded shows the task without that,
/// and waits until it was looked up. Taken to another list, the task leaves it
/// behind.
#[tokio::test]
async fn a_save_after_a_discarded_check_off_knows_nothing_of_it() {
    for moves in [false, true] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        f.checks_off_later("t1");
        f.let_go();
        f.board.answers(Answer::Fails(lost()));
        f.run().await;
        assert!(f.operations.discard(&f.journal()[0].id).unwrap());
        let mine = f.edited("t1", |t| t.title = "Mine".into());
        assert_eq!(mine.status, TaskStatus::Open);
        if moves {
            let before = f.opened("t1");
            let mut sent = f.operations.moving(ACC, LIST, &mine, &before);
            let up = f.up(&mine, &mut sent).unwrap();
            assert_eq!((up.status, up.title.as_str()), (TaskStatus::Open, "Mine"));
            f.moved("t1", sent);
            assert_eq!(f.journal(), []);
            continue;
        }
        let shown = f.begin(&mine).waits().unwrap();
        let mark = Some(PendingMark::NotSent);
        assert_eq!((shown.status, shown.pending), (TaskStatus::Open, mark));
        f.board.asked();
        f.runs_later().await;
        assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
        assert_eq!(f.board.row("t1").status, TaskStatus::Open);
        assert_eq!(f.states(), [OperationState::Landed]);
    }
}

/// What you saved with a check-off you discarded is not sent either, though the
/// check-off arrived without it.
#[tokio::test]
async fn nothing_of_a_discarded_check_off_is_sent_after_it() {
    let f = Fixture::new().await;
    f.repeats_on_demand("t1").await;
    f.hold();
    assert!(f.begin(&f.done_and_filed()).waits().is_some());
    f.all_but_the_section(lost());
    f.goes_on().await;
    let id = f.journal()[0].id.clone();
    assert!(f.operations.discard(&id).unwrap());
    f.board.asked();
    f.runs_later().await;
    assert_eq!(f.board.asked(), ["read list-1", "create Task t1"]);
    assert_eq!(f.board.row("t1").section_id, None);
}

/// Its task or its list is gone, or the account another one: a check-off you
/// discarded ends, and asks nothing nobody sees.
#[tokio::test]
async fn a_discarded_check_off_ends_with_its_list() {
    for gone in ["task", "list", "account"] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        f.checks_off_later("t1");
        f.let_go();
        f.board.answers(Answer::Lost(lost()));
        f.run().await;
        assert!(f.operations.discard(&f.journal()[0].id).unwrap());
        assert_eq!(f.states(), [OperationState::Waiting]);
        match gone {
            "task" => f.board.rows.lock().unwrap().retain(|row| row.id != "t1"),
            "list" => {
                let gone = Error::NotFound(LIST.into());
                f.board.reads.lock().unwrap().push_back(gone);
            }
            _ => f.sql("UPDATE write_operations SET made_for = 'another'"),
        }
        f.runs_later().await;
        assert_eq!(f.journal(), []);
        assert_eq!(f.created(), []);
    }
}

/// A check-off that was turned away is over once the turn is, though something else
/// of the one that completed it is still missing.
#[tokio::test]
async fn an_older_check_off_ends_with_the_turn() {
    for refused in [false, true] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        f.checks_off_later("t1");
        f.board.answers(Answer::Fails(read_only()));
        f.goes_on().await;
        assert_eq!(f.states(), [OperationState::Refused]);
        f.hold();
        assert!(f.begin(&f.done_and_filed()).waits().is_some());
        f.all_but_the_section(if refused { read_only() } else { busy() });
        f.goes_on().await;
        f.runs_later().await;
        let section = f.journal().remove(0);
        let fields = section.change.unwrap().fields;
        assert_eq!(fields, [TaskField::Section]);
        let state = match refused {
            true => OperationState::Refused,
            false => OperationState::Landed,
        };
        assert_eq!(f.states(), [state, OperationState::Landed]);
        assert_eq!(f.kinds()[1], OperationKind::NextTurn);
    }
}

/// The next turn was created, though the answer got lost, and you deleted it. It
/// does not come back.
#[tokio::test]
async fn a_next_turn_you_deleted_stays_gone() {
    for waits in [false, true] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        let next = f.checks_off("t1").await.unwrap();
        f.board.answers(Answer::Lost(lost()));
        f.operations.create(&*f.board, next).await;
        f.refresh().await;
        let id = f.created()[0].id.clone();
        f.told.list_changed();
        if waits {
            f.sql("UPDATE write_operations SET not_before_ms = not_before_ms + 600000");
            f.hold();
            let begun = f
                .operations
                .begin(ACC, LIST, &id, Next::Delete, None, SavedBy::You);
            assert!(begun.waits().is_some());
            f.let_go();
            f.run().await;
        } else {
            let begun = f
                .operations
                .begin(ACC, LIST, &id, Next::Delete, None, SavedBy::You);
            let Begun::Goes(sent) = begun else {
                panic!("it goes out");
            };
            f.board.delete_task(&ItemRef::new(LIST, &id)).await.unwrap();
            assert!(f.operations.saved(ACC, LIST, &id, None, sent).is_none());
            assert!(f.told.list_changed());
        }
        assert_eq!(f.states()[0], OperationState::Landed);
        f.board.asked();
        f.runs_later().await;
        assert_eq!(f.board.asked(), [""; 0]);
        assert_eq!(f.created(), []);
    }
}

/// The same where you checked it off, and it was the last one.
#[tokio::test]
async fn a_last_turn_you_checked_off_stays_done() {
    for waits in [false, true] {
        let f = Fixture::new().await;
        f.repeats_on_demand("t1").await;
        f.board.elsewhere("t1", |t| {
            let end = cal_core::RecurrenceEnd::After { occurrences: 2 };
            t.recurrence.as_mut().unwrap().end = Some(end);
        });
        f.refresh().await;
        let next = f.checks_off("t1").await.unwrap();
        f.board.answers(Answer::Lost(lost()));
        f.operations.create(&*f.board, next).await;
        f.refresh().await;
        let id = f.created()[0].id.clone();
        if waits {
            f.sql("UPDATE write_operations SET not_before_ms = not_before_ms + 600000");
            f.checks_off_later(&id);
            f.let_go();
            f.run().await;
        } else {
            assert!(f.checks_off(&id).await.is_none());
        }
        assert_eq!(f.states()[0], OperationState::Landed);
        f.board.asked();
        f.runs_later().await;
        assert_eq!(f.board.asked(), [""; 0]);
        assert_eq!(f.created().len(), 1);
        assert_eq!(f.created()[0].status, TaskStatus::Completed);
    }
}

/// Two saves complete the same turn, and the second one waited for the first: it
/// ends without a request. What else it says goes out.
#[tokio::test]
async fn a_turn_is_completed_by_one_of_two_saves() {
    for renamed in [false, true] {
        let f = Fixture::new().await;
        f.repeats_from("t1", true).await;
        let task = f.edited("t1", done);
        let first = f.outside(&task);
        let mut again = task.clone();
        if renamed {
            again.title = "Mine".into();
        }
        let mut second = f.kept(&again);
        f.arrives(task, first).await;
        f.board.asked();
        let Err(Stopped::Done(shown)) = f.up(&again, &mut second) else {
            panic!("the turn is over");
        };
        assert_eq!(
            (shown.status, shown.scheduled_date),
            (TaskStatus::Open, august(10))
        );
        drop(second);
        f.runs_later().await;
        let asked: &[&str] = match renamed {
            true => &["read list-1", "save Mine"],
            false => &[],
        };
        assert_eq!(f.board.asked(), asked);
        assert_eq!(f.shown("t1").scheduled_date, august(10));
        assert_eq!(f.created().len(), 1);
    }
}

/// A check-off that waited is turned away: the turn goes on, and nothing follows.
/// Where only a later step was, the turn is over, and the list says what is
/// missing.
#[tokio::test]
async fn a_check_off_that_is_turned_away_leaves_nothing() {
    for partly in [false, true] {
        let f = Fixture::new().await;
        f.repeats_from("t1", true).await;
        f.hold();
        let task = f.edited("t1", |t| {
            done(t);
            t.section_id = Some("7".into());
        });
        assert!(f.begin(&task).waits().is_some());
        f.board.answers(match partly {
            true => Answer::Lost(read_only().after_landed("section")),
            false => Answer::Fails(read_only()),
        });
        f.goes_on().await;
        let left = f.journal()[0].change.clone().unwrap().fields;
        assert_eq!(f.states()[0], OperationState::Refused);
        if partly {
            assert_eq!(left, [TaskField::Section]);
            assert_eq!(f.created().len(), 1);
        } else {
            assert_eq!(left, [TaskField::Status, TaskField::Section]);
            assert_eq!(f.board.asked(), ["read list-1", "save Task t1"]);
        }
    }
}
