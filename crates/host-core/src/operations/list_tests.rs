//! The list of the pending changes, and what you can do with it.

use cal_core::operation::{kept_error, Hold, OperationKind};
use cal_core::task_diff::TaskField;
use cal_core::ErrorClass;

use super::*;
use crate::account_gate::AccountGates;
use crate::cache::{CacheRefresher, Forcing, RefreshCoordinator};
use crate::gate_observer::ObservedTasks;
use crate::operations::runner::Looked;

impl Fixture {
    /// The one change in the list.
    fn listed(&self) -> PendingChange {
        let mut changes = self.operations.list().unwrap().changes;
        assert_eq!(changes.len(), 1);
        changes.remove(0)
    }

    /// The one account in the list.
    fn account(&self) -> PendingAccount {
        let mut accounts = self.operations.list().unwrap().accounts;
        assert_eq!(accounts.len(), 1);
        accounts.remove(0)
    }

    /// Where the changes of the journal stand that you are told of now.
    pub(super) fn news(&self) -> Vec<OperationState> {
        let news = self.operations.news().unwrap();
        news.into_iter().map(|news| news.state).collect()
    }

    /// What reads the account as the apps do.
    fn refresher(&self) -> Arc<CacheRefresher> {
        let refresher = CacheRefresher::new(
            Arc::clone(&self.operations.registry),
            Arc::clone(&self.cache),
            Arc::new(RefreshCoordinator::new()),
            self.db.shared(),
            Arc::clone(&self.told) as Arc<dyn CacheObserver>,
        );
        refresher.set_operations(Arc::clone(&self.operations));
        refresher
    }

    /// A title that waits, by the title.
    pub(super) fn id_of(&self, title: &str) -> String {
        let ops = self.journal();
        let op = ops.iter().find(|op| op.title == title);
        op.unwrap().id.clone()
    }

    /// Both sides give the task another title, and you are asked.
    pub(super) async fn clash(&self) -> String {
        self.hold();
        self.save("t1", "Mine").await.unwrap();
        self.board.elsewhere("t1", |t| t.title = "Theirs".into());
        self.let_go();
        self.run().await;
        assert_eq!(self.states(), [OperationState::Question]);
        self.board.asked();
        self.id_of("Mine")
    }

    /// The provider turns the title of a task away.
    pub(super) async fn refused(&self, id: &str, title: &str) -> String {
        self.refused_edit(&self.edited(id, |t| t.title = title.into()))
            .await
    }

    /// The provider turns `task` away.
    async fn refused_edit(&self, task: &Task) -> String {
        self.hold();
        assert!(self.begin(task).waits().is_some());
        self.let_go();
        self.board.answers(Answer::Fails(read_only()));
        self.run().await;
        self.board.asked();
        let id = self.id_of(&task.title);
        assert_eq!(self.state(&id), OperationState::Refused);
        id
    }

    fn state(&self, id: &str) -> OperationState {
        let ops = self.journal();
        ops.iter().find(|op| op.id == id).unwrap().state
    }

    /// Have the calls of the account watched, as those of every account are.
    fn watched(&self) {
        let board = Arc::clone(&self.board) as Arc<dyn TasksFeature>;
        let watched = ObservedTasks::new(ACC, AccountGates::new(self.db.clone()), board);
        let registry = &self.operations.registry;
        registry.register_host_adapter(ACC, None, Some(Arc::new(watched)));
    }
}

/// What waits says what it changes and when it goes; the account says why it
/// does not go now.
#[tokio::test]
async fn the_list_shows_what_waits() {
    let f = Fixture::new().await;
    let empty = f.operations.list().unwrap();
    assert_eq!((empty.accounts, empty.changes), (vec![], vec![]));
    f.hold();
    f.told.list_changed();
    f.save("t1", "Mine").await.unwrap();
    assert!(f.told.list_changed());

    let before = now_ms();
    let account = f.account();
    assert_eq!(account.account_id, ACC);
    assert_eq!((account.paused, account.hold), (false, Some(Hold::Busy)));
    let ends = account.next_at_ms.unwrap();
    assert!((before + 590_000..=before + 600_000).contains(&ends));
    let change = f.listed();
    assert_eq!(change.account_id, ACC);
    assert_eq!(change.account_name, None);
    assert_eq!(change.list_id, LIST);
    assert_eq!(change.item_id.as_deref(), Some("t1"));
    assert_eq!(change.kind, OperationKind::EditTask);
    assert_eq!(change.state, OperationState::Waiting);
    assert_eq!(change.title, "Mine");
    assert_eq!(change.reason, None);
    assert!(!change.unsure && !change.account_changed && !change.behind_another);
    let late = change.next_at_ms.unwrap() - ends;
    assert!(late.abs() < 5_000, "it goes with its account");
    let what = change.what.unwrap().task();
    assert_eq!(what.before.title, "Task t1");
    assert_eq!(what.after.unwrap().title, "Mine");
    assert_eq!(what.fields, [TaskField::Title]);
    assert_eq!((what.theirs, what.their_fields), (None, vec![]));

    f.let_go();
    let account = f.account();
    assert_eq!((account.hold, account.next_at_ms), (None, None));
    assert_eq!(f.listed().next_at_ms, None, "it goes now");

    f.operations
        .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You)
        .waits()
        .unwrap();
    let change = f.listed();
    assert_eq!(change.kind, OperationKind::DeleteTask);
    assert_eq!(change.title, "Task t1");
    assert_eq!(change.what.unwrap().task().after, None);
}

/// Aperio's own pauses count as the provider's do: the account's, and that of a
/// change that failed by itself.
#[tokio::test]
async fn the_list_shows_aperios_own_pauses() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(Error::unreached("no route")));
    f.save("t1", "Mine").await.unwrap();
    let account = f.account();
    assert_eq!(account.hold, Some(Hold::Offline));
    let pause = f.lane().pause.unwrap();
    let late = account.next_at_ms.unwrap() - pause.not_before_ms;
    assert!(late.abs() < 5_000);
    let change = f.listed();
    assert_eq!(change.reason.unwrap().class, ErrorClass::Unreached);
    assert!(change.next_at_ms.is_some());
    f.later();
    let account = f.account();
    assert_eq!((account.hold, account.next_at_ms), (None, None));

    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(lost()));
    f.save("t1", "Mine").await.unwrap();
    let account = f.account();
    assert_eq!((account.hold, account.next_at_ms), (None, None));
    let change = f.listed();
    assert!(change.unsure && change.next_at_ms.is_some());
    assert_eq!(change.hold, None, "it may have arrived");
    let gates = AccountGates::new(f.db.clone());
    gates.list_was_read::<Task>(ACC, LIST, now_ms()).unwrap();
    assert_eq!(
        f.listed().next_at_ms,
        change.next_at_ms,
        "no sign-in ends it"
    );
}

