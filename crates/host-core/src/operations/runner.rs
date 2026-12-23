//! Sending what waits. The accounts go beside one another, the changes of an
//! account one after the other, the oldest first (E3). Before a change is sent
//! its list is read, once per run and account: what the provider holds now
//! decides what is left of the change ([`TaskChange::remaining`]), and whether
//! one whose answer never came arrived after all. What is to be created is looked
//! for in it ([`stands_already`]).
//!
//! [`TaskChange::remaining`]: cal_core::operation::TaskChange::remaining

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cal_core::operation::{
    hold, kept_error, step_outcome, Hold, OperationKind, OperationState, Remaining, StepOutcome,
    TaskChange,
};
use cal_core::{
    stands_already, Error, ErrorClass, Landed, NewTask, Task, TaskStatus, TasksFeature,
};
use rusqlite::Connection;

use super::{
    clear_lane, created_after_all, hold_lane, landed, refuse, taken_back, turn_ended, Operation,
    Operations,
};
use crate::account_gate::now_ms;
use crate::account_traffic::for_the_queue;
use crate::cache::{
    drop_task, put_task, reread_tasks, task_row, task_rows, tell_refreshed, Forcing, SyncScope,
};
use crate::db::DbResult;
use crate::operations::journal;

/// How often one run sends the same change: more than once only where the
/// provider had another version, or lost an answer, in between.
const TRIES: u8 = 3;

/// How often a list is read again because this app wrote it meanwhile.
const READS: u8 = 3;

/// How often a run says that it still sends.
const RENEWAL: Duration = Duration::from_secs(30);

/// The longest sleep while something waits: a device that slept, or whose clock
/// was set, looks again soon.
const LONGEST_SLEEP: Duration = Duration::from_secs(60);

/// The longest sleep while nothing does: another Aperio on this database may have
/// put something aside and ended since.
const IDLE_SLEEP: Duration = Duration::from_secs(600);

/// What to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    /// What is due: neither the account nor the change has to wait.
    Due,
    /// Everything, now: you asked for it.
    Everything,
    /// Everything of an account, now: you asked for it, or changed the account.
    Account(String),
    /// One change, now, and those of its task that have to arrive first. It goes
    /// even where you stopped the account.
    Operation(String),
}

impl Run {
    /// Whether you asked: pauses of the provider's and Aperio's own do not count
    /// then.
    fn is_asked_for(&self) -> bool {
        !matches!(self, Self::Due)
    }

    /// Whether it sends nothing of an account in the state `lane`.
    fn is_held_by(&self, lane: &journal::Lane, now: i64) -> bool {
        let stopped = lane.paused && !matches!(self, Self::Operation(_));
        stopped || (!self.is_asked_for() && lane.holds(now))
    }
}

/// The next thing a run does for an account.
enum Step {
    /// Nothing is left to send.
    Nothing,
    /// The account is stopped, or has to wait.
    Held,
    /// The change comes, once its list was read.
    Look(Box<Operation>),
}

/// What was known as a list was read.
struct Read {
    /// When each change was last touched.
    touched: HashMap<String, i64>,
    /// [`Operations::unsettled`] of the list.
    unsettled: u64,
}

/// What a run went through for an account.
#[derive(Default)]
struct Went {
    /// The lists it read.
    read: HashMap<String, Read>,
    /// Whether it read any list.
    answered: bool,
    /// The lists it could not read. It does not ask for them again.
    unread: HashSet<String>,
    /// How often it sent each change.
    tries: HashMap<String, u8>,
}

/// What became of a change before it was sent.
enum Ready {
    /// Save this row, create it, or delete it.
    Send(OperationKind, Box<Task>),
    /// It was decided without a request.
    Settled,
    /// Somebody else has it, or the right to send is gone.
    Left,
}

/// A run while it goes on: the last one to end lets the lease go.
pub(super) struct Running(Arc<Operations>);

