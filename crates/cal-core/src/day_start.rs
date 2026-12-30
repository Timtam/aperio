//! The start of a day: which tasks you decide about, which go along by themselves, which you
//! are reminded of, when it is due, and what is said of it (DESIGN-core-frontends.md §3.34).
//!
//! A task whose deletion waits is still in its list. Nothing here picks it or counts it:
//! writing it would take the deletion back.

use std::collections::{HashMap, HashSet, VecDeque};

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};

use crate::message::{key, Message, Sentence, Slot};
use crate::moved_words::count;
use crate::operation::is_leaving;
use crate::settings::Settings;
use crate::spawn::turns_left;
use crate::task_assignment::mine_or_unassigned;
use crate::task_occurrences::next_task_occurrence;
use crate::{Task, TaskStatus};

/// What a list does at the start of a day with a task whose day has passed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum CarryOverDefault {
    /// Ask in the review.
    #[default]
    Ask,
    /// Move it to today, silently.
    Today,
    /// Move it to the backlog, silently.
    Backlog,
}

/// What counts in a task list as a day starts.
#[derive(Clone, Debug, Default)]
pub struct DayStartList {
    /// Who you are there. Where that is not known, every task counts as yours.
    pub me: Option<String>,
    /// The tasks above and below each other go together there.
    pub coupled: bool,
    pub carry_over: CarryOverDefault,
    /// One turn of a repeating task can be put on any day there. Elsewhere its day is the one
    /// the series counts from, and another one does not last.
    pub moves_turns: bool,
    /// Nothing can be changed there, so nothing of it is decided.
    pub read_only: bool,
}

/// The tasks of one account as a day starts.
pub struct DayStart<'a> {
    tasks: &'a [Task],
    lists: &'a HashMap<String, DayStartList>,
    today: NaiveDate,
    by_id: HashMap<&'a str, &'a Task>,
    below: HashMap<&'a str, Vec<&'a Task>>,
}

/// What becomes of the tasks whose day has passed.
#[derive(Default)]
pub struct Carried<'a> {
    /// You are asked about them.
    pub ask: Vec<&'a Task>,
    pub to_today: Vec<Carry<'a>>,
    pub to_backlog: Vec<Carry<'a>>,
}

/// A task that goes to another day by itself.
#[derive(Clone, Copy)]
pub struct Carry<'a> {
    pub task: &'a Task,
    /// Its own day has passed. Else it goes along with one above it, and is not counted.
    pub is_own: bool,
}

/// The tasks you are reminded of, each in one of them.
#[derive(Default)]
pub struct Reminded<'a> {
    /// Planned for today, at no time.
    pub untimed: Vec<&'a Task>,
    pub due_today: Vec<&'a Task>,
    /// Due soon, and in how many days.
    pub due_soon: Vec<(&'a Task, u32)>,
}

/// What the review of a day shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayStartReview {
    /// Their deadline has passed.
    pub overdue: Vec<ReviewRow>,
    /// Their day has passed.
    pub slipped: Vec<ReviewRow>,
    /// Nothing is to be decided about these.
    pub reminders: Vec<ReviewReminders>,
}

/// A task in the review, and what it is there for.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReviewRow {
    pub task: Task,
    pub why: Message,
}

/// Why you are reminded of a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum RemindedOf {
    PlannedToday,
    DueToday,
    DueSoon,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReviewReminders {
    pub of: RemindedOf,
    pub summary: Message,
    pub rows: Vec<ReviewRow>,
}

fn is_to_do(task: &Task) -> bool {
    let is_over = matches!(task.status, TaskStatus::Completed | TaskStatus::Cancelled);
    !is_over && !is_leaving(task.pending)
}

impl<'a> DayStart<'a> {
    /// `tasks` are those of the account that are shown here, each once.
    pub fn of(
        tasks: &'a [Task],
        lists: &'a HashMap<String, DayStartList>,
        today: NaiveDate,
    ) -> Self {
        let mut below: HashMap<&str, Vec<&Task>> = HashMap::new();
        for task in tasks {
            if let Some(above) = task.parent_id.as_deref() {
                below.entry(above).or_default().push(task);
            }
        }
        Self {
            tasks,
            lists,
            today,
            by_id: tasks.iter().map(|task| (&*task.id, task)).collect(),
            below,
        }
    }