/// What a change says holds it is what holds its account, or what its list met: a
/// list may want a sign-in while the others go on.
#[tokio::test]
async fn a_change_says_what_holds_it() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    assert_eq!(f.listed().hold, Some(Hold::Busy));
    f.let_go();
    assert_eq!(f.listed().hold, None);
    let signed_out = Error::Authentication("token".into());
    f.board.reads.lock().unwrap().push_back(signed_out);
    f.run().await;
    assert_eq!(f.account().hold, None);
    assert_eq!(f.listed().hold, Some(Hold::SignIn));
    f.hold();
    assert_eq!(f.listed().hold, Some(Hold::Busy), "the account comes first");
    f.let_go();

    // Another list says nothing about this one, nor does a read from before.
    let began = f.journal()[0].pause.unwrap().anchored_at_ms;
    let gates = AccountGates::new(f.db.clone());
    gates.list_was_read::<Task>(ACC, "other", began).unwrap();
    gates.list_was_read::<Task>(ACC, LIST, began - 1).unwrap();
    assert_eq!(f.listed().hold, Some(Hold::SignIn));
    f.watched();
    let ext = f.operations.registry.task_adapter(ACC).unwrap();
    ext.get_tasks(LIST).await.unwrap();
    assert_eq!(f.listed().hold, None);
    f.run().await;
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// A provider that is busy is reached again: how long Aperio would have waited for
/// a connection does not count any more.
#[tokio::test]
async fn another_reason_ends_the_pause_of_the_last_one() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(Error::unreached("no route")));
    f.save("t1", "Mine").await.unwrap();
    for _ in 0..3 {
        f.later();
        let unread = Error::unreached("no route");
        f.board.reads.lock().unwrap().push_back(unread);
        f.run().await;
    }
    assert_eq!(f.lane().failures, 4);
    let wait = Some(std::time::Duration::from_secs(60));
    let named = Error::provider_busy_waiting(BusyDetail::TooManyRequests, BusyReach::Account, wait);
    for (err, pauses) in [
        (named, false),
        (Error::unreached("no route"), true),
        (busy(), true),
    ] {
        let hold = cal_core::operation::hold(&err);
        f.board.reads.lock().unwrap().push_back(err);
        f.operations.run(Run::Everything).await;
        let lane = f.lane();
        assert_eq!(lane.hold(), hold);
        assert_eq!(lane.pause.is_some(), pauses, "{hold:?}");
        let first = hold == Some(Hold::Busy);
        assert_eq!(lane.failures, if first { 1 } else { 2 });
    }
}

/// While a change is on its way the list says so.
#[tokio::test]
async fn the_list_says_what_is_being_sent() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    f.told.list_changed();
    let (told, operations) = (Arc::clone(&f.told), Arc::clone(&f.operations));
    let seen = Arc::new(Mutex::new(None));
    let sees = Arc::clone(&seen);
    f.board.answers(Answer::Meanwhile(Box::new(move |_| {
        let state = operations.list().unwrap().changes[0].state;
        *sees.lock().unwrap() = Some((told.list_changed(), state));
    })));
    f.run().await;
    let seen = seen.lock().unwrap().take();
    assert_eq!(seen, Some((true, OperationState::Sending)));
}

/// What holds an account may change without any change having moved. The list is
/// told of that too, once.
#[tokio::test]
async fn the_list_is_told_of_another_hold() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(Error::unreached("no route")));
    f.save("t1", "Mine").await.unwrap();
    let runner = tokio::spawn(Arc::clone(&f.operations).keep_running());
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    f.told.list_changed();
    f.operations.look_again();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(!f.told.list_changed(), "it is held as before");
    // Another call of the account met the busy provider.
    f.hold();
    f.operations.look_again();
    f.until(|f| f.told.list_changed()).await;
    f.operations.look_again();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(!f.told.list_changed());
    // One the list showed between two looks is over: neither look saw it.
    f.let_go();
    f.operations.look_again();
    f.until(|f| f.told.list_changed()).await;
    f.operations.list().unwrap();
    f.operations.look_again();
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(!f.told.list_changed(), "it showed what it was told");
    f.hold();
    f.operations.list().unwrap();
    f.let_go();
    f.operations.look_again();
    f.until(|f| f.told.list_changed()).await;
    runner.abort();
}

/// A save on its way is none that waits. The one behind it is, and says so: its
/// time is that of the one before it.
#[tokio::test]
async fn a_change_behind_another_says_so() {
    let f = Fixture::new().await;
    let task = f.edited("t1", |t| t.title = "First".into());
    let _sent = f.kept(&task);
    assert_eq!(f.operations.list().unwrap().changes, []);
    f.save("t1", "Second").await.unwrap();
    f.hold();
    let change = f.listed();
    assert_eq!(change.title, "Second");
    assert!(change.behind_another);
    assert_eq!(change.next_at_ms, None);
}

/// Stopped, an account sends nothing by itself, however you ask for it. The one
/// change you ask for goes.
#[tokio::test]
async fn an_account_you_stop_sends_nothing() {
    let f = Fixture::new().await;
    f.told.list_changed();
    f.operations.pause(ACC, true).unwrap();
    assert!(f.told.list_changed());
    assert!(f.account().paused, "without a change, too");
    f.save("t1", "Mine").await.unwrap();
    f.save("t2", "Two").await.unwrap();
    f.hold();
    let account = f.account();
    assert_eq!((account.paused, account.next_at_ms), (true, None));
    let changes = f.operations.list().unwrap().changes;
    assert!(changes.iter().all(|change| change.next_at_ms.is_none()));
    for run in [Run::Due, Run::Everything, Run::Account(ACC.into())] {
        f.operations.run(run).await;
    }
    assert_eq!(f.board.asked(), [""; 0]);
    let sent = f.operations.retry(&f.id_of("Mine")).await.unwrap();
    assert_eq!(sent.unwrap().state, OperationState::Landed);
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);

    f.let_go();
    f.operations.pause(ACC, false).unwrap();
    assert!(!f.account().paused);
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Two"]);
    assert_eq!(f.operations.list().unwrap().accounts, []);
}

/// What was turned away goes again when you ask. The answer is told there, not
/// once more as news.
#[tokio::test]
async fn a_change_that_was_turned_away_is_tried_anew() {
    let f = Fixture::new().await;
    let id = f.refused("t1", "Mine").await;
    let change = f.listed();
    assert_eq!(change.reason.unwrap().class, ErrorClass::Forbidden);
    assert_eq!(f.operations.list().unwrap().accounts, [], "nothing waits");
    assert_eq!(f.news(), [OperationState::Refused]);

    f.board.answers(Answer::Fails(read_only()));
    let again = f.operations.retry(&id).await.unwrap().unwrap();
    assert_eq!(again.state, OperationState::Refused);
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
    assert_eq!(f.news(), []);

    f.told.list_changed();
    let again = f.operations.retry(&id).await.unwrap().unwrap();
    assert_eq!(again.state, OperationState::Landed);
    assert_eq!(again.reason, None);
    assert!(f.told.list_changed());
    assert_eq!(f.board.row("t1").title, "Mine");
    assert_eq!(f.news(), []);

    let landed = f.operations.retry(&id).await.unwrap().unwrap();
    assert_eq!(landed.state, OperationState::Landed);
    assert_eq!(f.operations.retry("gone").await.unwrap(), None);
    f.board.asked();
}