impl Drop for Running {
    fn drop(&mut self) {
        let mut runs = self.0.runs.lock().expect("task runs poison");
        *runs -= 1;
        if *runs > 0 {
            return;
        }
        let ended = self
            .0
            .db
            .with_conn(|c| journal::end_lease(c, &self.0.holder));
        if let Err(err) = ended {
            tracing::warn!(%err, "the right to send could not be given back; it runs out by itself");
        }
    }
}

/// The accounts that are being sent, one task for each.
#[derive(Default)]
struct Lanes {
    tasks: tokio::task::JoinSet<()>,
    accounts: HashMap<tokio::task::Id, String>,
}

impl Lanes {
    fn add(&mut self, account: String, lane: impl Future<Output = ()> + Send + 'static) {
        let id = self.tasks.spawn(lane).id();
        self.accounts.insert(id, account);
    }

    fn has(&self, account: &str) -> bool {
        self.accounts.values().any(|sent| sent == account)
    }

    /// The next account that is done; `None` where none is being sent.
    async fn next_done(&mut self) -> Option<String> {
        let id = match self.tasks.join_next_with_id().await? {
            Ok((id, ())) => id,
            Err(err) => {
                tracing::warn!(%err, "the changes of an account stopped being sent");
                err.id()
            }
        };
        self.accounts.remove(&id)
    }
}

/// A task that ends with the value.
struct Attached(tokio::task::JoinHandle<()>);

impl Drop for Attached {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Operations {
    /// Send what waits, for as long as the app runs: when something new waits,
    /// and when a pause is over. No account waits for the others to be done.
    pub async fn keep_running(self: Arc<Self>) {
        let mut lanes = Lanes::default();
        // To be looked at once more, as something came while they were sent.
        let mut looked = (now_ms(), Instant::now());
        let mut again = self.send_off(&Run::Due, None, &mut lanes);
        loop {
            self.tell_holds();
            // From when every account was looked at: one that came due since is
            // due now.
            let sleep = self.next_sleep(looked.0);
            let sleep = sleep.saturating_sub(looked.1.elapsed());
            let one = tokio::select! {
                () = self.wake.notified() => None,
                () = tokio::time::sleep(sleep) => None,
                Some(account) = lanes.next_done() => {
                    if !again.remove(&account) {
                        continue;
                    }
                    // Only this one: with the others looked at too, two accounts
                    // that have to wait would wake each other without end.
                    Some(account)
                }
            };
            if one.is_none() {
                looked = (now_ms(), Instant::now());
            }
            again.extend(self.send_off(&Run::Due, one.as_deref(), &mut lanes));
        }
    }

    /// Look again: what held an account may be over.
    pub fn look_again(&self) {
        self.wake.notify_one();
    }

    /// The accounts are read, those `forcing` names because you asked or changed
    /// them: what waits for these goes now, whatever held it (E10, G5, G13).
    pub(crate) fn go_along(self: &Arc<Self>, forcing: &Forcing) {
        let runs: Vec<Run> = match forcing {
            Forcing::None => return,
            Forcing::All => vec![Run::Everything],
            Forcing::Accounts(accounts) => accounts.iter().cloned().map(Run::Account).collect(),
        };
        for run in runs {
            let operations = Arc::clone(self);
            tokio::spawn(async move { operations.run(run).await });
        }
    }

    /// Send what waits now. Does nothing while another running Aperio on this
    /// database sends (F8).
    pub async fn run(self: &Arc<Self>, run: Run) {
        let mut lanes = Lanes::default();
        self.send_off(&run, None, &mut lanes);
        while lanes.next_done().await.is_some() {}
    }

