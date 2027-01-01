//! New tasks while their provider cannot take them, through the write path both apps
//! share.

use cal_core::operation::{is_own_name, Asked, OperationKind};
use cal_core::{NewTask, ASSIGNEES_STEP};

use super::*;
use crate::event_log::EventLogWriter;
use crate::task_write::{create_task, delete_task, update_task, TaskSave, TaskWriteHost};
use crate::write_fixture::{event_log, spoken, Heard};

/// The account's other list.
const OTHER: &str = "list-2";

/// Other settings of the account.
const TWO: &str = r#"{"server":"two"}"#;

/// What its provider is asked for a task named "Buy" that waited.
const CREATED: [&str; 3] = ["read list-1", "create Buy", "read list-1"];

/// A new task that comes every week, from the third of August.
fn weekly(title: &str) -> NewTask {
    NewTask {
        recurrence: Some(cal_core::TaskRecurrence {
            frequency: cal_core::RecurrenceFrequency::Weekly,
            interval: 1,
            day_of_week: None,
            day_of_month: None,
            end: None,
            anchor: cal_core::RecurrenceAnchor::FromDate,
            placement: cal_core::RecurrencePlacement::Schedule,
            fixed_dates: None,
        }),
        scheduled_date: day(3),
        ..new(title)
    }
}

/// The fixture as a surface sees it.
struct Surface {
    local: adapter_local::LocalAdapter,
    log: Arc<EventLogWriter>,
    heard: Heard,
    /// Last: its folder goes only once nothing else holds the database.
    f: Fixture,
}

impl std::ops::Deref for Surface {
    type Target = Fixture;
    fn deref(&self) -> &Fixture {
        &self.f
    }
}

fn new(title: &str) -> NewTask {
    NewTask {
        title: title.into(),
        ..NewTask::copy_of(&task("new"))
    }
}

fn under(title: &str, parent: &Task) -> NewTask {
    NewTask {
        parent_id: Some(parent.id.clone()),
        ..new(title)
    }
}

impl Surface {
    async fn new() -> Self {
        let f = Fixture::new().await;
        f.board.lists.lock().unwrap().push(OTHER.into());
        for list in [LIST, OTHER] {
            f.operations.registry.note_task_list_route(list, ACC);
        }
        Self {
            local: adapter_local::LocalAdapter::new(f.db.shared()),
            log: event_log(f.tmp.path()),
            heard: Heard::default(),
            f,
        }
    }

    fn host(&self) -> TaskWriteHost<'_> {
        TaskWriteHost {
            db: &self.f.db,
            local: &self.local,
            registry: &self.operations.registry,
            cache: &self.cache,
            event_log: &self.log,
            operations: &self.operations,
            notice: &self.heard,
        }
    }

    async fn creates(&self, new: NewTask) -> cal_core::Result<Task> {
        self.creates_by(Asked::default(), new).await
    }

    async fn creates_by(&self, asked: Asked, new: NewTask) -> cal_core::Result<Task> {
        create_task(&self.host(), LIST, new, asked).await
    }

    /// Create `new` while its account is held.
    async fn creates_later(&self, new: NewTask) -> Task {
        self.hold();
        let task = self.creates(new).await.unwrap();
        assert_eq!(task.pending, Some(PendingMark::NotSent));
        assert!(is_own_name(&task.id));
        assert_eq!(self.board.asked(), [""; 0]);
        task
    }

    /// Save `task` with `change` made to it; it may wait.
    async fn saves(&self, task: &Task, change: impl FnOnce(&mut Task)) -> cal_core::Result<Task> {
        self.saves_in(LIST, task, change).await
    }

    async fn saves_in(
        &self,
        list: &str,
        before: &Task,
        change: impl FnOnce(&mut Task),
    ) -> cal_core::Result<Task> {
        let mut task = before.clone();
        change(&mut task);
        let save = TaskSave {
            task,
            before: Task {
                list_id: list.into(),
                ..before.clone()
            },
            may_wait: true,
            by: SavedBy::You,
        };
        update_task(&self.host(), save).await
    }

    async fn deletes(&self, task: &Task) -> cal_core::Result<Option<Task>> {
        delete_task(&self.host(), task.id.clone(), LIST.into(), true).await
    }

    /// The titles of what a view of the list shows beside the two tasks that stood there
    /// before.
    fn titles(&self) -> Vec<String> {
        let rows = self.cache.shown_tasks(ACC, LIST).unwrap();
        let titles = rows.into_iter().map(|row| row.title);
        let (before, mut new): (Vec<_>, Vec<_>) = titles.partition(|t| t.starts_with("Task "));
        assert_eq!(before.len(), 2);
        new.sort();
        new
    }

    fn titled(&self, title: &str) -> Task {
        let rows = self.cache.shown_tasks(ACC, LIST).unwrap();
        rows.into_iter().find(|row| row.title == title).unwrap()
    }

    /// The account can be reached again, and what waits goes out.
    async fn goes_out(&self) {
        self.let_go();
        self.later();
        self.run().await;
    }

    /// Create `new`, whose answer gets lost; it `arrived`, or not.
    async fn loses(&self, new: NewTask, arrived: bool) -> Task {
        self.board.answers(match arrived {
            true => Answer::Lost(lost()),
            false => Answer::Fails(lost()),
        });
        let task = self.creates(new).await.unwrap();
        assert_eq!(task.pending, Some(PendingMark::Unconfirmed));
        self.board.asked();
        task
    }

    /// The account has the settings `config` now.
    fn is_set_to(&self, config: &str) {
        crate::accounts::AccountsRepo::new(&self.db.shared())
            .set_config(ACC, config, None)
            .unwrap();
        self.operations.registry.note_registered(ACC, config);
    }
}

/// A new task goes out at once where nothing holds its account, and leaves no trace.
#[tokio::test]
async fn a_new_task_that_arrives_leaves_no_trace() {
    let s = Surface::new().await;
    let made = s.creates(new("Buy")).await.unwrap();
    assert_eq!((made.id.as_str(), made.pending), ("new2", None));
    assert_eq!(s.journal(), []);
    assert_eq!(s.board.asked(), ["create Buy"]);
    // One that is turned away while its editor is open fails as ever.
    s.board.answers(Answer::Fails(read_only()));
    s.creates(new("Two")).await.unwrap_err();
    assert_eq!(s.journal(), []);
}

/// One asked of Siri is turned away with nobody in an editor: it stays in the list, where
/// it can be tried anew.
#[tokio::test]
async fn a_spoken_task_that_is_turned_away_at_once_is_in_the_list() {
    let s = Surface::new().await;
    s.board.answers(Answer::Fails(read_only()));
    let turned_away = s.creates_by(spoken(), new("Trip")).await.unwrap();
    assert_eq!(turned_away.pending, Some(PendingMark::NotSaved));
    assert_eq!(s.states(), [OperationState::Refused]);
    // The surface knows it again in the news.
    assert_eq!(s.operations.news().unwrap()[0].item, turned_away.id);
    assert_eq!(s.titles(), [""; 0]);
    s.operations.retry(&s.id_of("Trip")).await.unwrap();
    assert_eq!(s.states(), [OperationState::Landed]);
    assert_eq!(s.titles(), ["Trip"]);
}