/// Tried anew, a change takes its place among those of its task: after the one
/// made before it, before the one made after.
#[tokio::test]
async fn a_change_tried_anew_keeps_its_place() {
    let f = Fixture::new().await;
    let first = f.refused("t1", "First").await;
    let second = f.refused("t1", "Second").await;
    f.hold();
    f.save("t1", "Third").await.unwrap();
    f.board.answers(Answer::Fails(Error::unreached("no route")));
    f.operations.retry(&first).await.unwrap();
    assert_eq!(f.board.asked(), ["read list-1", "save First"]);
    let after = |title: &str| {
        let ops = f.journal();
        ops.into_iter().find(|op| op.title == title).unwrap().after
    };
    assert_eq!(after("First"), None);
    assert_eq!(after("Second"), None, "it is not sent");
    assert_eq!(after("Third"), Some(first.clone()));

    let sent = f.operations.retry(&second).await.unwrap().unwrap();
    assert_eq!(sent.state, OperationState::Landed);
    let both = ["read list-1", "save First", "save Second"];
    assert_eq!(f.board.asked(), both);
    assert_eq!(after("Third"), None);
    f.let_go();
    f.run().await;
    assert_eq!(f.board.row("t1").title, "Third");
}

/// A change that is over holds no other: one tried anew while a later one was on
/// its way waits for that, and may be over with it.
#[tokio::test]
async fn a_change_tried_anew_waits_for_the_one_on_its_way() {
    for covers in [true, false] {
        let f = Fixture::new().await;
        let first = f.refused("t1", "First").await;
        f.hold();
        let second = f.edited("t1", |t| {
            t.title = if covers { "Second" } else { "Task t1" }.into();
            t.priority = cal_core::TaskPriority::High;
        });
        assert!(f.begin(&second).waits().is_some());
        f.let_go();
        let again = Arc::new(Mutex::new(None));
        let (tried, operations, id) =
            (Arc::clone(&again), Arc::clone(&f.operations), first.clone());
        f.board.answers(Answer::Meanwhile(Box::new(move |_| {
            let retry = async move { operations.retry(&id).await.unwrap() };
            *tried.lock().unwrap() = Some(tokio::spawn(retry));
        })));
        f.run().await;
        let again = again.lock().unwrap().take().unwrap();
        let again = again.await.unwrap();
        assert_eq!(again.map(|change| change.state), {
            let arrives = OperationState::Landed;
            (!covers).then_some(arrives)
        });
        assert!(f.journal().iter().all(|op| op.after.is_none()));
        let row = f.board.row("t1");
        assert_eq!(row.title, if covers { "Second" } else { "First" });
        assert_eq!(row.priority, cal_core::TaskPriority::High);
    }
}

/// A save by hand is on its way before its turn has come. A change tried anew that
/// had the turn first lets it go before, and is over with it.
#[tokio::test]
async fn a_change_tried_anew_lets_a_save_by_hand_go_first() {
    let f = Fixture::new().await;
    let first = f.refused("t1", "First").await;
    let turn = f.operations.turn(ACC, "t1").await;
    let queued = || tokio::time::sleep(std::time::Duration::from_millis(20));
    let operations = Arc::clone(&f.operations);
    let again = tokio::spawn(async move { operations.retry(&first).await.unwrap() });
    queued().await;
    let task = f.edited("t1", |t| t.title = "Second".into());
    let sent = f.kept(&task);
    let operations = Arc::clone(&f.operations);
    let next = tokio::spawn(async move { operations.turn(ACC, "t1").await });
    queued().await;
    drop(turn);
    let turn = next.await.unwrap();
    f.arrives(task, sent).await;
    drop(turn);
    assert_eq!(again.await.unwrap(), None);
    assert_eq!(f.board.row("t1").title, "Second");
    assert_eq!(f.journal(), []);
}

/// Discarded from between two others, a change leaves the later one behind the
/// earlier one, whose value it is made from then.
#[tokio::test]
async fn the_one_after_a_discarded_change_waits_for_the_one_before() {
    let f = Fixture::new().await;
    let first = f.refused("t1", "First").await;
    let second = f.refused("t1", "Second").await;
    f.hold();
    f.save("t1", "Third").await.unwrap();
    for id in [&first, &second] {
        let unread = Error::unreached("no route");
        f.board.reads.lock().unwrap().push_back(unread);
        f.operations.retry(id).await.unwrap();
    }
    assert!(f.operations.discard(&second).unwrap());
    let last = f.journal().pop().unwrap();
    assert_eq!((last.title.as_str(), last.after), ("Third", Some(first)));
    f.let_go();
    f.later();
    f.run().await;
    let landed = [OperationState::Landed; 2];
    assert_eq!(f.states(), landed, "nobody is asked");
    assert_eq!(f.board.row("t1").title, "Third");
}

/// A save that cannot wait takes along what waits for its task. While that is on
/// its way it cannot be discarded: the provider has it by then.
#[tokio::test]
async fn what_a_save_takes_along_cannot_be_discarded() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let id = f.id_of("Mine");
    let turn = f.outside(&f.edited("t1", done));
    assert!(!f.operations.discard(&id).unwrap());
    assert_eq!(f.operations.failed(turn, &read_only()), None);
    assert!(f.operations.discard(&id).unwrap());
}

/// Discarded, a change leaves its task as the provider has it, and the one after
/// it goes on. One on its way, or that arrived, cannot be.
#[tokio::test]
async fn a_change_can_be_discarded() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.told.list_changed();
    f.told.0.lock().unwrap().clear();
    assert!(f.operations.discard(&f.id_of("Mine")).unwrap());
    assert!(f.told.list_changed());
    assert_eq!(*f.told.0.lock().unwrap(), [LIST]);
    assert_eq!(f.shown("t1").title, "Task t1");
    assert_eq!(f.shown("t1").pending, None);
    assert_eq!(f.journal(), []);
    assert!(!f.operations.discard("gone").unwrap());
    let read_at = || {
        let state = f.cache.get_sync_state(ACC, SyncScope::Tasks, LIST);
        state.unwrap().unwrap().last_refreshed_at
    };
    assert!(read_at().is_some(), "it never went out");

    f.let_go();
    f.board.answers(Answer::Fails(lost()));
    f.save("t1", "First").await.unwrap();
    f.save("t1", "Second").await.unwrap();
    assert!(f.operations.discard(&f.id_of("First")).unwrap());
    assert_eq!(read_at(), None, "it may have arrived");
    f.run().await;
    assert_eq!(f.board.row("t1").title, "Second");
    let landed = f.id_of("Second");
    assert_eq!(f.state(&landed), OperationState::Landed);
    assert!(!f.operations.discard(&landed).unwrap());
    let task = f.edited("t2", |t| t.title = "Two".into());
    let _sent = f.kept(&task);
    assert!(!f.operations.discard(&f.id_of("Two")).unwrap());
    assert_eq!(f.journal().len(), 2);
}

/// What a later change said about the same is over in one that was turned away:
/// tried anew, it brings only the rest. One made after it is not touched.
#[tokio::test]
async fn a_change_that_was_turned_away_keeps_what_no_later_one_said() {
    for outside in [false, true] {
        let f = Fixture::new().await;
        let both = f.edited("t1", |t| {
            t.title = "First".into();
            t.description = Some("Mine".into());
        });
        let first = f.refused_edit(&both).await;
        if outside {
            f.repeats("t1").await;
            let task = f.edited("t1", |t| {
                t.title = "Second".into();
                t.status = TaskStatus::Completed;
            });
            let sent = f.outside(&task);
            f.arrives(task, sent).await;
        } else {
            f.save("t1", "Second").await.unwrap();
        }
        let left = f.listed();
        assert_eq!(left.title, "Second", "{outside}");
        assert_eq!(left.what.unwrap().task().fields, [TaskField::Description]);
        let sent = f.operations.retry(&first).await.unwrap().unwrap();
        assert_eq!(sent.state, OperationState::Landed, "nobody is asked");
        let row = f.board.row("t1");
        assert_eq!(row.title, "Second");
        assert_eq!(row.description.as_deref(), Some("Mine"));
    }

    let f = Fixture::new().await;
    let first = f.refused("t1", "First").await;
    f.refused("t1", "Second").await;
    let sent = f.operations.retry(&first).await.unwrap().unwrap();
    assert_eq!(sent.state, OperationState::Landed);
    let states = [OperationState::Landed, OperationState::Refused];
    assert_eq!(f.states(), states, "the newer wish is still there");
}

