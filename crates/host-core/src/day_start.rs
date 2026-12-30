//! The start of a day: what Aperio does with your tasks by itself, what the review of the day
//! shows, and what you decide there (DESIGN-core-frontends.md §3.34). Which tasks these are
//! says [`cal_core::day_start`].

use std::collections::{HashMap, HashSet};

use cal_core::day_start::{
    day_for, next_turn_words, pinned_words, taken_back_words, Carried, Carry, CarryTo, DayStart,
    DayStartDue, DayStartList, DayStartNotice, DayStartReview, DecidedForAll,
};
use cal_core::failure_words::{failure_of_writes, write_failed, Failure, WritesStep};
use cal_core::message::Message;
use cal_core::operation::{is_leaving, SavedBy};
use cal_core::outcome::{Outcome, Stands};
use cal_core::settings::Settings;
use cal_core::task_change::TaskChange;
use cal_core::visibility::{SourceKind, Visibility};
use cal_core::{Error, Task, TaskStatus, WriteError};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::cache::{own_person, Lookup};
use crate::task_actions::{followed, items, not_all_followed, TaskActions, TaskToChange};
use crate::task_family::task_by_now;
use crate::task_status::{change_status, StatusChange, StatusesWritten};
use crate::task_write::{update_task, TaskSave};
use crate::user_prefs::settings;

/// The start of a day with the tasks this device shows.
pub struct DayStarts<'a> {
    pub tasks: TaskActions<'a>,
    pub shown: Visibility,
    /// The day it is on this device.
    pub today: NaiveDate,
}

/// How well the accounts were read before a day begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountsRead {
    /// One takes too long.
    InPart,
    /// A list that was never read may still come.
    Once,
    /// What did not come by now is not waited for: one that can never be read would keep the
    /// day open for good.
    Again,
}

impl AccountsRead {
    /// Whether it can be said that nothing comes up.
    fn are_enough(self, is_whole: bool) -> bool {
        match self {
            Self::InPart => false,
            Self::Once => is_whole,
            Self::Again => true,
        }
    }
}

/// What the start of a day did, and whether there is something for you.
#[derive(Debug, Default, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayBegun {
    /// What it did by itself, and what you are reminded of. Nothing where there is neither.
    pub said: Message,
    /// The review has something for you.
    pub opens: bool,
    /// For somebody who does not look at Aperio now.
    pub notice: Option<DayStartNotice>,
    /// What it did with tasks whose day has passed, each to be taken back.
    pub offers: Vec<CarryOffer>,
}

/// Beside a button that takes it back.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CarryOffer {
    pub said: Message,
    /// Nothing where all of them belong where they are now.
    pub back: Option<CarryBack>,
}

/// Tasks that went to another day by themselves.
#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct CarryBack {
    /// Where they went; `null` for the backlog.
    day: Option<NaiveDate>,
    tasks: Vec<WentElsewhere>,
}

#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
struct WentElsewhere {
    /// On the day and at the time it was before.
    was: Task,
    /// Its own day had passed. Else it went along with one above it.
    is_own: bool,
}

/// What you decide in the review of a day, about the tasks as it shows them.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum ReviewDecision {
    /// It is due today.
    DueToday { task: Task },
    /// Back to the backlog without its deadline.
    Undate { task: Task },
    /// It goes there, and what is below it goes along where its list has it so.
    Carry { task: Task, to: CarryTo },
    /// All of a part of the review.
    All {
        tasks: Vec<Task>,
        act: DecidedForAll,
    },
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReviewDecided {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// The ids of those that are decided on, as they were shown.
    pub gone: Vec<String>,
    /// An account was asked for it who you are there, and it is known since.
    pub person_found: bool,
}

/// The tasks of one account.
#[derive(Default)]
struct OfAccount {
    tasks: Vec<Task>,
    lists: HashMap<String, DayStartList>,
}

/// How an account is asked who you are there. It is asked only where that was never noted.
#[derive(Clone, Copy, PartialEq)]
enum Asks {
    /// The day waits for the answer.
    Waits,
    /// Nothing on the screen does: it is read again once the answer came.
    Behind,
}

struct Morning {
    accounts: Vec<OfAccount>,
    settings: Settings,
    /// Each list was read, now or earlier.
    is_whole: bool,
}