    /// Begin to send what `run` may send, each account in a lane of its own, or
    /// `only` one. The accounts whose lane from before still goes on, which are left
    /// to it.
    fn send_off(
        self: &Arc<Self>,
        run: &Run,
        only: Option<&str>,
        lanes: &mut Lanes,
    ) -> HashSet<String> {
        let mut busy = HashSet::new();
        let Some(running) = self.start() else {
            return busy;
        };
        let renewed = Arc::clone(self);
        let renewal = Attached(tokio::spawn(async move {
            loop {
                tokio::time::sleep(RENEWAL).await;
                renewed.renew();
            }
        }));
        // They last until the last of these lanes is done.
        let sending = Arc::new((running, renewal));
        let accounts = self.db.with_read_conn(|c| match run {
            Run::Due | Run::Everything => journal::waiting_accounts(c),
            Run::Account(account) => Ok(vec![account.clone()]),
            Run::Operation(id) => Ok(journal::get(c, id)?
                .map(|op| op.account)
                .into_iter()
                .collect()),
        });
        let accounts = accounts.unwrap_or_else(|err| {
            tracing::warn!(%err, "the changes that wait could not be read");
            Vec::new()
        });
        for account in accounts {
            if only.is_some_and(|only| only != account) {
                continue;
            }
            if lanes.has(&account) {
                busy.insert(account);
                continue;
            }
            let (operations, run) = (Arc::clone(self), run.clone());
            let (sent, sending) = (account.clone(), Arc::clone(&sending));
            lanes.add(account, async move {
                for_the_queue(run.is_asked_for(), operations.run_account(&sent, &run)).await;
                drop(sending);
            });
        }
        busy
    }

    /// Take the right to send; `None` while another running Aperio has it. Requests
    /// nobody waits for any more are looked up from now on.
    pub(super) fn start(self: &Arc<Self>) -> Option<Running> {
        let running = {
            let mut runs = self.runs.lock().expect("task runs poison");
            if !self.renew() {
                return None;
            }
            *runs += 1;
            Running(Arc::clone(self))
        };
        let now = now_ms();
        let freed = self.db.with_immediate_tx(|tx| {
            journal::settle_clock(tx, now)?;
            // Read while nobody else writes: a request goes out only after it was
            // marked, and is marked only after it was noted here.
            let flying = self.flying.lock().expect("flying changes poison");
            let flying: HashSet<String> = flying.keys().cloned().collect();
            journal::free_lost(tx, &self.holder, &flying, now)
        });
        match freed {
            Ok(lists) => {
                for (account, list) in lists {
                    self.changed(&account, &list);
                }
            }
            Err(err) => tracing::warn!(%err, "lost requests could not be looked for"),
        }
        Some(running)
    }

    /// Take the right to send, or keep it for longer.
    fn renew(&self) -> bool {
        let taken = self
            .db
            .with_immediate_tx(|tx| journal::take_lease(tx, &self.holder, now_ms()));
        taken.unwrap_or_else(|err| {
            tracing::warn!(%err, "the right to send the changes that wait could not be taken");
            false
        })
    }

    /// The adapter of an account, where it was opened with the settings the account
    /// has now. A change made since for another server would go to the one before.
    pub(super) fn adapter(&self, account: &str) -> Option<Arc<dyn TasksFeature>> {
        // Before the adapter, which comes first where another is registered.
        let registered = self.registry.registered_as(account);
        let ext = self.registry.task_adapter(account)?;
        let Some(registered) = registered else {
            return Some(ext);
        };
        let now = self.db.with_read_conn(|c| self.account_state(c, account));
        now.is_ok_and(|now| now == Some(registered)).then_some(ext)
    }

