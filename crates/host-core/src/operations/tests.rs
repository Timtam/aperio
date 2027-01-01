//! The changes that wait, against the real store, with a provider that keeps
//! tasks and answers as the test says.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use cal_core::account_gate::GateEntry;
use cal_core::operation::{is_own_name, Next, OperationState, PendingMark, SavedBy};
use cal_core::{
    BusyDetail, BusyReach, Error, LeftOut, Section, Task, TaskList, TaskPart, TaskStatus,
    TasksFeature,
};
use tempfile::TempDir;

use super::*;
use crate::accounts::AccountsRepo;
use crate::cache::tests::{setup_in, task, task_list, ACC, LIST};
use crate::cache::CacheRefreshStatus;

#[path = "leave_tests.rs"]
mod leave;
#[path = "list_tests.rs"]
mod list;
#[path = "new_items_tests.rs"]
mod new_items;
#[path = "turns_tests.rs"]
mod turns;

/// Let `change` wait for an item of `list`, for the tests of what shows it.
pub(crate) fn keep<T: Waits>(db: &DbHandle, account: &str, list: &str, change: Change<T>) {
    let item = key_of(T::SUBJECT, change.base.id());
    let mut op = Operation::new(account, list, &item, change, now_ms());
    let plugins = plugin_core::PluginManager::new("0.1.0");
    db.with_conn(|c| {
        op.made_for = journal::account_state(c, &plugins, account)?;
        journal::put(c, &op)
    })
    .unwrap();
}

/// How the provider answers one write.
enum Answer {
    /// It fails, and nothing changed.
    Fails(Error),
    /// It arrives, and the answer gets lost.
    Lost(Error),
    /// Somebody else is faster: the description is another one by now.
    Overtaken,
    /// The same, at a provider that keeps both without a word.
    Merged,
    /// This happens while the request is on its way, which goes through.
    Meanwhile(Box<dyn FnOnce(&Board) + Send>),
}

/// A provider that keeps tasks, each with a version tag a stale save conflicts
/// with.
struct Board {
    rows: Mutex<Vec<Task>>,
    lists: Mutex<Vec<String>>,
    asked: Mutex<Vec<String>>,
    /// The answers to the next writes; none left, a write goes through.
    writes: Mutex<VecDeque<Answer>>,
    /// The errors of the next reads.
    reads: Mutex<VecDeque<Error>>,
    /// Held, it answers no read of any list but [`LIST`].
    slow: tokio::sync::Mutex<()>,
    /// This happens during the next read.
    when_read: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// It moves a repeating task on to its next turn once one is completed.
    moves_on: AtomicBool,
    /// It keeps no section the next time a task is saved, and files a new one elsewhere.
    half: AtomicBool,
    /// The next task it creates stands without this part, and why.
    without: Mutex<Option<(TaskPart, Error)>>,
    /// It answers a creation with the id alone, and names a task by its address as well
    /// once it is read.
    addressed: AtomicBool,
    /// It finds a task by the key it was created under.
    keyed: AtomicBool,
    /// The key each creation went out with, and the id of what it became.
    keys: Mutex<Vec<(Option<String>, Option<String>)>>,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            rows: Mutex::default(),
            lists: Mutex::new(vec![LIST.to_owned()]),
            asked: Mutex::default(),
            writes: Mutex::default(),
            reads: Mutex::default(),
            slow: tokio::sync::Mutex::default(),
            when_read: Mutex::default(),
            moves_on: AtomicBool::default(),
            half: AtomicBool::default(),
            without: Mutex::default(),
            addressed: AtomicBool::default(),
            keyed: AtomicBool::default(),
            keys: Mutex::default(),
        }
    }
}

impl Board {
    fn answers(&self, answer: Answer) {
        self.writes.lock().unwrap().push_back(answer);
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn row(&self, id: &str) -> Task {
        let rows = self.rows.lock().unwrap();
        rows.iter().find(|row| row.id == id).unwrap().clone()
    }

    /// Somebody else changes a task there.
    fn elsewhere(&self, id: &str, change: impl FnOnce(&mut Task)) {
        let mut rows = self.rows.lock().unwrap();
        let row = rows.iter_mut().find(|row| row.id == id).unwrap();
        change(row);
        next_version(row);
    }

    fn write<T>(&self, apply: impl FnOnce() -> cal_core::Result<T>) -> cal_core::Result<T> {
        let answer = self.writes.lock().unwrap().pop_front();
        match answer {
            Some(Answer::Fails(err)) => Err(err),
            Some(Answer::Lost(err)) => apply().and(Err(err)),
            Some(Answer::Overtaken | Answer::Merged) | None => apply(),
            Some(Answer::Meanwhile(happens)) => {
                happens(self);
                apply()
            }
        }
    }
}

fn next_version(row: &mut Task) {
    let version: u32 = row.etag.as_ref().map_or(0, |etag| etag.parse().unwrap());
    row.etag = Some((version + 1).to_string());
}

/// A provider that keeps the rule of a weekly task goes on to its next turn.
fn move_on(row: &mut Task) {
    let rule = row.recurrence.as_ref();
    let keeps = rule.is_some_and(|rule| !recurrence_needs_extras(rule));
    if keeps && row.status == TaskStatus::Completed {
        row.status = TaskStatus::Open;
        row.completed_at = None;
        let next = |day: chrono::NaiveDate| day + chrono::Days::new(7);
        row.scheduled_date = row.scheduled_date.map(next);
    }
}

#[async_trait]
impl TasksFeature for Board {
    async fn list_task_lists(&self) -> cal_core::Result<Vec<TaskList>> {
        let lists = self.lists.lock().unwrap();
        Ok(lists.iter().map(|id| task_list(id)).collect())
    }
    async fn get_tasks(&self, list: &str) -> cal_core::Result<Vec<Task>> {
        self.asked.lock().unwrap().push(format!("read {list}"));
        if let Some(err) = self.reads.lock().unwrap().pop_front() {
            return Err(err);
        }
        if list != LIST {
            let _slow = self.slow.lock().await;
        }
        let happens = self.when_read.lock().unwrap().take();
        if let Some(happens) = happens {
            happens();
        }
        let rows = self.rows.lock().unwrap();
        Ok(rows.iter().filter(|t| t.list_id == list).cloned().collect())
    }
    async fn create_task(&self, list: &str, new: cal_core::NewTask) -> cal_core::Result<Task> {
        self.asked
            .lock()
            .unwrap()
            .push(format!("create {}", new.title));
        let parent = new.parent_id.as_deref();
        assert!(!parent.is_some_and(is_own_name), "only Aperio knows it");
        self.keys.lock().unwrap().push((new.key.clone(), None));
        let asks_back = new.keep_what_landed;
        let created = self.write(|| {
            let mut rows = self.rows.lock().unwrap();
            let id = format!("new{}", rows.len());
            self.keys.lock().unwrap().last_mut().unwrap().1 = Some(id.clone());
            let mut row = Task {
                id: id.clone(),
                etag: Some("1".into()),
                ..new.not_yet_created(list, chrono::Utc::now())
            };
            if self.half.swap(false, Ordering::SeqCst) {
                row.section_id = Some("inbox".into());
            }
            rows.push(match self.addressed.load(Ordering::SeqCst) {
                true => Task {
                    id: format!("/list/{id}.ics|{id}"),
                    ..row.clone()
                },
                false => row.clone(),
            });
            Ok(row)
        })?;
        match self.without.lock().unwrap().take() {
            None => Ok(created),
            Some((part, why)) if asks_back => Ok(Task {
                left_out: vec![LeftOut::new(part, &why)],
                ..created
            }),
            Some((_, why)) => Err(why.after_landed("assignees")),
        }
    }
    async fn created_task_id(&self, _: &str, key: &str) -> cal_core::Result<Option<String>> {
        if !self.keyed.load(Ordering::SeqCst) {
            return Err(Error::Unsupported("no key".into()));
        }
        self.asked.lock().unwrap().push("look".into());
        let keys = self.keys.lock().unwrap();
        let mut made = keys.iter().filter(|(of, _)| of.as_deref() == Some(key));
        Ok(made.find_map(|(_, id)| id.clone()))
    }
    async fn update_task(&self, task: Task) -> cal_core::Result<Task> {
        let asked = format!("save {}", task.title);
        self.asked.lock().unwrap().push(asked);
        if let Some(Answer::Overtaken) = self.writes.lock().unwrap().front() {
            self.elsewhere(&task.id, |row| row.description = Some("theirs".into()));
        }
        let merged = matches!(self.writes.lock().unwrap().front(), Some(Answer::Merged));
        let merged = merged.then(|| "theirs".to_owned());
        let answer = self.write(|| {
            let mut rows = self.rows.lock().unwrap();
            let Some(row) = rows.iter_mut().find(|row| row.id == task.id) else {
                return Err(Error::NotFound(task.id.clone()));
            };
            if row.etag != task.etag {
                return Err(Error::Conflict("another version".into()));
            }
            assert_eq!(task.pending, None, "never sent");
            let parent = task.parent_id.as_deref();
            assert!(!parent.is_some_and(is_own_name), "only Aperio knows it");
            let section_id = match self.half.swap(false, Ordering::SeqCst) {
                true => row.section_id.clone(),
                false => task.section_id.clone(),
            };
            *row = Task {
                description: merged.or(task.description.clone()),
                section_id,
                ..task
            };
            if self.moves_on.load(Ordering::SeqCst) {
                move_on(row);
            }
            next_version(row);
            Ok(row.clone())
        });
        // Whoever began something meanwhile gets as far as it can before the answer.
        tokio::task::yield_now().await;
        answer
    }
    async fn delete_task(&self, task: &cal_core::ItemRef) -> cal_core::Result<()> {
        let id = task.id.as_str();
        self.asked.lock().unwrap().push(format!("delete {id}"));
        self.write(|| {
            let mut rows = self.rows.lock().unwrap();
            let before = rows.len();
            rows.retain(|row| row.id != id);
            if rows.len() == before {
                return Err(Error::NotFound(id.to_owned()));
            }
            Ok(())
        })
    }
    async fn list_sections(&self, _: &str) -> cal_core::Result<Vec<Section>> {
        Ok(Vec::new())
    }
}

/// Which lists the views were told to read again, and whether the list of the
/// pending changes was.
#[derive(Default)]
struct Told(Mutex<Vec<String>>, AtomicBool);

impl Told {
    /// Whether the list of the pending changes changed since this was last asked.
    fn list_changed(&self) -> bool {
        self.1.swap(false, Ordering::SeqCst)
    }
}

impl CacheObserver for Told {
    fn cache_updated(&self, update: &CacheUpdatedPayload) {
        if update.scope == "tasks" {
            self.0.lock().unwrap().push(update.container_id.clone());
        }
    }
    fn refresh_status(&self, _: &CacheRefreshStatus) {}
    fn pending_changed(&self) {
        self.1.store(true, Ordering::SeqCst);
    }
}

impl PendingWhat {
    fn task(self) -> PendingEdit<Task, TaskField> {
        match self {
            Self::Task(edit) => *edit,
            Self::Contact(edit) => panic!("a contact: {edit:?}"),
            Self::Event(edit) => panic!("an event: {edit:?}"),
            Self::Meeting(edit) => panic!("a meeting: {edit:?}"),
        }
    }
}

impl Begun {
    /// The task as it is shown, where the save waits.
    fn waits(self) -> Option<Task> {
        match self {
            Self::Waits(shown) => Some(*shown),
            Self::Goes(_) | Self::Over | Self::Named(_) => None,
        }
    }
}

struct Fixture {
    db: DbHandle,
    cache: Arc<CacheStore>,
    board: Arc<Board>,
    told: Arc<Told>,
    operations: Arc<Operations>,
    /// Each task as the editor opened on it last showed it.
    opened: Mutex<HashMap<String, Task>>,
    /// Last, so that the database is closed when its folder goes.
    tmp: TempDir,
}

impl Fixture {
    /// One account with the tasks "t1" and "t2" in one list, read a moment ago.
    async fn new() -> Self {
        let tmp = TempDir::new().unwrap();
        let db = DbHandle::open(tmp.path().join("test.sqlite")).unwrap();
        let cache = Arc::new(setup_in(db.clone()));
        let board = Arc::new(Board::default());
        *board.rows.lock().unwrap() = ["t1", "t2"]
            .map(|id| Task {
                etag: Some("1".into()),
                ..task(id)
            })
            .to_vec();
        let told = Arc::new(Told::default());
        let operations = running(&tmp, &db, &cache, &board, &told);
        crate::cache::refresh_tasks(&cache, &*board, ACC, LIST)
            .await
            .unwrap();
        board.asked();
        Self {
            tmp,
            db,
            cache,
            board,
            told,
            operations,
            opened: Mutex::default(),
        }
    }

    /// Another Aperio on the same database.
    fn another(&self) -> Arc<Operations> {
        running(&self.tmp, &self.db, &self.cache, &self.board, &self.told)
    }

    fn shown(&self, id: &str) -> Task {
        let rows = self.cache.shown_tasks(ACC, LIST).unwrap();
        rows.into_iter().find(|row| row.id == id).unwrap()
    }

    /// What an editor opened on the task saves.
    fn edited(&self, id: &str, change: impl FnOnce(&mut Task)) -> Task {
        let mut task = self.shown(id);
        let mut opened = self.opened.lock().unwrap();
        opened.insert(id.to_owned(), task.clone());
        change(&mut task);
        task.pending = None;
        task
    }

    /// The task as the last editor of it showed it; without one, as it is shown.
    fn opened(&self, id: &str) -> Task {
        let opened = self.opened.lock().unwrap().get(id).cloned();
        opened.unwrap_or_else(|| self.shown(id))
    }