/// Discarded, a change tried anew takes nothing back of a later one that was not
/// made over it.
#[tokio::test]
async fn a_change_tried_anew_can_be_discarded() {
    let f = Fixture::new().await;
    let first = f.refused("t1", "First").await;
    f.board.elsewhere("t1", |t| t.title = "Theirs".into());
    f.refresh().await;
    f.hold();
    f.save("t1", "Second").await.unwrap();
    let asked = f.operations.retry(&first).await.unwrap().unwrap();
    assert_eq!(asked.state, OperationState::Question);
    assert!(f.operations.discard(&first).unwrap());
    f.let_go();
    f.later();
    f.run().await;
    assert_eq!(f.states(), [OperationState::Landed], "nobody is asked");
    assert_eq!(f.board.row("t1").title, "Second");
}

/// A try you asked for that fails lets the change wait again. The runner, which
/// had nothing to wait for, hears of it.
#[tokio::test]
async fn the_runner_hears_of_a_try_that_failed() {
    let f = Fixture::new().await;
    let id = f.refused("t1", "Mine").await;
    let woken = || {
        let woken = f.operations.wake.notified();
        tokio::time::timeout(std::time::Duration::from_millis(20), woken)
    };
    let _ = woken().await;
    assert!(woken().await.is_err());
    f.board.answers(Answer::Fails(Error::unreached("no route")));
    let change = f.operations.retry(&id).await.unwrap().unwrap();
    assert_eq!(change.state, OperationState::Waiting);
    assert!(woken().await.is_ok());
}

/// The list the task is in is gone, and with it the change you tried anew. A
/// question about the same task waits for it no longer.
#[tokio::test]
async fn a_question_waits_for_no_change_of_a_list_that_is_gone() {
    let f = Fixture::new().await;
    let first = f.refused("t1", "First").await;
    f.hold();
    f.save("t1", "Second").await.unwrap();
    f.board.elsewhere("t1", |t| t.title = "Theirs".into());
    f.let_go();
    f.run().await;
    let second = f.id_of("Second");
    assert_eq!(f.state(&second), OperationState::Question);
    let gone = Error::NotFound(LIST.into());
    f.board.reads.lock().unwrap().push_back(gone);
    f.operations.retry(&first).await.unwrap();
    assert_eq!(f.state(&first), OperationState::Refused);
    let second = f.journal().pop().unwrap();
    assert_eq!(
        (second.state, second.after),
        (OperationState::Question, None)
    );
}

/// Over, a change waits for no other, wherever the one before it stands.
#[tokio::test]
async fn a_change_that_is_over_waits_for_none() {
    let f = Fixture::new().await;
    let asked = f.clash().await;
    let row = f.shown("t1");
    let mut later = row.clone();
    later.description = Some("Later".into());
    keep(&f.db, ACC, LIST, TaskChange::edit(row, later).unwrap());
    f.sql(&format!(
        "UPDATE write_operations SET after_id = '{asked}' WHERE id <> '{asked}'"
    ));
    f.hold();
    f.save("t2", "Two").await.unwrap();
    f.let_go();
    let gone = Error::NotFound(LIST.into());
    f.board.reads.lock().unwrap().push_back(gone);
    f.run().await;
    let refused = OperationState::Refused;
    assert_eq!(f.states(), [OperationState::Question, refused, refused]);
    let changes = f.operations.list().unwrap().changes;
    assert!(changes.iter().all(|change| !change.behind_another));
}

/// Both sides are shown where they changed the same, and yours goes over theirs
/// where you say so.
#[tokio::test]
async fn you_decide_where_both_changed_the_same() {
    let f = Fixture::new().await;
    let id = f.clash().await;
    let what = f.listed().what.unwrap().task();
    assert_eq!(what.theirs.unwrap().title, "Theirs");
    assert_eq!(what.their_fields, [TaskField::Title]);
    assert!(what.can_keep_mine);
    assert!(!f.listed().account_changed);

    f.told.list_changed();
    assert!(f.operations.decide(&id, true).unwrap());
    assert!(f.told.list_changed());
    assert!(!f.operations.decide(&id, true).unwrap(), "decided");
    assert!(!f.operations.decide(&id, false).unwrap());
    assert_eq!(f.shown("t1").title, "Mine");
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
    assert_eq!(f.board.row("t1").title, "Mine");

    let f = Fixture::new().await;
    let id = f.clash().await;
    assert!(f.operations.decide(&id, false).unwrap());
    assert_eq!(f.journal(), []);
    assert_eq!(f.shown("t1").title, "Theirs");
    assert!(!f.operations.decide("gone", true).unwrap());
}

/// Somebody moved the repeating task you checked off to another day: you decide
/// whether it is done there too. Yours completes the turn it is on by then, with
/// what follows from that.
#[tokio::test]
async fn a_moved_turn_is_completed_by_deciding() {
    let day = |day| chrono::NaiveDate::from_ymd_opt(2026, 8, day);
    for keep in [true, false] {
        let f = Fixture::new().await;
        f.board.moves_on.store(true, Ordering::SeqCst);
        f.board.elsewhere("t1", |t| t.scheduled_date = day(3));
        f.repeats("t1").await;
        f.hold();
        let task = f.edited("t1", done);
        assert!(f.begin(&task).waits().is_some());
        f.board.elsewhere("t1", |t| t.scheduled_date = day(5));
        f.let_go();
        f.run().await;
        let change = f.listed();
        assert_eq!(change.state, OperationState::Question);
        let what = change.what.unwrap().task();
        assert!(what.can_keep_mine);
        assert_eq!(what.their_fields, [TaskField::ScheduledDate]);
        f.board.asked();
        assert!(f.operations.decide(&change.id, keep).unwrap());
        f.run().await;
        if keep {
            let asked = ["read list-1", "save Task t1", "create Task t1"];
            assert_eq!(f.board.asked(), asked);
            assert_eq!(f.board.row("new2").scheduled_date, day(5));
        } else {
            assert_eq!(f.board.asked(), [""; 0]);
            assert_eq!(f.shown("t1").status, TaskStatus::Open);
        }
    }
}