    async fn run_account(&self, account: &str, run: &Run) {
        let mut went = Went::default();
        // Whoever waits for the lane stops the reads of the account, so not for
        // changes that stay where they are anyway. One you ask for may be on its
        // way in another run, and goes once more where that fails.
        match self.next_step(account, run, &went) {
            Ok(Step::Held) => return,
            Ok(Step::Nothing) if !run.is_asked_for() => return,
            _ => {}
        }
        // One run after the other, or two would send the changes side by side, and
        // no refresh of the account meanwhile.
        let _lane = self.db.traffic(account).to_send().await;
        let mut before: Option<Arc<dyn TasksFeature>> = None;
        loop {
            // Asked for each time: a run may take long, and the account may be
            // changed or switched off meanwhile.
            let Some(ext) = self.adapter(account) else {
                // Its plugin is missing or switched off, or it has not been set up
                // yet since the start: a later run finds it.
                tracing::debug!(account, "changes wait for an account no adapter serves now");
                return;
            };
            if before.is_some_and(|before| !Arc::ptr_eq(&before, &ext)) {
                went.read.clear();
            }
            before = Some(Arc::clone(&ext));
            let step = match self.next_step(account, run, &went) {
                Ok(step) => step,
                Err(err) => {
                    tracing::warn!(account, %err, "the changes that wait could not be read");
                    return;
                }
            };
            let op = match step {
                Step::Look(op) => op,
                // A save by hand may have met the busy provider meanwhile.
                Step::Held => return,
                Step::Nothing => {
                    // It answered, and turned nothing away as busy.
                    if went.answered {
                        let cleared = self.db.with_conn(|c| clear_lane(c, account));
                        if let Err(err) = cleared {
                            tracing::warn!(account, %err, "an account is held although it answers");
                        }
                        self.tell_holds();
                    }
                    return;
                }
            };
            let _turn = self.turn(account, &op.item).await;
            if self.waits_as_told(account, run) {
                return;
            }
            // One that failed after the list was read is looked up anew, and so is
            // every one where a save by hand may have landed since.
            let unsettled = self.unsettled(account, &op.list);
            let known = went.read.get(&op.list).is_some_and(|read| {
                let touched = read.touched.get(&op.id) == Some(&op.changed_at_ms);
                read.unsettled == unsettled && (!(op.unsure || op.outdated) || touched)
            });
            if !known {
                match self.ask_for_another(&op) {
                    Ok(true) => {
                        self.changed(account, &op.list);
                        continue;
                    }
                    Ok(false) => {}
                    Err(err) => {
                        tracing::warn!(account, %err, "a change that waits could not be checked");
                        return;
                    }
                }
                let touched = self.touched(account);
                match self.look(&ext, account, &op.list).await {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(err) => {
                        went.unread.insert(op.list.clone());
                        let ends = self.look_failed(account, &op.list, &err);
                        self.changed(account, &op.list);
                        if ends {
                            return;
                        }
                        continue;
                    }
                }
                went.answered = true;
                let read = Read { touched, unsettled };
                went.read.insert(op.list.clone(), read);
            }
            let _flight = self.flight(&op.id);
            match self.begin_step(&op, run) {
                Ok(Ready::Send(kind, row)) => {
                    *went.tries.entry(op.id.clone()).or_default() += 1;
                    self.list_changed();
                    let answer = send(&*ext, kind, *row).await;
                    // What was created is not in the store.
                    if answer.is_err() || kind.creates() {
                        went.read.remove(&op.list);
                    }
                    if self.finish_step(&op.id, &op.list, account, answer) {
                        return;
                    }
                }
                Ok(Ready::Settled) => self.changed(account, &op.list),
                // Not sent, and not to be asked for again in this run.
                Ok(Ready::Left) => {
                    went.tries.insert(op.id.clone(), TRIES);
                }
                Err(err) => {
                    tracing::warn!(account, %err, "a change that waits could not be decided");
                    return;
                }
            }
        }
    }

    /// Whether `run` leaves the account alone for as long as its provider said.
    fn waits_as_told(&self, account: &str, run: &Run) -> bool {
        !run.is_asked_for() && self.cache.held(account, SyncScope::Tasks).is_some()
    }