/// Asked for again, because Aperio ended before Siri's request was off its list, it makes
/// no second task, whether the first one waits or stands by now.
#[tokio::test]
async fn a_spoken_task_asked_for_again_is_created_once() {
    for waits in [true, false] {
        let s = Surface::new().await;
        if waits {
            s.hold();
        }
        let first = s.creates_by(spoken(), new("Buy")).await.unwrap();
        assert_eq!(first.pending.is_some(), waits);
        s.creates_by(spoken(), new("Buy")).await.unwrap();
        if waits {
            assert_eq!(s.titles(), ["Buy"]);
            s.goes_out().await;
        }
        s.creates_by(spoken(), new("Buy")).await.unwrap();
        let created = |call: &String| call == "create Buy";
        assert_eq!(s.board.asked().into_iter().filter(created).count(), 1);
    }
}

/// While its account cannot take it, it stands in its list and says that it waits. Once
/// it is there its row takes its place, by whatever id the reads give it.
#[tokio::test]
async fn a_new_task_waits_and_arrives() {
    for (addressed, id) in [(false, "new2"), (true, "/list/new2.ics|new2")] {
        let s = Surface::new().await;
        s.board.addressed.store(addressed, Ordering::SeqCst);
        let shown = s.creates_later(new("Buy")).await;
        assert_eq!(s.titles(), ["Buy"]);
        assert_eq!(s.titled("Buy"), shown);
        assert_eq!(shown.was.as_ref(), Some(&shown.id));
        assert_eq!(s.heard.take(), ["written list-1", "changed"]);
        let listed = s.operations.list().unwrap().changes.remove(0);
        assert_eq!(listed.kind, OperationKind::CreateTask);
        assert_eq!(listed.item_id.as_deref(), Some(shown.id.as_str()));

        s.goes_out().await;
        assert_eq!(s.board.asked(), CREATED);
        assert_eq!(s.states(), [OperationState::Landed]);
        assert_eq!(s.titles(), ["Buy"]);
        let row = s.titled("Buy");
        assert_eq!((row.id.as_str(), row.pending), (id, None));
        assert_eq!(row.was, shown.was, "a surface knows it by that");
        // A surface that was open since before goes on with the task that stands.
        s.saves(&shown, |t| t.title = "Buy milk".into())
            .await
            .unwrap();
        assert_eq!(s.board.asked(), ["save Buy milk"]);
        assert!(s.deletes(&shown).await.unwrap().is_none());
        assert_eq!(s.board.asked(), [format!("delete {id}")]);
        assert_eq!(s.titles(), [""; 0]);
    }
}

/// What you change of it before it went out is part of it, and one you delete never goes
/// out at all.
#[tokio::test]
async fn what_you_do_to_a_waiting_task_is_done_here() {
    let s = Surface::new().await;
    let shown = s.creates_later(new("Buy")).await;
    let shown = s.saves(&shown, |t| t.title = "Buy milk".into()).await;
    let shown = shown.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(shown, s.titled("Buy milk"));
    // From an editor that was open since before: what it did not touch stays.
    let old = Task {
        title: "Buy".into(),
        ..shown.clone()
    };
    s.saves(&old, |t| t.description = Some("two".into()))
        .await
        .unwrap();
    assert_eq!(s.kinds(), [OperationKind::CreateTask]);
    let gone = s.creates_later(new("Gone")).await;
    assert_eq!(s.titles(), ["Buy milk", "Gone"]);
    assert!(s.deletes(&gone).await.unwrap().is_none());
    assert_eq!(s.titles(), ["Buy milk"]);
    // Neither saved nor deleted once more: it is over.
    let late = s.saves(&gone, |t| t.title = "Late".into()).await;
    assert!(matches!(late, Err(Error::NotFound(_))), "{late:?}");
    assert!(s.deletes(&gone).await.unwrap().is_none());

    s.goes_out().await;
    let asked = ["read list-1", "create Buy milk", "read list-1"];
    assert_eq!(s.board.asked(), asked);
    assert_eq!(s.board.row("new2").description.as_deref(), Some("two"));
}

/// While it is on its way what you save comes after it, and goes out as a change of the
/// task that stands by then.
#[tokio::test]
async fn a_change_made_while_it_goes_out_comes_after_it() {
    for deletes in [false, true] {
        let s = Surface::new().await;
        let task = s.operations.new_task(ACC, LIST, new("Buy"), None);
        let begun =
            s.operations
                .begin_new(ACC, LIST, task.clone(), Along::default(), Meant::default());
        let ItemBegun::Goes { sent, .. } = begun.unwrap() else {
            panic!("nothing holds it");
        };
        assert_eq!(s.titles(), [""; 0], "not saved yet");
        match deletes {
            true => assert!(s.deletes(&task).await.unwrap().is_some()),
            false => {
                let saved = s.saves(&task, |t| t.title = "Buy milk".into()).await;
                assert_eq!(saved.unwrap().title, "Buy milk");
            }
        }
        let made = s.board.create_task(LIST, new("Buy")).await.unwrap();
        s.operations.new_saved(&sent, &made);
        s.board.asked();
        s.run().await;
        let (asked, left) = match deletes {
            true => ("delete new2", vec![]),
            false => ("save Buy milk", vec!["Buy milk"]),
        };
        assert_eq!(s.board.asked(), ["read list-1", asked]);
        assert_eq!(s.titles(), left);
        assert!(s
            .states()
            .iter()
            .all(|state| *state == OperationState::Landed));
    }
}

/// Without an answer nobody knows whether it was created. Aperio looks before it creates
/// it again, and asks where what it finds is not quite it.
#[tokio::test]
async fn a_lost_creation_is_looked_for_first() {
    // It stands as it was sent.
    let s = Surface::new().await;
    s.loses(new("Buy"), true).await;
    s.goes_out().await;
    assert_eq!(s.board.asked(), ["read list-1"]);
    assert_eq!(s.states(), [OperationState::Landed]);
    assert_eq!(s.titled("Buy").id, "new2");

    // It never arrived.
    let s = Surface::new().await;
    s.loses(new("Buy"), false).await;
    s.goes_out().await;
    assert_eq!(s.board.asked(), CREATED);
    assert_eq!(s.titles(), ["Buy"]);

    // One of its name stood there before.
    let s = Surface::new().await;
    s.creates(new("Buy")).await.unwrap();
    s.refresh().await;
    s.loses(new("Buy"), false).await;
    s.goes_out().await;
    assert_eq!(s.board.asked(), CREATED);
    assert_eq!(s.titles(), ["Buy", "Buy"]);

    // Somebody touched it meanwhile, or it is another one of that name.
    let s = Surface::new().await;
    let shown = s.loses(new("Buy"), true).await;
    s.board
        .elsewhere("new2", |t| t.description = Some("theirs".into()));
    s.goes_out().await;
    assert_eq!(s.board.asked(), ["read list-1"], "nothing goes out twice");
    assert_eq!(s.states(), [OperationState::Question]);
    let marked = Some(PendingMark::Question);
    let rows = s.cache.shown_tasks(ACC, LIST).unwrap();
    assert!(rows.iter().any(|t| t.id == shown.id && t.pending == marked));
    let id = s.journal()[0].id.clone();
    // What is there is it.
    assert!(s.operations.decide(&id, false).unwrap());
    assert_eq!(s.journal(), []);
    assert_eq!(s.titles(), ["Buy"]);
}