    fn begin(&self, task: &Task) -> Begun {
        self.begin_from(&self.opened(&task.id), task)
    }

    /// Save `task` from an editor that showed `before`.
    fn begin_from(&self, before: &Task, task: &Task) -> Begun {
        let next = Next::Edit(Box::new(task.clone()));
        self.operations
            .begin(ACC, LIST, &task.id, next, Some(before), SavedBy::You)
    }

    /// Save a new title as the shared write path does; it may wait.
    async fn save(&self, id: &str, title: &str) -> cal_core::Result<Task> {
        let task = self.edited(id, |t| t.title = title.into());
        let mut sent = match self.begin(&task) {
            Begun::Waits(shown) => return Ok(*shown),
            Begun::Goes(sent) => sent,
            Begun::Over | Begun::Named(_) => panic!("it is no new task"),
        };
        let task = self.operations.brought_up(task, &mut sent).unwrap();
        match self.board.update_task(task).await {
            Ok(row) => {
                self.operations.saved(ACC, LIST, id, Some(&row), sent);
                Ok(row)
            }
            Err(err) => self.operations.failed(sent, &err).ok_or(err),
        }
    }

    /// Begin a save that goes out now, and can wait where it fails.
    fn kept(&self, task: &Task) -> OnItsWay {
        match self.begin(task) {
            Begun::Goes(sent @ OnItsWay::Kept(_)) => sent,
            begun => panic!("it goes out and is kept: {begun:?}"),
        }
    }

    /// Begin a save the surface cannot show as waiting.
    fn outside(&self, task: &Task) -> OnItsWay {
        self.outside_from(&self.opened(&task.id), task)
    }

    fn outside_from(&self, before: &Task, task: &Task) -> OnItsWay {
        let next = Next::Edit(Box::new(task.clone()));
        self.operations
            .outside(ACC, LIST, &task.id, next, Some(before), SavedBy::You)
    }

    /// The save `sent` of `task` reaches the provider.
    async fn arrives(&self, task: Task, mut sent: OnItsWay) -> Task {
        let task = self.operations.brought_up(task, &mut sent).unwrap();
        let row = self.board.update_task(task).await.unwrap();
        let id = native_id(&row.id);
        let next = self.operations.saved(ACC, LIST, id, Some(&row), sent);
        if let Some(next) = next {
            self.operations.create(&*self.board, next).await;
        }
        row
    }

    /// The move `sent` made the copy of the task `id`, and its original went.
    fn moved(&self, id: &str, sent: OnItsWay) {
        drop(sent);
        self.operations.item_left::<Task>(ACC, LIST, id);
        let gone = self.operations.item_outside::<Task>(ACC, LIST, id, false);
        self.operations.item_saved::<Task>(&gone, None);
        self.operations.did(ACC, id, Turns::moved_away);
    }

    /// What becomes of a save that has its turn now.
    fn up(&self, task: &Task, sent: &mut OnItsWay) -> Result<Task, Stopped> {
        self.operations.brought_up(task.clone(), sent)
    }

    async fn refresh(&self) {
        crate::cache::refresh_tasks(&self.cache, &*self.board, ACC, LIST)
            .await
            .unwrap();
        self.board.asked();
    }

    /// The task repeats every week from now on.
    async fn repeats(&self, id: &str) {
        let weekly = cal_core::TaskRecurrence {
            frequency: cal_core::RecurrenceFrequency::Weekly,
            interval: 1,
            day_of_week: None,
            day_of_month: None,
            end: None,
            anchor: cal_core::RecurrenceAnchor::FromDate,
            placement: cal_core::RecurrencePlacement::Schedule,
            fixed_dates: None,
        };
        self.board.elsewhere(id, |t| t.recurrence = Some(weekly));
        self.refresh().await;
    }

    /// Hold the account for ten minutes, as a provider that named them does.
    fn hold(&self) {
        hold(&self.db);
    }

    fn let_go(&self) {
        crate::account_gate::AccountGates::new(self.db.clone())
            .succeeded(ACC, None, now_ms())
            .unwrap();
        assert!(self.cache.held(ACC, SyncScope::Tasks).is_none());
    }

    /// Every pause of Aperio's own is over.
    fn later(&self) {
        self.sql("UPDATE write_lanes SET not_before_ms = anchored_at_ms");
        self.sql("UPDATE write_operations SET not_before_ms = anchored_at_ms");
    }

    fn sql(&self, sql: &str) {
        self.db.with_conn(|c| c.execute(sql, [])).unwrap();
    }

    /// A change of `title` for a task the account has in another list, whose
    /// reads take as long as the test wants.
    fn waits_elsewhere(&self, title: &str) {
        let row = Task {
            list_id: "slow".into(),
            etag: Some("1".into()),
            ..task("t9")
        };
        self.board.rows.lock().unwrap().push(row.clone());
        let mut target = row.clone();
        target.title = title.into();
        let change = TaskChange::edit(row, target).unwrap();
        keep(&self.db, ACC, "slow", change);
    }

    /// Wait until `there`, for a moment.
    async fn until(&self, there: impl Fn(&Self) -> bool) {
        for _ in 0..200 {
            if there(self) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("it never came: {:?}", self.states());
    }

    async fn run(&self) {
        self.operations.run(Run::Due).await;
    }

    /// Every change in the journal, the oldest first.
    fn journal(&self) -> Vec<Operation> {
        let all = |c: &Connection| -> DbResult<Vec<Operation>> {
            let mut stmt = c.prepare("SELECT id FROM write_operations ORDER BY seq")?;
            let ids: Vec<String> = stmt
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            ids.iter()
                .map(|id| Ok(journal::get(c, id)?.unwrap()))
                .collect()
        };
        self.db.with_conn(all).unwrap()
    }

    fn states(&self) -> Vec<OperationState> {
        self.journal().into_iter().map(|op| op.state).collect()
    }

    /// Wait until every change stands at `state`.
    async fn stands(&self, state: OperationState) {
        self.until(|f| f.states().iter().all(|now| *now == state))
            .await;
    }

    fn lane(&self) -> journal::Lane {
        self.db.with_conn(|c| journal::lane(c, ACC)).unwrap()
    }
}

fn running(
    tmp: &TempDir,
    db: &DbHandle,
    cache: &Arc<CacheStore>,
    board: &Arc<Board>,
    told: &Arc<Told>,
) -> Arc<Operations> {
    let registry = AdapterRegistry::new(
        Arc::new(sample_plugins::with(&[sample_plugins::suite::linked])),
        Arc::new(sync_engine::test_support::FakeSecrets::default()),
    );
    registry.register_host_adapter(ACC, None, Some(Arc::clone(board) as Arc<dyn TasksFeature>));
    let observer = Arc::clone(told) as Arc<dyn CacheObserver>;
    Arc::new(Operations::new(
        Arc::new(registry),
        Arc::clone(cache),
        db.clone(),
        crate::write_fixture::event_log(tmp.path()),
        observer,
    ))
}

fn hold(db: &DbHandle) {
    let wait = Some(std::time::Duration::from_secs(600));
    let busy = Error::provider_busy_waiting(BusyDetail::TooManyRequests, BusyReach::Account, wait);
    crate::account_gate::AccountGates::new(db.clone())
        .note(ACC, None, &busy)
        .unwrap();
}

fn busy() -> Error {
    Error::provider_busy(BusyDetail::TooManyRequests, BusyReach::Account)
}

fn lost() -> Error {
    Error::Network("timed out".into())
}

fn done(task: &mut Task) {
    task.status = TaskStatus::Completed;
}

fn read_only() -> Error {
    Error::turned_down(403, "read only").unwrap()
}

/// A save goes out at once where nothing holds the account, and nothing says
/// that it waits, before its answer or after.
#[tokio::test]
async fn a_save_that_arrives_leaves_no_trace() {
    let f = Fixture::new().await;
    let task = f.edited("t1", |t| t.title = "Mine".into());
    let sent = f.kept(&task);
    assert_eq!(f.shown("t1").title, "Task t1", "not saved yet");
    assert_eq!(f.shown("t1").pending, None);
    let row = f.arrives(task, sent).await;
    assert_eq!(f.shown("t1"), row);
    assert_eq!(f.journal(), []);
    f.run().await;
    assert_eq!(f.board.asked(), ["save Mine"]);
}

/// The provider is busy without saying for how long: the save waits, its task
/// shows it, and it goes out by itself once Aperio's own pause is over, half a
/// minute at first.
#[tokio::test]
async fn a_save_that_meets_a_busy_provider_waits_and_arrives() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(busy()));
    let shown = f.save("t1", "Mine").await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    assert_eq!(shown, f.shown("t1"));
    assert_eq!(shown.title, "Mine");
    assert_eq!(f.shown("t2").pending, None);
    assert_eq!(f.cache.read_tasks(ACC, LIST).unwrap()[0].title, "Task t1");
    let pause = f.lane().pause.unwrap();
    assert_eq!(pause.not_before_ms - pause.anchored_at_ms, 30_000);
    assert_eq!(f.board.asked(), ["save Mine"]);

    f.run().await;
    assert_eq!(f.board.asked(), [""; 0], "still held");
    f.later();
    f.board
        .elsewhere("t1", |t| t.description = Some("theirs".into()));
    f.told.0.lock().unwrap().clear();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
    let row = f.board.row("t1");
    assert_eq!(row.description.as_deref(), Some("theirs"));
    assert_eq!(f.shown("t1"), row, "nothing waits any more");
    assert_eq!(f.states(), [OperationState::Landed]);
    assert_eq!(f.lane(), journal::Lane::default());
    assert!(!f.told.0.lock().unwrap().is_empty(), "the views hear of it");
}

/// While the account waits out a time its provider named, or a pause after it
/// was busy, a new save is kept without asking. One that failed for want of a
/// connection does not keep the next one from being tried.
#[tokio::test]
async fn a_new_save_waits_with_a_busy_account_only() {
    let f = Fixture::new().await;
    f.hold();
    let shown = f.save("t1", "Mine").await.unwrap();
    assert_eq!(shown.pending, Some(PendingMark::NotSent));
    f.run().await;
    assert_eq!(f.board.asked(), [""; 0]);
    f.let_go();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);

    f.board.answers(Answer::Fails(busy()));
    f.save("t1", "Again").await.unwrap();
    f.save("t2", "Two").await.unwrap();
    assert_eq!(f.board.asked(), ["save Again"], "the second was not tried");

    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(Error::unreached("no route")));
    f.save("t1", "Mine").await.unwrap();
    assert_eq!(f.lane().hold(), Some(cal_core::operation::Hold::Offline));
    f.save("t2", "Two").await.unwrap();
    assert_eq!(f.board.asked(), ["save Mine", "save Two"]);
    assert_eq!(f.lane(), journal::Lane::default(), "it is reachable again");
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
}

/// Without an answer nobody knows whether a save arrived: the list is read
/// first, and it goes out again only where it did not.
#[tokio::test]
async fn a_lost_answer_is_looked_up_first() {
    for arrived in [true, false] {
        let f = Fixture::new().await;
        f.board.answers(match arrived {
            true => Answer::Lost(lost()),
            false => Answer::Fails(lost()),
        });
        let shown = f.save("t1", "Mine").await.unwrap();
        assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
        assert_eq!(f.lane(), journal::Lane::default(), "only this one waits");
        f.run().await;
        assert_eq!(f.board.asked(), ["save Mine"], "it stands back itself");
        f.later();
        f.run().await;
        let asked: &[&str] = match arrived {
            true => &["read list-1"],
            false => &["read list-1", "save Mine"],
        };
        assert_eq!(f.board.asked(), asked, "{arrived}");
        assert_eq!(f.states(), [OperationState::Landed]);
        assert_eq!(f.shown("t1"), f.board.row("t1"));
    }
}

/// Somebody else changed the same field while your change waited: you decide.
#[tokio::test]
async fn a_change_of_the_same_field_is_asked_about() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.board.elsewhere("t1", |t| t.title = "Theirs".into());
    f.let_go();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1"], "nothing is overwritten");
    assert_eq!(f.states(), [OperationState::Question]);
    let shown = f.shown("t1");
    assert_eq!(shown.pending, Some(PendingMark::Question));
    assert_eq!(shown.title, "Mine");
    f.run().await;
    assert_eq!(f.board.asked(), [""; 0], "it waits for you");
}

/// What the provider turned away for good says so, and the task shows what the
/// provider holds, until a later save of the same field arrives.
#[tokio::test]
async fn a_refused_change_stays_until_a_later_one_covers_it() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.board.answers(Answer::Fails(read_only()));
    f.let_go();
    f.run().await;
    let shown = f.shown("t1");
    assert_eq!(shown.pending, Some(PendingMark::NotSaved));
    assert_eq!(shown.title, "Task t1");
    let refused = &f.journal()[0];
    assert_eq!(refused.state, OperationState::Refused);
    let error = refused.last_error.clone().unwrap();
    assert_eq!(error.class, cal_core::ErrorClass::Forbidden);
    assert_eq!(error.detail, "", "nothing of the answer is kept");

    let other = f.edited("t1", |t| t.description = Some("more".into()));
    let sent = f.kept(&other);
    f.arrives(other, sent).await;
    assert_eq!(f.shown("t1").pending, Some(PendingMark::NotSaved));
    f.save("t1", "Better").await.unwrap();
    assert_eq!(f.shown("t1").pending, None);
    assert_eq!(f.journal(), []);
}