/// After other settings of the account the task may be another one: the list says
/// that this is why you are asked, and your word sends it.
#[tokio::test]
async fn the_list_says_that_the_account_changed() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    AccountsRepo::new(&f.db.shared())
        .set_config(ACC, r#"{"server":"two"}"#, None)
        .unwrap();
    assert!(!f.listed().account_changed, "nobody asks yet");
    let registry = &f.operations.registry;
    registry.note_registered(ACC, r#"{"server":"two"}"#);
    f.let_go();
    f.run().await;
    let change = f.listed();
    assert!(change.account_changed);
    let keep = |change: PendingChange| change.what.unwrap().task().can_keep_mine;
    assert!(!keep(change.clone()), "the new server was not read yet");
    assert!(!f.operations.decide(&change.id, true).unwrap());
    f.refresh().await;
    assert!(keep(f.listed()));
    assert!(f.operations.decide(&change.id, true).unwrap());
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
    assert_eq!(f.states(), [OperationState::Landed]);

    // It stood back for a sign-in before: that was the other account's.
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    f.board
        .reads
        .lock()
        .unwrap()
        .push_back(Error::authentication("expired"));
    f.run().await;
    assert_eq!(f.listed().hold, Some(Hold::SignIn));
    AccountsRepo::new(&f.db.shared())
        .set_config(ACC, r#"{"server":"two"}"#, None)
        .unwrap();
    let registry = &f.operations.registry;
    registry.note_registered(ACC, r#"{"server":"two"}"#);
    f.operations.run(Run::Account(ACC.to_owned())).await;
    f.refresh().await;
    let change = f.listed();
    assert!(change.account_changed);
    assert!(f.operations.decide(&change.id, true).unwrap());
    let change = f.listed();
    assert_eq!((change.hold, change.next_at_ms), (None, None));
}

/// Of a change another build wrote the list knows its name, and you can only
/// discard it.
#[tokio::test]
async fn a_change_of_a_later_build_can_only_be_discarded() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.sql("UPDATE write_operations SET version = 2, base_json = '{\"later\":1}'");
    let change = f.listed();
    assert_eq!((change.title.as_str(), change.what), ("Mine", None));
    assert_eq!(change.state, OperationState::Question);
    assert!(!change.account_changed);
    assert!(!f.operations.decide(&change.id, true).unwrap());
    f.operations.retry(&change.id).await.unwrap();
    assert_eq!(f.board.asked(), [""; 0]);
    let state = || -> String {
        let sql = "SELECT state FROM write_operations";
        f.db.with_conn(|c| c.query_row(sql, [], |r| r.get(0)))
            .unwrap()
    };
    f.sql("UPDATE write_operations SET announced = 0");
    assert_eq!(f.news(), [OperationState::Question], "it needs you");
    assert_eq!(f.news(), []);
    assert_eq!(state(), "waiting", "the later build finds it as it was");
    assert!(f.operations.discard(&change.id).unwrap());
}

/// The answer of a change you asked to be sent now says what became of it, also
/// where a run that went on already sent it.
#[tokio::test]
async fn what_you_ask_for_is_told_there_alone() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.save("t2", "Two").await.unwrap();
    let id = f.id_of("Mine");
    // The account is being sent just now.
    let lane = f.operations.db.traffic(ACC).to_send().await;
    let (operations, asked) = (Arc::clone(&f.operations), id.clone());
    let retry = tokio::spawn(async move { operations.retry(&asked).await.unwrap() });
    f.until(|f| f.operations.asked.lock().unwrap().contains_key(&id))
        .await;
    f.sql("UPDATE write_operations SET state = 'landed'");
    let news = f.operations.news().unwrap();
    let titles: Vec<&str> = news.iter().map(|news| news.title.as_str()).collect();
    assert_eq!(titles, ["Two"]);
    drop(lane);
    let answer = retry.await.unwrap().unwrap();
    assert_eq!(answer.state, OperationState::Landed);
    assert_eq!(f.news(), []);
}

/// The provider names a wait while the list is read before a change is sent: the
/// change, which had to wait for its turn, stays and goes when the provider said.
/// A read of the account is not beside it.
#[tokio::test]
async fn a_change_heeds_a_wait_named_as_it_waited_for_its_turn() {
    let f = Fixture::new().await;
    f.watched();
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    f.board.asked();
    f.db.traffic(ACC).declare(50);
    let db = f.db.clone();
    *f.board.when_read.lock().unwrap() = Some(Box::new(move || {
        // Later than the read began, whose success would lift it otherwise.
        std::thread::sleep(std::time::Duration::from_millis(5));
        hold(&db);
    }));
    let reads = f.db.traffic(ACC).to_read().await;
    let operations = Arc::clone(&f.operations);
    let run = tokio::spawn(async move { operations.run(Run::Due).await });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(f.board.asked(), [""; 0]);
    drop(reads);
    run.await.unwrap();
    assert_eq!(f.board.asked(), [format!("read {LIST}")]);
    assert_eq!(f.states(), [OperationState::Waiting]);
    let ends = f.account().next_at_ms.unwrap();
    assert!(ends > now_ms() + 500_000, "as long as the provider said");
    f.let_go();
    f.later();
    f.run().await;
    assert_eq!(f.board.row("t1").title, "Mine");
}

/// A change that stays where it is does not stand in the way of the reads of its
/// account, however long one of them takes.
#[tokio::test]
async fn a_change_that_stays_stops_no_read() {
    let f = Fixture::new().await;
    f.watched();
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let traffic = f.db.traffic(ACC);
    let hanging = traffic.to_read().await;
    let ends = |run: Run| async {
        let soon = std::time::Duration::from_secs(5);
        let run = f.operations.run(run);
        tokio::time::timeout(soon, run).await.expect("it ends");
    };
    ends(Run::Due).await;
    f.let_go();
    f.operations.pause(ACC, true).unwrap();
    ends(Run::Due).await;
    ends(Run::Account(ACC.into())).await;
    assert_eq!(f.board.asked(), [""; 0]);
    drop(hanging);
}

/// Of the changes that arrived the list keeps the last ones, and each until you
/// were told of it.
#[tokio::test]
async fn what_arrived_stays_until_it_was_told() {
    let f = Fixture::new().await;
    let kept = usize::try_from(journal::ARRIVED_KEPT).unwrap();
    f.save("t1", "Mine").await.unwrap();
    for nr in 0..kept + 5 {
        f.hold();
        f.save("t1", &format!("Title {nr}")).await.unwrap();
        f.let_go();
        f.run().await;
    }
    assert_eq!(f.journal().len(), kept + 5);
    assert_eq!(f.news().len(), kept + 5);
    f.hold();
    f.save("t2", "Last").await.unwrap();
    f.let_go();
    f.run().await;
    let left = f.journal();
    assert_eq!(left.len(), kept + 1, "and one not told");
    assert_eq!(left.last().unwrap().title, "Last");
    assert_eq!(left[0].title, "Title 5");
}

/// You are told once of what is over or needs you, and nothing of a change that
/// waits.
#[tokio::test]
async fn news_are_told_once() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    assert_eq!(f.news(), []);
    f.let_go();
    f.run().await;
    let news = f.operations.news().unwrap();
    assert_eq!(news.len(), 1);
    assert_eq!(news[0].id, f.id_of("Mine"));
    assert_eq!(
        (news[0].title.as_str(), &news[0].account_name),
        ("Mine", &None)
    );
    assert_eq!(news[0].kind, OperationKind::EditTask);
    assert_eq!(news[0].state, OperationState::Landed);
    assert_eq!(news[0].account_id, ACC);
    assert_eq!(f.news(), []);

    let f = Fixture::new().await;
    let id = f.clash().await;
    assert_eq!(f.news(), [OperationState::Question]);
    f.operations.decide(&id, true).unwrap();
    assert_eq!(f.news(), []);
    f.told.list_changed();
    AccountsRepo::new(&f.db.shared()).delete(ACC).unwrap();
    // Deleted on another device, it may have had no adapter on this one.
    f.operations.accounts_synced();
    assert!(f.told.list_changed());
    f.operations.accounts_synced();
    assert!(!f.told.list_changed(), "nothing else went");
    let news = f.operations.news().unwrap();
    assert_eq!(news[0].state, OperationState::GivenUp);
    assert_eq!(news[0].account_name.as_deref(), Some("Work"));
    let change = f.listed();
    assert_eq!(change.account_name.as_deref(), Some("Work"));
    assert_eq!(f.operations.list().unwrap().accounts, []);
}