/// Deleted once its answer got lost, you are not asked about it any more, whatever stands
/// there of its name.
#[tokio::test]
async fn a_deleted_task_asks_nothing() {
    let s = Surface::new().await;
    let shown = s.loses(new("Buy"), true).await;
    s.board
        .elsewhere("new2", |t| t.description = Some("theirs".into()));
    s.deletes(&shown).await.unwrap();
    s.goes_out().await;
    assert_eq!(s.board.asked(), ["read list-1"]);
    assert_eq!(s.journal(), []);
    assert_eq!(s.titles(), ["Buy"]);
}

/// Its subtasks that nobody but you knows go with a task you delete before it was sent,
/// at once as well as where it turns out that it never arrived.
#[tokio::test]
async fn a_deleted_task_takes_its_new_subtasks_along() {
    for sent in [false, true] {
        let s = Surface::new().await;
        let parent = match sent {
            true => s.loses(new("Trip"), false).await,
            false => s.creates_later(new("Trip")).await,
        };
        let child = s.creates_later(under("Pack", &parent)).await;
        s.creates_later(under("Socks", &child)).await;
        s.creates_later(new("Buy")).await;
        s.saves(&s.shown("t1"), |t| t.parent_id = Some(parent.id.clone()))
            .await
            .unwrap();
        s.deletes(&parent).await.unwrap();
        if !sent {
            assert_eq!(s.titles(), ["Buy"]);
        }
        s.goes_out().await;
        let asked: &[&str] = match sent {
            true => &["read list-1", "create Buy", "read list-1"],
            false => &CREATED,
        };
        assert_eq!(s.board.asked(), asked);
        assert_eq!(s.titles(), ["Buy"]);
        assert_eq!(s.states(), [OperationState::Landed]);
        assert_eq!(s.board.row("t1").parent_id, None);
    }
}

/// So they do where the deleted one did arrive: it is deleted there, and none is created
/// below it first.
#[tokio::test]
async fn a_deleted_task_that_arrived_gets_no_new_subtasks() {
    let s = Surface::new().await;
    let parent = s.loses(new("Trip"), true).await;
    let child = s.creates_later(under("Pack", &parent)).await;
    s.creates_later(under("Socks", &child)).await;
    s.deletes(&parent).await.unwrap();
    s.goes_out().await;
    assert_eq!(s.board.asked(), ["read list-1", "delete new2"]);
    assert_eq!(s.titles(), [""; 0]);
    assert!(s.states().iter().all(|now| *now == OperationState::Landed));
}

/// Asked whether to create it all the same, you say so: whatever is there of its name is
/// another one.
#[tokio::test]
async fn a_new_task_you_insist_on_is_created() {
    let s = Surface::new().await;
    s.loses(new("Buy"), true).await;
    s.board
        .elsewhere("new2", |t| t.description = Some("theirs".into()));
    s.goes_out().await;
    let id = s.journal()[0].id.clone();
    assert!(s.operations.decide(&id, true).unwrap());
    s.board.asked();
    s.run().await;
    assert_eq!(s.board.asked(), CREATED);
    assert_eq!(s.states(), [OperationState::Landed]);
    assert_eq!(s.titles(), ["Buy", "Buy"]);
}

/// Changed while its answer is missing, it takes what you changed along where it has to
/// be created again, and is told of it where it stands. Deleted then, it is deleted where
/// it stands, and is no more where it does not.
#[tokio::test]
async fn what_you_do_after_a_lost_answer_is_not_lost() {
    for arrived in [true, false] {
        let s = Surface::new().await;
        let shown = s.loses(new("Buy"), arrived).await;
        s.saves(&shown, |t| t.title = "Buy milk".into())
            .await
            .unwrap();
        s.goes_out().await;
        let asked: &[&str] = match arrived {
            true => &["read list-1", "save Buy milk"],
            false => &["read list-1", "create Buy", "read list-1", "save Buy milk"],
        };
        assert_eq!(s.board.asked(), asked);
        assert_eq!(s.titles(), ["Buy milk"]);

        let s = Surface::new().await;
        let shown = s.loses(new("Buy"), arrived).await;
        assert!(s.deletes(&shown).await.unwrap().is_some());
        s.goes_out().await;
        let asked: &[&str] = match arrived {
            true => &["read list-1", "delete new2"],
            false => &["read list-1"],
        };
        assert_eq!(s.board.asked(), asked);
        assert_eq!(s.titles(), [""; 0]);
    }
}

/// A subtask of a task that waits waits for that, and is created under the id it got.
#[tokio::test]
async fn a_subtask_goes_out_after_its_parent() {
    let s = Surface::new().await;
    let parent = s.creates_later(new("Trip")).await;
    let child = s.creates_later(under("Pack", &parent)).await;
    let grandchild = s.creates_later(under("Socks", &child)).await;
    assert_eq!(grandchild.parent_id, Some(child.id));
    // One that stands becomes a part of it as well.
    let row = s.shown("t1");
    let moved = s.saves(&row, |t| t.parent_id = Some(parent.id.clone()));
    assert_eq!(moved.await.unwrap().pending, Some(PendingMark::NotSent));
    s.goes_out().await;
    assert!(s
        .states()
        .iter()
        .all(|state| *state == OperationState::Landed));
    assert_eq!(s.titled("Pack").parent_id, Some(s.titled("Trip").id));
    assert_eq!(s.titled("Socks").parent_id, Some(s.titled("Pack").id));
    assert_eq!(s.titled("Task t1").parent_id, Some(s.titled("Trip").id));
    let asked = s.board.asked();
    let writes = asked.iter().filter(|asked| !asked.starts_with("read"));
    let writes: Vec<_> = writes.map(String::as_str).collect();
    assert_eq!(writes.first(), Some(&"create Trip"));
    assert_eq!(writes.len(), 4, "{writes:?}");
}

/// Saved just as its new parent arrives, or is dropped, a task still names that as Aperio
/// did. It goes out all the same: under the one that stands, or where it was before.
#[tokio::test]
async fn a_subtask_saved_as_its_parent_arrives_is_not_left_behind() {
    for comes in [true, false] {
        let s = Surface::new().await;
        s.board.elsewhere("t2", |t| t.parent_id = Some("t1".into()));
        s.refresh().await;
        s.creates_later(new("Shoes")).await;
        let parent = s.creates_later(new("Trip")).await;
        match comes {
            true => s.goes_out().await,
            false => assert!(s.operations.discard(&s.id_of("Trip")).unwrap()),
        }
        s.let_go();
        let child = s
            .operations
            .new_task(ACC, LIST, under("Pack", &parent), None);
        let begun = s
            .operations
            .begin_new(ACC, LIST, child, Along::default(), Meant::default());
        assert!(matches!(begun, Ok(ItemBegun::Waits(_))));
        for row in [s.titled("Shoes"), s.shown("t2")] {
            let moved = Task {
                parent_id: Some(parent.id.clone()),
                ..row.clone()
            };
            let next = Next::Edit(Box::new(moved));
            let operations = &s.operations;
            let begun = operations.begin(ACC, LIST, &row.id, next, Some(&row), SavedBy::You);
            assert!(matches!(begun, Begun::Waits(_)));
        }
        s.later();
        s.run().await;
        let trip = comes.then(|| s.titled("Trip").id);
        assert_eq!(s.titled("Pack").parent_id, trip);
        assert_eq!(s.titled("Shoes").parent_id, trip);
        let stays = trip.or(Some("t1".into()));
        assert_eq!(s.titled("Task t2").parent_id, stays);
        assert!(s.states().iter().all(|now| *now == OperationState::Landed));
    }
}

