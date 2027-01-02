//! Sending what waits. The accounts go beside one another, the changes of an
//! account one after the other, the oldest first (E3). Before a change is sent
//! its list is read, once per run and account, or the one event it is made to: what
//! the provider holds now decides what is left of the change ([`Change::remaining`]),
//! and whether one whose answer never came arrived after all. What is to be created
//! is looked for in it ([`stands_already`]).

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cal_core::attendee::MailTo;
use cal_core::operation::{
    hold, is_own_name, kept_error, step_outcome, Change, Hold, OperationKind, OperationState,
    Remaining, StepOutcome, Subject,
};
use cal_core::{
    stands_already, CalendarFeature, Contact, ContactPhoto, ContactsFeature, Error, ErrorClass,
    Event, ItemRef, Landed, NewContact, NewTask, Task, TaskStatus, TasksFeature,
};
use rusqlite::Connection;
use vc_core::VcAdapter;

use super::items::drop_if_over;
use super::journal::{AnyChange, AnyOperation, Container};
use super::new_items::{arrived, key_of_new, others_know};
use super::{
    clear_lane, days, family, give_up, hold_lane, is_busy_with, landed, put_or_drop, replaced,
    scope_of, taken_back, turn_ended, whatever, whole_of, Operation, Operations, Waits,
};
use crate::account_gate::now_ms;
use crate::account_traffic::for_the_queue;
use crate::cache::{task_rows, tell_refreshed, Forcing};
use crate::db::DbResult;
use crate::operations::journal;

/// How often one run sends the same change: more than once only where the
/// provider had another version, or lost an answer, in between.
const TRIES: u8 = 3;

/// How often a list is read again because this app wrote it meanwhile.
pub(super) const READS: u8 = 3;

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
    pub(super) fn is_asked_for(&self) -> bool {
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
    Look(Box<AnyOperation>),
}

/// What serves an account now.
#[derive(Clone, Default)]
pub(crate) struct Adapters {
    tasks: Option<Arc<dyn TasksFeature>>,
    contacts: Option<Arc<dyn ContactsFeature>>,
    events: Option<Arc<dyn CalendarFeature>>,
    meetings: Option<Arc<dyn VcAdapter>>,
}

impl Adapters {
    pub(super) fn serve(&self, subject: Subject) -> bool {
        match subject {
            Subject::Task => self.tasks.is_some(),
            Subject::Contact => self.contacts.is_some(),
            Subject::Event => self.events.is_some(),
            Subject::Meeting => self.meetings.is_some(),
        }
    }

    pub(super) fn tasks(&self) -> cal_core::Result<&dyn TasksFeature> {
        self.tasks.as_deref().ok_or_else(unserved)
    }

    pub(super) fn contacts(&self) -> cal_core::Result<&dyn ContactsFeature> {
        self.contacts.as_deref().ok_or_else(unserved)
    }

    pub(super) fn events(&self) -> cal_core::Result<&dyn CalendarFeature> {
        self.events.as_deref().ok_or_else(unserved)
    }

    pub(super) fn meetings(&self) -> cal_core::Result<&dyn VcAdapter> {
        self.meetings.as_deref().ok_or_else(unserved)
    }

    /// Whether they are the very ones `other` has.
    pub(super) fn are(&self, other: &Self) -> bool {
        fn same<A: ?Sized>(one: Option<&Arc<A>>, other: Option<&Arc<A>>) -> bool {
            match (one, other) {
                (Some(one), Some(other)) => Arc::ptr_eq(one, other),
                (None, None) => true,
                _ => false,
            }
        }
        same(self.tasks.as_ref(), other.tasks.as_ref())
            && same(self.contacts.as_ref(), other.contacts.as_ref())
            && same(self.events.as_ref(), other.events.as_ref())
            && same(self.meetings.as_ref(), other.meetings.as_ref())
    }
}

fn unserved() -> Error {
    Error::Internal("no adapter serves the account".into())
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
    read: HashMap<Container, Read>,
    /// What it read any list of.
    answered: HashSet<Subject>,
    /// What the provider is busy with. It sends no more of that, also where you
    /// asked for it.
    busy: HashSet<Subject>,
    /// The lists it could not read. It does not ask for them again.
    unread: HashSet<Container>,
    /// What its provider cannot be asked for by a key.
    unkeyed: HashSet<Subject>,
    /// How often it sent each change.
    tries: HashMap<String, u8>,
}

impl Went {
    /// A call for a `T` failed with `err`.
    fn met<T: Waits>(&mut self, err: &Error) {
        if is_busy_with(err, T::SUBJECT) {
            self.busy.insert(T::SUBJECT);
        }
    }
}