    fn list(&self, task: &Task) -> Option<&'a DayStartList> {
        self.lists.get(&task.list_id)
    }

    /// Nobody else has it.
    fn is_mine(&self, task: &Task) -> bool {
        let me = self.list(task).and_then(|list| list.me.as_deref());
        mine_or_unassigned(task.assignees.iter().map(|who| &*who.id), me)
    }

    fn is_coupled(&self, task: &Task) -> bool {
        self.list(task).is_some_and(|list| list.coupled)
    }

    fn can_be_changed(&self, task: &Task) -> bool {
        !self.list(task).is_some_and(|list| list.read_only)
    }

    /// You can decide about it, and nobody else does.
    fn is_up_to_you(&self, task: &Task) -> bool {
        is_to_do(task) && self.can_be_changed(task) && self.is_mine(task)
    }

    /// What is still to be done below it, however deep, also below what is done.
    pub fn to_do_below(&self, task: &Task) -> Vec<&'a Task> {
        // A provider may deliver a circle of parents.
        let mut seen: HashSet<&str> = HashSet::from([&*task.id]);
        let mut found = Vec::new();
        let mut next: VecDeque<&'a Task> = self.just_below(&task.id).collect();
        while let Some(task) = next.pop_front() {
            if seen.insert(&task.id) {
                next.extend(self.just_below(&task.id));
                found.push(task);
            }
        }
        found.retain(|task| is_to_do(task));
        found
    }

    fn just_below(&self, id: &str) -> impl Iterator<Item = &'a Task> + '_ {
        self.below.get(id).into_iter().flatten().copied()
    }

    /// Of a project its tasks come up, not itself.
    fn is_project(&self, task: &Task) -> bool {
        !self.to_do_below(task).is_empty()
    }

    fn is_overdue(&self, task: &Task) -> bool {
        let has_passed = task.deadline_date.is_some_and(|day| day < self.today);
        has_passed && self.is_up_to_you(task) && !self.is_project(task)
    }

    fn chosen(&self, is_it: impl Fn(&Task) -> bool) -> Vec<&'a Task> {
        self.tasks.iter().filter(|task| is_it(task)).collect()
    }

    /// Their deadline has passed. A day alone that has passed was no commitment.
    pub fn overdue(&self) -> Vec<&'a Task> {
        self.chosen(|task| self.is_overdue(task))
    }

    /// Their day has passed, and not their deadline as well. Where a list couples its tasks,
    /// one below another of these is left out: it goes with that one.
    pub fn slipped(&self) -> Vec<&'a Task> {
        let mut slipped = self.chosen(|task| {
            let has_passed = task.scheduled_date.is_some_and(|day| day < self.today);
            has_passed && self.is_up_to_you(task) && !self.is_overdue(task)
        });
        let ids: HashSet<&str> = slipped.iter().map(|task| &*task.id).collect();
        slipped.retain(|task| !(self.is_coupled(task) && self.is_below(task, &ids)));
        slipped
    }

    /// Whether one of `ids` is above it.
    fn is_below(&self, task: &Task, ids: &HashSet<&str>) -> bool {
        let mut seen: HashSet<&str> = HashSet::from([&*task.id]);
        let mut above = task.parent_id.as_deref();
        while let Some(id) = above.filter(|id| seen.insert(*id)) {
            if ids.contains(id) {
                return true;
            }
            let task = self.by_id.get(id);
            above = task.and_then(|task| task.parent_id.as_deref());
        }
        false
    }

    /// It is due today, so its place is today.
    fn belongs_to_today(&self, task: &Task) -> bool {
        task.deadline_date == Some(self.today) && self.is_up_to_you(task) && !self.is_project(task)
    }

    /// Those due today that are not planned for today yet.
    pub fn to_pin(&self) -> Vec<&'a Task> {
        let is_there = |task: &Task| task.scheduled_date == Some(self.today);
        self.chosen(|task| !is_there(task) && self.belongs_to_today(task))
    }

    /// Where a task whose day has passed goes by itself. One that would not stay where it is
    /// put is asked about.
    fn carries(&self, task: &Task) -> CarryOverDefault {
        let Some(list) = self.list(task) else {
            return CarryOverDefault::Ask;
        };
        let goes = match list.carry_over {
            CarryOverDefault::Backlog if self.belongs_to_today(task) => CarryOverDefault::Today,
            goes => goes,
        };
        let keeps_its_day = task.recurrence.is_some() && !list.moves_turns;
        match goes {
            CarryOverDefault::Today
                if day_for(task, self.today, list.moves_turns) != Some(self.today) =>
            {
                CarryOverDefault::Ask
            }
            CarryOverDefault::Backlog if keeps_its_day => CarryOverDefault::Ask,
            goes => goes,
        }
    }

    /// What goes along where `task` is put on another day: what is still to be done below it,
    /// where its list couples that. Of what others have only where `with_others`.
    pub fn along(&self, task: &Task, with_others: bool) -> Vec<&'a Task> {
        if !self.is_coupled(task) {
            return Vec::new();
        }
        let mut below = self.to_do_below(task);
        below.retain(|task| self.can_be_changed(task) && (with_others || self.is_mine(task)));
        below
    }

    /// Those whose day has passed, by where they go. One that goes along with another is not
    /// asked about. Due today it never goes to the backlog, whatever its list or the task above
    /// it does: it goes to today, where [`Self::to_pin`] puts it as well.
    pub fn carried(&self) -> Carried<'a> {
        let slipped = self.slipped();
        let goes = |task: &&&Task| self.carries(task) != CarryOverDefault::Ask;
        let along: HashMap<&str, Vec<&Task>> = slipped
            .iter()
            .filter(goes)
            .map(|task| (&*task.id, self.along(task, false)))
            .collect();
        let taken: HashSet<&str> = along.values().flatten().map(|task| &*task.id).collect();
        let mut carried = Carried::default();
        for task in slipped {
            if taken.contains(&*task.id) {
                continue;
            }
            let along = along.get(&*task.id).into_iter().flatten().copied();
            let own = Carry { task, is_own: true };
            let with = along.map(|task| Carry {
                task,
                is_own: false,
            });
            match self.carries(task) {
                CarryOverDefault::Ask => carried.ask.push(task),
                CarryOverDefault::Today => {
                    carried.to_today.push(own);
                    carried.to_today.extend(with);
                }
                CarryOverDefault::Backlog => {
                    let (due, others): (Vec<_>, Vec<_>) =
                        with.partition(|carry| self.belongs_to_today(carry.task));
                    carried.to_backlog.push(own);
                    carried.to_backlog.extend(others);
                    let is_there = |carry: &Carry| carry.task.scheduled_date == Some(self.today);
                    carried
                        .to_today
                        .extend(due.into_iter().filter(|carry| !is_there(carry)));
                }
            }
        }
        carried
    }

    /// What you are reminded of, as set. Due today goes before planned for today, and that
    /// before due soon.
    pub fn reminded(&self, settings: &Settings) -> Reminded<'a> {
        let is_one = |task: &Task| is_to_do(task) && self.is_mine(task) && !self.is_project(task);
        let mut reminded = Reminded::default();
        for task in self.tasks {
            let is_due = task.deadline_date == Some(self.today);
            let is_untimed =
                task.scheduled_date == Some(self.today) && task.scheduled_time.is_none();
            let soon = self.due_in(task, settings.deadline_countdown_days);
            if settings.remind_deadline_arrived && is_due {
                if is_one(task) {
                    reminded.due_today.push(task);
                }
            } else if settings.remind_untimed_today && is_untimed {
                if is_one(task) {
                    reminded.untimed.push(task);
                }
            } else if let Some(days) = soon.filter(|_| settings.remind_deadline_countdown) {
                if is_one(task) {
                    reminded.due_soon.push((task, days));
                }
            }
        }
        reminded
    }

    /// How many tasks come up: you decide about them, or are reminded of them. `carries`: what
    /// goes elsewhere by itself is still to go, so nobody is asked about it.
    pub fn comes_up(&self, settings: &Settings, carries: bool) -> usize {
        let reminded = self.reminded(settings);
        let reminded = reminded.untimed.len() + reminded.due_today.len() + reminded.due_soon.len();
        let left_over = match carries {
            true => self.carried().ask.len(),
            false => self.slipped().len(),
        };
        self.overdue().len() + left_over + reminded
    }

    /// In how many days it is due, where that is among the `window` days before, or among
    /// those the task itself says.
    fn due_in(&self, task: &Task, window: u32) -> Option<u32> {
        let own = task.deadline_reminder_days.filter(|days| *days >= 1);
        let days = (task.deadline_date? - self.today).num_days();
        let is_near = (1..=own.unwrap_or(window.into())).contains(&days);
        u32::try_from(days).ok().filter(|_| is_near)
    }
}