/// The news say why a change is not saved. One that was turned away and told
/// ends no other way when its account goes: only what still waited is news then.
#[tokio::test]
async fn a_change_that_failed_is_told_with_its_reason_and_only_once() {
    let f = Fixture::new().await;
    f.refused("t1", "Mine").await;
    let news = f.operations.news().unwrap();
    let reason = news[0].reason.as_ref().unwrap();
    assert_eq!(reason.class, ErrorClass::Forbidden);
    f.hold();
    f.save("t2", "Waits").await.unwrap();
    AccountsRepo::new(&f.db.shared()).delete(ACC).unwrap();
    f.operations.account_gone();
    assert_eq!(f.states(), [OperationState::GivenUp; 2]);
    let news = f.operations.news().unwrap();
    let told: Vec<_> = news.iter().map(|news| news.title.as_str()).collect();
    assert_eq!(told, ["Waits"]);

    // Turned away, and not told yet.
    let f = Fixture::new().await;
    f.refused("t1", "Mine").await;
    AccountsRepo::new(&f.db.shared()).delete(ACC).unwrap();
    assert_eq!(f.news(), [OperationState::GivenUp]);

    // The list shows it as given up now, and hears of it, news or not.
    let f = Fixture::new().await;
    f.refused("t1", "Mine").await;
    assert_eq!(f.news(), [OperationState::Refused]);
    f.told.list_changed();
    AccountsRepo::new(&f.db.shared()).delete(ACC).unwrap();
    f.operations.accounts_synced();
    assert!(f.told.list_changed());
    assert_eq!(f.news(), []);
}

/// A read that reached the account ends its pause for want of a connection or a
/// sign-in, where it began after the failure. A busy provider said no such thing.
#[tokio::test]
async fn a_read_that_arrives_ends_the_pause() {
    for (err, ends) in [
        (Error::unreached("no route"), true),
        (Error::Authentication("token".into()), true),
        (busy(), false),
    ] {
        let f = Fixture::new().await;
        f.board.answers(Answer::Fails(err));
        f.save("t1", "Mine").await.unwrap();
        let pause = f.lane().pause.unwrap();
        let gates = AccountGates::new(f.db.clone());
        gates.reached(ACC, pause.anchored_at_ms - 1).unwrap();
        assert_eq!(f.lane().pause, Some(pause), "that read began before it");
        gates.reached(ACC, pause.anchored_at_ms).unwrap();
        assert_eq!(f.lane().pause.is_none(), ends);
        assert_eq!(f.lane().failures, 1, "until a change arrives");
    }
}

/// A change that waits for a connection goes as soon as a pass reached its account,
/// and not when Aperio would have tried again by itself.
#[tokio::test]
async fn what_waits_goes_once_a_pass_reached_the_account() {
    let f = Fixture::new().await;
    f.watched();
    let runner = tokio::spawn(Arc::clone(&f.operations).keep_running());
    f.board.answers(Answer::Fails(Error::unreached("no route")));
    f.save("t1", "Mine").await.unwrap();
    f.refresher().warm_all(Forcing::None).await;
    f.stands(OperationState::Landed).await;
    runner.abort();
}

/// The list shows the provider's copy beside a question, so it is read again where
/// a refresh brings another one, and only there.
#[tokio::test]
async fn the_list_follows_the_copy_it_asks_about() {
    let f = Fixture::new().await;
    let other = |title: &str| f.board.elsewhere("t1", |t| t.title = title.into());
    other("Before");
    f.refresher().warm_all(Forcing::None).await;
    assert!(!f.told.list_changed());
    f.clash().await;
    f.told.list_changed();
    other("Once more");
    f.refresher().warm_all(Forcing::None).await;
    assert!(f.told.list_changed());
    let theirs = f.listed().what.unwrap().task().theirs.unwrap();
    assert_eq!(theirs.title, "Once more");
    // The list the task is in goes.
    f.board.lists.lock().unwrap().clear();
    f.refresher().warm_all(Forcing::None).await;
    assert!(f.told.list_changed());
    assert_eq!(f.listed().what.unwrap().task().theirs, None);
}

/// Another change of the list the question is in is sent: its read may bring
/// another copy too.
#[tokio::test]
async fn the_list_follows_what_a_run_reads() {
    let f = Fixture::new().await;
    f.clash().await;
    f.told.list_changed();
    for told in [true, false] {
        if told {
            f.board.elsewhere("t1", |t| t.title = "Once more".into());
        }
        let adapters = f.operations.adapters(ACC);
        let op = f.journal().remove(0);
        let read = f.operations.look(&adapters, &op).await;
        assert_eq!(read.unwrap(), Looked::Read(None));
        assert_eq!(f.told.list_changed(), told);
    }
}

/// With a refresh you ask for goes what waits, whatever holds it; one of Aperio's
/// own begins by reading.
#[tokio::test]
async fn what_waits_goes_with_a_refresh() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.operations
        .go_along(&Forcing::Accounts(["other".to_owned()].into()));
    f.operations.go_along(&Forcing::None);
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(f.board.asked(), [""; 0]);
    f.operations
        .go_along(&Forcing::Accounts([ACC.to_owned()].into()));
    f.stands(OperationState::Landed).await;
    f.save("t2", "Two").await.unwrap();
    f.operations.go_along(&Forcing::All);
    f.stands(OperationState::Landed).await;
    assert_eq!(f.board.row("t2").title, "Two");
}

/// An account that wants a sign-in says so until a call got through, not only
/// while Aperio's pause goes on, and a change you change again does not hide it.
#[tokio::test]
async fn a_sign_in_is_wanted_until_it_works() {
    let f = Fixture::new().await;
    let holds = || {
        let list = f.operations.list().unwrap();
        (list.accounts[0].hold, list.changes[0].hold)
    };
    let sign_in = Some(Hold::SignIn);
    f.board
        .answers(Answer::Fails(Error::authentication("expired")));
    f.save("t1", "Mine").await.unwrap();
    assert_eq!(holds(), (sign_in, sign_in));
    f.later();
    assert_eq!(holds(), (sign_in, sign_in));
    f.save("t1", "Mine again").await.unwrap();
    assert_eq!(holds(), (sign_in, sign_in));
    crate::operations::reached(&f.db, ACC, now_ms()).unwrap();
    assert_eq!(holds(), (None, None));

    // One list wants it, not the account.
    let mut op = f.journal().remove(0);
    op.last_error = Some(kept_error(&Error::authentication("expired")));
    op.stand_back(now_ms());
    f.db.with_conn(|c| journal::put(c, &op)).unwrap();
    f.later();
    f.save("t1", "Mine once more").await.unwrap();
    assert_eq!(holds(), (None, sign_in));
    crate::operations::list_was_read::<Task>(&f.db, ACC, LIST, now_ms()).unwrap();
    assert_eq!(holds(), (None, None));
}