/// The change `op` is found done in `row`, as its provider lists the item. Where a listing
/// does not tell everything, the version `row` has may be somebody else's: `op` does not say
/// that it left it.
fn found_done<T: Waits>(
    tx: &Connection,
    op: &mut Operation<Change<T>>,
    row: Option<&T>,
) -> DbResult<()> {
    let Some((change, row)) = op.change.clone().zip(row) else {
        return Ok(());
    };
    if let Some(base) = change.base.clone().unversioned() {
        let place = (op.account.as_str(), op.list.as_str());
        if T::known_as(tx, place, (&base, row.clone()))?
            .version()
            .is_none()
        {
            op.set_change(change.made_from(base));
        }
    }
    Ok(())
}

/// What goes out of a change.
pub(crate) struct Sending<T> {
    pub kind: OperationKind,
    /// The item as it is to be; for a deletion, as its provider has it.
    pub item: T,
    /// The provider's copy it is laid over; `None` for one to create.
    pub over: Option<T>,
    /// Its guests are to be told of it.
    pub tells: bool,
    /// The picture of a new contact.
    pub photo: Option<ContactPhoto>,
    /// What an earlier try made of something new and did not finish.
    pub resumes: Option<String>,
    /// The key something new goes out under, where that is not the one its name holds.
    pub key: Option<String>,
    /// The occurrences of a new series that differ from it.
    pub occurrences: Vec<Event>,
}

/// What came of reading what a change is made to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Looked {
    /// It was read. Of a creation whose answer was lost: whether its provider has one of its
    /// key, `None` where that cannot be asked.
    Read(Option<bool>),
    /// The account got another adapter meanwhile: what this one reads is not kept.
    Outdated,
}