impl DayStartReview {
    /// What `accounts` have for the day.
    pub fn of(accounts: &[DayStart], settings: &Settings) -> Self {
        let mut review = Self::default();
        let mut reminded = Reminded::default();
        for day in accounts {
            let row = |task: &Task, why: &str, day: Option<NaiveDate>| ReviewRow {
                task: task.clone(),
                why: match day {
                    Some(date) => key(why).with("date", Slot::Date { date }).into(),
                    None => Message::default(),
                },
            };
            let due = "dialogs.dayStartReview.deadlines.dateLabel";
            let overdue = day.overdue().into_iter();
            let overdue = overdue.map(|task| row(task, due, task.deadline_date));
            review.overdue.extend(overdue);
            let planned = "dialogs.dayStartReview.carryOver.dateLabel";
            let slipped = day.slipped().into_iter();
            let slipped = slipped.map(|task| row(task, planned, task.scheduled_date));
            review.slipped.extend(slipped);
            let more = day.reminded(settings);
            reminded.untimed.extend(more.untimed);
            reminded.due_today.extend(more.due_today);
            reminded.due_soon.extend(more.due_soon);
        }
        review.reminders = reminder_groups(&reminded);
        review
    }
}

fn reminder_groups(reminded: &Reminded) -> Vec<ReviewReminders> {
    let word = |word: &str| key(format!("dialogs.dayStartReview.reminders.{word}"));
    let row = |task: &Task, why: Message| ReviewRow {
        task: task.clone(),
        why,
    };
    let group = |of, summary: &str, rows: Vec<ReviewRow>| {
        (!rows.is_empty()).then(|| ReviewReminders {
            of,
            summary: word(summary).with("count", count(rows.len())).into(),
            rows,
        })
    };
    let all = |tasks: &[&Task], why: &str| {
        let row = |task: &&Task| row(task, word(why).into());
        tasks.iter().map(row).collect()
    };
    let soon = reminded.due_soon.iter().map(|(task, days)| {
        let lead = word("inDays").with("count", *days);
        row(task, word("whyCountdown").with("lead", lead).into())
    });
    let groups = [
        group(
            RemindedOf::PlannedToday,
            "untimedToday",
            all(&reminded.untimed, "whyUntimed"),
        ),
        group(
            RemindedOf::DueToday,
            "deadlineArrived",
            all(&reminded.due_today, "whyDeadlineToday"),
        ),
        group(RemindedOf::DueSoon, "countdown", soon.collect()),
    ];
    groups.into_iter().flatten().collect()
}