    /// The oldest change of the account this run may send now.
    fn next_step(&self, account: &str, run: &Run, went: &Went) -> DbResult<Step> {
        let now = now_ms();
        let asked = run.is_asked_for();
        if self.waits_as_told(account, run) {
            return Ok(Step::Held);
        }
        self.db.with_read_conn(|c| {
            if run.is_held_by(&journal::lane(c, account)?, now) {
                return Ok(Step::Held);
            }
            let one = match run {
                Run::Operation(id) => Some(id),
                _ => None,
            };
            let ops = journal::open_of(c, account)?;
            let first = one.map(|id| first_before(&ops, id).to_owned());
            let due = ops.iter().find(|op| {
                op.state == OperationState::Waiting
                    && op.after.is_none()
                    && !is_put_off(&ops, op)
                    && (asked || !op.holds(now))
                    && !went.unread.contains(&op.list)
                    && went.tries.get(&op.id).is_none_or(|tries| *tries < TRIES)
                    && first.as_ref().is_none_or(|first| *first == op.id)
            });
            Ok(due.map_or(Step::Nothing, |op| Step::Look(Box::new(op.clone()))))
        })
    }

    /// When each change of the account was last touched.
    fn touched(&self, account: &str) -> HashMap<String, i64> {
        let ops = self.db.with_read_conn(|c| journal::open_of(c, account));
        let ops = ops.unwrap_or_default().into_iter();
        ops.map(|op| (op.id, op.changed_at_ms)).collect()
    }

    /// Read a list from the provider and keep it. `false` where the account got
    /// another adapter meanwhile: what this one reads is not kept.
    pub(super) async fn look(
        &self,
        ext: &Arc<dyn TasksFeature>,
        account: &str,
        list: &str,
    ) -> cal_core::Result<bool> {
        for _ in 0..READS {
            let read = reread_tasks(&self.cache, &**ext, account, list).await;
            let now = self.adapter(account);
            if !now.is_some_and(|now| Arc::ptr_eq(&now, ext)) {
                return Ok(false);
            }
            match read? {
                Ok(Some(changed)) => {
                    if changed {
                        let (observer, scope) = (&*self.observer, SyncScope::Tasks);
                        tell_refreshed(observer, &self.cache, scope, account, list);
                    }
                    return Ok(true);
                }
                // This app wrote the list meanwhile, so what was read is older.
                Ok(None) => {}
                Err(err) => return Err(Error::Internal(format!("the list was not kept: {err}"))),
            }
        }
        Err(Error::Internal(
            "the list changed here every time it was read".into(),
        ))
    }

    /// A list could not be read, so nothing is known of what waits in it. Whether
    /// the run ends for the account.
    fn look_failed(&self, account: &str, list: &str, err: &Error) -> bool {
        let now = now_ms();
        // Any other list would meet the same. A list that wants a sign-in may
        // only be one you have no right to any more, and the others go on.
        let all = matches!(hold(err), Some(Hold::Busy | Hold::Offline));
        let gone = err.class() == ErrorClass::NotFound;
        let kept = self.db.with_immediate_tx(|tx| {
            if all {
                return hold_lane(tx, account, err, now);
            }
            for op in journal::open_of(tx, account)? {
                // The one before it may have changed it since.
                let waits = |op: &Operation| op.state == OperationState::Waiting;
                let Some(mut op) = journal::get(tx, &op.id)?.filter(waits) else {
                    continue;
                };
                if op.list != list || (op.after.is_some() && !gone) {
                    continue;
                }
                if gone && taken_back(tx, &op)? {
                    continue;
                }
                op.last_error = Some(kept_error(err));
                if gone {
                    refuse(tx, &mut op, now)?;
                } else {
                    op.stand_back(now);
                }
                journal::put(tx, &op)?;
            }
            Ok(())
        });
        if let Err(err) = &kept {
            tracing::warn!(account, %err, "why changes wait could not be kept");
        }
        all || kept.is_err()
    }