/// What you do to a new task while Aperio still keeps that it arrived is done to what it
/// became.
#[tokio::test]
async fn what_you_do_just_as_it_arrives_is_done_to_what_it_became() {
    for doing in ["edit", "delete", "move"] {
        let s = Surface::new().await;
        let shown = s.creates_later(new("Buy")).await;
        s.goes_out().await;
        s.board.asked();
        let name = |from: &str, to: &str| {
            let (from, to) = (from.to_owned(), to.to_owned());
            move |c: &rusqlite::Connection| {
                let sql = "UPDATE own_names SET name = ?2 WHERE name = ?1";
                assert_eq!(c.execute(sql, [from, to])?, 1);
                Ok::<_, rusqlite::Error>(())
            }
        };
        s.db.with_conn(name(&shown.id, "aside")).unwrap();
        // As the one who creates it: with its turn, until that is kept.
        let turn = s.operations.turn(ACC, &shown.id).await;
        let (db, arrives) = (s.db.clone(), name("aside", &shown.id));
        let (tell, told) = std::sync::mpsc::channel();
        let keeps = std::thread::spawn(move || {
            let kept = db.with_immediate_tx(|tx| {
                arrives(tx)?;
                tell.send(()).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(200));
                Ok(())
            });
            drop(turn);
            kept.unwrap();
        });
        told.recv().unwrap();
        let rename = |t: &mut Task| t.title = "Renamed".into();
        match doing {
            "edit" => assert_eq!(s.saves(&shown, rename).await.unwrap().id, "new2"),
            "delete" => assert_eq!(s.deletes(&shown).await.unwrap(), None),
            _ => {
                let moved = s.saves_in(LIST, &shown, |t| t.list_id = OTHER.into()).await;
                assert_eq!(moved.unwrap().list_id, OTHER);
            }
        }
        keeps.join().unwrap();
        let asked = s.board.asked();
        let wanted: &[&str] = match doing {
            "edit" => &["save Renamed"],
            "delete" => &["delete new2"],
            _ => &["create Buy", "delete new2"],
        };
        assert_eq!(asked, wanted, "{doing}");
    }
}

/// Nor is one left behind that goes to the list of its new parent just as that arrives.
#[tokio::test]
async fn a_new_task_moved_to_its_parent_as_that_arrives_goes_out() {
    let s = Surface::new().await;
    s.hold();
    let parent = create_task(&s.host(), OTHER, new("Trip"), Asked::default()).await;
    let parent = parent.unwrap();
    s.goes_out().await;
    s.board.asked();
    let shown = s.creates_later(new("Pack")).await;
    let moved = Task {
        list_id: OTHER.into(),
        parent_id: Some(parent.id.clone()),
        ..shown.clone()
    };
    let how = (&moved, &shown);
    let moved = s.operations.moved_here((ACC, LIST), ACC, how, SavedBy::You);
    let trip = s.operations.named_now::<Task>(ACC, OTHER, &parent.id);
    assert_ne!(trip, parent.id);
    assert_eq!(moved.unwrap().unwrap().parent_id, Some(trip.clone()));
    s.goes_out().await;
    let there = s.cache.shown_tasks(ACC, OTHER).unwrap();
    let pack = there.iter().find(|row| row.title == "Pack").unwrap();
    assert_eq!((&pack.parent_id, &pack.pending), (&Some(trip), &None));
}

/// Without its parent a subtask stands on its own, and a task that was to become one
/// stays where it is.
#[tokio::test]
async fn a_subtask_outlives_a_parent_that_does_not_come() {
    let s = Surface::new().await;
    let parent = s.creates_later(new("Trip")).await;
    s.creates_later(under("Pack", &parent)).await;
    let row = s.shown("t1");
    let moved = s.saves(&row, |t| t.parent_id = Some(parent.id.clone()));
    moved.await.unwrap();
    let id = s.id_of("Trip");
    s.operations.discard(&id).unwrap();
    assert_eq!(s.titled("Pack").parent_id, None);
    assert_eq!(s.shown("t1"), row);
    // One made from an editor that still knew it does not hang on it either.
    let late = s.creates_later(under("Late", &parent)).await;
    assert_eq!(late.parent_id, None);
    s.goes_out().await;
    assert_eq!(s.titles(), ["Late", "Pack"]);
}

/// Turned away, it is not shown as one of the list's any more, but stands among what waits
/// with all you want of it, until you try it anew or drop it. What hangs on it waits.
#[tokio::test]
async fn a_new_task_that_is_turned_away_can_be_tried_anew() {
    let s = Surface::new().await;
    let parent = s.creates_later(new("Trip")).await;
    s.creates_later(under("Pack", &parent)).await;
    s.board.answers(Answer::Fails(read_only()));
    s.goes_out().await;
    let (refused, waiting) = (OperationState::Refused, OperationState::Waiting);
    assert_eq!(s.board.asked(), ["read list-1", "create Trip"]);
    assert_eq!(s.states(), [refused, waiting]);
    assert_eq!(s.titles(), ["Pack"]);
    let listed = s.operations.list().unwrap().changes;
    let trip = listed.iter().find(|change| change.title == "Trip").unwrap();
    assert_eq!((trip.state, &trip.item_id), (refused, &None));
    s.run().await;
    assert_eq!(s.board.asked(), [""; 0]);

    // An editor still open on it saves: that tries it anew, as it is now.
    let saved = s.saves(&parent, |t| t.title = "Journey".into()).await;
    assert_eq!(saved.unwrap().pending, Some(PendingMark::NotSent));
    s.run().await;
    assert!(s
        .states()
        .iter()
        .all(|state| *state == OperationState::Landed));
    assert_eq!(s.titled("Pack").parent_id, Some(s.titled("Journey").id));

    // Or you do from the list.
    let s = Surface::new().await;
    s.creates_later(new("Trip")).await;
    s.board.answers(Answer::Fails(read_only()));
    s.goes_out().await;
    s.operations.retry(&s.id_of("Trip")).await.unwrap();
    assert_eq!(s.states(), [OperationState::Landed]);
    assert_eq!(s.titles(), ["Trip"]);
}

/// Moved before it went out it is created in the other list alone, with what it was.
#[tokio::test]
async fn a_waiting_task_is_moved_here() {
    let s = Surface::new().await;
    let parent = s.creates_later(new("Trip")).await;
    let shown = s.creates_later(under("Buy", &parent)).await;
    let moved = s.saves(&shown, |t| {
        t.list_id = OTHER.into();
        t.parent_id = None;
    });
    let moved = moved.await.unwrap();
    assert_eq!(moved.pending, Some(PendingMark::NotSent));
    assert_eq!((moved.list_id.as_str(), &moved.parent_id), (OTHER, &None));
    assert_eq!(s.titles(), ["Trip"]);
    let there = s.cache.shown_tasks(ACC, OTHER).unwrap();
    assert_eq!(there, [moved]);
    s.goes_out().await;
    assert_eq!(s.board.row("new2").title, "Trip");
    assert_eq!(s.board.row("new3").list_id, OTHER);
    assert_eq!(s.board.rows.lock().unwrap().len(), 4);

    // It may be on its way: it would stand in both.
    let s = Surface::new().await;
    let shown = s.loses(new("Buy"), true).await;
    let moved = s.saves(&shown, |t| t.list_id = OTHER.into()).await;
    let refusal = moved.unwrap_err().refusal();
    assert_eq!(refusal, Some(cal_core::WriteRefusal::EarlierChangeWaits));
}