/// On which day `task` stands once it is put on `day`. Where the source cannot move a single
/// turn, that is the first turn of the series that is not before it, and none where the
/// series ends before.
pub fn day_for(task: &Task, day: NaiveDate, moves_turns: bool) -> Option<NaiveDate> {
    let (Some(rule), Some(mut turn)) = (&task.recurrence, task.scheduled_date) else {
        return Some(day);
    };
    if moves_turns {
        return Some(day);
    }
    // The one it stands on is one of them.
    let mut left = turns_left(rule);
    while turn < day {
        if left.is_some_and(|turns| turns < 2) {
            return None;
        }
        turn = next_task_occurrence(turn, Some(rule))?;
        left = left.map(|turns| turns - 1);
    }
    Some(turn)
}

/// That `tasks` due today were planned for today.
pub fn pinned_words(tasks: usize) -> Sentence {
    key("dialogs.deadlinePin.announce").with("count", count(tasks))
}

/// Where a task goes whose day has passed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum CarryTo {
    Today,
    Tomorrow,
    Backlog,
}

/// What you do with all tasks of a part of the review.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "snake_case")]
pub enum DecidedForAll {
    Done,
    Today,
    Backlog,
}

impl CarryTo {
    /// `None` for the backlog.
    pub fn day(self, today: NaiveDate) -> Option<NaiveDate> {
        match self {
            Self::Today => Some(today),
            Self::Tomorrow => today.succ_opt(),
            Self::Backlog => None,
        }
    }

    fn word(self, before: &str, after: &str) -> Sentence {
        let place = match self {
            Self::Today => "Today",
            Self::Tomorrow => "Tomorrow",
            Self::Backlog => "Backlog",
        };
        key(format!(
            "dialogs.dayStartReview.carryOver.{before}{place}{after}"
        ))
    }

    /// That the task called `title` was put there.
    pub fn said(self, title: &str) -> Sentence {
        self.word("announce", "").with("title", title)
    }

    /// That `tasks` went there by themselves: today, or the backlog.
    pub fn by_itself(self, tasks: usize) -> Sentence {
        self.word("auto", "").with("count", count(tasks))
    }

    /// The same beside a button that takes it back.
    pub fn to_take_back(self, tasks: usize) -> Sentence {
        self.word("auto", "Toast").with("count", count(tasks))
    }
}

impl DecidedForAll {
    /// That it was done with `tasks`.
    pub fn said(self, tasks: usize) -> Sentence {
        let word = match self {
            Self::Done => "deadlines.announceAllCompleted",
            Self::Today => "carryOver.announceAllToday",
            Self::Backlog => "carryOver.announceAllBacklog",
        };
        key(format!("dialogs.dayStartReview.{word}")).with("count", count(tasks))
    }
}