    /// Ask about the change `seen` where its account became another: the list it
    /// was made in may not be there, or be somebody else's.
    fn ask_for_another(&self, seen: &Operation) -> DbResult<bool> {
        let now = now_ms();
        self.db.with_immediate_tx(|tx| {
            let op = journal::get(tx, &seen.id)?;
            let Some(mut op) = op.filter(|op| op.state == OperationState::Waiting) else {
                return Ok(false);
            };
            let another = op.made_for != self.account_state(tx, &op.account)?;
            if another && !taken_back(tx, &op)? {
                op.ask(now);
                journal::put(tx, &op)?;
            }
            Ok(another)
        })
    }

    /// Decide what is left of the change `seen`, now that its list was read, and
    /// keep that it is about to be sent.
    fn begin_step(&self, seen: &Operation, run: &Run) -> DbResult<Ready> {
        let now = now_ms();
        // The list may have taken long to read. Its provider may have asked to be
        // left alone meanwhile, or you may have stopped the account.
        if self.waits_as_told(&seen.account, run) {
            return Ok(Ready::Left);
        }
        self.db.with_immediate_tx(|tx| {
            if !journal::take_lease(tx, &self.holder, now)? {
                return Ok(Ready::Left);
            }
            if run.is_held_by(&journal::lane(tx, &seen.account)?, now) {
                return Ok(Ready::Left);
            }
            let Some(op) = journal::get(tx, &seen.id)? else {
                return Ok(Ready::Settled);
            };
            let failed_since = (op.unsure || op.outdated) && op.changed_at_ms != seen.changed_at_ms;
            if op.state != OperationState::Waiting || op.after.is_some() || failed_since {
                return Ok(Ready::Left);
            }
            self.what_is_left(tx, op, now)
        })
    }

    /// [`Self::begin_step`] for `op`, which nothing speaks against.
    fn what_is_left(&self, tx: &Connection, mut op: Operation, now: i64) -> DbResult<Ready> {
        let row = task_row(tx, &op.account, &op.list, &op.item)?;
        let Some(mut change) = op.change.clone() else {
            return Ok(Ready::Left);
        };
        // Under other settings the same ids may name somebody else's task. They
        // may have come while the list was read.
        if op.made_for != self.account_state(tx, &op.account)? {
            if !taken_back(tx, &op)? {
                op.ask(now);
                journal::put(tx, &op)?;
            }
            return Ok(Ready::Settled);
        }
        if let Some(created) = change.target.as_ref().filter(|_| op.kind.creates()) {
            let rows = task_rows(tx, &op.account, &op.list)?;
            // The turn goes on where the task itself stands open, or does again.
            let open = |row: &Task| matches!(row.status, TaskStatus::Open | TaskStatus::InProgress);
            let goes_on = op.kind == OperationKind::NextTurn && row.as_ref().is_some_and(open);
            if goes_on || stands_already(created, &rows) {
                op.unsure = false;
                landed(tx, op, None, now)?;
                return Ok(Ready::Settled);
            }
            let send = Box::new(created.clone());
            op.send_by(&self.holder);
            op.changed_at_ms = now;
            journal::put(tx, &op)?;
            return Ok(Ready::Send(op.kind, send));
        }
        let after = row.as_ref().and_then(|row| op.after_its_turn(row));
        // The task stands there still. Of a check-off you discarded only the turn
        // counts, and that is not over.
        if after.is_none() && (row.is_some() || op.is_dropped_unsure()) && taken_back(tx, &op)? {
            return Ok(Ready::Settled);
        }
        if let Some((row, left)) = after {
            // Sent as it is, it would complete the next turn too. Made over a task
            // that is done, it would complete none any more.
            self.what_follows(tx, &op, true, now)?;
            let Some(left) = left.filter(|_| !op.taken_back) else {
                op.unsure = false;
                op.outdated = false;
                landed(tx, op, Some(row), now)?;
                return Ok(Ready::Settled);
            };
            turn_ended(tx, &mut op, row, left.clone())?;
            change = left;
        }
        match change.remaining(row.as_ref()) {
            Remaining::Nothing => {
                self.what_follows(tx, &op, true, now)?;
                op.unsure = false;
                op.outdated = false;
                landed(tx, op, row.as_ref(), now)?;
                return Ok(Ready::Settled);
            }
            Remaining::Ask(_) => op.ask(now),
            Remaining::Gone => {
                op.last_error = Some(kept_error(&Error::NotFound(String::new())));
                refuse(tx, &mut op, now)?;
            }
            Remaining::Send(send) => {
                let Some(row) = row else {
                    return Ok(Ready::Left);
                };
                // The provider refused this very version as if it were another:
                // that will not change by sending it again.
                if op.outdated && row.etag == change.base.etag {
                    refuse(tx, &mut op, now)?;
                } else {
                    op.set_change(change.made_from(row));
                    op.send_by(&self.holder);
                    op.changed_at_ms = now;
                    journal::put(tx, &op)?;
                    return Ok(Ready::Send(op.kind, send));
                }
            }
        }
        journal::put(tx, &op)?;
        Ok(Ready::Settled)
    }