/// A save the provider turns away while the editor is open fails as ever.
#[tokio::test]
async fn a_save_turned_away_at_once_fails() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(read_only()));
    let err = f.save("t1", "Mine").await.unwrap_err();
    assert_eq!(err.to_string(), read_only().to_string());
    assert_eq!(f.journal(), []);
    assert_eq!(f.shown("t1").pending, None);
}

/// Two saves of a task that wait are one change; taking the first back leaves
/// nothing to send.
#[tokio::test]
async fn a_later_save_joins_the_one_that_waits() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let again = f.edited("t1", |t| {
        t.title = "Better".into();
        t.description = Some("more".into());
    });
    let Begun::Waits(shown) = f.begin(&again) else {
        panic!("the first one waits");
    };
    assert_eq!(shown.description.as_deref(), Some("more"));
    assert_eq!(f.journal().len(), 1);
    f.save("t2", "Two").await.unwrap();
    f.save("t2", "Task t2").await.unwrap();
    assert_eq!(f.journal().len(), 1, "taken back");
    assert_eq!(f.shown("t2").pending, None);
    f.let_go();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Better"]);
    assert_eq!(f.board.row("t1").description.as_deref(), Some("more"));
}

/// A save made while another one of the same task is on its way comes after it,
/// and starts from what that one left at the provider.
#[tokio::test]
async fn a_save_waits_for_the_one_on_its_way() {
    let f = Fixture::new().await;
    let first = f.edited("t1", |t| t.title = "Mine".into());
    let sent = f.kept(&first);
    let mut second = first.clone();
    second.description = Some("more".into());
    let Begun::Waits(shown) = f.begin(&second) else {
        panic!("the first one is on its way");
    };
    assert_eq!(shown.title, "Mine");
    assert_eq!(shown.description.as_deref(), Some("more"));
    f.run().await;
    assert_eq!(f.board.asked(), [""; 0], "it comes after the first");

    f.arrives(first, sent).await;
    f.run().await;
    assert_eq!(f.board.asked(), ["save Mine", "read list-1", "save Mine"]);
    assert_eq!(f.board.row("t1").description.as_deref(), Some("more"));
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// The first one was turned away: the one after it goes out alone, without what
/// only the first one wanted.
#[tokio::test]
async fn a_save_goes_on_without_the_one_that_was_turned_away() {
    let f = Fixture::new().await;
    let first = f.edited("t1", |t| t.title = "Mine".into());
    let sent = f.kept(&first);
    let mut second = first.clone();
    second.description = Some("more".into());
    assert!(matches!(f.begin(&second), Begun::Waits(_)));
    assert_eq!(f.operations.failed(sent, &read_only()), None);
    f.run().await;
    let row = f.board.row("t1");
    assert_eq!(row.title, "Task t1");
    assert_eq!(row.description.as_deref(), Some("more"));
}

/// A save that cannot wait takes what was shown to wait along.
#[tokio::test]
async fn a_save_that_cannot_wait_takes_the_rest_along() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let done = f.edited("t1", done);
    let sent = f.outside(&done);
    f.let_go();
    let row = f.arrives(done, sent).await;
    assert_eq!(row.title, "Mine");
    assert_eq!(f.journal(), []);
    assert_eq!(f.shown("t1"), row);
}

/// A task that will be deleted stays in sight and says so (F1). Deleted there
/// already, the deletion is done.
#[tokio::test]
async fn a_deletion_waits_and_arrives() {
    for gone in [false, true] {
        let f = Fixture::new().await;
        f.hold();
        let Begun::Waits(shown) =
            f.operations
                .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You)
        else {
            panic!("the account is held");
        };
        assert_eq!(shown.pending, Some(PendingMark::Deleting));
        assert_eq!(f.shown("t1"), *shown);
        if gone {
            f.board.answers(Answer::Fails(Error::NotFound("t1".into())));
        }
        f.let_go();
        f.run().await;
        assert_eq!(f.board.asked(), ["read list-1", "delete t1"]);
        assert_eq!(f.states(), [OperationState::Landed]);
        let left = f.cache.shown_tasks(ACC, LIST).unwrap();
        assert_eq!(left.len(), 1, "{gone}");
    }
}

/// A task saved again stays, although nobody knows whether its deletion arrived:
/// that is looked up, not sent once more.
#[tokio::test]
async fn a_save_takes_an_unsure_deletion_back() {
    for arrived in [false, true] {
        for changed in [true, false] {
            let f = Fixture::new().await;
            f.hold();
            let begun = f
                .operations
                .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
            assert!(begun.waits().is_some());
            f.let_go();
            f.board.answers(match arrived {
                true => Answer::Lost(lost()),
                false => Answer::Fails(lost()),
            });
            f.run().await;
            assert_eq!(f.board.asked(), ["read list-1", "delete t1"]);
            assert!(f.journal()[0].unsure);
            let as_it_was = f.shown("t1").title;
            let title = if changed { "Mine" } else { &as_it_was };
            let shown = f.save("t1", title).await.unwrap();
            let mark = if changed {
                PendingMark::NotSent
            } else {
                PendingMark::Unconfirmed
            };
            assert_eq!(shown.pending, Some(mark));
            f.later();
            f.run().await;
            let mut asked = vec!["read list-1"];
            let left: &[OperationState] = match (arrived, changed) {
                // You are told that it is gone after all.
                (true, false) => &[OperationState::Landed],
                (true, true) => &[OperationState::Landed, OperationState::Refused],
                (false, false) => &[],
                (false, true) => {
                    asked.push("save Mine");
                    &[OperationState::Landed]
                }
            };
            assert_eq!(f.board.asked(), asked, "{arrived} {changed}");
            assert_eq!(f.states(), left, "{arrived} {changed}");
        }
    }
}

/// Saved again while its deletion is on its way, a task stays where that did not
/// arrive.
#[tokio::test]
async fn a_save_takes_a_failed_deletion_back() {
    // Without a connection it certainly did not arrive: nothing is left to look up.
    let nowhere = Error::unreached("no route");
    for (failed, unsure) in [(Some(lost()), true), (Some(nowhere), false), (None, true)] {
        for changed in [true, false] {
            let f = Fixture::new().await;
            let deletion = f
                .operations
                .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
            let Begun::Goes(deletion) = deletion else {
                panic!("nothing holds the account");
            };
            let as_it_was = f.shown("t1").title;
            let title = if changed { "Mine" } else { &as_it_was };
            f.save("t1", title).await.unwrap();
            assert_eq!(f.journal().len(), if changed { 2 } else { 1 });
            match &failed {
                Some(err) => {
                    let shown = f.operations.failed(deletion, err).unwrap();
                    let mark = match changed {
                        true => Some(PendingMark::NotSent),
                        false => unsure.then_some(PendingMark::Unconfirmed),
                    };
                    assert_eq!(shown.pending, mark, "{err} {changed}");
                }
                None => drop(deletion),
            }
            f.later();
            f.run().await;
            let asked: &[&str] = match (changed, unsure) {
                (true, _) => &["read list-1", "save Mine"],
                (false, true) => &["read list-1"],
                (false, false) => &[],
            };
            assert_eq!(f.board.asked(), asked, "{failed:?} {changed}");
            let left: &[OperationState] = if changed {
                &[OperationState::Landed]
            } else {
                &[]
            };
            assert_eq!(f.states(), left, "{failed:?} {changed}");
        }
    }
}

/// Deleted twice, a task is deleted once. Saved after that, it stays, whatever
/// came of the deletion so far.
#[tokio::test]
async fn a_save_takes_a_repeated_deletion_back() {
    for by_hand in [true, false] {
        for changed in [true, false] {
            let f = Fixture::new().await;
            f.hold();
            let mut sent = None;
            if by_hand {
                f.let_go();
            }
            match f
                .operations
                .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You)
            {
                Begun::Goes(deletion) => sent = Some(deletion),
                Begun::Over | Begun::Named(_) => panic!("it is no new task"),
                Begun::Waits(_) => {
                    f.let_go();
                    f.board.answers(Answer::Fails(lost()));
                    f.run().await;
                    f.board.asked();
                }
            }
            assert_eq!(sent.is_some(), by_hand);
            let again = f
                .operations
                .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
            let shown = again.waits().unwrap();
            assert_eq!(shown.pending, Some(PendingMark::Deleting));
            assert_eq!(f.journal().len(), 1);
            let title = if changed { "Mine" } else { "Task t1" };
            f.save("t1", title).await.unwrap();
            if let Some(deletion) = sent {
                let nowhere = Error::unreached("no route");
                let shown = f.operations.failed(deletion, &nowhere).unwrap();
                assert_eq!(shown.pending, changed.then_some(PendingMark::NotSent));
            }
            f.later();
            f.run().await;
            let asked: &[&str] = match (changed, by_hand) {
                (true, _) => &["read list-1", "save Mine"],
                (false, true) => &[],
                (false, false) => &["read list-1"],
            };
            assert_eq!(f.board.asked(), asked, "{by_hand} {changed}");
        }
    }
}

/// Deleted once more after it was saved, a task goes after all.
#[tokio::test]
async fn a_deletion_taken_back_is_wanted_again() {
    let f = Fixture::new().await;
    let begun = f
        .operations
        .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
    let Begun::Goes(deletion) = begun else {
        panic!("nothing holds the account");
    };
    f.save("t1", "Task t1").await.unwrap();
    assert!(f.journal()[0].taken_back);
    let again = f
        .operations
        .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
    assert_eq!(again.waits().unwrap().pending, Some(PendingMark::Deleting));
    let shown = f.operations.failed(deletion, &lost()).unwrap();
    assert_eq!(shown.pending, Some(PendingMark::Deleting));
    f.later();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "delete t1"]);
}

/// A deletion that comes before other changes is taken back by a save that joins
/// the last of them.
#[tokio::test]
async fn a_save_takes_back_what_was_deleted_before() {
    let f = Fixture::new().await;
    f.hold();
    let begun = f
        .operations
        .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
    assert!(begun.waits().is_some());
    f.let_go();
    f.board.answers(Answer::Fails(read_only()));
    f.run().await;
    f.board.asked();
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let deletion = f.journal()[0].id.clone();
    let nowhere = Error::unreached("no route");
    f.board.answers(Answer::Fails(nowhere));
    f.operations.retry(&deletion).await.unwrap();
    f.board.asked();
    assert_eq!(f.states(), [OperationState::Waiting; 2]);
    f.save("t1", "Better").await.unwrap();
    f.let_go();
    f.later();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Better"]);
}

/// A check-off outside the queue that fails changed nothing: the task is deleted
/// as you said before.
#[tokio::test]
async fn a_failed_check_off_leaves_a_deletion_alone() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    f.hold();
    let begun = f
        .operations
        .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
    assert!(begun.waits().is_some());
    f.let_go();
    f.board.answers(Answer::Fails(lost()));
    f.run().await;
    f.board.asked();
    let turn = f.outside(&f.edited("t1", done));
    let nowhere = Error::unreached("no route");
    assert_eq!(f.operations.failed(turn, &nowhere), None);
    assert_eq!(f.shown("t1").pending, Some(PendingMark::Deleting));
    f.later();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "delete t1"]);
}

/// Saved again, a task is not asked about any longer, although another save may
/// still take the question with it.
#[tokio::test]
async fn a_save_answers_whether_to_delete() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    f.hold();
    let begun = f
        .operations
        .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
    assert!(begun.waits().is_some());
    f.board.elsewhere("t1", |t| t.title = "Theirs".into());
    f.let_go();
    f.run().await;
    f.board.asked();
    assert_eq!(f.states(), [OperationState::Question]);
    let turn = f.outside(&f.edited("t1", done));
    f.save("t1", "Mine").await.unwrap();
    assert_eq!(f.shown("t1").pending, Some(PendingMark::NotSent));
    assert_eq!(f.operations.failed(turn, &read_only()), None);
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// Deleted again while another save may take the question along, the task is not
/// asked about any longer either, and once discarded nothing deletes it.
#[tokio::test]
async fn a_second_deletion_answers_whether_to_delete() {
    for discarded in [false, true] {
        let f = Fixture::new().await;
        f.repeats("t1").await;
        f.hold();
        let begun = f
            .operations
            .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
        assert!(begun.waits().is_some());
        f.board.elsewhere("t1", |t| t.title = "Theirs".into());
        f.let_go();
        f.run().await;
        f.board.asked();
        let turn = f.outside(&f.edited("t1", done));
        let again = f
            .operations
            .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
        assert_eq!(again.waits().unwrap().pending, Some(PendingMark::Deleting));
        assert_eq!(f.states(), [OperationState::Waiting; 2]);
        assert_eq!(f.operations.failed(turn, &read_only()), None);
        // One entry is left, for the deletion that counts.
        assert_eq!(f.states(), [OperationState::Waiting]);
        if discarded {
            assert!(f.operations.discard(&f.journal()[0].id).unwrap());
        }
        f.run().await;
        // Discarded, nothing is left to send.
        let sent = ["read list-1", "delete t1"];
        assert_eq!(f.board.asked(), &sent[..if discarded { 0 } else { 2 }]);
        if discarded {
            assert_eq!(f.shown("t1").pending, None);
        }
    }
}

/// Another save may take the deletion along, and it is taken back meanwhile. Once
/// that save failed, the next one takes the deletion's place, and goes out.
#[tokio::test]
async fn a_save_in_the_place_of_a_deletion_goes_out() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    f.hold();
    let begun = f
        .operations
        .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
    assert!(begun.waits().is_some());
    let turn = f.outside(&f.edited("t1", done));
    let as_it_was = f.shown("t1").title;
    f.save("t1", &as_it_was).await.unwrap();
    assert!(f.journal()[0].taken_back);
    let no_right = Error::Unsupported("no right".into());
    assert_eq!(f.operations.failed(turn, &no_right), None);
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
}