/// A new repeating task that is checked off before it went out is created open, and
/// checked off then: its provider goes on to the next turn, as with one that stood.
#[tokio::test]
async fn a_new_repeating_task_is_checked_off_once_it_stands() {
    let s = Surface::new().await;
    s.board.moves_on.store(true, Ordering::SeqCst);
    let shown = s.creates_later(weekly("Bins")).await;
    let shown = s.saves(&shown, done).await.unwrap();
    assert_eq!(shown.status, TaskStatus::Completed);
    s.goes_out().await;
    let asked = s.board.asked();
    let asked: Vec<_> = asked.iter().map(String::as_str).collect();
    assert_eq!(
        asked[..4],
        ["read list-1", "create Bins", "read list-1", "save Bins"]
    );
    let row = s.board.row("new2");
    assert_eq!(
        (row.status, row.scheduled_date),
        (TaskStatus::Open, day(10))
    );

    // One that does not repeat is created as done.
    let s = Surface::new().await;
    let shown = s.creates_later(new("Buy")).await;
    s.saves(&shown, done).await.unwrap();
    s.goes_out().await;
    assert_eq!(s.board.asked(), CREATED);
    assert_eq!(s.board.row("new2").status, TaskStatus::Completed);
}

/// Taken back from the list, it leaves nothing, whatever you saved over it.
#[tokio::test]
async fn a_new_task_can_be_discarded() {
    let s = Surface::new().await;
    let shown = s.loses(new("Buy"), false).await;
    s.saves(&shown, |t| t.title = "Buy milk".into())
        .await
        .unwrap();
    assert_eq!(s.journal().len(), 2);
    s.operations.discard(&s.journal()[0].id).unwrap();
    assert_eq!(s.journal(), []);
    assert_eq!(s.titles(), [""; 0]);
    s.goes_out().await;
    assert_eq!(s.board.asked(), [""; 0]);
}

/// Turned away, it keeps that you checked it off, and so it does where an editor that was
/// still open checks it off then. Tried anew it is created, and then its turn completed.
#[tokio::test]
async fn a_check_off_outlives_a_creation_that_is_turned_away() {
    let (refused, waiting) = (OperationState::Refused, OperationState::Waiting);
    for before in [true, false] {
        let s = Surface::new().await;
        s.board.moves_on.store(true, Ordering::SeqCst);
        let shown = s.creates_later(weekly("Bins")).await;
        if before {
            s.saves(&shown, |t| t.description = Some("two".into()))
                .await
                .unwrap();
            s.saves(&s.titled("Bins"), done).await.unwrap();
        }
        s.board.answers(Answer::Fails(read_only()));
        s.goes_out().await;
        assert_eq!(s.board.asked(), ["read list-1", "create Bins"]);
        assert_eq!(s.titles(), [""; 0]);
        if before {
            assert_eq!(s.states(), [refused, waiting]);
            // Nothing of it goes by itself.
            let left = s.operations.left().unwrap();
            assert_eq!((left.waiting, left.next_in), (vec![], None));
            s.run().await;
            assert_eq!(s.board.asked(), [""; 0]);
            s.operations.retry(&s.id_of("Bins")).await.unwrap();
        } else {
            assert_eq!(s.states(), [refused]);
            let saved = s.saves(&shown, done).await.unwrap();
            assert_eq!(saved.status, TaskStatus::Completed);
        }
        s.run().await;
        assert!(s.states().iter().all(|now| *now == OperationState::Landed));
        let row = s.board.row("new2");
        assert_eq!(
            (row.status, row.scheduled_date),
            (TaskStatus::Open, day(10))
        );
        assert_eq!(row.description.is_some(), before);
    }
}

/// The new parent you gave a task is known to nobody but Aperio: a save that cannot wait
/// goes out without it, and it follows once it stands.
#[tokio::test]
async fn a_save_that_cannot_wait_names_no_parent_to_come() {
    let s = Surface::new().await;
    let before = s.shown("t1");
    let parent = s.creates_later(new("Trip")).await;
    s.saves(&before, |t| t.parent_id = Some(parent.id.clone()))
        .await
        .unwrap();
    let save = TaskSave {
        task: Task {
            title: "Renamed".into(),
            ..before.clone()
        },
        before,
        may_wait: false,
        by: SavedBy::You,
    };
    update_task(&s.host(), save).await.unwrap();
    assert_eq!(s.board.asked(), ["save Renamed"]);
    assert_eq!(s.board.row("t1").parent_id, None);
    s.goes_out().await;
    let row = s.board.row("t1");
    assert_eq!(row.parent_id, Some(s.titled("Trip").id));
    assert_eq!(row.title, "Renamed");
}

/// Without the new parent you gave it a task hangs on the one it had, for all you did to
/// it since as well: deleted after that, nothing asks you about its parent.
#[tokio::test]
async fn a_task_keeps_its_parent_where_the_new_one_does_not_come() {
    let s = Surface::new().await;
    s.repeats("t2").await;
    s.board.elsewhere("t2", |t| t.parent_id = Some("t1".into()));
    s.refresh().await;
    let parent = s.creates_later(new("Trip")).await;
    s.saves(&s.shown("t2"), |t| t.parent_id = Some(parent.id.clone()))
        .await
        .unwrap();
    s.saves(&s.shown("t2"), done).await.unwrap();
    s.deletes(&s.shown("t2")).await.unwrap();
    assert!(s.operations.discard(&s.id_of("Trip")).unwrap());
    s.goes_out().await;
    assert!(s.states().iter().all(|now| *now == OperationState::Landed));
}

/// What else you changed of a task goes out where the new parent you gave it does not
/// come, and so does what you did to it after that.
#[tokio::test]
async fn a_change_outlives_the_parent_it_named() {
    let s = Surface::new().await;
    s.repeats("t2").await;
    s.board.elsewhere("t2", |t| t.scheduled_date = day(3));
    s.refresh().await;
    let parent = s.creates_later(new("Trip")).await;
    s.saves(&s.shown("t1"), |t| {
        t.title = "Renamed".into();
        t.parent_id = Some(parent.id.clone());
    })
    .await
    .unwrap();
    s.saves(&s.shown("t2"), |t| t.parent_id = Some(parent.id.clone()))
        .await
        .unwrap();
    s.saves(&s.shown("t2"), done).await.unwrap();
    assert!(s.operations.discard(&s.id_of("Trip")).unwrap());
    s.goes_out().await;
    assert!(s.states().iter().all(|now| *now == OperationState::Landed));
    let (t1, t2) = (s.board.row("t1"), s.board.row("t2"));
    assert_eq!((t1.title.as_str(), t1.parent_id), ("Renamed", None));
    assert_eq!((t2.status, t2.parent_id), (TaskStatus::Completed, None));
}