/// One task that went to another day.
struct Put {
    /// As it was, by the name it has since.
    was: Task,
    is_own: bool,
    saved: Task,
}

/// What several writes made of the tasks they were for.
#[derive(Default)]
struct Wrote {
    /// The ids they had before.
    gone: Vec<String>,
    saved: Vec<Task>,
    failures: Vec<WriteError>,
}

impl OfAccount {
    fn on(&self, day: NaiveDate) -> DayStart<'_> {
        DayStart::of(&self.tasks, &self.lists, day)
    }
}

impl Morning {
    fn on(&self, day: NaiveDate) -> Vec<DayStart<'_>> {
        self.accounts
            .iter()
            .map(|account| account.on(day))
            .collect()
    }

    fn come_up(&self, day: NaiveDate, carries: bool) -> usize {
        let days = self.on(day);
        let days = days.iter();
        days.map(|day| day.comes_up(&self.settings, carries)).sum()
    }
}

impl DayStarts<'_> {
    /// Do what is `due`. The answer says as well what of it is over for the day: where nothing
    /// came up, only if the accounts were read well enough to say so.
    pub async fn begin(
        &self,
        due: DayStartDue,
        read: AccountsRead,
    ) -> cal_core::Result<(DayBegun, DayStartDue)> {
        let mut morning = self.read(Asks::Waits).await?;
        let mut begun = DayBegun::default();
        let mut over = DayStartDue::default();
        let mut saved = Vec::new();
        if due.pin {
            let to_pin = |account: &OfAccount| -> Vec<Task> {
                let due = account.on(self.today).to_pin();
                due.into_iter().cloned().collect()
            };
            let due: Vec<_> = morning.accounts.iter().flat_map(to_pin).collect();
            over.pin = !due.is_empty() || read.are_enough(morning.is_whole);
            let due = due.into_iter().map(|task| (task, true)).collect();
            let put = self.put(due, Some(self.today)).await;
            if !put.is_empty() {
                begun.said = pinned_words(put.len()).into();
                saved.extend(put.into_iter().map(|put| put.saved));
                // The review goes by where they are now, and so does what is carried: a list
                // that came meanwhile may be the first with somebody else's tasks.
                match self.read(Asks::Waits).await {
                    Ok(now) => morning = now,
                    Err(err) => {
                        tracing::warn!(%err, "the tasks of the day cannot be read again");
                        return Ok((self.with_waiting(begun, &saved), over));
                    }
                }
            }
        }
        if due.review {
            let comes_up = morning.come_up(self.today, due.carry);
            begun.opens = comes_up > 0;
            begun.notice = begun.opens.then(|| DayStartNotice::of(comes_up));
            let (reminders, mut carried) = self.found(&morning);
            begun.said = begun.said.then(reminders);
            if !due.carry {
                carried = Default::default();
            }
            over.review = begun.opens
                || carried.iter().any(|(_, tasks)| !tasks.is_empty())
                || read.are_enough(morning.is_whole);
            over.carry = over.review && due.carry;
            for (to, tasks) in carried {
                let put = self.put(tasks, to.day(self.today)).await;
                if put.is_empty() {
                    continue;
                }
                let count = counted(put.iter().map(|put| put.is_own));
                begun.said = begun.said.then(to.by_itself(count));
                saved.extend(put.iter().map(|put| put.saved.clone()));
                begun.offers.push(CarryOffer {
                    said: to.to_take_back(count).into(),
                    back: self.back(to, put),
                });
            }
        }
        Ok((self.with_waiting(begun, &saved), over))
    }

    fn with_waiting(&self, begun: DayBegun, saved: &[Task]) -> DayBegun {
        let waits = self.tasks.waiting().of_saved(&items(saved), true);
        DayBegun {
            said: begun.said.then(waits),
            ..begun
        }
    }

    /// What you are reminded of, in words, and the tasks that go somewhere by themselves.
    fn found(&self, morning: &Morning) -> (Message, Vec<(CarryTo, Vec<(Task, bool)>)>) {
        let days = morning.on(self.today);
        let review = DayStartReview::of(&days, &morning.settings);
        let groups = review.reminders.into_iter();
        let reminders = groups.fold(Message::default(), |said, group| said.then(group.summary));
        let carried: Vec<Carried> = days.iter().map(DayStart::carried).collect();
        let named = |carries: &[Carry]| -> Vec<(Task, bool)> {
            let named = |carry: &Carry| (carry.task.clone(), carry.is_own);
            carries.iter().map(named).collect()
        };
        let to_today = carried.iter().flat_map(|carried| named(&carried.to_today));
        let to_backlog = carried
            .iter()
            .flat_map(|carried| named(&carried.to_backlog));
        let carried = vec![
            (CarryTo::Today, to_today.collect()),
            (CarryTo::Backlog, to_backlog.collect()),
        ];
        (reminders, carried)
    }

    /// How `put`, which went `to`, is taken back. One due today stays: its place is today.
    fn back(&self, to: CarryTo, put: Vec<Put>) -> Option<CarryBack> {
        let stays = |put: &Put| to == CarryTo::Today && put.was.deadline_date == Some(self.today);
        let tasks: Vec<_> = put
            .into_iter()
            .filter(|put| !stays(put))
            .map(|Put { was, is_own, .. }| WentElsewhere { was, is_own })
            .collect();
        (!tasks.is_empty()).then(|| CarryBack {
            day: to.day(self.today),
            tasks,
        })
    }

    /// What the review shows now.
    pub async fn review(&self) -> cal_core::Result<DayStartReview> {
        let morning = self.read(Asks::Behind).await?;
        Ok(DayStartReview::of(
            &morning.on(self.today),
            &morning.settings,
        ))
    }

    /// How much comes up on each of `days`, as the tasks are now, and as what is left over
    /// still goes elsewhere by itself or not.
    pub async fn comes_up(&self, days: &[(NaiveDate, bool)]) -> cal_core::Result<Vec<usize>> {
        let morning = self.read(Asks::Behind).await?;
        let days = days.iter();
        let come_up = days.map(|(day, carries)| morning.come_up(*day, *carries));
        Ok(come_up.collect())
    }

    /// Put the tasks of `back` where they were. One that went on since is left alone.
    pub async fn take_back(&self, back: CarryBack) -> Outcome {
        let writes = &self.tasks.writes;
        let mut wrote = Wrote::default();
        let mut own = Vec::new();
        for WentElsewhere { was, is_own } in back.tasks {
            let Some(now) = task_by_now(writes, &was).await else {
                continue;
            };
            if is_leaving(now.pending) || now.scheduled_date != back.day {
                continue;
            }
            let task = Task {
                scheduled_date: was.scheduled_date,
                scheduled_time: was.scheduled_time,
                scheduled_end_time: was.scheduled_end_time,
                ..now.clone()
            };
            let saved = self.save(task, now, SavedBy::You).await;
            if saved.is_ok() {
                own.push(is_own);
            }
            wrote.note(&was.id, saved);
        }
        let Wrote {
            gone,
            saved,
            failures,
        } = wrote;
        let done = match failures.is_empty() || !gone.is_empty() {
            true => taken_back_words(counted(own.into_iter())).into(),
            false => Message::default(),
        };
        self.outcome(done, &saved, &failures, WritesStep::Undo)
    }

    /// What several writes say: `done`, what of it waits, and what became of the rest.
    fn outcome(
        &self,
        done: Message,
        saved: &[Task],
        failures: &[WriteError],
        step: WritesStep,
    ) -> Outcome {
        let waits = self.tasks.waiting().of_saved(&items(saved), true);
        if failures.is_empty() {
            return Outcome::whole(done.then(waits));
        }
        let failures: Vec<_> = failures.iter().map(Failure::from).collect();
        let failure = failure_of_writes(step, &failures, !saved.is_empty());
        Outcome {
            said: done.then(write_failed(&failure)).then(waits),
            stands: match saved.is_empty() {
                true => Stands::Nothing,
                false => Stands::Partly,
            },
        }
    }

    pub async fn decide(&self, decision: ReviewDecision) -> ReviewDecided {
        match decision {
            ReviewDecision::DueToday { task } => {
                self.dated(task, TaskChange::DueOn { day: self.today })
                    .await
            }
            ReviewDecision::Undate { task } => self.dated(task, TaskChange::Undate).await,
            ReviewDecision::Carry { task, to } => self.carry(task, to).await,
            ReviewDecision::All {
                tasks,
                act: DecidedForAll::Done,
            } => self.all_done(tasks).await,
            ReviewDecision::All { tasks, act } => self.all_carried(tasks, act).await,
        }
    }

    async fn dated(&self, task: Task, change: TaskChange) -> ReviewDecided {
        let id = task.id.clone();
        let today = self.today;
        let done = self
            .tasks
            .change(TaskToChange {
                task,
                change,
                today,
            })
            .await;
        ReviewDecided {
            gone: match done.outcome.stands {
                Stands::Nothing => Vec::new(),
                _ => vec![id],
            },
            outcome: done.outcome,
            person_found: done.person_found,
        }
    }

    async fn carry(&self, task: Task, to: CarryTo) -> ReviewDecided {
        let decided = |outcome, gone| ReviewDecided {
            outcome,
            gone,
            person_found: false,
        };
        if let Some(why) = self.tasks.only_to_read(&task).await {
            return decided(why.outcome, Vec::new());
        }
        // What cannot be read stays where it is, as one that is not yours to move.
        let mut along = match self.read(Asks::Behind).await {
            Ok(morning) => morning.along(&task, self.today, true),
            Err(err) => return decided(Outcome::failed(&err), Vec::new()),
        };
        // One that is there already goes nowhere.
        along.retain(|below| self.there(below, to).0 != *below);
        let others = along.len();
        let (own, day) = self.moved(&task, to).await;
        let own = match own {
            Ok(own) => own,
            Err(err) => return decided(Outcome::failed(&err), Vec::new()),
        };
        let mut is_next_turn = day.is_some_and(|day| to.day(self.today) != Some(day));
        let mut wrote = Wrote::default();
        for below in along {
            let (saved, day) = self.moved(&below, to).await;
            is_next_turn |= day.is_some_and(|day| to.day(self.today) != Some(day));
            wrote.note(&below.id, saved);
        }
        let said: Message = match is_next_turn {
            true => next_turn_words().into(),
            false => to.said(&task.title).into(),
        };
        let mut gone = wrote.gone;
        gone.push(task.id);
        wrote.saved.push(own);
        let waits = self
            .tasks
            .waiting()
            .of_saved(&items(&wrote.saved), others > 0);
        let outcome = match wrote.failures.is_empty() {
            true => Outcome::whole(said.then(followed(others)).then(waits)),
            false => {
                let behind = not_all_followed(others, &wrote.failures);
                Outcome::partly(said.then(behind).then(waits))
            }
        };
        decided(outcome, gone)
    }

    /// Put one task there because you said so, and on which day that is.
    async fn moved(&self, task: &Task, to: CarryTo) -> (cal_core::Result<Task>, Option<NaiveDate>) {
        let (put, day) = self.there(task, to);
        let saved = match put == *task {
            true => Ok(put),
            false => self.save(put, task.clone(), SavedBy::You).await,
        };
        (saved, day)
    }

    /// The task as it stands there, and on which day that is.
    fn there(&self, task: &Task, to: CarryTo) -> (Task, Option<NaiveDate>) {
        let writes = &self.tasks.writes;
        let can = writes
            .operations
            .task_capabilities(&writes.account_of(&task.list_id));
        // Behind the last turn of its series it goes where you said.
        let turn = |day| day_for(task, day, can.reschedule_single_occurrence).unwrap_or(day);
        let day = to.day(self.today).map(turn);
        let put = put_on(day).made(task, self.tasks.changed_in(&task.list_id));
        (put, day)
    }

    async fn all_carried(&self, tasks: Vec<Task>, act: DecidedForAll) -> ReviewDecided {
        let to = match act {
            DecidedForAll::Backlog => CarryTo::Backlog,
            _ => CarryTo::Today,
        };
        let along = match self.read(Asks::Behind).await {
            Ok(morning) => {
                let below = tasks
                    .iter()
                    .flat_map(|task| morning.along(task, self.today, false));
                below.collect()
            }
            Err(err) => {
                return ReviewDecided {
                    outcome: Outcome::failed(&err),
                    gone: Vec::new(),
                    person_found: false,
                }
            }
        };
        let own: HashSet<String> = tasks.iter().map(|task| task.id.clone()).collect();
        let mut asked = HashSet::new();
        let mut wrote = Wrote::default();
        let mut is_next_turn = false;
        for task in [tasks, along].concat() {
            if !asked.insert(task.id.clone()) {
                continue;
            }
            let (saved, day) = self.moved(&task, to).await;
            let is_there = saved.is_ok();
            wrote.note(&task.id, saved);
            is_next_turn |= is_there && day.is_some_and(|day| to.day(self.today) != Some(day));
        }
        let more = match is_next_turn {
            true => next_turn_words().into(),
            false => Message::default(),
        };
        self.all_decided(wrote, &own, act, more)
    }

    async fn all_done(&self, tasks: Vec<Task>) -> ReviewDecided {
        let own: HashSet<String> = tasks.iter().map(|task| task.id.clone()).collect();
        let mut wrote = Wrote::default();
        let mut went_along = 0;
        let mut was_found = false;
        for task in tasks {
            let id = task.id.clone();
            let press = StatusChange {
                task,
                status: Some(TaskStatus::Completed),
                today: self.today,
                by: SavedBy::You,
            };
            // One after the other: tasks above them go by what is done below.
            match change_status(&self.tasks.writes, press).await {
                Ok(changed) => {
                    let StatusesWritten {
                        saved,
                        own_failure,
                        failures,
                        person_found,
                    } = changed.written;
                    was_found |= person_found;
                    let has_it = own_failure
                        .as_deref()
                        .is_none_or(|own| Error::from(own.clone()).status_landed());
                    if has_it {
                        went_along += changed.others.saturating_sub(failures.len());
                        wrote.gone.push(id);
                    }
                    wrote.saved.extend(saved);
                    wrote.failures.extend(own_failure.map(|own| *own));
                    wrote.failures.extend(failures);
                }
                Err(err) => wrote.failures.push(err.to_write_error()),
            }
        }
        let more = followed(went_along);
        ReviewDecided {
            person_found: was_found,
            ..self.all_decided(wrote, &own, DecidedForAll::Done, more)
        }
    }

    /// What is said of all tasks of a part, of which `own` are the rows. `more` stands behind
    /// how many it was done with.
    fn all_decided(
        &self,
        wrote: Wrote,
        own: &HashSet<String>,
        act: DecidedForAll,
        more: Message,
    ) -> ReviewDecided {
        let done = wrote.gone.iter().filter(|id| own.contains(*id)).count();
        let said = match done {
            0 => Message::default(),
            _ => Message::from(act.said(done)).then(more),
        };
        ReviewDecided {
            outcome: self.outcome(said, &wrote.saved, &wrote.failures, WritesStep::Batch),
            gone: wrote.gone,
            person_found: false,
        }
    }

    /// Put `tasks` on `day`, or into the backlog, without being asked to. One after the
    /// other: side by side, a provider turns some away. One that somebody changed since it
    /// was read is left to them. What fails stands in the list of the pending changes.
    async fn put(&self, tasks: Vec<(Task, bool)>, day: Option<NaiveDate>) -> Vec<Put> {
        let mut put = Vec::new();
        for (planned, is_own) in tasks {
            let Some(now) = task_by_now(&self.tasks.writes, &planned).await else {
                continue;
            };
            if !stands_as(&planned, &now) || now.scheduled_date == day {
                continue;
            }
            let task = put_on(day).made(&now, self.tasks.changed_in(&now.list_id));
            match self.save(task, now.clone(), SavedBy::Aperio).await {
                Ok(saved) => put.push(Put {
                    was: Task {
                        scheduled_date: now.scheduled_date,
                        scheduled_time: now.scheduled_time,
                        scheduled_end_time: now.scheduled_end_time,
                        ..saved.clone()
                    },
                    is_own,
                    saved,
                }),
                Err(err) => tracing::warn!(%err, "a task was not put on another day"),
            }
        }
        put
    }

    async fn save(&self, task: Task, before: Task, by: SavedBy) -> cal_core::Result<Task> {
        let save = TaskSave {
            task,
            before,
            may_wait: true,
            by,
        };
        update_task(&self.tasks.writes, save).await
    }

    /// The tasks of the lists that are shown on this device.
    async fn read(&self, asks: Asks) -> cal_core::Result<Morning> {
        let TaskActions { reads, writes } = &self.tasks;
        let settings = settings(&writes.db.shared());
        let mut accounts: Vec<(String, OfAccount)> = Vec::new();
        let mut seen = HashSet::new();
        let mut is_whole = reads.has_read_task_lists();
        for row in reads.task_lists(writes.registry.plugins()).await? {
            let (id, read_only) = (row.inner.id, row.inner.read_only);
            let is_shown = self.shown.shows(SourceKind::Tasks, &id, read_only);
            // Two accounts may have one list.
            if !is_shown || !seen.insert(id.clone()) {
                continue;
            }
            let tasks = match reads.tasks(&id).await {
                Ok(tasks) => tasks,
                Err(err) => {
                    tracing::warn!(list_id = %id, %err, "a task list is left out of the day");
                    is_whole = false;
                    continue;
                }
            };
            is_whole &= reads.has_read_tasks(&id);
            let account = writes.account_of(&id);
            let set = settings.of_list(&id);
            let list = DayStartList {
                me: None,
                coupled: set.cascade,
                carry_over: set.carry_over_default,
                moves_turns: writes
                    .operations
                    .task_capabilities(&account)
                    .reschedule_single_occurrence,
                read_only,
            };
            let at = accounts.iter().position(|(known, _)| *known == account);
            let at = at.unwrap_or_else(|| {
                accounts.push((account, OfAccount::default()));
                accounts.len() - 1
            });
            let of = &mut accounts[at].1;
            of.tasks.extend(tasks);
            of.lists.insert(id, list);
        }
        for (account, of) in &mut accounts {
            // One that somebody moved stands in two lists until both are read again.
            let mut ids = HashSet::new();
            of.tasks.retain(|task| ids.insert(task.id.clone()));
            if of.tasks.iter().any(|task| !task.assignees.is_empty()) {
                let me = self.me(account, asks, of.lists.keys().next()).await;
                for list in of.lists.values_mut() {
                    list.me.clone_from(&me);
                }
            }
        }
        Ok(Morning {
            accounts: accounts.into_iter().map(|(_, of)| of).collect(),
            settings,
            is_whole,
        })
    }

    /// Your id at an account that has `list`, `None` where that is not known.
    async fn me(&self, account: &str, asks: Asks, list: Option<&String>) -> Option<String> {
        let TaskActions { reads, writes } = &self.tasks;
        if asks == Asks::Behind {
            return reads.person_so_far(list?).map(|me| me.id);
        }
        let ext = writes.registry.task_adapter(account)?;
        match own_person(writes.cache, ext.as_ref(), account, Lookup::OnlyUnknown).await {
            Ok(me) => me.map(|me| me.id),
            Err(err) => {
                tracing::warn!(%account, %err, "who you are is unknown: every task counts as yours");
                None
            }
        }
    }
}