/// A deletion that was turned away and is tried anew goes out, although the task
/// was saved in between: what you said last counts.
#[tokio::test]
async fn a_deletion_tried_anew_is_sent() {
    let f = Fixture::new().await;
    f.hold();
    let begun = f
        .operations
        .begin(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
    assert!(begun.waits().is_some());
    f.let_go();
    f.board
        .answers(Answer::Fails(Error::Unsupported("no right".into())));
    f.run().await;
    assert_eq!(f.states(), [OperationState::Refused]);
    f.board.asked();
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    let deletion = f.journal()[0].id.clone();
    f.operations.retry(&deletion).await.unwrap();
    assert_eq!(f.board.asked(), ["read list-1", "delete t1"]);
}

/// Somebody else deleted the task a change waits for.
#[tokio::test]
async fn a_change_of_a_deleted_task_is_over() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.board.rows.lock().unwrap().retain(|row| row.id != "t1");
    f.let_go();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1"]);
    let op = &f.journal()[0];
    assert_eq!(op.state, OperationState::Refused);
    let class = op.last_error.as_ref().unwrap().class;
    assert_eq!(class, cal_core::ErrorClass::NotFound);
    assert_eq!(op.title, "Mine", "the list still names it");
}

/// Where somebody else was faster, their version is read and saved over in the
/// same run. A conflict over the very version just read is a refusal.
#[tokio::test]
async fn a_conflict_is_looked_up() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    f.board.answers(Answer::Overtaken);
    f.run().await;
    let twice = ["read list-1", "save Mine", "read list-1", "save Mine"];
    assert_eq!(f.board.asked(), twice);
    assert_eq!(f.states(), [OperationState::Landed]);
    let row = f.board.row("t1");
    assert_eq!(row.title, "Mine");
    assert_eq!(row.description.as_deref(), Some("theirs"));

    f.hold();
    f.save("t2", "Two").await.unwrap();
    f.let_go();
    f.board
        .answers(Answer::Fails(Error::Conflict("412".into())));
    f.run().await;
    let once = ["read list-1", "save Two", "read list-1"];
    assert_eq!(f.board.asked(), once);
    assert_eq!(f.states()[1], OperationState::Refused);
}

/// A list cannot be read: without a connection everything of the account waits;
/// gone, its changes are over; anything else, what waits in it stands back. A
/// sign-in may be wanted for that list alone, where you lost the right to it.
#[tokio::test]
async fn a_failed_read_says_what_waits() {
    let answers = [
        (Error::unreached("no route"), OperationState::Waiting, true),
        (
            Error::Authentication("403".into()),
            OperationState::Waiting,
            false,
        ),
        (
            Error::Protocol("HTTP 500".into()),
            OperationState::Waiting,
            false,
        ),
        (
            Error::NotFound("list".into()),
            OperationState::Refused,
            false,
        ),
    ];
    for (err, state, held) in answers {
        let f = Fixture::new().await;
        f.hold();
        f.save("t1", "Mine").await.unwrap();
        f.save("t2", "Two").await.unwrap();
        f.let_go();
        let said = err.to_string();
        f.board.reads.lock().unwrap().push_back(err);
        f.told.0.lock().unwrap().clear();
        f.run().await;
        assert_eq!(f.board.asked(), ["read list-1"], "{said}");
        assert_eq!(*f.told.0.lock().unwrap(), [LIST], "{said}");
        assert_eq!(f.states(), [state, state], "{said}");
        assert_eq!(f.lane().pause.is_some(), held, "{said}");
        for op in f.journal() {
            assert_eq!(op.pause.is_some(), !held && state.is_open(), "{said}");
            assert_eq!(op.last_error.is_some(), !held, "{said}");
        }
        f.run().await;
        assert_eq!(
            f.board.asked(),
            [""; 0],
            "{said}: not before the pause ends"
        );
    }
}

/// A list you may not read any more holds up what waits in it, not the rest of
/// the account.
#[tokio::test]
async fn a_list_that_cannot_be_read_does_not_hold_the_others() {
    let f = Fixture::new().await;
    let other = Task {
        list_id: "list-2".into(),
        etag: Some("1".into()),
        ..task("t3")
    };
    f.board.rows.lock().unwrap().push(other.clone());
    crate::cache::refresh_tasks(&f.cache, &*f.board, ACC, "list-2")
        .await
        .unwrap();
    f.board.asked();
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let change = TaskChange::edit(
        other.clone(),
        Task {
            title: "Three".into(),
            ..other
        },
    );
    keep(&f.db, ACC, "list-2", change.unwrap());
    f.save("t2", "Two").await.unwrap();
    f.let_go();
    let denied = || Error::Authentication("403".into());
    f.board.reads.lock().unwrap().push_back(denied());
    f.run().await;
    let asked = ["read list-1", "read list-2", "save Three"];
    assert_eq!(f.board.asked(), asked);
    // Asked for, it is read again, once.
    f.board.reads.lock().unwrap().push_back(denied());
    f.operations.run(Run::Account(ACC.into())).await;
    assert_eq!(f.board.asked(), ["read list-1"]);
}

/// One change after the other, each list read once; you may ask for an account
/// while it waits, and for one change alone.
#[tokio::test]
async fn a_run_you_ask_for_does_not_wait() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.save("t2", "Two").await.unwrap();
    let second = f.journal()[1].id.clone();
    f.operations.run(Run::Operation(second)).await;
    assert_eq!(f.board.asked(), ["read list-1", "save Two"]);
    f.save("t2", "Three").await.unwrap();
    f.operations.run(Run::Account(ACC.into())).await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine", "save Three"]);
    f.operations.run(Run::Account("gone".into())).await;

    // One that comes after another takes that one along, even where you stopped
    // the account. Asked for the account, the stop counts.
    f.let_go();
    f.board.answers(Answer::Fails(lost()));
    f.save("t1", "First").await.unwrap();
    f.save("t1", "Second").await.unwrap();
    f.sql("INSERT OR REPLACE INTO write_lanes (account_id, paused) VALUES ('acc-1', 1)");
    f.board.asked();
    f.operations.run(Run::Everything).await;
    assert_eq!(f.board.asked(), [""; 0]);
    let second = f.journal().pop().unwrap();
    assert!(second.after.is_some());
    f.operations.run(Run::Operation(second.id)).await;
    let both = ["read list-1", "save First", "save Second"];
    assert_eq!(f.board.asked(), both);
    assert!(f.lane().paused, "still yours to go on");
}

/// The provider stays busy: the first change that meets it ends the run, and
/// the pause doubles.
#[tokio::test]
async fn a_busy_answer_ends_the_run() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.save("t2", "Two").await.unwrap();
    f.let_go();
    for failures in 1..=3 {
        f.board.answers(Answer::Fails(busy()));
        f.run().await;
        assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
        let lane = f.lane();
        assert_eq!(lane.failures, failures);
        let pause = lane.pause.unwrap();
        let ms = pause.not_before_ms - pause.anchored_at_ms;
        assert_eq!(ms, 15_000 << failures);
        f.later();
    }
    // Asked for within a pause, one more failure does not make it longer.
    f.board.answers(Answer::Fails(busy()));
    f.run().await;
    f.board.answers(Answer::Fails(busy()));
    f.operations.run(Run::Account(ACC.into())).await;
    assert_eq!(f.lane().failures, 4);
}

/// A save outside the queue ends the changes its task was shown with. One made
/// while it was on its way stays, and starts from what it left there.
#[tokio::test]
async fn a_save_outside_the_queue_ends_what_it_took() {
    for later in [false, true] {
        let f = Fixture::new().await;
        f.repeats("t1").await;
        f.hold();
        f.save("t1", "Mine").await.unwrap();
        let turn = f.edited("t1", done);
        let sent = f.outside(&turn);
        if later {
            let more = f.edited("t1", |t| t.description = Some("more".into()));
            assert!(matches!(f.begin(&more), Begun::Waits(_)));
        }
        f.let_go();
        let row = f.arrives(turn, sent).await;
        assert_eq!(f.journal().len(), usize::from(later));
        let shown = f.shown("t1");
        assert_eq!(shown.status, TaskStatus::Completed);
        assert_eq!(shown.pending.is_some(), later);
        if !later {
            assert_eq!(shown, row);
            continue;
        }
        assert_eq!(shown.description.as_deref(), Some("more"));
        f.run().await;
        let row = f.board.row("t1");
        assert_eq!(row.description.as_deref(), Some("more"));
        assert_eq!(row.title, "Mine");
        assert_eq!(f.states(), [OperationState::Landed]);
    }
}

/// The change a save outside the queue took was sent as well, and another one
/// waits behind it: that one goes on alone.
#[tokio::test]
async fn what_waits_behind_a_change_that_was_taken_goes_on() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    f.board.answers(Answer::Fails(lost()));
    f.save("t1", "Mine").await.unwrap();
    let turn = f.edited("t1", done);
    let sent = f.outside(&turn);
    let more = f.edited("t1", |t| t.description = Some("more".into()));
    assert!(matches!(f.begin(&more), Begun::Waits(_)));
    assert!(f.journal()[1].after.is_some());
    f.arrives(turn, sent).await;
    let left = f.journal();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].after, None);
    f.run().await;
    let row = f.board.row("t1");
    assert_eq!(row.description.as_deref(), Some("more"));
}

/// What the provider turned away was not shown, so a save outside the queue
/// ends it only where it says something about the same fields, and a task that
/// goes to another list leaves it in the list of changes.
#[tokio::test]
async fn a_save_outside_the_queue_leaves_what_was_refused() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let refuse = |title: &'static str| {
        let f = &f;
        async move {
            f.hold();
            f.save("t1", title).await.unwrap();
            f.board.answers(Answer::Fails(read_only()));
            f.let_go();
            f.run().await;
        }
    };
    refuse("Mine").await;
    let turn = f.edited("t1", done);
    let sent = f.outside(&turn);
    f.arrives(turn, sent).await;
    assert_eq!(f.states(), [OperationState::Refused]);
    f.board.elsewhere("t1", |t| t.status = TaskStatus::Open);
    f.refresh().await;
    let turn = f.edited("t1", |t| {
        done(t);
        t.title = "Better".into();
    });
    let sent = f.outside(&turn);
    f.arrives(turn, sent).await;
    assert_eq!(f.journal(), []);

    refuse("Again").await;
    f.hold();
    let other = f.edited("t1", |t| t.description = Some("more".into()));
    assert!(matches!(f.begin(&other), Begun::Waits(_)));
    let task = f.edited("t1", |_| ());
    let mut moved = f.operations.moving(ACC, LIST, &task, &f.opened(&task.id));
    f.operations.brought_up(task, &mut moved).unwrap();
    drop(moved);
    f.operations.item_left::<Task>(ACC, LIST, "t1");
    assert_eq!(f.states(), [OperationState::Refused]);
}

/// The first change took a while, and somebody else changed what only the
/// second one touches: that is not overwritten.
#[tokio::test]
async fn a_second_change_sees_what_somebody_else_did_meanwhile() {
    let f = Fixture::new().await;
    let first = f.edited("t1", |t| t.title = "Mine".into());
    let sent = f.kept(&first);
    let mut second = first.clone();
    second.description = Some("more".into());
    assert!(matches!(f.begin(&second), Begun::Waits(_)));
    f.board.answers(Answer::Merged);
    let row = f.arrives(first, sent).await;
    assert_eq!(row.description.as_deref(), Some("theirs"));
    f.run().await;
    assert_eq!(f.states(), [OperationState::Question]);
    assert_eq!(f.board.row("t1"), row);
}

/// A provider with one date for each task gives a deadline back as the day. It
/// is kept that way, or the day it has would win over your deadline.
#[tokio::test]
async fn a_deadline_waits_as_the_one_date_the_provider_keeps() {
    let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 7, d);
    for (kind, one_date) in [("suite", true), ("server", false)] {
        let f = Fixture::new().await;
        f.sql(&format!("UPDATE accounts SET adapter_kind = '{kind}'"));
        f.hold();
        let due = f.edited("t1", |t| t.deadline_date = day(4));
        let Begun::Waits(shown) = f.begin(&due) else {
            panic!("the account is held");
        };
        let dates = match one_date {
            true => (day(4), None),
            false => (None, day(4)),
        };
        assert_eq!((shown.scheduled_date, shown.deadline_date), dates);
    }
}