/// What taking back says that put `tasks` on their day again.
pub fn taken_back_words(tasks: usize) -> Sentence {
    match tasks {
        0 => key("dialogs.dayStartReview.carryOver.undoNothing"),
        _ => key("dialogs.dayStartReview.carryOver.undoAnnounce").with("count", count(tasks)),
    }
}

/// That the series went to its next turn instead of the day it was to go to.
pub fn next_turn_words() -> Sentence {
    key("dialogs.dayStartReview.carryOver.announceAdvancedSeries")
}

/// What the notification for a day says that brings up some tasks.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DayStartNotice {
    pub title: Message,
    pub body: Message,
}

impl DayStartNotice {
    pub fn of(tasks: usize) -> Self {
        let word = |word: &str| key(format!("dialogs.dayStartReview.reminders.{word}"));
        let body = word("notificationBody").with("count", count(tasks));
        Self {
            title: word("notificationTitle").into(),
            body: body.into(),
        }
    }
}

/// What this device knows of the days it began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DaysBegun {
    /// The last day on which those due that day were planned for it.
    pub pinned: Option<NaiveDate>,
    /// The last day whose review came, or that had nothing to review.
    pub reviewed: Option<NaiveDate>,
    /// Until then the review was put off. Nothing once it came again, or was gone through.
    pub put_off: Option<DateTime<Utc>>,
}

/// What of the start of a day is still to come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DayStartDue {
    pub pin: bool,
    /// What was left over goes where its list has it, before the review. Once a day: what you
    /// took back stays there when a review comes that was put off.
    pub carry: bool,
    pub review: bool,
}

impl DayStartDue {
    pub fn is_any(self) -> bool {
        self.pin || self.review
    }
}

/// For how long "later" puts the review off. The sentence says it.
const PUT_OFF_FOR: Duration = Duration::hours(4);

/// The day starts with the app, not at a time.
const WITH_THE_APP: &str = "app-start";

/// At which time of day it starts as `trigger` has it, `None` for with the app.
fn starts_at(trigger: &str) -> Option<NaiveTime> {
    let time = || NaiveTime::parse_from_str(trigger, "%H:%M").unwrap_or(NaiveTime::MIN);
    (trigger != WITH_THE_APP).then(time)
}

/// At which time of day a phone rings for it, also while the app is closed. Not at midnight:
/// that stands for the first time you look at the app that day.
pub fn rings_at(trigger: &str) -> Option<NaiveTime> {
    starts_at(trigger).filter(|time| *time != NaiveTime::MIN)
}

impl DaysBegun {
    /// What of the day of `wall`, the time on this device, is due `now`. `opened` is the day
    /// on which the app was opened.
    pub fn due(
        &self,
        trigger: &str,
        now: DateTime<Utc>,
        wall: NaiveDateTime,
        opened: NaiveDate,
    ) -> DayStartDue {
        let today = wall.date();
        let comes_again = self.put_off.is_some_and(|until| until <= now);
        let has_come = match starts_at(trigger) {
            Some(time) => wall.time() >= time,
            // Put off past midnight it comes as well.
            None => opened == today || comes_again,
        };
        let is_new = self.reviewed != Some(today) && !self.is_put_off(now);
        DayStartDue {
            pin: has_come && self.pinned != Some(today),
            carry: has_come && is_new,
            review: has_come && (is_new || comes_again),
        }
    }

    /// "Later" was the last word on the review, and at `at` it still is.
    pub fn is_put_off(&self, at: DateTime<Utc>) -> bool {
        self.put_off.is_some_and(|until| at < until)
    }

    /// `parts` of the start of `day` are over. A review that was put off while they were
    /// done still comes later.
    pub fn over(&mut self, parts: DayStartDue, day: NaiveDate, now: DateTime<Utc>) {
        if parts.pin {
            self.pinned = Some(day);
        }
        if parts.review {
            self.reviewed = Some(day);
            self.put_off = self.put_off.filter(|until| now < *until);
        }
    }

    /// Whether a phone rang for the review that is due, where it rings also while the app is
    /// closed.
    pub fn has_rung(&self, trigger: &str) -> bool {
        self.put_off.is_some() || rings_at(trigger).is_some()
    }

    /// The review comes later, also the one that was open.
    pub fn put_off(&mut self, now: DateTime<Utc>) -> Message {
        self.put_off = Some(now + PUT_OFF_FOR);
        key("dialogs.dayStartReview.snoozed").into()
    }
}

#[cfg(test)]
#[path = "day_start_tests.rs"]
mod tests;