/// Made a subtask of a task that waits while its own list is being read, it waits as well:
/// nobody but Aperio knows the name of that parent.
#[tokio::test]
async fn a_parent_given_at_the_last_moment_is_waited_for() {
    let s = Surface::new().await;
    let shown = s.creates_later(new("Pack")).await;
    let parent = s.creates_later(new("Trip")).await;
    let child = Task {
        parent_id: Some(parent.id.clone()),
        ..shown.clone()
    };
    let operations = Arc::clone(&s.operations);
    *s.board.when_read.lock().unwrap() = Some(Box::new(move || {
        let next = Next::Edit(Box::new(child));
        let begun = operations.begin(ACC, LIST, &shown.id, next, Some(&shown), SavedBy::You);
        assert!(matches!(begun, Begun::Waits(_)));
    }));
    s.goes_out().await;
    assert_eq!(s.states()[0], OperationState::Waiting);
    s.run().await;
    assert!(s.states().iter().all(|now| *now == OperationState::Landed));
    assert_eq!(s.titled("Pack").parent_id, Some(s.titled("Trip").id));
}

/// A section its provider did not take is told once the task stands, and a person it
/// turned away does not make it create the task twice.
#[tokio::test]
async fn a_new_task_that_stands_in_part_is_completed() {
    let s = Surface::new().await;
    let filed = NewTask {
        section_id: Some("errands".into()),
        ..new("Buy")
    };
    s.creates_later(filed).await;
    s.board.half.store(true, Ordering::SeqCst);
    s.goes_out().await;
    let asked = ["read list-1", "create Buy", "read list-1", "save Buy"];
    assert_eq!(s.board.asked(), asked);
    let section = s.board.row("new2").section_id;
    assert_eq!(section.as_deref(), Some("errands"));
    assert_eq!(s.states(), [OperationState::Landed]);

    let s = Surface::new().await;
    s.creates_later(new("Buy")).await;
    let partly = Error::server_refused(403, "no").after_landed(ASSIGNEES_STEP);
    s.board.answers(Answer::Lost(partly));
    s.goes_out().await;
    s.later();
    s.run().await;
    let asked = s.board.asked();
    let created = asked.iter().filter(|asked| *asked == "create Buy");
    assert_eq!(created.count(), 1);
    assert_eq!(s.states(), [OperationState::Landed]);
    assert_eq!(s.titles(), ["Buy"]);
}

/// Two of one name and of one content are two: what one became the other one did not. Nor
/// is one that only has the name taken for it.
#[tokio::test]
async fn nobody_elses_task_is_taken_for_a_lost_one() {
    let s = Surface::new().await;
    s.loses(new("Buy"), true).await;
    s.loses(new("Buy"), false).await;
    s.goes_out().await;
    assert_eq!(s.titles(), ["Buy", "Buy"]);
    assert!(s.states().iter().all(|now| *now == OperationState::Landed));

    let s = Surface::new().await;
    let dated = NewTask {
        scheduled_date: day(3),
        ..new("Buy")
    };
    s.loses(dated, false).await;
    let theirs = Task {
        title: "Buy".into(),
        ..task("theirs")
    };
    s.board.rows.lock().unwrap().push(theirs);
    s.goes_out().await;
    assert_eq!(s.board.asked(), ["read list-1"]);
    assert_eq!(s.states(), [OperationState::Question]);
}

/// Its provider finds it by the key it went out with: it is the one, whatever somebody made
/// of it since.
#[tokio::test]
async fn a_lost_task_is_found_by_its_key() {
    for addressed in [false, true] {
        let s = Surface::new().await;
        s.board.keyed.store(true, Ordering::SeqCst);
        s.board.addressed.store(addressed, Ordering::SeqCst);
        s.loses(new("Buy"), true).await;
        s.board.rows.lock().unwrap().last_mut().unwrap().title = "Bought".into();
        s.goes_out().await;
        assert_eq!(s.board.asked(), ["look", "read list-1"]);
        assert_eq!(s.titles(), ["Bought"]);
        assert_eq!(s.states(), [OperationState::Landed]);
    }
}

/// Its provider has none of its key: it goes again under that, whoever else has its name.
/// Each of two is looked for by its own.
#[tokio::test]
async fn a_task_its_provider_does_not_have_goes_again() {
    let s = Surface::new().await;
    s.board.keyed.store(true, Ordering::SeqCst);
    s.loses(new("Buy"), true).await;
    s.loses(new("Buy"), false).await;
    s.goes_out().await;
    let asked = s.board.asked();
    let of = |what: &str| asked.iter().filter(|asked| *asked == what).count();
    assert_eq!((of("look"), of("create Buy")), (2, 1), "{asked:?}");
    assert_eq!(s.titles(), ["Buy", "Buy"]);
    assert!(s.states().iter().all(|now| *now == OperationState::Landed));
    let keys = s.board.keys.lock().unwrap();
    let keys: Vec<_> = keys.iter().map(|(key, _)| key.clone().unwrap()).collect();
    assert_ne!(keys[0], keys[1]);
    assert_eq!(keys[1], keys[2]);
}

/// Its provider cannot be asked for a key: the list is read once for all that got lost.
#[tokio::test]
async fn lost_tasks_without_a_key_are_looked_for_together() {
    let s = Surface::new().await;
    s.loses(new("Buy"), true).await;
    s.loses(new("Sell"), true).await;
    s.goes_out().await;
    let asked = s.board.asked();
    let read = asked.iter().filter(|asked| *asked == "read list-1");
    assert_eq!(read.count(), 1, "{asked:?}");
    assert!(s.states().iter().all(|now| *now == OperationState::Landed));
}

/// Both answers got lost, and one of the two arrived: what you change of the row that
/// stands there says so of that one alone.
#[tokio::test]
async fn one_row_is_not_two_new_tasks() {
    let s = Surface::new().await;
    s.loses(new("Buy"), true).await;
    s.loses(new("Buy"), false).await;
    s.refresh().await;
    let row = s.board.row("new2");
    s.let_go();
    s.saves(&row, |t| t.description = Some("two".into()))
        .await
        .unwrap();
    s.goes_out().await;
    assert_eq!(s.titles(), ["Buy", "Buy"]);
    assert!(s.states().iter().all(|now| *now == OperationState::Landed));
}

/// Somebody else's task that says less than the new one is not taken for it, though you
/// change that one just now: what says all of it stands beside it.
#[tokio::test]
async fn the_nearest_of_two_is_the_new_one() {
    let s = Surface::new().await;
    let whole = NewTask {
        scheduled_date: day(3),
        description: Some("mine".into()),
        ..new("Buy")
    };
    s.loses(whole, true).await;
    let theirs = Task {
        title: "Buy".into(),
        scheduled_date: day(3),
        etag: Some("1".into()),
        ..task("theirs")
    };
    s.board.rows.lock().unwrap().push(theirs.clone());
    s.refresh().await;
    s.let_go();
    s.saves(&theirs, |t| t.priority = cal_core::TaskPriority::High)
        .await
        .unwrap();
    s.goes_out().await;
    assert_eq!(s.states(), [OperationState::Landed]);
    assert_eq!(s.board.row("theirs").description, None);
}

/// You delete the row a new task became, though its answer got lost: nothing is left to
/// tell of it, and nothing reads as not saved.
#[tokio::test]
async fn a_new_task_you_delete_where_it_stands_is_over() {
    let s = Surface::new().await;
    s.board.half.store(true, Ordering::SeqCst);
    let filed = NewTask {
        section_id: Some("errands".into()),
        ..new("Buy")
    };
    s.loses(filed, true).await;
    s.refresh().await;
    s.let_go();
    let row = s.board.row("new2");
    assert_eq!(row.section_id.as_deref(), Some("inbox"));
    s.deletes(&row).await.unwrap();
    s.goes_out().await;
    assert_eq!(s.states(), [OperationState::Landed]);
    assert_eq!(s.titles(), [""; 0]);
}