/// Another server under the same account may have a task with the same id that
/// is somebody else's: you decide. The host's own bookkeeping, written anew
/// when you sign in again, says nothing about that.
#[tokio::test]
async fn a_change_asks_where_the_account_became_another() {
    let f = Fixture::new().await;
    let config = |config: &str| {
        let accounts = f.db.shared();
        AccountsRepo::new(&accounts)
            .set_config(ACC, config, None)
            .unwrap();
    };
    config(r#"{"server":"one","user":"me"}"#);
    f.refresh().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.save("t2", "Two").await.unwrap();
    let id = f.journal()[0].id.clone();
    config(r#"{"user":"me","server":"one","client_fingerprint":"new"}"#);
    f.operations.run(Run::Operation(id)).await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
    // It becomes another one while a run goes through its changes.
    f.save("t1", "Again").await.unwrap();
    let shared = f.db.shared();
    f.board.answers(Answer::Meanwhile(Box::new(move |_| {
        let config = r#"{"server":"two","user":"me"}"#;
        AccountsRepo::new(&shared)
            .set_config(ACC, config, None)
            .unwrap();
    })));
    f.sql("UPDATE write_operations SET seq = seq + 10 WHERE title = 'Two'");
    f.let_go();
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Again"]);
    let states = [
        OperationState::Landed,
        OperationState::Landed,
        OperationState::Question,
    ];
    assert_eq!(f.states(), states);
    f.refresh().await;
    assert_eq!(f.shown("t2").pending, Some(PendingMark::Question));
}

/// The version one before it left was never refused either.
#[tokio::test]
async fn a_change_behind_one_that_arrives_goes_over_its_version() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Lost(lost()));
    f.save("t1", "Mine").await.unwrap();
    let more = f.edited("t1", |t| t.description = Some("Later".into()));
    f.begin(&more).waits().unwrap();
    f.sql("UPDATE write_operations SET outdated = 1 WHERE after_id IS NOT NULL");
    f.later();
    f.run().await;
    assert_eq!(f.states(), [OperationState::Landed; 2]);
    let row = f.board.row("t1");
    let left = (row.title.as_str(), row.description.as_deref());
    assert_eq!(left, ("Mine", Some("Later")));
}

/// Changed again after a conflict, a change is new: the version it is made from
/// now was never refused.
#[tokio::test]
async fn a_change_you_edit_after_a_conflict_is_new() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.sql("UPDATE write_operations SET outdated = 1");
    f.board
        .elsewhere("t1", |t| t.description = Some("theirs".into()));
    f.refresh().await;
    f.save("t1", "Better").await.unwrap();
    assert!(!f.journal()[0].outdated);
    f.let_go();
    f.run().await;
    assert_eq!(f.board.row("t1").title, "Better");
}

/// A change saved in part and then turned away: the store does not have what
/// arrived, so the list is read again.
#[tokio::test]
async fn a_list_is_read_again_after_a_change_that_arrived_in_part() {
    for partly in [true, false] {
        let f = Fixture::new().await;
        f.hold();
        f.save("t1", "Mine").await.unwrap();
        f.let_go();
        let err = match partly {
            true => read_only().after_landed("assignees"),
            false => read_only(),
        };
        f.board.answers(Answer::Fails(err));
        f.run().await;
        assert_eq!(f.states(), [OperationState::Refused]);
        let state = f.cache.get_sync_state(ACC, SyncScope::Tasks, LIST);
        let read_at = state.unwrap().unwrap().last_refreshed_at;
        assert_eq!(read_at.is_none(), partly);
    }
}

/// Nobody waits any more for the answer to a request: it is looked up. One of
/// this Aperio's own that is still on its way is left alone, and one of another
/// that may still be.
#[tokio::test]
async fn a_request_nobody_waits_for_is_looked_up() {
    let f = Fixture::new().await;
    let task = f.edited("t1", |t| t.title = "Mine".into());
    let sent = f.kept(&task);
    f.run().await;
    assert_eq!(f.states(), [OperationState::Sending]);
    f.another().run(Run::Due).await;
    assert_eq!(f.states(), [OperationState::Sending], "it may still arrive");
    assert_eq!(f.shown("t1").pending, None);
    assert_eq!(f.board.asked(), [""; 0]);

    // The save ended without a word, as where its answer could not be stored.
    drop(sent);
    f.told.0.lock().unwrap().clear();
    f.board
        .reads
        .lock()
        .unwrap()
        .push_back(Error::unreached("no route"));
    f.run().await;
    assert_eq!(f.states(), [OperationState::Waiting]);
    assert_eq!(f.told.0.lock().unwrap()[0], LIST, "the task shows it now");
    assert_eq!(f.shown("t1").pending, Some(PendingMark::Unconfirmed));
    f.later();
    f.run().await;
    assert_eq!(f.board.row("t1").title, "Mine");
}

/// Another Aperio's request that is long overdue is looked up. Should its
/// answer come after all, that counts.
#[tokio::test]
async fn another_ones_overdue_request_is_looked_up() {
    for arrived in [true, false] {
        let f = Fixture::new().await;
        let task = f.edited("t1", |t| t.title = "Mine".into());
        let sent = f.kept(&task);
        let lasts = i64::try_from(journal::LEASE.as_millis()).unwrap();
        f.sql(&format!(
            "UPDATE write_operations SET changed_at_ms = changed_at_ms - {lasts}"
        ));
        let unread = Error::unreached("no route");
        f.board.reads.lock().unwrap().push_back(unread);
        f.another().run(Run::Due).await;
        assert_eq!(f.states(), [OperationState::Waiting]);
        if arrived {
            f.arrives(task, sent).await;
            assert_eq!(f.states(), [OperationState::Landed]);
            assert_eq!(f.shown("t1").pending, None);
        } else {
            // Not a failure to tell: the other one sees to it.
            let shown = f.operations.failed(sent, &read_only()).unwrap();
            assert_eq!(shown.pending, Some(PendingMark::Unconfirmed));
            assert_eq!(f.states(), [OperationState::Waiting]);
        }
    }
}

/// The clock was ahead when a pause began: set back, it holds once more for as
/// long, not until the clock is there again.
#[tokio::test]
async fn a_pause_ends_after_the_clock_was_set_back() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(busy()));
    f.save("t1", "Mine").await.unwrap();
    f.board.answers(Answer::Fails(lost()));
    f.sql("UPDATE write_lanes SET not_before_ms = anchored_at_ms");
    f.save("t2", "Two").await.unwrap();
    let hour = 3_600_000;
    for (table, held) in [("write_lanes", 30_000), ("write_operations", 30_000)] {
        f.sql(&format!(
            "UPDATE {table} SET anchored_at_ms = anchored_at_ms + {hour},
                    not_before_ms = anchored_at_ms + {hour} + {held}
              WHERE anchored_at_ms IS NOT NULL"
        ));
    }
    let before = now_ms();
    f.run().await;
    let ends = |pause: Option<GateEntry>| {
        let pause = pause.unwrap();
        assert!((before..before + 10_000).contains(&pause.anchored_at_ms));
        pause.not_before_ms - pause.anchored_at_ms
    };
    assert_eq!(ends(f.journal()[1].pause), 30_000);
}

/// Of two running Aperios on one database, one sends (F8). When it lets go the
/// other may; a request it left without an answer is looked up.
#[tokio::test]
async fn only_one_running_aperio_sends() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    let other = f.another();
    let sending = other.start().expect("nobody else sends");
    f.run().await;
    assert_eq!(f.board.asked(), [""; 0]);
    // It stopped in the middle of a request, a while ago.
    f.sql(
        "UPDATE write_operations
            SET state = 'sending', sent_by = 'other', changed_at_ms = changed_at_ms - 90000",
    );
    drop(sending);
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// A right to send that ran out, or whose end no clock could have set, is free.
#[test]
fn a_right_to_send_runs_out() {
    let db = DbHandle::open_in_memory().unwrap();
    let take = |holder: &str, now| {
        db.with_immediate_tx(|tx| journal::take_lease(tx, holder, now))
            .unwrap()
    };
    let lasts = i64::try_from(journal::LEASE.as_millis()).unwrap();
    assert!(take("a", 1_000));
    assert!(!take("b", 1_000 + lasts - 1));
    assert!(take("a", 2_000), "its own is renewed");
    assert!(take("b", 2_000 + lasts));
    assert!(take("a", 0), "the clock went back: b's end is too far away");
}

/// A change another build wrote in a form this one does not know is never sent,
/// keeps every word, and is yours to decide. A save beside it goes out as ever.
#[tokio::test]
async fn a_change_of_a_later_build_is_left_alone() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.sql("UPDATE write_operations SET version = 2, base_json = '{\"later\":1}'");
    f.let_go();
    f.run().await;
    assert_eq!(f.board.asked(), [""; 0]);
    let op = &f.journal()[0];
    assert_eq!((op.state, &op.change), (OperationState::Question, &None));
    assert_eq!(op.title, "Mine");
    assert_eq!(f.shown("t1").pending, Some(PendingMark::Question));
    assert_eq!(f.shown("t1").title, "Task t1");
    let task = f.edited("t1", |t| t.title = "New".into());
    let sent = f.outside(&task);
    f.arrives(task, sent).await;
    assert_eq!(f.journal().len(), 1);
    let base: String =
        f.db.with_conn(|c| c.query_row("SELECT base_json FROM write_operations", [], |r| r.get(0)))
            .unwrap();
    assert_eq!(base, "{\"later\":1}");
    // Deleted, the task has nothing left to want.
    let next = Next::Delete;
    let Begun::Goes(sent) = f
        .operations
        .begin(ACC, LIST, "t1", next, None, SavedBy::You)
    else {
        panic!("nothing holds it");
    };
    f.operations.saved(ACC, LIST, "t1", None, sent);
    assert_eq!(f.journal(), []);
}

/// A field name this build does not know would be sent as if you had not
/// changed it.
#[tokio::test]
async fn a_change_with_an_unknown_field_is_not_sent() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.sql("UPDATE write_operations SET fields_json = '[\"title\",\"mood\"]'");
    f.let_go();
    f.run().await;
    assert_eq!(f.board.asked(), [""; 0]);
    assert_eq!(f.journal()[0].change, None);
}

/// An account that goes takes nothing it had not sent with it: the list still
/// says what never arrived (E9).
#[tokio::test]
async fn an_account_that_goes_gives_its_changes_up() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(busy()));
    f.save("t1", "Mine").await.unwrap();
    let task = f.edited("t2", |t| t.title = "Two".into());
    f.later();
    let _sent = f.kept(&task);
    AccountsRepo::new(&f.db.shared()).delete(ACC).unwrap();
    let left = f.journal();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].state, OperationState::GivenUp);
    assert_eq!(left[0].title, "Mine");
    assert_eq!(left[0].account_name.as_deref(), Some("Work"));
    assert_eq!(f.lane(), journal::Lane::default());
    f.run().await;
    assert_eq!(f.board.asked(), ["save Mine"]);
    // Another device deleted the account too.
    use sync_engine::SyncStore;
    let adapter = Arc::new(adapter_local::LocalAdapter::new(f.db.shared()));
    let store = crate::event_log::DesktopSyncStore::new(f.db.shared(), adapter);
    store.delete_account(ACC).unwrap();
    assert_eq!(f.journal(), left);
}

/// An editor opened before a change of Aperio's own arrived holds the version
/// from before it: its save goes over the one that change made.
#[tokio::test]
async fn an_editor_from_before_an_own_change_saves_over_it() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let better = f.edited("t1", |t| t.title = "Better".into());
    f.let_go();
    f.run().await;
    assert_eq!(f.board.row("t1").etag.as_deref(), Some("2"));
    assert_eq!(better.etag.as_deref(), Some("1"));
    let mut sent = f.kept(&better);
    let over = f.up(&better, &mut sent).unwrap();
    assert_eq!(over.etag.as_deref(), Some("2"));
}

/// The list shows the old row while a save is on its way, and a second one is
/// made from that: it takes nothing of the first one back.
#[tokio::test]
async fn a_second_save_keeps_what_the_first_one_changed() {
    let f = Fixture::new().await;
    let first = f.edited("t1", |t| t.title = "Mine".into());
    let sent = f.kept(&first);
    let second = f.edited("t1", |t| t.description = Some("more".into()));
    assert_eq!(second.title, "Task t1", "not shown yet");
    let Begun::Waits(shown) = f.begin(&second) else {
        panic!("the first one is on its way");
    };
    assert_eq!(shown.title, "Mine");
    f.arrives(first, sent).await;
    f.run().await;
    let row = f.board.row("t1");
    assert_eq!(row.title, "Mine");
    assert_eq!(row.description.as_deref(), Some("more"));
}

/// The same where the second one cannot wait: it goes over what the first one
/// left, or leaves that waiting where it did not arrive.
#[tokio::test]
async fn a_save_outside_the_queue_leaves_what_it_did_not_show() {
    for arrives in [true, false] {
        let f = Fixture::new().await;
        f.repeats("t1").await;
        let first = f.edited("t1", |t| t.title = "Mine".into());
        let sent = f.kept(&first);
        let turn = f.edited("t1", done);
        assert_eq!(turn.title, "Task t1", "not shown yet");
        let second = f.outside(&turn);
        if arrives {
            f.arrives(first, sent).await;
        } else {
            assert!(f.operations.failed(sent, &lost()).is_some());
        }
        let row = f.arrives(turn, second).await;
        assert_eq!(row.status, TaskStatus::Completed);
        assert_eq!(row.title == "Mine", arrives);
        assert_eq!(f.states().len(), usize::from(!arrives));
        f.later();
        f.run().await;
        let row = f.board.row("t1");
        assert_eq!(row.title, "Mine");
        assert_eq!(row.status, TaskStatus::Completed);
    }
}

/// What it says about the same field is the later word.
#[tokio::test]
async fn a_save_outside_the_queue_decides_about_its_fields() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let first = f.edited("t1", |t| {
        t.title = "Mine".into();
        t.description = Some("more".into());
    });
    let sent = f.kept(&first);
    let turn = f.edited("t1", |t| {
        done(t);
        t.title = "Better".into();
    });
    let second = f.outside(&turn);
    assert!(f.operations.failed(sent, &lost()).is_some());
    f.arrives(turn, second).await;
    f.later();
    f.run().await;
    let row = f.board.row("t1");
    assert_eq!(row.title, "Better");
    assert_eq!(row.description.as_deref(), Some("more"));
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// Your change waits and somebody else changed the same: a save that cannot wait
/// does not answer that for you.
#[tokio::test]
async fn a_save_outside_the_queue_leaves_a_question_open() {
    for looked in [true, false] {
        let f = Fixture::new().await;
        f.repeats("t1").await;
        f.hold();
        f.save("t1", "Mine").await.unwrap();
        f.board.elsewhere("t1", |t| t.title = "Theirs".into());
        if looked {
            f.let_go();
            f.run().await;
        } else {
            f.refresh().await;
        }
        let turn = f.edited("t1", done);
        assert_eq!(turn.title, "Mine");
        let sent = f.outside(&turn);
        f.let_go();
        let row = f.arrives(turn, sent).await;
        assert_eq!(row.status, TaskStatus::Completed);
        assert_eq!(row.title, "Theirs", "{looked}");
        f.run().await;
        assert_eq!(f.states(), [OperationState::Question]);
        assert_eq!(f.shown("t1").title, "Mine");
        assert_eq!(f.board.row("t1").title, "Theirs");
    }
}