impl Fixture {
    /// What `by` made of "t1" is turned away: sent at once, or once it waited.
    async fn turns_away(&self, by: SavedBy, waits: bool, change: impl FnOnce(&mut Task)) {
        if waits {
            self.hold();
        }
        let task = self.edited("t1", change);
        let next = Next::Edit(Box::new(task.clone()));
        let before = self.opened("t1");
        let begun = self
            .operations
            .begin(ACC, LIST, "t1", next, Some(&before), by);
        match begun {
            Begun::Goes(sent) => {
                self.board.answers(Answer::Fails(read_only()));
                let err = self.board.update_task(task).await.unwrap_err();
                assert_eq!(self.operations.failed(sent, &err), None);
            }
            Begun::Over | Begun::Named(_) => panic!("it is no new task"),
            Begun::Waits(_) => {
                self.let_go();
                self.board.answers(Answer::Fails(read_only()));
                self.run().await;
            }
        }
    }
}

/// Made every morning and turned away each time, a change of Aperio's own is in the
/// list once and is said once, whichever way it went out. What you check off on the
/// widget is there once too, and said each time.
#[tokio::test]
async fn what_is_turned_away_again_is_said_again_where_it_is_yours() {
    let ways = [(false, false), (false, true), (true, false), (true, true)];
    for (first, second) in ways {
        for (by, again) in [(SavedBy::Aperio, 0), (SavedBy::Widget, 1)] {
            let f = Fixture::new().await;
            f.turns_away(by, first, done).await;
            assert_eq!(f.news().len(), 1);
            f.turns_away(by, second, done).await;
            assert_eq!(f.states(), [OperationState::Refused]);
            assert_eq!(f.news().len(), again, "{by:?} {first} {second}");
        }
    }
}

/// What you wanted stays in the list until you try it again or discard it, whatever
/// Aperio makes by itself. Its own wish gives way to yours.
#[tokio::test]
async fn what_aperio_makes_by_itself_replaces_nothing_of_yours() {
    let on =
        |day| move |t: &mut Task| t.scheduled_date = chrono::NaiveDate::from_ymd_opt(2026, 8, day);
    let days = |f: &Fixture| {
        let day = |op: Operation| op.change.unwrap().target.unwrap().scheduled_date;
        let days = f.journal().into_iter().map(day);
        days.map(|day| chrono::Datelike::day(&day.unwrap()))
            .collect::<Vec<_>>()
    };
    let f = Fixture::new().await;
    f.turns_away(SavedBy::You, true, on(7)).await;
    f.turns_away(SavedBy::Aperio, false, on(4)).await;
    assert_eq!(days(&f), [7, 4]);
    assert_eq!(f.news().len(), 2);
    f.turns_away(SavedBy::Aperio, true, on(5)).await;
    assert_eq!(days(&f), [7, 5]);
    assert_eq!(f.news().len(), 0);
    // Another day of yours is another wish; the same one is there once.
    f.turns_away(SavedBy::You, true, on(9)).await;
    assert_eq!(days(&f), [7, 9]);
    f.turns_away(SavedBy::You, true, on(9)).await;
    assert_eq!(days(&f), [7, 9]);
}

/// The same where Aperio's own change arrives: yours is there to be tried again, over
/// what that one left. Aperio's own that failed before is over.
#[tokio::test]
async fn what_arrives_by_itself_ends_nothing_of_yours() {
    let on =
        |day| move |t: &mut Task| t.scheduled_date = chrono::NaiveDate::from_ymd_opt(2026, 8, day);
    for could_wait in [true, false] {
        let f = Fixture::new().await;
        f.turns_away(SavedBy::You, true, on(7)).await;
        f.turns_away(SavedBy::Aperio, false, on(4)).await;
        let task = f.edited("t1", on(5));
        let next = Next::Edit(Box::new(task.clone()));
        let before = f.opened("t1");
        let (operations, by) = (&f.operations, SavedBy::Aperio);
        let sent = match could_wait {
            true => match operations.begin(ACC, LIST, "t1", next, Some(&before), by) {
                Begun::Goes(sent) => sent,
                begun => panic!("nothing holds it: {begun:?}"),
            },
            false => operations.outside(ACC, LIST, "t1", next, Some(&before), by),
        };
        f.arrives(task, sent).await;
        assert_eq!(f.states(), [OperationState::Refused]);
        assert_eq!(f.shown("t1").pending, Some(PendingMark::NotSaved));
        let id = f.journal()[0].id.clone();
        let after = f.operations.retry(&id).await.unwrap().unwrap();
        assert_eq!(after.state, OperationState::Landed);
        let day = f.board.row("t1").scheduled_date;
        assert_eq!(day, chrono::NaiveDate::from_ymd_opt(2026, 8, 7));
    }
}

/// A deleted task takes what was turned away along, whoever deleted it: nothing of it
/// is left to do.
#[tokio::test]
async fn a_deletion_that_arrived_ends_what_was_turned_away() {
    for by in [SavedBy::You, SavedBy::Aperio] {
        let f = Fixture::new().await;
        f.turns_away(SavedBy::You, true, |t| t.title = "Mine".into())
            .await;
        f.hold();
        f.operations
            .begin(ACC, LIST, "t1", Next::Delete, None, by)
            .waits()
            .unwrap();
        f.let_go();
        f.run().await;
        assert_eq!(f.states(), [OperationState::Landed]);
    }
}