/// So it is once it was turned away, and what hangs on it goes out without it.
#[tokio::test]
async fn a_new_task_you_delete_where_it_stands_is_not_created_later() {
    let s = Surface::new().await;
    let shown = s.loses(new("Trip"), true).await;
    s.creates_later(under("Pack", &shown)).await;
    let gone = Error::NotFound("list-1".into());
    s.board.reads.lock().unwrap().push_back(gone);
    s.goes_out().await;
    assert_eq!(s.states(), [OperationState::Refused; 2]);
    s.refresh().await;
    s.deletes(&s.board.row("new2")).await.unwrap();
    s.board.asked();
    // It goes out at once.
    s.operations.retry(&s.id_of("Pack")).await.unwrap();
    assert_eq!(s.states(), [OperationState::Landed; 2]);
    assert_eq!(s.titles(), ["Pack"]);
    assert_eq!(s.titled("Pack").parent_id, None);
    let created = ["read list-1", "create Pack", "read list-1"];
    assert_eq!(s.board.asked(), created);
}

/// Its answer got lost, but the list was read since: what you change of the row that
/// stands there says that it is it.
#[tokio::test]
async fn a_change_of_what_stands_tells_that_it_arrived() {
    let s = Surface::new().await;
    s.loses(new("Buy"), true).await;
    s.refresh().await;
    let row = s.cache.shown_tasks(ACC, LIST).unwrap();
    let row = row.into_iter().find(|row| row.id == "new2").unwrap();
    s.let_go();
    s.saves(&row, |t| t.description = Some("two".into()))
        .await
        .unwrap();
    s.goes_out().await;
    assert_eq!(s.titles(), ["Buy"]);
    assert!(s.states().iter().all(|now| *now == OperationState::Landed));
    assert_eq!(s.board.row("new2").description.as_deref(), Some("two"));
}

/// Read again before it is over, its list shows it once.
#[tokio::test]
async fn a_new_task_never_stands_beside_itself() {
    let s = Surface::new().await;
    s.creates_later(new("Buy")).await;
    s.board.create_task(LIST, new("Buy")).await.unwrap();
    assert_eq!(s.titles(), ["Buy"]);
    s.sql("UPDATE write_operations SET stands_as = 'new2', unsure = 1");
    s.refresh().await;
    assert_eq!(s.titles(), ["Buy"]);
}

/// Its list cannot be read any more once it was created. It can be dropped from what
/// waits, and tried anew it is found, not created twice.
#[tokio::test]
async fn a_new_task_whose_list_went_is_not_created_twice() {
    for drops in [true, false] {
        let s = Surface::new().await;
        s.creates_later(new("Buy")).await;
        s.board.answers(Answer::Meanwhile(Box::new(|board| {
            let gone = Error::NotFound("list-1".into());
            board.reads.lock().unwrap().push_back(gone);
        })));
        s.goes_out().await;
        assert_eq!(s.board.asked(), CREATED);
        assert_eq!(s.states(), [OperationState::Refused]);
        let id = s.id_of("Buy");
        if drops {
            assert!(s.operations.discard(&id).unwrap());
            assert_eq!(s.journal(), []);
            continue;
        }
        s.operations.retry(&id).await.unwrap();
        assert_eq!(s.board.asked(), ["read list-1"]);
        assert_eq!(s.states(), [OperationState::Landed]);
        assert_eq!(s.titles(), ["Buy"]);
    }
}

/// Its answer got lost, and then its list cannot be read. Tried anew it is looked for as it
/// was sent, whatever you saved over it since; an editor still open on it neither creates
/// it in another list nor takes it for one nobody has.
#[tokio::test]
async fn a_lost_task_is_still_looked_for_once_it_was_turned_away() {
    let (refused, waiting) = (OperationState::Refused, OperationState::Waiting);
    for edits in [false, true] {
        let s = Surface::new().await;
        let shown = s.loses(new("Buy"), true).await;
        if edits {
            s.saves(&shown, |t| t.title = "Buy milk".into())
                .await
                .unwrap();
        }
        let gone = Error::NotFound("list-1".into());
        s.board.reads.lock().unwrap().push_back(gone);
        s.goes_out().await;
        let states = [refused, waiting];
        assert_eq!(s.states(), states[..1 + usize::from(edits)]);
        assert_eq!(s.board.asked(), ["read list-1"]);
        let moved = s.saves(&shown, |t| t.list_id = OTHER.into()).await;
        let refusal = moved.unwrap_err().refusal();
        assert_eq!(refusal, Some(cal_core::WriteRefusal::EarlierChangeWaits));

        s.operations.retry(&s.journal()[0].id).await.unwrap();
        s.run().await;
        assert!(s.states().iter().all(|now| *now == OperationState::Landed));
        let asked: &[&str] = match edits {
            true => &["read list-1", "read list-1", "save Buy milk"],
            false => &["read list-1"],
        };
        assert_eq!(s.board.asked(), asked);
        assert_eq!(s.board.rows.lock().unwrap().len(), 3);
    }

    // Deleted there, it is deleted where it stands.
    let s = Surface::new().await;
    let shown = s.loses(new("Buy"), true).await;
    let gone = Error::NotFound("list-1".into());
    s.board.reads.lock().unwrap().push_back(gone);
    s.goes_out().await;
    assert_eq!(s.states(), [refused]);
    s.deletes(&shown).await.unwrap();
    s.board.asked();
    s.run().await;
    assert_eq!(s.board.asked(), ["read list-1", "delete new2"]);
    assert_eq!(s.titles(), [""; 0]);
}

/// Its account has other settings since its answer got lost: you are asked whether it is
/// still meant for that, and it is looked for before it is created again.
#[tokio::test]
async fn a_lost_task_is_looked_for_where_the_account_changed() {
    let s = Surface::new().await;
    s.loses(new("Buy"), true).await;
    s.is_set_to(TWO);
    s.goes_out().await;
    assert_eq!(s.states(), [OperationState::Question]);
    let listed = s.operations.list().unwrap().changes.remove(0);
    assert!(listed.account_changed && listed.unsure);
    assert!(s.operations.decide(&listed.id, true).unwrap());
    s.board.asked();
    s.run().await;
    assert_eq!(s.board.asked(), ["read list-1"]);
    assert_eq!(s.states(), [OperationState::Landed]);
    assert_eq!(s.board.rows.lock().unwrap().len(), 3);
}

/// Asked about its account, nobody looked for it yet: it may stand, so it is neither moved
/// nor deleted as one that never went out. Set back to what it was, the account is asked
/// for it all the same.
#[tokio::test]
async fn a_lost_task_may_stand_while_you_are_asked_about_its_account() {
    let s = Surface::new().await;
    s.is_set_to("{}");
    let shown = s.loses(new("Buy"), true).await;
    s.is_set_to(TWO);
    s.goes_out().await;
    assert_eq!(s.states(), [OperationState::Question]);
    s.board.asked();
    let waits = Some(cal_core::WriteRefusal::EarlierChangeWaits);
    let moved = s.saves(&shown, |t| t.list_id = OTHER.into()).await;
    assert_eq!(moved.unwrap_err().refusal(), waits);
    let deleted = s.deletes(&shown).await;
    assert_eq!(deleted.unwrap_err().refusal(), waits);
    assert_eq!(s.states(), [OperationState::Question]);

    s.is_set_to("{}");
    assert!(s.operations.decide(&s.journal()[0].id, true).unwrap());
    s.run().await;
    assert_eq!(s.board.asked(), ["read list-1"]);
    assert_eq!(s.states(), [OperationState::Landed]);
    assert_eq!(s.board.rows.lock().unwrap().len(), 3);
}