impl Morning {
    /// What goes along with `task` ([`DayStart::along`]).
    fn along(&self, task: &Task, today: NaiveDate, with_others: bool) -> Vec<Task> {
        let has_it = |account: &&OfAccount| account.lists.contains_key(&task.list_id);
        let Some(account) = self.accounts.iter().find(has_it) else {
            return Vec::new();
        };
        let along = account.on(today).along(task, with_others);
        along.into_iter().cloned().collect()
    }
}

impl Wrote {
    fn note(&mut self, id: &str, saved: cal_core::Result<Task>) {
        match saved {
            Ok(saved) => {
                self.gone.push(id.to_owned());
                self.saved.push(saved);
            }
            Err(err) => self.failures.push(err.to_write_error()),
        }
    }
}

/// As how many tasks these count: what went along does not, unless nothing else went.
fn counted(own: impl ExactSizeIterator<Item = bool>) -> usize {
    let all = own.len();
    match own.filter(|is_own| *is_own).count() {
        0 => all,
        own => own,
    }
}

fn put_on(day: Option<NaiveDate>) -> TaskChange {
    match day {
        Some(day) => TaskChange::PutOnDay { day },
        None => TaskChange::ToBacklog,
    }
}

/// Nobody decided about it since it was read.
fn stands_as(planned: &Task, now: &Task) -> bool {
    let facts = |task: &Task| (task.scheduled_date, task.deadline_date, task.status);
    facts(planned) == facts(now) && planned.list_id == now.list_id && !is_leaving(now.pending)
}

#[cfg(test)]
#[path = "day_start_tests.rs"]
mod tests;