/// Also what another build wrote, which this one cannot read.
#[tokio::test]
async fn a_deletion_that_arrived_ends_what_nobody_can_read() {
    let f = Fixture::new().await;
    f.turns_away(SavedBy::You, true, |t| t.title = "Mine".into())
        .await;
    f.hold();
    let deletion = f
        .operations
        .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
    deletion.waits().unwrap();
    // Beside one it cannot read this build lets nothing wait.
    f.sql(
        "UPDATE write_operations SET version = 2, base_json = '{\"later\":1}'
          WHERE state = 'refused'",
    );
    f.let_go();
    f.run().await;
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// Nor does it where another change of yours waits as well, whichever came first.
#[tokio::test]
async fn what_waits_by_itself_stays_apart_while_one_of_yours_was_turned_away() {
    let on =
        |day| move |t: &mut Task| t.scheduled_date = chrono::NaiveDate::from_ymd_opt(2026, 8, day);
    for yours_first in [true, false] {
        let f = Fixture::new().await;
        f.turns_away(SavedBy::You, true, on(7)).await;
        f.hold();
        let waits = |by, edit: &dyn Fn(&mut Task)| {
            let next = Next::Edit(Box::new(f.edited("t1", edit)));
            let before = f.opened("t1");
            let begun = f.operations.begin(ACC, LIST, "t1", next, Some(&before), by);
            assert!(begun.waits().is_some());
        };
        let titled = |t: &mut Task| t.title = "Mine".into();
        if yours_first {
            waits(SavedBy::You, &titled);
            waits(SavedBy::Aperio, &on(5));
        } else {
            waits(SavedBy::Aperio, &on(5));
            waits(SavedBy::You, &titled);
        }
        let by_itself = |op: &Operation| op.by_itself;
        let made: Vec<_> = f.journal().iter().map(by_itself).collect();
        assert_eq!(made, [false, !yours_first, yours_first]);
        f.let_go();
        f.run().await;
        let (landed, refused) = (OperationState::Landed, OperationState::Refused);
        assert_eq!(f.states(), [refused, landed, landed]);
        assert_eq!(f.board.row("t1").title, "Mine");
        let day = f.board.row("t1").scheduled_date;
        assert_eq!(day, chrono::NaiveDate::from_ymd_opt(2026, 8, 5));
    }
}

/// Two changes of the same maker are one while they wait, whatever of yours was turned
/// away before.
#[tokio::test]
async fn what_waits_twice_is_one_change_beside_one_turned_away() {
    for by in [SavedBy::You, SavedBy::Aperio] {
        let f = Fixture::new().await;
        f.turns_away(SavedBy::You, true, |t| t.description = Some("no".into()))
            .await;
        f.hold();
        for title in ["One", "Two"] {
            let next = Next::Edit(Box::new(f.edited("t1", |t| t.title = title.into())));
            let before = f.opened("t1");
            let begun = f.operations.begin(ACC, LIST, "t1", next, Some(&before), by);
            assert!(begun.waits().is_some());
        }
        assert_eq!(
            f.states(),
            [OperationState::Refused, OperationState::Waiting]
        );
    }
}

/// A change Aperio made is yours once you decided for it, or tried it again.
#[tokio::test]
async fn a_change_you_decide_for_is_yours() {
    let f = Fixture::new().await;
    f.turns_away(SavedBy::Aperio, false, done).await;
    assert!(f.journal()[0].by_itself);
    f.board.answers(Answer::Fails(read_only()));
    f.operations.retry(&f.journal()[0].id).await.unwrap();
    assert_eq!(f.states(), [OperationState::Refused]);
    assert!(!f.journal()[0].by_itself);

    f.sql("UPDATE write_operations SET by_itself = 1, state = 'question'");
    assert!(f.operations.decide(&f.journal()[0].id, true).unwrap());
    assert!(!f.journal()[0].by_itself);
}

/// A change you made joins one Aperio made by itself: from then on it is yours.
#[tokio::test]
async fn a_change_with_something_of_yours_in_it_is_yours() {
    for (first, second, by_itself) in [
        (SavedBy::Aperio, SavedBy::Aperio, true),
        (SavedBy::Aperio, SavedBy::You, false),
        (SavedBy::You, SavedBy::Aperio, false),
    ] {
        let f = Fixture::new().await;
        f.hold();
        for (by, title) in [(first, "One"), (second, "Two")] {
            let task = f.edited("t1", |t| t.title = title.into());
            let next = Next::Edit(Box::new(task));
            let before = f.opened("t1");
            let begun = f.operations.begin(ACC, LIST, "t1", next, Some(&before), by);
            assert!(begun.waits().is_some());
        }
        let journal = f.journal();
        let made: Vec<_> = journal.iter().map(|op| op.by_itself).collect();
        assert_eq!(made, [by_itself]);
    }
}

/// Turned away with nobody there to be told, the task says so at once, and a save
/// that could not wait leaves nothing of another one in the list.
#[tokio::test]
async fn a_refused_save_outside_the_queue_is_in_the_list_with_its_own() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let task = f.edited("t1", done);
    let next = Next::Edit(Box::new(task.clone()));
    let before = f.opened("t1");
    let by = SavedBy::Widget;
    let mut sent = f
        .operations
        .outside(ACC, LIST, "t1", next, Some(&before), by);
    f.up(&task, &mut sent).unwrap();
    f.told.0.lock().unwrap().clear();
    assert_eq!(f.operations.failed(sent, &read_only()), None);
    assert_eq!(*f.told.0.lock().unwrap(), [LIST]);
    let journal = f.journal();
    let fields = |op: &Operation| op.change.as_ref().unwrap().fields.clone();
    let kept: Vec<_> = journal.iter().map(|op| (op.state, fields(op))).collect();
    assert_eq!(
        kept,
        [
            (OperationState::Waiting, vec![TaskField::Title]),
            (OperationState::Refused, vec![TaskField::Status]),
        ]
    );
    // Of one whose answer was lost nobody knows; the list is read again.
    let sent = f.operations.outside(
        ACC,
        LIST,
        "t2",
        Next::Edit(Box::new(f.edited("t2", done))),
        Some(&f.opened("t2")),
        by,
    );
    f.operations.failed(sent, &lost());
    assert_eq!(f.journal().len(), 2);
}

/// One Aperio made by itself stays Aperio's own there; one from the widget is yours.
#[tokio::test]
async fn a_refused_save_outside_the_queue_says_whose_it_is() {
    for (by, by_itself) in [(SavedBy::Aperio, true), (SavedBy::Widget, false)] {
        let f = Fixture::new().await;
        let next = Next::Edit(Box::new(f.edited("t1", done)));
        let before = f.opened("t1");
        let sent = f
            .operations
            .outside(ACC, LIST, "t1", next, Some(&before), by);
        f.operations.failed(sent, &read_only());
        let made: Vec<_> = f.journal().iter().map(|op| op.by_itself).collect();
        assert_eq!(made, [by_itself]);
    }
}

/// The phone's own reminders are at hand at any time, so no change of them is ever in
/// the list, nor is one they turned away.
#[tokio::test]
async fn the_phones_own_reminders_leave_nothing_in_the_list() {
    let f = Fixture::new().await;
    let kind = crate::builtin_adapters::device_calendar_kind();
    f.sql(&format!("UPDATE accounts SET adapter_kind = '{kind}'"));
    let next = Next::Edit(Box::new(f.edited("t1", done)));
    let (before, by) = (f.opened("t1"), SavedBy::Widget);
    let sent = f
        .operations
        .outside(ACC, LIST, "t1", next, Some(&before), by);
    f.operations.failed(sent, &read_only());
    assert_eq!(f.journal(), []);
}

/// Where only a later step of it was turned away, the list says what is missing.
#[tokio::test]
async fn a_save_outside_the_queue_that_arrived_in_part_is_in_the_list() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let task = f.edited("t1", |t| {
        done(t);
        t.section_id = Some("7".into());
    });
    let next = Next::Edit(Box::new(task.clone()));
    let before = f.opened("t1");
    let by = SavedBy::Widget;
    let mut sent = f
        .operations
        .outside(ACC, LIST, "t1", next, Some(&before), by);
    f.up(&task, &mut sent).unwrap();
    f.operations
        .failed(sent, &read_only().after_landed("section"));
    let journal = f.journal();
    assert_eq!(f.states(), [OperationState::Refused]);
    let fields = &journal[0].change.as_ref().unwrap().fields;
    assert_eq!(*fields, [TaskField::Section]);
}

/// The same where it could wait, and was sent at once.
#[tokio::test]
async fn a_task_says_at_once_that_a_save_nobody_saw_was_turned_away() {
    let f = Fixture::new().await;
    f.told.0.lock().unwrap().clear();
    f.turns_away(SavedBy::Aperio, false, done).await;
    assert_eq!(*f.told.0.lock().unwrap(), [LIST]);
    assert_eq!(f.shown("t1").pending, Some(PendingMark::NotSaved));
}