/// A change you take back while a save outside the queue carries it to the
/// provider: taking it back is a change of its own.
#[tokio::test]
async fn a_change_taken_back_while_it_is_carried_is_sent() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let turn = f.edited("t1", done);
    let sent = f.outside(&turn);
    f.save("t1", "Task t1").await.unwrap();
    assert_eq!(f.journal().len(), 2);
    let row = f.arrives(turn, sent).await;
    assert_eq!(row.title, "Mine");
    assert_eq!(f.shown("t1").title, "Task t1");
    f.let_go();
    f.run().await;
    assert_eq!(f.board.row("t1").title, "Task t1");
    // The save is over: from here on changes join again.
    f.hold();
    f.save("t2", "Two").await.unwrap();
    f.save("t2", "Task t2").await.unwrap();
    assert_eq!(f.states(), [OperationState::Landed]);
}

/// A save by hand that may have landed makes the list a run read unsure: what it
/// left there is not sent over.
#[tokio::test]
async fn a_run_reads_a_list_again_that_a_save_may_have_changed() {
    for landed in [true, false] {
        let f = Fixture::new().await;
        f.repeats("t2").await;
        let turn = f.edited("t2", done);
        let sent = f.outside(&turn);
        f.hold();
        f.save("t1", "One").await.unwrap();
        f.save("t2", "Two").await.unwrap();
        f.let_go();
        let operations = Arc::clone(&f.operations);
        f.board.answers(Answer::Meanwhile(Box::new(move |board| {
            let err = if landed {
                board.elsewhere("t2", done);
                lost()
            } else {
                read_only()
            };
            assert_eq!(operations.failed(sent, &err), None);
        })));
        f.run().await;
        let mut asked = vec!["read list-1", "save One", "read list-1", "save Two"];
        if !landed {
            asked.remove(2);
        }
        assert_eq!(f.board.asked(), asked);
        let row = f.board.row("t2");
        assert_eq!(row.title, "Two");
        assert_eq!(row.status == TaskStatus::Completed, landed);
    }
}

/// On another server the list may not be there: it is asked about without
/// reading it.
#[tokio::test]
async fn a_change_asks_about_another_account_before_its_list_is_read() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.sql(r#"UPDATE accounts SET config_json = '{"server":"two"}'"#);
    let gone = Error::NotFound("no such list".into());
    f.board.reads.lock().unwrap().push_back(gone);
    f.let_go();
    f.run().await;
    assert_eq!(f.board.asked(), [""; 0]);
    assert_eq!(f.states(), [OperationState::Question]);
}