    /// Keep what the provider answered. Whether the run ends for the account.
    fn finish_step(
        &self,
        id: &str,
        list: &str,
        account: &str,
        answer: Result<Option<Task>, Error>,
    ) -> bool {
        let ends = self.keep_answer(id, list, account, answer);
        self.changed(account, list);
        ends
    }

    /// [`Self::finish_step`] without telling anyone.
    pub(super) fn keep_answer(
        &self,
        id: &str,
        list: &str,
        account: &str,
        answer: Result<Option<Task>, Error>,
    ) -> bool {
        let now = now_ms();
        let kept = match &answer {
            Ok(row) => self.cache.changing_tasks(account, list, |tx| {
                let Some(op) = journal::get(tx, id)? else {
                    return Ok(None);
                };
                // Another running Aperio took over and looks for itself.
                if !op.is_sent_by(&self.holder) {
                    return Ok(None);
                }
                // Another server by now, where the same ids name something else.
                if op.made_for == self.account_state(tx, account)? {
                    if let Some((change, row)) = op.change.as_ref().zip(row.as_ref()) {
                        self.did(account, &op.item, |done| done.arrived(change, row));
                    }
                    // What is created stands beside its task, which stays as it is. The
                    // list is read again.
                    if !op.kind.creates() {
                        created_after_all(tx, account, list, &op.item, now)?;
                        match row {
                            Some(row) => put_task(tx, account, list, row)?,
                            None => drop_task(tx, account, list, &op.item)?,
                        }
                    }
                    clear_lane(tx, account)?;
                    self.what_follows(tx, &op, true, now)?;
                }
                landed(tx, op, row.as_ref(), now)?;
                Ok(None)
            }),
            Err(err) => self.db.with_immediate_tx(|tx| {
                let Some(op) = journal::get(tx, id)? else {
                    return Ok(None);
                };
                if !op.is_sent_by(&self.holder) {
                    return Ok(None);
                }
                self.settle(tx, op, err, now).map(Some)
            }),
        };
        // What arrived of it is not in the store, and nobody may read the list
        // again in this run.
        if answer.is_err_and(|err| err.landed() != Landed::Never) {
            let _ = self.cache.invalidate(account, SyncScope::Tasks, list);
        }
        match kept {
            Ok(outcome) => matches!(outcome, Some(StepOutcome::Held(_))),
            Err(err) => {
                tracing::warn!(account, %err, "what became of a change could not be kept");
                true
            }
        }
    }

    /// How long to sleep until something is due, or may be.
    pub(super) fn next_sleep(&self, now: i64) -> Duration {
        self.soonest(now).unwrap_or_else(|err| {
            tracing::warn!(%err, "when the next change is due is unknown");
            LONGEST_SLEEP
        })
    }