/// What became of a change before it was sent.
pub(crate) enum Ready<T> {
    Send(Box<Sending<T>>),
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
        self.originals_here_go();
        let mut lanes = Lanes::default();
        // To be looked at once more, as something came while they were sent.
        let mut looked = (now_ms(), Instant::now());
        let mut again = self.send_off(&Run::Due, None, &mut lanes);
        loop {
            // Whoever read a calendar may have found a new event standing there.
            if self.meetings_follow() {
                self.observer.pending_changed();
            }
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
            Run::Operation(id) => Ok(journal::get::<AnyChange>(c, id)?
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
                let runs = Box::pin(operations.run_account(&sent, &run));
                for_the_queue(run.is_asked_for(), runs).await;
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
            let freed = journal::free_lost(tx, &self.holder, &flying, now)?;
            let respelled = days::zone_here().map(|zone| days::settle(tx, &chrono::Local, zone));
            Ok((freed, respelled.transpose()?.unwrap_or_default()))
        });
        match freed {
            Ok((freed, respelled)) => {
                let of = |op: AnyOperation| (op.kind.subject(), op.account, op.list);
                let mut lists: HashSet<_> = freed.into_iter().map(of).collect();
                let calendar = |(account, list)| (Subject::Event, account, list);
                lists.extend(respelled.into_iter().map(calendar));
                for (subject, account, list) in lists {
                    self.changed(subject, &account, &list);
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

    /// What serves an account, where it was opened with the settings the account has
    /// now. A change made since for another server would go to the one before.
    pub(super) fn adapters(&self, account: &str) -> Adapters {
        // Before the adapters, which come first where others are registered.
        let registered = self.registry.registered_as(account);
        let adapters = Adapters {
            tasks: self.registry.task_adapter(account),
            contacts: self.registry.contact_adapter(account),
            events: self.registry.calendar_adapter(account),
            meetings: self.registry.vc_adapter(account),
        };
        let Some(registered) = registered else {
            return adapters;
        };
        let now = self.db.with_read_conn(|c| self.account_state(c, account));
        match now.is_ok_and(|now| now == Some(registered)) {
            true => adapters,
            false => Adapters::default(),
        }
    }

    async fn run_account(&self, account: &str, run: &Run) {
        let mut went = Went::default();
        // Whoever waits for the lane stops the reads of the account, so not for
        // changes that stay where they are anyway. One you ask for may be on its
        // way in another run, and goes once more where that fails.
        match self.next_step(account, run, &went, &self.adapters(account)) {
            Ok(Step::Held) => return,
            Ok(Step::Nothing) if !run.is_asked_for() => return,
            _ => {}
        }
        // One run after the other, or two would send the changes side by side, and
        // no refresh of the account meanwhile.
        let _lane = self.db.traffic(account).to_send().await;
        let mut before: Option<Adapters> = None;
        loop {
            // Asked for each time: a run may take long, and the account may be
            // changed or switched off meanwhile. Where its plugin is missing or
            // switched off, or it has not been set up yet since the start, a later
            // run finds it.
            let adapters = self.adapters(account);
            if before.is_some_and(|before| !before.are(&adapters)) {
                went.read.clear();
            }
            before = Some(adapters.clone());
            let step = match self.next_step(account, run, &went, &adapters) {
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
                    let reached = |subject: &Subject| Some(family(*subject));
                    let cleared = self.db.with_conn(|c| {
                        let mut answered = went.answered.iter().map(reached);
                        answered.try_for_each(|family| clear_lane(c, account, family))
                    });
                    if let Err(err) = cleared {
                        tracing::warn!(account, %err, "an account is held although it answers");
                    }
                    if !went.answered.is_empty() {
                        self.tell_holds();
                    }
                    return;
                }
            };
            let goes_on = whatever!(op, op => {
                self.take_step(&adapters, *op, run, &mut went).await
            });
            if !goes_on {
                return;
            }
        }
    }

    /// Send the change `op`, once its list was read, or find out what became of it.
    /// Whether the run goes on for the account.
    async fn take_step<T: Waits>(
        &self,
        adapters: &Adapters,
        op: Operation<Change<T>>,
        run: &Run,
        went: &mut Went,
    ) -> bool {
        let (account, list) = (op.account.as_str(), op.list.as_str());
        let _turn = self.turn_of(T::SUBJECT, account, &op.item).await;
        if self.waits_as_told(account, T::SUBJECT, run) {
            return true;
        }
        let places = self.places_it_takes(&op.id);
        // One that failed after the list was read is looked up anew, and so is
        // every one where a save by hand may have landed since.
        let unsettled = self.unsettled(account, list);
        let container = op.read_with();
        let known = went.read.get(&container).is_some_and(|read| {
            let touched = read.touched.get(&op.id) == Some(&op.changed_at_ms);
            read.unsettled == unsettled && (!(op.unsure || op.outdated) || touched)
        });
        // Each is asked for by its own key, though the list was read for another one.
        let known = known && !(op.is_lost() && !went.unkeyed.contains(&T::SUBJECT));
        let mut is_none = false;
        if !known {
            match self.ask_for_another(&op) {
                Ok(true) => {
                    self.changed(T::SUBJECT, account, list);
                    return true;
                }
                Ok(false) => {}
                Err(err) => {
                    tracing::warn!(account, %err, "a change that waits could not be checked");
                    return false;
                }
            }
            let touched = self.touched(account);
            match self.look(adapters, &op).await {
                Ok(Looked::Read(asked)) => {
                    is_none = asked == Some(false);
                    if asked.is_none() && op.is_lost() {
                        went.unkeyed.insert(T::SUBJECT);
                    }
                }
                Ok(Looked::Outdated) => return true,
                Err(err) => {
                    went.unread.insert(container);
                    went.met::<T>(&err);
                    let ends = self.look_failed(&op, &err);
                    self.changed(T::SUBJECT, account, list);
                    return !ends;
                }
            }
            went.answered.insert(T::SUBJECT);
            let read = Read { touched, unsettled };
            went.read.insert(container.clone(), read);
        }
        let is_copy = op.kind.is_new() && op.stands_as.is_none();
        if is_copy && !T::catches_up(self, &op, run).await {
            went.tries.insert(op.id.clone(), TRIES);
            self.changed(T::SUBJECT, account, list);
            return true;
        }
        let _flight = self.flight(&op.id);
        match self.begin_step(&op, is_none, run) {
            Ok(Ready::Send(sending)) => {
                *went.tries.entry(op.id.clone()).or_default() += 1;
                self.list_changed();
                let (kind, sent) = (sending.kind, sending.item.id().to_owned());
                let is_one_of_more = sending.item.is_one_of_more();
                let over = sending.over.clone();
                let answer = T::send(&self.cache, adapters, account, *sending).await;
                // What was created is not in the store, and what stands beside the
                // item may have another version now, or the item itself where its
                // provider named none.
                if answer.is_err() || kind.creates() || kind.stands_alone() || is_one_of_more {
                    went.read.remove(&container);
                }
                if let Err(err) = &answer {
                    went.met::<T>(err);
                }
                let arrived = answer.as_ref().ok().cloned();
                let ends = self.keep_answer(&op.id, (account, list), over, answer);
                if let Some(row) = arrived.filter(|_| !kind.creates()) {
                    T::is_over(self, kind, (account, list), &sent, row.as_ref());
                }
                self.changed(T::SUBJECT, account, list);
                self.changed_there(T::SUBJECT, places);
                return !ends;
            }
            Ok(Ready::Settled) => {
                self.is_settled(&op);
                self.changed(T::SUBJECT, account, list);
                self.changed_there(T::SUBJECT, places);
            }
            // Not sent, and not to be asked for again in this run.
            Ok(Ready::Left) => {
                went.tries.insert(op.id.clone(), TRIES);
            }
            Err(err) => {
                tracing::warn!(account, %err, "a change that waits could not be decided");
                return false;
            }
        }
        true
    }

    /// Whether `run` leaves what is made to `subject` alone for now
    /// ([`Self::told_to_wait`]).
    fn waits_as_told(&self, account: &str, subject: Subject, run: &Run) -> bool {
        !run.is_asked_for() && self.told_to_wait(account, subject, now_ms()).is_some()
    }

    /// The oldest change of the account this run may send now, with `adapters`.
    fn next_step(
        &self,
        account: &str,
        run: &Run,
        went: &Went,
        adapters: &Adapters,
    ) -> DbResult<Step> {
        let now = now_ms();
        let asked = run.is_asked_for();
        let told: Vec<Subject> = Subject::ALL
            .into_iter()
            .filter(|subject| {
                went.busy.contains(subject) || self.waits_as_told(account, *subject, run)
            })
            .collect();
        self.db.with_read_conn(|c| {
            if run.is_held_by(&journal::lane(c, account)?, now) {
                return Ok(Step::Held);
            }
            let one = match run {
                Run::Operation(id) => Some(id),
                _ => None,
            };
            let ops = replaced::without_moved_turns(c, journal::open_of(c, account)?)?;
            let first = one.map(|id| first_before(&ops, id).to_owned());
            let due = ops.iter().find(|op| {
                let subject = op.kind.subject();
                op.is_next()
                    && !is_put_off(&ops, op)
                    && (asked || !op.holds(now))
                    && !told.contains(&subject)
                    && adapters.serve(subject)
                    && !went.unread.contains(&op.read_with())
                    && went.tries.get(&op.id).is_none_or(|tries| *tries < TRIES)
                    && first.as_ref().is_none_or(|first| *first == op.id)
            });
            Ok(match due {
                Some(op) => Step::Look(Box::new(op.clone())),
                None if told.is_empty() => Step::Nothing,
                None => Step::Held,
            })
        })
    }

    /// When each change of the account was last touched.
    fn touched(&self, account: &str) -> HashMap<String, i64> {
        let ops = self.db.with_read_conn(|c| journal::open_of(c, account));
        let ops = ops.unwrap_or_default().into_iter();
        ops.map(|op| (op.id, op.changed_at_ms)).collect()
    }

    /// The change `op` was decided without a request. Where that is because its provider has
    /// it already, as the answer to it was lost, it is over like one that was sent
    /// ([`Waits::is_over`]). One that became a question instead is still to go out, and one
    /// that was dropped says nothing of its item.
    fn is_settled<T: Waits>(&self, op: &Operation<Change<T>>) {
        let Some(change) = op.change.as_ref().filter(|_| !op.kind.creates()) else {
            return;
        };
        let there: DbResult<_> = self.db.with_read_conn(|c| {
            let now = journal::get::<journal::AnyChange>(c, &op.id)?;
            let landed = now.as_ref().map(|now| now.state == OperationState::Landed);
            let row = T::row(c, &op.account, &op.list, &op.item)?;
            // A deletion nobody has to be told of is kept no longer.
            let is_over = match row {
                Some(_) => landed == Some(true) && !op.is_deletion(),
                None => landed != Some(false) && op.is_deletion(),
            };
            Ok(is_over.then_some(row))
        });
        match there {
            Ok(Some(row)) => {
                let place = (op.account.as_str(), op.list.as_str());
                T::is_over(self, op.kind, place, change.base.id(), row.as_ref());
            }
            Ok(None) => {}
            Err(err) => tracing::warn!(%err, "what became of a change could not be read"),
        }
    }

    /// Read what `op` is made to from the provider and keep it. A creation whose answer was
    /// lost is asked for by its key first.
    pub(super) async fn look<T: Waits>(
        &self,
        adapters: &Adapters,
        op: &Operation<Change<T>>,
    ) -> cal_core::Result<Looked> {
        let (account, list) = (op.account.as_str(), op.list.as_str());
        let unkept = |err| Error::Internal(format!("the list was not kept: {err}"));
        let (mut named, mut asked) = (None, None);
        if op.is_lost() {
            let found = T::by_key(adapters, op).await;
            if !self.adapters(account).are(adapters) {
                return Ok(Looked::Outdated);
            }
            match found {
                Ok(found) => {
                    asked = Some(found.is_some());
                    if let Some(id) = found {
                        named = self.stands_as(op, id).map_err(unkept)?;
                    }
                }
                // It is looked for by what it holds.
                Err(Error::Unsupported(_)) if !T::ONLY_BY_KEY => {}
                Err(err) => return Err(err),
            }
        }
        let op = named.as_ref().unwrap_or(op);
        for _ in 0..READS {
            let read = T::reread(&self.cache, adapters, op).await;
            if !self.adapters(account).are(adapters) {
                return Ok(Looked::Outdated);
            }
            match read? {
                Ok(Some(changed)) => {
                    if changed {
                        let (observer, scope) = (&*self.observer, scope_of(T::SUBJECT));
                        tell_refreshed(observer, &self.cache, scope, account, list);
                    }
                    return Ok(Looked::Read(asked));
                }
                // This app wrote the list meanwhile, so what was read is older.
                Ok(None) => {}
                Err(err) => return Err(unkept(err)),
            }
        }
        Err(Error::Internal(
            "the list changed here every time it was read".into(),
        ))
    }

    /// The provider has the new item of `seen` as `id`: what is read next is that one.
    /// `None` where something became of it meanwhile. That it was found changes nothing
    /// about what was looked for.
    fn stands_as<T: Waits>(
        &self,
        seen: &Operation<Change<T>>,
        id: String,
    ) -> DbResult<Option<Operation<Change<T>>>> {
        self.db.with_immediate_tx(|tx| {
            let op = journal::get::<Change<T>>(tx, &seen.id)?;
            let same = |op: &Operation<Change<T>>| {
                op.is_lost() && op.is_where(seen) && op.changed_at_ms == seen.changed_at_ms
            };
            let Some(mut op) = op.filter(same) else {
                return Ok(None);
            };
            others_know(tx, &op, &id)?;
            op.stands_as = Some(id);
            op.unfinished = T::is_made_in_steps(&op);
            // They were failures to create it, none to finish it.
            op.failures = 0;
            journal::put(tx, &op)?;
            Ok(Some(op))
        })
    }

    /// What `seen` is made to could not be read, so nothing is known of the changes in
    /// it. Whether the run ends for the account.
    fn look_failed<T: Waits>(&self, seen: &Operation<Change<T>>, err: &Error) -> bool {
        let (now, account, unread) = (now_ms(), seen.account.as_str(), seen.read_with());
        // Any other list would meet the same. A list that wants a sign-in may
        // only be one you have no right to any more, and the others go on.
        let all = matches!(hold(err), Some(Hold::Busy | Hold::Offline));
        let ends = all && !is_busy_with(err, T::SUBJECT);
        // It is not there, or its adapter never reads one like it: asked again it says
        // the same.
        let gone = matches!(err.class(), ErrorClass::NotFound | ErrorClass::Unsupported);
        let kept = self.db.with_immediate_tx(|tx| {
            let mut shown_again = Vec::new();
            if all {
                hold_lane(tx, account, T::SUBJECT, err, now)?;
                return Ok(shown_again);
            }
            for op in journal::open_of(tx, account)? {
                if op.read_with() != unread {
                    continue;
                }
                // The one before it may have changed it since.
                let waits = |op: &Operation<Change<T>>| op.state == OperationState::Waiting;
                let Some(mut op) = journal::get(tx, &op.id)?.filter(waits) else {
                    continue;
                };
                // What was saved over a new item waits for that, whatever becomes of it.
                if op.after.is_some() && (!gone || is_own_name(&op.item)) {
                    continue;
                }
                if gone && taken_back(tx, &op)? {
                    continue;
                }
                op.last_error = Some(op.unread_for(err));
                if T::ONLY_BY_KEY && op.is_lost() && err.class() == ErrorClass::Unsupported {
                    // Only you can see whether it is there.
                    op.ask(now);
                    op.looked = true;
                } else if gone {
                    give_up(tx, &mut op, now)?;
                } else if op.unfinished {
                    // No failure to finish it.
                    op.wait_longer(now);
                } else {
                    op.stand_back(now);
                }
                journal::put(tx, &op)?;
                if !op.state.is_open() {
                    shown_again.extend(replaced::places_of(tx, &op.id)?);
                }
            }
            Ok(shown_again)
        });
        match kept {
            Ok(places) => {
                self.changed_there(T::SUBJECT, places);
                ends
            }
            Err(err) => {
                tracing::warn!(account, %err, "why changes wait could not be kept");
                true
            }
        }
    }

    /// Ask about the change `seen` where its account became another: the list it
    /// was made in may not be there, or be somebody else's.
    fn ask_for_another<T: Waits>(&self, seen: &Operation<Change<T>>) -> DbResult<bool> {
        let now = now_ms();
        self.db.with_immediate_tx(|tx| {
            let op = journal::get::<Change<T>>(tx, &seen.id)?;
            let waits = |op: &Operation<Change<T>>| {
                op.state == OperationState::Waiting && op.is_where(seen)
            };
            let Some(mut op) = op.filter(waits) else {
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
    /// keep that it is about to be sent. `is_none` says of a new one that its provider was
    /// asked for its key and has none.
    fn begin_step<T: Waits>(
        &self,
        seen: &Operation<Change<T>>,
        is_none: bool,
        run: &Run,
    ) -> DbResult<Ready<T>> {
        let now = now_ms();
        // The list may have taken long to read. Its provider may have asked to be
        // left alone meanwhile, or you may have stopped the account.
        if self.waits_as_told(&seen.account, T::SUBJECT, run) {
            return Ok(Ready::Left);
        }
        self.db.with_immediate_tx(|tx| {
            if !journal::take_lease(tx, &self.holder, now)? {
                return Ok(Ready::Left);
            }
            if run.is_held_by(&journal::lane(tx, &seen.account)?, now) {
                return Ok(Ready::Left);
            }
            let Some(op) = journal::get::<Change<T>>(tx, &seen.id)? else {
                return Ok(Ready::Settled);
            };
            // You may have moved it meanwhile: this account has nothing to do with it any
            // more, nor was the other list read.
            let moved = !op.is_where(seen);
            let failed_since = (op.unsure || op.outdated) && op.changed_at_ms != seen.changed_at_ms;
            // You may have made it a part of something meanwhile that is not there yet, or
            // deleted what stands below it.
            let ops = journal::open_of(tx, &seen.account)?;
            let mut this = ops.iter().filter(|other| other.id == op.id);
            let is_put_off = this.any(|op| is_put_off(&ops, op));
            if !op.is_next() || moved || failed_since || is_put_off {
                return Ok(Ready::Left);
            }
            self.what_is_left(tx, op, is_none, now)
        })
    }

    /// [`Self::begin_step`] for `op`, which nothing speaks against.
    fn what_is_left<T: Waits>(
        &self,
        tx: &Connection,
        mut op: Operation<Change<T>>,
        is_none: bool,
        now: i64,
    ) -> DbResult<Ready<T>> {
        if op.change.is_none() {
            return Ok(Ready::Left);
        }
        // Under other settings the same ids may name somebody else's item. They
        // may have come while the list was read.
        if op.made_for != self.account_state(tx, &op.account)? {
            if !taken_back(tx, &op)? {
                op.ask(now);
                journal::put(tx, &op)?;
            }
            return Ok(Ready::Settled);
        }
        if op.kind.is_new() {
            return self.prepared_new(tx, op, is_none, now);
        }
        let row = T::row(tx, &op.account, &op.list, &op.item)?;
        let mut op = match T::prepared(self, tx, op, row.as_ref(), now)? {
            ControlFlow::Continue(op) => op,
            ControlFlow::Break(ready) => return Ok(ready),
        };
        let Some(change) = op.change.clone() else {
            return Ok(Ready::Left);
        };
        let left = match op.is_of_a_move() {
            true => change.remaining_of_moved(row.as_ref()),
            false => change.remaining(row.as_ref()),
        };
        if !matches!(left, Remaining::Nothing) && drop_if_over(tx, &op)? {
            return Ok(Ready::Settled);
        }
        let against = row.as_ref().map(|row| T::speaks_against(tx, &op, row));
        if let Some(err) = against.transpose()?.flatten() {
            op.last_error = Some(kept_error(&err));
            give_up(tx, &mut op, now)?;
            journal::put(tx, &op)?;
            return Ok(Ready::Settled);
        }
        match left {
            Remaining::Nothing => {
                T::followed(self, tx, &op, now)?;
                op.unsure = false;
                op.outdated = false;
                found_done(tx, &mut op, row.as_ref())?;
                landed(tx, op, row.as_ref(), now)?;
                return Ok(Ready::Settled);
            }
            Remaining::Ask(_) => {
                let asked = match &row {
                    Some(row) => T::asks_first(tx, &mut op, row, now)?,
                    None => false,
                };
                if !asked {
                    op.ask(now);
                }
            }
            Remaining::Gone => {
                op.last_error = Some(kept_error(&Error::NotFound(String::new())));
                give_up(tx, &mut op, now)?;
            }
            Remaining::Send(send) => {
                let Some(row) = row else {
                    return Ok(Ready::Left);
                };
                // The provider refused this very version as if it were another: that
                // will not change by sending it again. It goes once more without a
                // version, and no more where it went out so over this very copy.
                let known = change.base.version();
                let sent = match op.outdated {
                    true if known.is_none() && T::changed_since(&change, &row).is_empty() => None,
                    true if known.is_some() && known == row.version() => {
                        (*send).unversioned().zip(row.clone().unversioned())
                    }
                    _ => Some((*send, row.clone())),
                };
                let Some((send, base)) = sent else {
                    give_up(tx, &mut op, now)?;
                    journal::put(tx, &op)?;
                    return Ok(Ready::Settled);
                };
                if T::asks_first(tx, &mut op, &row, now)? {
                    journal::put(tx, &op)?;
                    return Ok(Ready::Settled);
                }
                let mail = op.mailed(tx, &row, op.tells)?;
                if mail.is_some() && !self.has_word(&op) {
                    op.ask_for_mail(now);
                    journal::put(tx, &op)?;
                    return Ok(Ready::Settled);
                }
                op.set_change(change.made_from(base));
                op.send_by(&self.holder);
                op.changed_at_ms = now;
                journal::put(tx, &op)?;
                return Ok(Ready::Send(Box::new(Sending {
                    kind: op.kind,
                    item: send,
                    over: Some(row),
                    // Not where the provider is to tell nobody by now.
                    tells: op.tells && mail == Some(MailTo::Guests),
                    photo: None,
                    resumes: None,
                    key: None,
                    occurrences: Vec::new(),
                })));
            }
        }
        journal::put(tx, &op)?;
        Ok(Ready::Settled)
    }

    /// [`Waits::prepared`] for a task: what its turn left to create is looked for first,
    /// and so is whether the turn a change completes is over.
    pub(super) fn prepared_task(
        &self,
        tx: &Connection,
        mut op: Operation,
        row: Option<&Task>,
        now: i64,
    ) -> DbResult<ControlFlow<Ready<Task>, Operation>> {
        let change = op.change.as_ref().filter(|_| op.kind.creates());
        let created = change.and_then(|change| Some((change.base.clone(), change.target.clone()?)));
        if let Some((completed, created)) = created {
            let rows = task_rows(tx, &op.account, &op.list)?;
            // The turn goes on where the task itself stands open, or does again.
            let open = |row: &Task| matches!(row.status, TaskStatus::Open | TaskStatus::InProgress);
            let goes_on = op.kind == OperationKind::NextTurn && row.is_some_and(open);
            if goes_on || stands_already(&completed, &created, &rows) {
                op.unsure = false;
                landed(tx, op, None, now)?;
                return Ok(ControlFlow::Break(Ready::Settled));
            }
            op.send_by(&self.holder);
            op.changed_at_ms = now;
            journal::put(tx, &op)?;
            let send = Sending {
                kind: op.kind,
                item: created,
                over: None,
                tells: false,
                photo: None,
                resumes: None,
                key: None,
                occurrences: Vec::new(),
            };
            return Ok(ControlFlow::Break(Ready::Send(Box::new(send))));
        }
        let after = row.and_then(|row| op.after_its_turn(row));
        // The task stands there still. Of a check-off you discarded only the turn
        // counts, and that is not over.
        if after.is_none() && (row.is_some() || op.is_dropped_unsure()) && taken_back(tx, &op)? {
            return Ok(ControlFlow::Break(Ready::Settled));
        }
        if let Some((row, left)) = after {
            // Sent as it is, it would complete the next turn too. Made over a task
            // that is done, it would complete none any more.
            self.what_follows(tx, &op, true, now)?;
            let Some(left) = left.filter(|_| !op.taken_back) else {
                op.unsure = false;
                op.outdated = false;
                landed(tx, op, Some(row), now)?;
                return Ok(ControlFlow::Break(Ready::Settled));
            };
            turn_ended(tx, &mut op, row, left)?;
        }
        Ok(ControlFlow::Continue(op))
    }

    /// Keep what the provider answered to the change that went out `over` its copy. Whether
    /// the run ends for the account.
    pub(super) fn keep_answer<T: Waits>(
        &self,
        id: &str,
        (account, list): (&str, &str),
        over: Option<T>,
        answer: Result<Option<T>, Error>,
    ) -> bool {
        let now = now_ms();
        let scope = scope_of(T::SUBJECT);
        let kept = match &answer {
            Ok(row) => self.cache.changing(scope, account, list, |tx| {
                let Some(mut op) = journal::get::<Change<T>>(tx, id)? else {
                    return Ok(None);
                };
                // Another running Aperio took over and looks for itself.
                if !op.is_sent_by(&self.holder) {
                    return Ok(None);
                }
                // Sent without a version, it still says which one it was laid over.
                if let Some((change, over)) = op.change.clone().zip(over.clone()) {
                    if change.base.version().is_none() && over.version().is_some() {
                        op.set_change(change.made_from(over));
                    }
                }
                if let Some(new) = row.as_ref().filter(|_| op.kind.is_new()) {
                    clear_lane(tx, account, Some(family(T::SUBJECT)))?;
                    arrived(tx, op, new, now)?;
                    return Ok(None);
                }
                // Another server by now, where the same ids name something else.
                if op.made_for == self.account_state(tx, account)? {
                    if T::answered(self, tx, &op, row.as_ref(), now)? {
                        put_or_drop(tx, account, list, &op.item, row.as_ref())?;
                    }
                    self.keep_undone(tx, (account, list), (row.as_ref(), Some(&op)), now)?;
                    clear_lane(tx, account, Some(family(T::SUBJECT)))?;
                    T::followed(self, tx, &op, now)?;
                }
                landed(tx, op, row.as_ref(), now)?;
                Ok(None)
            }),
            Err(err) => self.db.with_immediate_tx(|tx| {
                let Some(op) = journal::get::<Change<T>>(tx, id)? else {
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
        let failed = answer.err();
        if failed
            .as_ref()
            .is_some_and(|err| err.landed() != Landed::Never)
        {
            let _ = self.cache.invalidate(account, scope, list);
        }
        let alone = failed.is_some_and(|err| is_busy_with(&err, T::SUBJECT));
        match kept {
            Ok(Some(StepOutcome::Held(_))) => !alone,
            Ok(_) => false,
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
        for account in accounts.into_keys() {
            let told = |subject| (subject, self.told_to_wait(&account, subject, now));
            let told: HashMap<Subject, _> = Subject::ALL.into_iter().map(told).collect();
            let due = self.db.with_read_conn(|c| -> DbResult<_> {
                let lane = journal::lane(c, &account)?;
                if lane.paused {
                    return Ok(None);
                }
                let held = lane.pause.and_then(|pause| pause.at(now).left(now));
                let due_in = |op: &AnyOperation| {
                    let own = op.pause.and_then(|pause| pause.at(now).left(now));
                    let left = own.max(told[&op.kind.subject()]).max(held);
                    // What is due already is on its way, or could not go a moment ago.
                    left.filter(|left| !left.is_zero()).unwrap_or(LONGEST_SLEEP)
                };
                let ops = journal::open_of(c, &account)?;
                // Where nothing goes, the list says what holds the account.
                let due = ops.iter().filter(|op| op.is_next()).map(due_in).min();
                Ok(Some(due.unwrap_or(LONGEST_SLEEP)))
            });
            if let Some(due) = due? {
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

impl<C> Operation<C> {
    /// Whether it stands back by itself.
    fn holds(&self, now: i64) -> bool {
        self.pause.is_some_and(|pause| pause.at(now).holds(now))
    }
}

/// The change among `ops` that `op` waits for, though it was not made after it:
///
/// - The one that opens the turn again whose end `op` creates something for. Once that
///   arrived `op` is not to come; where it does not, it is.
/// - The last one made to what the item of `op` is a part of ([`whole_of`]).
/// - The one that creates the task `op` makes its own a part of.
/// - The last one that deletes a subtask of the task `op` deletes the original of: you
///   may be asked about that one, and keep it. Two that stand below one another do not
///   wait.
pub(super) fn put_off_by<'a>(
    ops: &'a [AnyOperation],
    op: &AnyOperation,
) -> Option<&'a AnyOperation> {
    let subject = op.kind.subject();
    let whole = whole_of(subject, &op.item);
    let new = hangs_on(op);
    fn below(op: &AnyOperation) -> Option<&str> {
        op.change.as_ref()?.deletes_below()
    }
    let holds = |other: &&'a AnyOperation| {
        let reopens = || other.change.as_ref().is_some_and(AnyChange::reopens);
        other.state.is_open()
            && other.kind.subject() == subject
            && (&other.account, &other.list) == (&op.account, &op.list)
            && match whole {
                Some(whole) => other.item == whole,
                None if other.kind.is_new() => Some(other.item.as_str()) == new,
                None if op.is_of_a_move() => {
                    below(other) == Some(op.item.as_str()) && below(op) != Some(other.item.as_str())
                }
                None => op.kind.is_of_a_turn() && other.item == op.item && reopens(),
            }
    };
    ops.iter().rev().find(holds)
}

/// Whether `op` waits for another change among `ops`, though it was not made after it
/// ([`put_off_by`]). Also for one that was turned away, where it cannot go without that.
pub(super) fn is_put_off(ops: &[AnyOperation], op: &AnyOperation) -> bool {
    hangs_on(op).is_some() || put_off_by(ops, op).is_some()
}

/// The new task `op` makes its own a part of.
fn hangs_on(op: &AnyOperation) -> Option<&str> {
    op.change.as_ref()?.hangs_on()
}

/// The change that has to arrive before `id` and all others in between: itself
/// where it waits for none.
fn first_before<'a>(ops: &'a [AnyOperation], id: &'a str) -> &'a str {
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

/// Save, create or delete a task. The provider's answer, `None` for one that is gone,
/// and for what a turn left to create: nothing here waits for that.
pub(super) async fn send_task(
    ext: &dyn TasksFeature,
    sending: Sending<Task>,
) -> cal_core::Result<Option<Task>> {
    let Sending {
        kind,
        item: row,
        key,
        ..
    } = sending;
    if kind.creates() {
        let mut new = NewTask::copy_of(&row);
        new.key = key.or_else(|| key_of_new(&row.id));
        let created = ext.create_task(&row.list_id, new).await;
        return created.map(|created| kind.is_new().then_some(created));
    }
    if kind.is_deletion() {
        return deleted(
            kind,
            ext.delete_task(&ItemRef::new(row.list_id, row.id)).await,
        );
    }
    ext.update_task(row).await.map(Some)
}

/// [`send_task`] for a contact, over the very version it was read in. A new one takes its
/// picture along.
pub(super) async fn send_contact(
    ext: &dyn ContactsFeature,
    sending: Sending<Contact>,
) -> cal_core::Result<Option<Contact>> {
    let Sending {
        kind,
        item: row,
        photo,
        key,
        ..
    } = sending;
    if kind.is_new() {
        let mut new = NewContact::copy_of(&row, photo);
        new.key = key.or_else(|| key_of_new(&row.id));
        return ext.create_contact(&row.list_id, new).await.map(Some);
    }
    if kind.is_deletion() {
        let contact = ItemRef::new(&row.list_id, &row.id).seen_as(row.etag);
        return deleted(kind, ext.delete_contact(&contact).await);
    }
    ext.update_contact(row).await.map(Some)
}

/// What the answer to a deletion leaves. One of something that is gone is done.
pub(super) fn deleted<T>(
    kind: OperationKind,
    answer: cal_core::Result<()>,
) -> cal_core::Result<Option<T>> {
    match answer {
        Err(err) if step_outcome(kind, &err) != StepOutcome::Landed => Err(err),
        _ => Ok(None),
    }
}