/// With another server the rows of the one before go, or a change of them would
/// be sent to whatever has the same id there. Its own settings written anew
/// change nothing.
#[tokio::test]
async fn another_server_takes_the_rows_of_the_one_before_along() {
    use sync_engine::SyncStore;
    let f = Fixture::new().await;
    let shared = f.db.shared();
    let accounts = AccountsRepo::new(&shared);
    let rows = || f.cache.shown_tasks(ACC, LIST).unwrap().len();
    let by_hand = |config: &str| {
        accounts.set_config(ACC, config, None).unwrap();
    };
    by_hand(r#"{"server":"one"}"#);
    assert_eq!(rows(), 0);
    f.refresh().await;
    by_hand(r#"{"server":"one","client_source":"builtin"}"#);
    assert_eq!(rows(), 2);
    by_hand(r#"{"server":"two"}"#);
    assert_eq!(rows(), 0);
    let state = f.cache.get_sync_state(ACC, SyncScope::Tasks, LIST);
    assert!(state.unwrap().is_none(), "it is read anew");

    // Nor do the waits and failures of the server before hold it.
    f.refresh().await;
    f.hold();
    f.sql(
        "INSERT INTO write_lanes (account_id, paused, failures, not_before_ms, anchored_at_ms)
         VALUES ('acc-1', 1, 8, 9, 9)",
    );
    by_hand(r#"{"server":"two","client_source":"builtin"}"#);
    assert!(f.cache.held(ACC, SyncScope::Tasks).is_some());
    assert_eq!(f.lane().failures, 8);
    by_hand(r#"{"server":"three"}"#);
    assert!(f.cache.held(ACC, SyncScope::Tasks).is_none());
    let yours = journal::Lane {
        paused: true,
        ..journal::Lane::default()
    };
    assert_eq!(f.lane(), yours);
    by_hand(r#"{"server":"two"}"#);

    f.refresh().await;
    let adapter = Arc::new(adapter_local::LocalAdapter::new(f.db.shared()));
    let store = crate::event_log::DesktopSyncStore::new(f.db.shared(), adapter);
    for (config, left) in [(r#"{"server":"two"}"#, 2), (r#"{"server":"three"}"#, 0)] {
        let account = accounts.get(ACC).unwrap().unwrap();
        let received = sync_engine::SnapshotAccount {
            id: account.id,
            adapter_kind: account.adapter_kind.as_str().to_owned(),
            display_name: account.display_name,
            config_json: config.into(),
            created_at: account.created_at,
            updated_at: account.updated_at,
        };
        store.upsert_account(&received).unwrap();
        assert_eq!(rows(), left);
    }
}

/// The runner sends by itself: when a save waits, and when what held the
/// account is over.
#[tokio::test]
async fn the_runner_goes_on_by_itself() {
    let f = Fixture::new().await;
    f.hold();
    let runner = tokio::spawn(Arc::clone(&f.operations).keep_running());
    f.save("t1", "Mine").await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(f.board.asked(), [""; 0], "held");
    f.let_go();
    f.operations.look_again();
    f.stands(OperationState::Landed).await;
    runner.abort();
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
}

/// An account that takes its time holds no other one up, and what comes for it
/// meanwhile is looked at as soon as it is done.
#[tokio::test]
async fn a_slow_account_holds_nobody_up() {
    let f = Fixture::new().await;
    // The list that is read first cannot be, so nothing of it goes in this run.
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    f.waits_elsewhere("Slow");
    let unread = Error::Internal("unreadable".into());
    f.board.reads.lock().unwrap().push_back(unread);
    let slow = f.board.slow.lock().await;
    let runner = tokio::spawn(Arc::clone(&f.operations).keep_running());
    f.until(|f| f.board.asked.lock().unwrap().len() == 2).await;

    f.sql(
        "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
         SELECT 'other', adapter_kind, 'Other', config_json, created_at, updated_at
           FROM accounts WHERE id = 'acc-1'",
    );
    let quick = Arc::new(Board::default());
    let row = Task {
        etag: Some("1".into()),
        ..task("q1")
    };
    quick.rows.lock().unwrap().push(row.clone());
    let provider = Arc::clone(&quick) as Arc<dyn TasksFeature>;
    let registry = &f.operations.registry;
    registry.register_host_adapter("other", None, Some(provider));
    let mut target = row.clone();
    target.title = "Quick".into();
    keep(&f.db, "other", LIST, TaskChange::edit(row, target).unwrap());
    f.operations.look_again();
    f.until(|_| quick.asked.lock().unwrap().len() == 2).await;
    assert_eq!(quick.asked(), ["read list-1", "save Quick"]);

    // You save the one that could not go once more: it is due again.
    assert_eq!(f.board.asked(), ["read list-1", "read slow"]);
    f.save("t1", "Again").await.unwrap();
    drop(slow);
    f.stands(OperationState::Landed).await;
    runner.abort();
    assert_eq!(f.board.asked(), ["save Slow", "read list-1", "save Again"]);
}

/// The provider answered a run you asked for, though nothing was left to send:
/// what held the account is over, and the next save goes at once.
#[tokio::test]
async fn an_account_that_answers_is_not_held() {
    let f = Fixture::new().await;
    f.board.answers(Answer::Fails(busy()));
    f.save("t1", "Mine").await.unwrap();
    f.board.elsewhere("t1", |t| t.title = "Theirs".into());
    assert!(f.lane().keeps_saves(now_ms()));
    f.operations.run(Run::Everything).await;
    assert_eq!(f.states(), [OperationState::Question]);
    assert_eq!(f.lane(), journal::Lane::default());

    // Reads that work say nothing about saves that do not.
    f.board.answers(Answer::Fails(busy()));
    f.save("t2", "Two").await.unwrap();
    f.board.answers(Answer::Fails(busy()));
    f.later();
    f.run().await;
    assert_eq!(f.lane().failures, 2);
}

/// Switched off, or set up anew for another server while a run goes on, the
/// account gets nothing more through the adapter it had.
#[tokio::test]
async fn a_run_ends_with_the_adapter_it_has() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.save("t2", "Two").await.unwrap();
    f.let_go();
    let operations = Arc::clone(&f.operations);
    f.board.answers(Answer::Meanwhile(Box::new(move |_| {
        operations.registry.unregister(ACC);
    })));
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
    let states = [OperationState::Landed, OperationState::Waiting];
    assert_eq!(f.states(), states);

    // The row names another server already, and its adapter does not yet.
    let registry = &f.operations.registry;
    let provider = Arc::clone(&f.board) as Arc<dyn TasksFeature>;
    registry.register_host_adapter(ACC, None, Some(provider));
    registry.note_registered(ACC, "{}");
    f.sql("UPDATE accounts SET config_json = '{\"server\":\"two\"}'");
    f.run().await;
    assert_eq!(f.board.asked(), [""; 0]);
    assert_eq!(f.states(), states);
    registry.note_registered(ACC, r#"{"server":"two"}"#);
    f.run().await;
    let states = [OperationState::Landed, OperationState::Question];
    assert_eq!(f.states(), states);
}

/// What the adapter before still reads of a list is not kept.
#[tokio::test]
async fn a_list_read_by_the_adapter_before_is_not_kept() {
    let f = Fixture::new().await;
    f.hold();
    f.waits_elsewhere("Slow");
    f.let_go();
    let slow = f.board.slow.lock().await;
    let operations = Arc::clone(&f.operations);
    let run = tokio::spawn(async move { operations.run(Run::Due).await });
    f.until(|f| f.board.asked.lock().unwrap().len() == 1).await;
    f.operations.registry.unregister(ACC);
    f.cache.adapter_replaced(ACC, true);
    drop(slow);
    run.await.unwrap();
    assert_eq!(f.board.asked(), ["read slow"]);
    assert_eq!(f.cache.read_tasks(ACC, "slow").unwrap().len(), 0);
    assert_eq!(f.states(), [OperationState::Waiting]);
}

/// The sleep ends with the first pause that ends, a minute at most.
#[tokio::test]
async fn the_runner_sleeps_until_something_is_due() {
    let f = Fixture::new().await;
    let sleep = |at| f.operations.next_sleep(at).as_secs();
    assert_eq!(sleep(now_ms()), 600, "nothing waits");
    f.board.answers(Answer::Fails(busy()));
    f.save("t1", "Mine").await.unwrap();
    let anchor = f.lane().pause.unwrap().anchored_at_ms;
    assert_eq!(sleep(anchor), 30);
    assert_eq!(sleep(anchor + 20_000), 10);
    // It could not go although it was due: not at once again.
    assert_eq!(sleep(anchor + 40_000), 60);
    f.hold();
    assert_eq!(sleep(anchor), 60);
    f.sql("UPDATE write_operations SET state = 'question'");
    assert_eq!(sleep(now_ms()), 60, "the list says what holds the account");
    f.sql("UPDATE write_operations SET state = 'waiting'");
    f.sql("UPDATE write_lanes SET paused = 1");
    assert_eq!(sleep(now_ms()), 600, "yours to go on");
    // A request on its way may get lost.
    f.sql("UPDATE write_operations SET state = 'sending', sent_by = 'other'");
    assert_eq!(sleep(anchor), 60);
    // One that is due and could not go hides no other one's pause.
    f.sql(
        "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
         SELECT 'other', adapter_kind, 'Other', config_json, created_at, updated_at
           FROM accounts WHERE id = 'acc-1'",
    );
    let change = f.journal().pop().unwrap().change.unwrap();
    keep(&f.db, "other", LIST, change);
    f.let_go();
    f.sql("UPDATE write_operations SET state = 'waiting', sent_by = NULL");
    f.sql("UPDATE write_lanes SET paused = 0");
    assert_eq!(sleep(anchor + 20_000), 10);
    // What cannot be read may be due.
    f.sql("ALTER TABLE write_operations RENAME TO elsewhere");
    assert_eq!(sleep(anchor), 60);
}

/// Nor does one that is due and could not go hide another's beside it.
#[tokio::test]
async fn one_that_cannot_go_hides_no_others_pause() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.save("t2", "Two").await.unwrap();
    f.let_go();
    let now = now_ms();
    f.sql(&format!(
        "UPDATE write_operations SET anchored_at_ms = {now}, not_before_ms = {now} + 30000
          WHERE title = 'Two'"
    ));
    assert_eq!(f.operations.next_sleep(now).as_secs(), 30);
}

/// Only one change of a task is on its way at a time.
#[tokio::test]
async fn changes_of_a_task_take_turns() {
    let f = Fixture::new().await;
    let first = f.operations.turn(ACC, "t1").await;
    f.operations.turn(ACC, "t2").await;
    let second = f.operations.turn(ACC, "t1");
    tokio::pin!(second);
    let soon = std::time::Duration::from_millis(20);
    assert!(tokio::time::timeout(soon, &mut second).await.is_err());
    drop(first);
    tokio::time::timeout(soon * 50, second).await.unwrap();
}

/// A task that goes to another list takes all that waits for it along, shown or
/// not, and where somebody else changed the same it goes as you saw it: in the
/// other list there is nobody left to ask.
#[tokio::test]
async fn a_move_takes_all_that_waits_along() {
    let f = Fixture::new().await;
    let first = f.edited("t1", |t| t.title = "Mine".into());
    let sent = f.kept(&first);
    let moved = f.edited("t1", |t| {
        t.list_id = "list-2".into();
        t.section_id = Some("7".into());
    });
    let mut taken = f.operations.moving(ACC, LIST, &moved, &f.opened(&moved.id));
    assert!(f.operations.failed(sent, &lost()).is_some());
    // The section it goes to is the move's to say.
    f.board.elsewhere("t1", |t| t.section_id = Some("5".into()));
    f.refresh().await;
    let copy = f.operations.brought_up(moved, &mut taken).unwrap();
    assert_eq!(
        (copy.title.as_str(), copy.list_id.as_str()),
        ("Mine", "list-2")
    );
    assert_eq!(copy.section_id.as_deref(), Some("7"));
    f.moved("t1", taken);
    assert_eq!(f.journal(), []);

    f.save("t2", "Two").await.unwrap();
    f.board.asked();
    f.hold();
    f.save("t2", "Mine").await.unwrap();
    f.board.elsewhere("t2", |t| t.title = "Theirs".into());
    f.refresh().await;
    let moved = f.edited("t2", |t| t.list_id = "list-2".into());
    let mut taken = f.operations.moving(ACC, LIST, &moved, &f.opened(&moved.id));
    let copy = f.operations.brought_up(moved, &mut taken).unwrap();
    assert_eq!(copy.title, "Mine");
    // Nothing is left to change once the original is gone.
    f.moved("t2", taken);
    assert_eq!(f.journal(), []);
}

/// An editor opened before a change began to wait does not show it. Saved from
/// there, only what it changed itself is a wish: the change that waits stays,
/// whichever way the save goes.
#[tokio::test]
async fn an_editor_from_before_a_waiting_change_does_not_take_it_back() {
    let f = Fixture::new().await;
    let opened = f.edited("t1", |_| ());
    let mut save = opened.clone();
    save.priority = cal_core::TaskPriority::High;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    let Begun::Waits(shown) = f.begin_from(&opened, &save) else {
        panic!("it joins the one that waits");
    };
    assert_eq!(
        (shown.title.as_str(), shown.priority),
        ("Mine", cal_core::TaskPriority::High)
    );
    assert_eq!(f.journal().len(), 1);

    // The first answer was lost: it comes after that one, and says no more.
    f.let_go();
    f.refresh().await;
    let sent = f.kept(&f.edited("t2", |t| t.title = "Mine".into()));
    let opened = f.edited("t2", |_| ());
    f.operations.failed(sent, &lost()).unwrap();
    let mut save = opened.clone();
    save.priority = cal_core::TaskPriority::High;
    let begun = f.begin_from(&opened, &save);
    assert!(matches!(begun, Begun::Waits(_)));
    let next = f.journal().pop().unwrap().change.unwrap();
    assert_eq!(next.fields, [TaskField::Priority]);
    assert_eq!(next.target.unwrap().title, "Mine");

    // Outside the queue: what it did not show goes out by itself.
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let opened = f.edited("t1", |_| ());
    let sent = f.kept(&f.edited("t1", |t| t.title = "Mine".into()));
    f.operations.failed(sent, &busy()).unwrap();
    let mut turn = opened.clone();
    done(&mut turn);
    let sent = f.outside_from(&opened, &turn);
    let row = f.arrives(turn, sent).await;
    assert_eq!(row.status, TaskStatus::Completed);
    assert_eq!(f.shown("t1").title, "Mine");
}

/// Somebody else changed the task since the editor opened: what the save leaves
/// alone stays theirs, and a field both changed is for the provider to judge.
#[tokio::test]
async fn an_editor_from_before_somebody_elses_change_keeps_theirs() {
    for theirs in [TaskField::Description, TaskField::Title] {
        let f = Fixture::new().await;
        let opened = f.edited("t1", |_| ());
        let mut save = opened.clone();
        save.title = "Mine".into();
        f.board.elsewhere("t1", |t| match theirs {
            TaskField::Title => t.title = "Theirs".into(),
            _ => t.description = Some("theirs".into()),
        });
        f.refresh().await;
        let Begun::Goes(mut sent) = f.begin_from(&opened, &save) else {
            panic!("nothing holds it");
        };
        let up = f.operations.brought_up(save, &mut sent).unwrap();
        let kept = matches!(sent, OnItsWay::Kept(_));
        let answer = f.board.update_task(up).await;
        if theirs == TaskField::Title {
            assert!(!kept);
            assert!(matches!(answer, Err(Error::Conflict(_))));
        } else {
            assert!(kept);
            assert_eq!(answer.unwrap().description.as_deref(), Some("theirs"));
        }
    }
}

/// A save that can wait, made while one outside the queue is on its way, takes
/// nothing back of what that one changes.
#[tokio::test]
async fn a_kept_save_leaves_what_the_one_before_it_changed() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let turn = f.edited("t1", done);
    let first = f.outside(&turn);
    let mut second = f.edited("t1", |t| t.title = "Mine".into());
    let mut sent = f.kept(&second);
    f.arrives(turn, first).await;
    second = f.operations.brought_up(second, &mut sent).unwrap();
    assert_eq!(second.status, TaskStatus::Completed);
    assert_eq!(second.title, "Mine");
    // It is kept as it goes out.
    f.operations.failed(sent, &busy()).unwrap();
    let kept = f.journal().pop().unwrap().change.unwrap();
    assert_eq!(kept.fields, [TaskField::Title]);
    assert_eq!(kept.base.status, TaskStatus::Completed);
}

/// Where somebody else changed the same field while a save waited for its turn,
/// the journal keeps what it was made from: held then, it asks.
#[tokio::test]
async fn a_kept_save_still_sees_what_somebody_else_changed() {
    let f = Fixture::new().await;
    let save = f.edited("t1", |t| t.title = "Mine".into());
    let mut sent = f.kept(&save);
    f.board.elsewhere("t1", |t| t.title = "Theirs".into());
    f.refresh().await;
    let up = f.operations.brought_up(save, &mut sent).unwrap();
    assert_eq!(up.etag.as_deref(), Some("1"));
    f.operations.failed(sent, &busy()).unwrap();
    f.operations.run(Run::Everything).await;
    assert_eq!(f.states(), [OperationState::Question]);
}

/// What came between a move and its turn goes along with it.
#[tokio::test]
async fn a_change_made_before_a_move_has_its_turn_goes_along() {
    let f = Fixture::new().await;
    let sent = f.kept(&f.edited("t1", |t| t.title = "First".into()));
    let moved = f.edited("t1", |t| t.list_id = "list-2".into());
    let mut taken = f.operations.moving(ACC, LIST, &moved, &f.opened(&moved.id));
    f.operations.failed(sent, &lost()).unwrap();
    f.hold();
    f.save("t1", "Second").await.unwrap();
    let copy = f.operations.brought_up(moved, &mut taken).unwrap();
    assert_eq!(copy.title, "Second");
    f.moved("t1", taken);
    assert_eq!(f.journal(), []);
}

/// A change made for another account under the same row stays out of a save by
/// hand: it is neither sent there nor ended, and no save joins it.
#[tokio::test]
async fn a_save_leaves_the_change_of_another_account_alone() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    f.sql("UPDATE write_operations SET made_for = 'another'");
    let turn = f.edited("t1", done);
    let row = f.arrives(turn.clone(), f.outside(&turn)).await;
    assert_eq!(row.title, "Task t1");
    assert_eq!(f.journal().len(), 1);
    let save = f.edited("t1", |t| t.priority = cal_core::TaskPriority::High);
    f.outside(&save);
    let deleted = f
        .operations
        .outside(ACC, LIST, "t1", Next::Delete, None, SavedBy::You);
    f.operations.saved(ACC, LIST, "t1", None, deleted);
    assert_eq!(f.journal().len(), 1);
}

/// A turn that is over is not completed again; a move of a task that is gone
/// makes no second copy.
#[tokio::test]
async fn nothing_is_sent_for_what_is_over() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let turn = f.edited("t1", done);
    let (first, mut second) = (f.outside(&turn), f.outside(&turn));
    let mut titled = turn.clone();
    titled.title = "Mine".into();
    let mut third = f.outside(&titled);
    f.arrives(turn.clone(), first).await;
    match f.operations.brought_up(turn, &mut second) {
        Err(Stopped::Done(shown)) => assert_eq!(*shown, f.shown("t1")),
        up => panic!("{up:?}"),
    }
    // It wanted more than that.
    let up = f.operations.brought_up(titled, &mut third);
    assert!(is_conflict(&up), "{up:?}");

    let moved = f.edited("t2", |t| t.list_id = "list-2".into());
    let first = f.operations.moving(ACC, LIST, &moved, &f.opened(&moved.id));
    let mut second = f.operations.moving(ACC, LIST, &moved, &f.opened(&moved.id));
    f.moved("t2", first);
    let up = f.operations.brought_up(moved.clone(), &mut second);
    assert!(matches!(up, Err(Stopped::Fails(Error::NotFound(_)))));
    // Nor from a list that was not read since.
    let mut late = f.operations.moving(ACC, LIST, &moved, &f.opened(&moved.id));
    let up = f.operations.brought_up(moved.clone(), &mut late);
    assert!(matches!(up, Err(Stopped::Fails(Error::NotFound(_)))));
    // Deleted elsewhere while its move waited, it does not come back.
    let gone = f.edited("t1", |t| t.list_id = "list-2".into());
    let mut waited = f.operations.moving(ACC, LIST, &gone, &f.opened(&gone.id));
    f.board.rows.lock().unwrap().retain(|row| row.id != "t1");
    f.refresh().await;
    let up = f.operations.brought_up(gone, &mut waited);
    assert!(matches!(up, Err(Stopped::Fails(Error::NotFound(_)))));
    // One the store never had goes as it is.
    let never = Task {
        id: "t7".into(),
        ..moved
    };
    let mut unknown = f.operations.moving(ACC, LIST, &never, &never);
    assert!(f.operations.brought_up(never, &mut unknown).is_ok());
}

fn is_conflict(up: &Result<Task, Stopped>) -> bool {
    matches!(up, Err(Stopped::Fails(Error::Conflict(_))))
}

fn day(d: u32) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::from_ymd_opt(2026, 7, d)
}

/// Moved to another day, or begun, while the box was ticked: the turn is the same
/// one, and it is completed there.
#[tokio::test]
async fn a_check_off_goes_out_over_your_own_change() {
    for begun in [false, true] {
        let f = Fixture::new().await;
        f.repeats("t1").await;
        let first = f.edited("t1", |t| match begun {
            true => t.status = TaskStatus::InProgress,
            false => t.scheduled_date = day(5),
        });
        let (moved, turn) = (f.kept(&first), f.edited("t1", done));
        let mut ticked = f.outside(&turn);
        f.arrives(first, moved).await;
        let up = f.up(&turn, &mut ticked).unwrap();
        assert_eq!(up.status, TaskStatus::Completed);
        assert_eq!(up.scheduled_date, day(5).filter(|_| !begun));
    }

    // What waited and was sent by the runner is your own change too.
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let turn = f.edited("t1", done);
    let mut ticked = f.outside(&turn);
    f.hold();
    let moved = f.edited("t1", |t| t.scheduled_date = day(5));
    assert!(matches!(f.begin(&moved), Begun::Waits(_)));
    f.let_go();
    f.run().await;
    assert_eq!(f.up(&turn, &mut ticked).unwrap().scheduled_date, day(5));
}

/// The task is on another day, and nobody here put it there: it may be the next
/// turn. You are told, and nothing is completed.
#[tokio::test]
async fn a_check_off_of_a_task_somebody_else_moved_is_not_sent() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let turn = f.edited("t1", done);
    let mut ticked = f.outside(&turn);
    f.board.elsewhere("t1", |t| t.scheduled_date = day(5));
    f.refresh().await;
    let up = f.up(&turn, &mut ticked);
    assert!(is_conflict(&up), "{up:?}");
}

/// With "assign to me" on, a check-off names you as well. The second press finds
/// you there, so nothing is missing.
#[tokio::test]
async fn a_second_press_that_wants_nothing_more_is_done() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let me = cal_core::TaskUser {
        id: "me".into(),
        ..serde_json::from_str(r#"{"id":"me","username":"me","name":"Me","email":null}"#).unwrap()
    };
    let turn = f.edited("t1", |t| {
        done(t);
        t.assignees = vec![me];
    });
    let (first, mut second) = (f.outside(&turn), f.outside(&turn));
    f.arrives(turn.clone(), first).await;
    assert!(matches!(f.up(&turn, &mut second), Err(Stopped::Done(_))));
}

/// Nobody knows whether the save before arrived: a second one behind it would
/// complete the next turn, or make a second copy.
#[tokio::test]
async fn nothing_follows_a_save_that_may_have_arrived() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let turn = f.edited("t1", done);
    let titled = f.edited("t1", |t| t.title = "Mine".into());
    let (first, mut second) = (f.outside(&turn), f.outside(&turn));
    let mut kept = f.kept(&titled);
    assert!(f.operations.failed(first, &lost()).is_none());
    let up = f.up(&turn, &mut second);
    assert!(is_conflict(&up), "{up:?}");
    // One that can wait does, until its list was read.
    let Err(Stopped::Done(shown)) = f.up(&titled, &mut kept) else {
        panic!("it waits");
    };
    assert_eq!(
        (shown.title.as_str(), shown.pending),
        ("Mine", Some(PendingMark::Unconfirmed))
    );
    drop(kept);
    f.board.elsewhere("t1", |t| t.scheduled_date = day(10));
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1", "save Mine"]);
    assert_eq!(f.board.row("t1").scheduled_date, day(10));
    // Pressed again once you were told, it goes: that is your word on it.
    let turn = f.edited("t1", done);
    f.up(&turn, &mut f.outside(&turn)).unwrap();
    // What was turned away says nothing.
    let (first, mut second) = (f.outside(&turn), f.outside(&turn));
    f.operations.failed(first, &busy());
    f.up(&turn, &mut second).unwrap();
    // A title may be lost: it completes no turn.
    let titled = f.edited("t1", |t| t.title = "Again".into());
    let first = f.operations.outside(
        ACC,
        LIST,
        "t1",
        Next::Edit(Box::new(titled)),
        Some(&f.opened("t1")),
        SavedBy::You,
    );
    let mut second = f.outside(&turn);
    f.operations.failed(first, &lost());
    f.up(&turn, &mut second).unwrap();

    let moved = f.edited("t2", |t| t.list_id = "list-2".into());
    let moving = || f.operations.moving(ACC, LIST, &moved, &f.opened(&moved.id));
    let (first, mut second) = (moving(), moving());
    f.operations.failed(first, &busy());
    f.up(&moved, &mut second).unwrap();
    // The copy stands, whatever kept the original here.
    let (first, mut second) = (moving(), moving());
    drop(first);
    f.operations.did(ACC, "t2", Turns::lost);
    let up = f.up(&moved, &mut second);
    assert!(is_conflict(&up), "{up:?}");
}