    fn soonest(&self, now: i64) -> DbResult<Duration> {
        let mut soonest: Option<Duration> = None;
        let accounts = self.db.with_read_conn(journal::open_accounts)?;
        for account in accounts {
            let gate = self
                .cache
                .held(&account, SyncScope::Tasks)
                .and_then(|(_, entry)| entry.left(now));
            let due = self.db.with_read_conn(|c| -> DbResult<_> {
                let lane = journal::lane(c, &account)?;
                if lane.paused {
                    return Ok(None);
                }
                let ops = journal::open_of(c, &account)?;
                let own = ops
                    .iter()
                    .filter(|op| op.state == OperationState::Waiting && op.after.is_none())
                    .map(|op| op.pause.and_then(|pause| pause.at(now).left(now)))
                    .min();
                // Nothing goes, but the list says what holds the account.
                let Some(own) = own else {
                    return Ok(Some(LONGEST_SLEEP));
                };
                let lane = lane.pause.and_then(|pause| pause.at(now).left(now));
                Ok(Some(own.max(lane).unwrap_or_default()))
            });
            if let Some(due) = due? {
                let due = due.max(gate.unwrap_or_default());
                // What is due already is on its way, or could not go a moment ago.
                let due = if due.is_zero() { LONGEST_SLEEP } else { due };
                soonest = Some(soonest.map_or(due, |soonest| soonest.min(due)));
            }
        }
        // A request on its way may be one nobody waits for any more
        // ([`journal::free_lost`]).
        if self.db.with_read_conn(journal::is_any_sent)? {
            soonest = Some(soonest.unwrap_or(LONGEST_SLEEP));
        }
        Ok(match soonest {
            None => IDLE_SLEEP,
            Some(soonest) => soonest.min(LONGEST_SLEEP),
        })
    }
}

impl Operation {
    /// Whether it stands back by itself.
    fn holds(&self, now: i64) -> bool {
        self.pause.is_some_and(|pause| pause.at(now).holds(now))
    }
}

/// The change among `ops` that opens the turn again whose end `op` creates
/// something for. Once that arrived it is not to come; where it does not, it is.
fn put_off_by<'a>(ops: &'a [Operation], op: &Operation) -> Option<&'a Operation> {
    let reopens = |other: &&Operation| {
        (&other.account, &other.list, &other.item) == (&op.account, &op.list, &op.item)
            && other.state.is_open()
            && other.change.as_ref().is_some_and(TaskChange::reopens)
    };
    ops.iter().filter(|_| op.kind.creates()).find(reopens)
}

/// Whether `op` waits for a change among `ops` to tell whether it is to come at all
/// ([`put_off_by`]).
pub(super) fn is_put_off(ops: &[Operation], op: &Operation) -> bool {
    put_off_by(ops, op).is_some()
}

/// The change that has to arrive before `id` and all others in between: itself
/// where it waits for none.
fn first_before<'a>(ops: &'a [Operation], id: &'a str) -> &'a str {
    let mut first = id;
    // Each step goes to another change, so there are no more than those.
    for _ in ops {
        let Some(op) = ops.iter().find(|op| op.id == first) else {
            break;
        };
        let other = put_off_by(ops, op).map(|other| other.id.as_str());
        let Some(before) = op.after.as_deref().or(other) else {
            break;
        };
        first = before;
    }
    first
}

/// Send `row`: save it, create it, or delete it. The provider's answer, `None` for
/// a task that is gone, or that was created: the id it has there may not be the one
/// a read gives it.
async fn send(
    ext: &dyn TasksFeature,
    kind: OperationKind,
    row: Task,
) -> Result<Option<Task>, Error> {
    match kind {
        OperationKind::EditTask => ext.update_task(row).await.map(Some),
        OperationKind::NextTurn | OperationKind::TurnRecord => {
            let new = NewTask::copy_of(&row);
            ext.create_task(&row.list_id, new).await.map(|_| None)
        }
        OperationKind::DeleteTask => match ext.delete_task(&row.id).await {
            Err(err) if step_outcome(kind, Err(&err)) != StepOutcome::Landed => Err(err),
            _ => Ok(None),
        },
    }
}