/// Deleted while its answer was missing, it is still to be deleted where it stands, though
/// the account got other settings or its list could not be read.
#[tokio::test]
async fn a_lost_task_you_deleted_is_looked_for_all_the_same() {
    for asks in [true, false] {
        let s = Surface::new().await;
        let shown = s.loses(new("Buy"), true).await;
        s.deletes(&shown).await.unwrap();
        if asks {
            s.is_set_to(TWO);
        } else {
            let gone = Error::NotFound("list-1".into());
            s.board.reads.lock().unwrap().push_back(gone);
        }
        s.goes_out().await;
        let first = match asks {
            true => OperationState::Question,
            false => OperationState::Refused,
        };
        assert_eq!(s.states(), [first, OperationState::Waiting]);
        let id = s.journal()[0].id.clone();
        if asks {
            // Each of the two asks for itself.
            assert!(s.operations.decide(&id, true).unwrap());
            s.run().await;
            let deletion = s.journal()[1].id.clone();
            assert!(s.operations.decide(&deletion, true).unwrap());
        } else {
            s.operations.retry(&id).await.unwrap();
        }
        s.later();
        s.run().await;
        assert_eq!(s.states(), [OperationState::Landed; 2]);
        assert_eq!(s.board.rows.lock().unwrap().len(), 2);
    }
}

/// Moved while its list is being read, it is not sent for that one any more: with another
/// account it would go to the wrong provider.
#[tokio::test]
async fn a_task_moved_at_the_last_moment_is_not_sent_from_here() {
    let s = Surface::new().await;
    let shown = s.creates_later(new("Buy")).await;
    let there = Task {
        list_id: OTHER.into(),
        ..shown.clone()
    };
    let operations = Arc::clone(&s.operations);
    *s.board.when_read.lock().unwrap() = Some(Box::new(move || {
        let moved = operations.moved_here((ACC, LIST), ACC, (&there, &shown), SavedBy::You);
        assert!(moved.unwrap().is_some());
    }));
    s.goes_out().await;
    assert_eq!(s.board.asked(), ["read list-1"]);
    assert_eq!(s.states(), [OperationState::Waiting]);
    s.run().await;
    assert_eq!(
        s.board.asked(),
        ["read list-2", "create Buy", "read list-2"]
    );
    assert_eq!(s.board.row("new2").list_id, OTHER);
}

/// Its provider said that it stands, without one of its parts, and has it no more where it
/// was created. It is not created twice, and what you saved over it says that it is gone.
#[tokio::test]
async fn a_task_that_stood_in_part_is_not_created_again() {
    let s = Surface::new().await;
    let partly = lost().after_landed(ASSIGNEES_STEP);
    s.board.answers(Answer::Lost(partly));
    let shown = s.creates(new("Buy")).await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
    s.saves(&shown, |t| t.title = "Buy milk".into())
        .await
        .unwrap();
    s.board.rows.lock().unwrap().retain(|row| row.id != "new2");
    s.board.asked();
    // That its list cannot be read at first changes nothing.
    let unread = Error::Protocol("cut off".into());
    s.board.reads.lock().unwrap().push_back(unread);
    s.goes_out().await;
    assert_eq!(s.states(), [OperationState::Waiting; 2]);
    s.goes_out().await;
    assert_eq!(s.board.asked(), ["read list-1", "read list-1"]);
    let (landed, refused) = (OperationState::Landed, OperationState::Refused);
    assert_eq!(s.states(), [landed, refused]);
    assert_eq!(s.titles(), [""; 0]);
}

/// What became of a name Aperio gave is known for a month.
#[tokio::test]
async fn an_old_name_is_forgotten() {
    let s = Surface::new().await;
    let shown = s.creates_later(new("Buy")).await;
    s.goes_out().await;
    s.saves(&shown, |t| t.title = "Buy milk".into())
        .await
        .unwrap();
    s.board.asked();
    s.sql("UPDATE own_names SET named_at_ms = named_at_ms - 2700000000");
    s.creates_later(new("Two")).await;
    s.goes_out().await;
    let late = s.saves(&shown, |t| t.title = "Late".into()).await;
    assert!(matches!(late, Err(Error::NotFound(_))), "{late:?}");
}

/// Where the journal cannot be written, a subtask of a new task cannot go out either.
#[tokio::test]
async fn a_subtask_never_names_a_parent_nobody_knows() {
    let s = Surface::new().await;
    let parent = s.creates_later(new("Trip")).await;
    s.let_go();
    s.sql("ALTER TABLE write_operations RENAME TO gone");
    let refusal = s.creates(under("Pack", &parent)).await.unwrap_err();
    let waits = Some(cal_core::WriteRefusal::EarlierChangeWaits);
    assert_eq!(refusal.refusal(), waits);
    assert_eq!(s.board.asked(), [""; 0]);
}

/// Moved with a turn you completed, it is created in the other list and completed there,
/// at a provider as in the list of this device.
#[tokio::test]
async fn a_check_off_moves_along() {
    let s = Surface::new().await;
    s.board.moves_on.store(true, Ordering::SeqCst);
    let shown = s.creates_later(weekly("Bins")).await;
    let shown = s.saves(&shown, done).await.unwrap();
    s.let_go();
    let moved = s.saves(&shown, |t| t.list_id = OTHER.into()).await.unwrap();
    assert_eq!(
        (&moved.id, moved.status),
        (&shown.id, TaskStatus::Completed)
    );
    assert_eq!(
        s.board.asked(),
        [""; 0],
        "it is one step, and nothing went out yet"
    );
    assert_eq!(s.titles(), [""; 0]);
    s.goes_out().await;
    let row = s.board.row("new2");
    assert_eq!(
        (row.list_id.as_str(), row.status),
        (OTHER, TaskStatus::Open)
    );
    assert_eq!(row.scheduled_date, day(10));

    let s = Surface::new().await;
    let home = s.local.create_task_list("Home", None, None, None, None);
    let home = home.unwrap().id;
    let shown = s.creates_later(weekly("Bins")).await;
    let shown = s.saves(&shown, done).await.unwrap();
    let moved = s.saves(&shown, |t| t.list_id = home.clone()).await.unwrap();
    assert_eq!(moved.status, TaskStatus::Completed);
    assert_eq!(s.journal(), []);
    let rows = s.local.get_tasks(&home).await.unwrap();
    let mut turns: Vec<_> = rows.iter().map(|t| (t.scheduled_date, t.status)).collect();
    turns.sort_by_key(|(day, _)| *day);
    // This device counts on from today.
    assert_eq!(turns[0], (day(3), TaskStatus::Completed));
    assert_eq!(turns[1].1, TaskStatus::Open);
    assert_eq!(turns.len(), 2);
}

#[path = "kept_reminders_tests.rs"]
mod kept_reminders;