/// Somebody took the repeat away since the editor opened: your check-off is one
/// like any other, may wait, and brings no repeat back.
#[tokio::test]
async fn a_kept_check_off_does_not_bring_the_repeat_back() {
    let f = Fixture::new().await;
    f.repeats("t1").await;
    let opened = f.edited("t1", |_| ());
    let mut turn = opened.clone();
    done(&mut turn);
    f.board.elsewhere("t1", |t| {
        t.recurrence = None;
        t.scheduled_date = day(5);
    });
    f.refresh().await;
    let Begun::Goes(mut sent) = f.begin_from(&opened, &turn) else {
        panic!("nothing holds it");
    };
    assert!(matches!(sent, OnItsWay::Kept(_)));
    let up = f.up(&turn, &mut sent).unwrap();
    assert_eq!((up.status, up.recurrence), (TaskStatus::Completed, None));
    assert_eq!(up.scheduled_date, day(5));
}

/// Half of what only fits together went away while a save that can wait came to
/// its turn: the provider's copy decides, and the old one is not sent.
#[tokio::test]
async fn a_kept_save_that_does_not_fit_any_more_waits() {
    let f = Fixture::new().await;
    f.board.elsewhere("t1", |t| t.scheduled_date = day(5));
    f.refresh().await;
    let nine = chrono::NaiveTime::from_hms_opt(9, 0, 0);
    let timed = f.edited("t1", |t| t.scheduled_time = nine);
    let mut sent = f.kept(&timed);
    f.board.elsewhere("t1", |t| t.scheduled_date = None);
    f.refresh().await;
    let up = f.up(&timed, &mut sent);
    assert!(matches!(up, Err(Stopped::Done(_))), "{up:?}");
    drop(sent);
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1"]);
    assert_eq!(f.states(), [OperationState::Question]);
}

/// The one date a provider keeps is the one you set, also over a day somebody
/// else gave the task meanwhile.
#[tokio::test]
async fn a_deadline_goes_out_as_the_one_date_the_provider_keeps() {
    for before in [false, true] {
        let f = Fixture::new().await;
        f.sql("UPDATE accounts SET adapter_kind = 'suite'");
        let opened = f.edited("t1", |_| ());
        let due = f.edited("t1", |t| t.deadline_date = day(4));
        let kept = (!before).then(|| f.kept(&due));
        f.board.elsewhere("t1", |t| t.scheduled_date = day(1));
        f.refresh().await;
        let mut sent = kept.unwrap_or_else(|| match f.begin_from(&opened, &due) {
            Begun::Goes(sent @ OnItsWay::Outside(_)) => sent,
            begun => panic!("both gave it a day: {begun:?}"),
        });
        let up = f.up(&due, &mut sent).unwrap();
        assert_eq!((up.scheduled_date, up.deadline_date), (day(4), None));
        // Another list may keep both.
        let mut moved = due;
        (moved.scheduled_date, moved.list_id) = (day(2), "list-2".into());
        let mut taken = f.operations.moving(ACC, LIST, &moved, &opened);
        let up = f.up(&moved, &mut taken).unwrap();
        assert_eq!((up.scheduled_date, up.deadline_date), (day(2), day(4)));
    }
}

/// The answer to a save the server before got is not the new one's task.
#[tokio::test]
async fn an_answer_of_the_server_before_is_not_kept() {
    let two = r#"{"server":"two"}"#;
    let becomes_another = |db: &DbHandle| {
        AccountsRepo::new(&db.shared())
            .set_config(ACC, two, None)
            .unwrap();
    };
    for waits in [false, true] {
        let f = Fixture::new().await;
        let save = f.edited("t1", |t| t.title = "Mine".into());
        let other = f.edited("t1", |t| t.title = "Another".into());
        let new_rows = [other.clone(), f.edited("t2", |_| ())];
        if waits {
            f.hold();
            f.save("t1", "Mine").await.unwrap();
            f.let_go();
            let (db, cache) = (f.db.clone(), Arc::clone(&f.cache));
            f.board.answers(Answer::Meanwhile(Box::new(move |_| {
                becomes_another(&db);
                cache.replace_list_tasks(ACC, LIST, &new_rows).unwrap();
            })));
            f.run().await;
        } else {
            let next = Next::Edit(Box::new(save.clone()));
            let sent =
                f.operations
                    .outside(ACC, LIST, "t1", next, Some(&f.opened("t1")), SavedBy::You);
            let kept = f.kept(&save);
            becomes_another(&f.db);
            f.cache.replace_list_tasks(ACC, LIST, &new_rows).unwrap();
            f.operations.saved(ACC, LIST, "t1", Some(&save), sent);
            f.operations.saved(ACC, LIST, "t1", Some(&save), kept);
        }
        assert_eq!(f.shown("t1").title, "Another");
        assert!(f.states().iter().all(|state| !state.is_open()));
    }
}

/// What the server before said to a save holds no lane of the new one, and the
/// save goes there only when you say so.
#[tokio::test]
async fn a_failure_at_the_server_before_asks() {
    for err in [busy(), lost()] {
        let f = Fixture::new().await;
        let sent = f.kept(&f.edited("t1", |t| t.title = "Mine".into()));
        AccountsRepo::new(&f.db.shared())
            .set_config(ACC, r#"{"server":"two"}"#, None)
            .unwrap();
        // The rows of that server are gone, so there is none to show it on.
        assert!(f.operations.failed(sent, &err).is_none(), "{err}");
        assert_eq!(f.states(), [OperationState::Question], "{err}");
        assert!(f.lane().pause.is_none(), "{err}");
    }
}

/// A task its list was not read with yet may go by another id there: no row is kept under
/// this one. Where the list was read while the save was on its way, the row has the answer.
#[tokio::test]
async fn an_answer_makes_no_row_of_its_own() {
    for was_read in [false, true] {
        let f = Fixture::new().await;
        let new = Task {
            id: "new".into(),
            ..f.opened("t1")
        };
        let save = Task {
            title: "Mine".into(),
            ..new.clone()
        };
        let next = Next::Edit(Box::new(save.clone()));
        let sent = f
            .operations
            .outside(ACC, LIST, "new", next, Some(&new), SavedBy::You);
        if was_read {
            f.cache.replace_list_tasks(ACC, LIST, &[new]).unwrap();
        }
        f.operations.saved(ACC, LIST, "new", Some(&save), sent);
        let rows = f.cache.read_tasks(ACC, LIST).unwrap();
        let row = rows.iter().find(|row| row.id == "new");
        let expected = was_read.then_some("Mine");
        assert_eq!(row.map(|row| &*row.title), expected);
    }
}

/// Where the store could not be read as a save by hand began, its answer is the
/// task all the same, and what waits stays.
#[tokio::test]
async fn an_answer_is_kept_though_the_store_was_unreadable() {
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    let save = f.edited("t1", |t| t.description = Some("by hand".into()));
    f.sql("ALTER TABLE write_operations RENAME TO elsewhere");
    let next = Next::Edit(Box::new(save.clone()));
    let sent = f
        .operations
        .outside(ACC, LIST, "t1", next, Some(&f.opened("t1")), SavedBy::You);
    f.sql("ALTER TABLE elsewhere RENAME TO write_operations");
    f.operations.saved(ACC, LIST, "t1", Some(&save), sent);
    assert_eq!(f.shown("t1").description.as_deref(), Some("by hand"));
    assert_eq!(f.states(), [OperationState::Waiting]);
}

/// Two accounts that have to wait do not keep each other awake.
#[tokio::test]
async fn accounts_that_have_to_wait_let_the_runner_sleep() {
    let f = Fixture::new().await;
    f.sql(
        "INSERT INTO accounts (id, adapter_kind, display_name, config_json, created_at, updated_at)
         SELECT 'other', adapter_kind, 'Other', config_json, created_at, updated_at
           FROM accounts WHERE id = 'acc-1'",
    );
    let row = f.edited("t1", |_| ());
    for account in [ACC, "other"] {
        let mut target = row.clone();
        target.title = "Mine".into();
        keep(
            &f.db,
            account,
            LIST,
            TaskChange::edit(row.clone(), target).unwrap(),
        );
    }
    f.sql(
        "INSERT INTO write_lanes (account_id, paused, failures)
         VALUES ('acc-1', 1, 0), ('other', 1, 0)",
    );
    f.operations.look_again();
    let runner = tokio::spawn(Arc::clone(&f.operations).keep_running());
    let pause = || tokio::time::sleep(std::time::Duration::from_millis(100));
    pause().await;
    let changes = || {
        f.db.with_conn(|c| c.query_row("SELECT total_changes()", [], |r| r.get::<_, i64>(0)))
            .unwrap()
    };
    let before = changes();
    pause().await;
    assert_eq!(changes(), before, "nothing is written while they wait");
    runner.abort();
    assert_eq!(f.board.asked(), [""; 0]);
}

/// You stop the account, or a save by hand meets a busy provider, while a run
/// reads the list: nothing more goes out, and the pause stays.
#[tokio::test]
async fn a_run_heeds_what_holds_the_account_since() {
    // Stopped by you.
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    let stop = "INSERT INTO write_lanes (account_id, paused, failures) VALUES ('acc-1', 1, 0)";
    let db = f.db.clone();
    *f.board.when_read.lock().unwrap() = Some(Box::new(move || {
        db.with_conn(|c| c.execute(stop, [])).unwrap();
    }));
    f.operations.run(Run::Everything).await;
    assert_eq!(f.board.asked(), ["read list-1"]);
    assert_eq!(f.states(), [OperationState::Waiting]);
    // Asked for by itself it goes all the same.
    let id = f.journal().pop().unwrap().id;
    f.operations.run(Run::Operation(id)).await;
    assert_eq!(f.states(), [OperationState::Landed]);

    // Held by a busy provider, though the list was read and nothing was left of
    // the change that waited.
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    f.board.elsewhere("t1", |t| t.title = "Mine".into());
    let by_hand = f.kept(&f.edited("t2", |t| t.title = "Two".into()));
    let operations = Arc::clone(&f.operations);
    *f.board.when_read.lock().unwrap() = Some(Box::new(move || {
        operations.failed(by_hand, &busy()).unwrap();
    }));
    f.run().await;
    assert_eq!(f.board.asked(), ["read list-1"]);
    assert_eq!(f.lane().failures, 1);
    assert!(f.lane().keeps_saves(now_ms()));

    // Its provider named a wait, to whoever asked it something.
    for (run, saves) in [(Run::Due, false), (Run::Everything, true)] {
        let f = Fixture::new().await;
        f.hold();
        f.save("t1", "Mine").await.unwrap();
        f.let_go();
        let db = f.db.clone();
        *f.board.when_read.lock().unwrap() = Some(Box::new(move || hold(&db)));
        f.operations.run(run).await;
        assert_eq!(f.board.asked().len(), 1 + usize::from(saves));
    }
    // The same while it waited for its turn.
    let f = Fixture::new().await;
    f.hold();
    f.save("t1", "Mine").await.unwrap();
    f.let_go();
    let turn = f.operations.turn(ACC, "t1").await;
    let meanwhile = async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        f.hold();
        drop(turn);
    };
    tokio::join!(f.run(), meanwhile);
    assert_eq!(f.board.asked(), [""; 0]);
}
