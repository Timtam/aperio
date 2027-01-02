//! A task while it is written in an editor: what its form holds, what it shows, and what is
//! saved of it (DESIGN-core-frontends.md §3.35). The frontend keeps the form between two
//! questions and sets a plain field itself; whatever takes another field along is asked for
//! here.

use std::borrow::Cow;
use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, NaiveTime, Timelike, Utc};
use serde::{Deserialize, Serialize};

use crate::home::{FilledGoes, NamedHome};
use crate::message::{key, Message};
use crate::recurrence_summary::unread_repeat_words;
use crate::task_priority::normal_priority;
use crate::task_repeat::{RepeatEnds, RepeatShown, RepeatTakes, TaskRepeat};
use crate::{
    recurrence_needs_extras, ColorLabelId, NewTask, RecurrenceFrequency, Reminder, Task,
    TaskAssignment, TaskEffort, TaskPriority, TaskRecurrence, TaskStatus, TaskUser, UnreadRepeat,
    Weekday,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskForm {
    pub title: String,
    /// Empty where none is chosen yet.
    pub list_id: String,
    pub section_id: Option<String>,
    /// The task it is a subtask of.
    pub parent_id: Option<String>,
    pub status: TaskStatus,
    /// Somebody chose it here. Otherwise it follows the subtasks.
    pub status_chosen: bool,
    pub priority: TaskPriority,
    /// What it has once it is not important any more.
    pub unimportant: TaskPriority,
    pub effort: TaskEffort,
    pub planned: TypedDay,
    pub deadline: TypedDay,
    /// None where all tasks are reminded of alike.
    pub deadline_reminder_days: Option<i64>,
    pub description: String,
    pub repeat: TaskRepeat,
    /// It had a repeat at some time since it was opened. The field for it then stays where
    /// the list keeps none, so that it can be ended.
    pub had_repeat: bool,
    /// Instead of `repeat`: one its provider keeps, which Aperio cannot read.
    pub unread_repeat: Option<UnreadRepeat>,
    pub reminders: Vec<Reminder>,
    pub color_label: Option<ColorLabelId>,
    pub assignees: Vec<TaskUser>,
    /// What it had in each list it left. Arrow keys on a closed picker go through every list
    /// on the way, and back in one it has that again.
    pub left_on: BTreeMap<String, LeftInList>,
}

/// What of a task belongs to its list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct LeftInList {
    pub section_id: Option<String>,
    pub assignees: Vec<TaskUser>,
    pub unread_repeat: Option<UnreadRepeat>,
}

/// A day of the form, and its times. Without a day the times stand but do not count.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TypedDay {
    pub day: Option<NaiveDate>,
    #[serde(with = "minutes")]
    #[cfg_attr(feature = "ts-export", ts(type = "string | null"))]
    pub time: Option<NaiveTime>,
    /// Only the planned day has one.
    #[serde(with = "minutes")]
    #[cfg_attr(feature = "ts-export", ts(type = "string | null"))]
    pub until: Option<NaiveTime>,
}

/// What an editor opens on.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "opens", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum TaskFormOn {
    Task {
        task: Task,
    },
    New {
        list_id: String,
        parent_id: Option<String>,
        title: String,
        day: Option<NaiveDate>,
    },
}

/// A change that takes other fields along.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "set", rename_all = "snake_case")]
pub enum TaskFormChange {
    List {
        to: String,
    },
    Status {
        to: TaskStatus,
    },
    Priority {
        to: TaskPriority,
    },
    Important {
        to: bool,
    },
    /// The planned time. Without one there is no end either.
    Time {
        #[serde(with = "minutes")]
        #[cfg_attr(feature = "ts-export", ts(type = "string | null"))]
        to: Option<NaiveTime>,
    },
    /// Off its planned day.
    NotPlanned,
    NoDeadline,
    Frequency {
        to: Option<RecurrenceFrequency>,
        takes: Option<TaskListTakes>,
    },
    Weekdays {
        to: Vec<Weekday>,
    },
    /// The end of the repeat. One on a date starts with a date.
    Ends {
        to: RepeatEnds,
        /// The day it is here.
        today: NaiveDate,
    },
}

/// What a list keeps of its tasks: the part of its capabilities
/// (`plugin_core::TaskCapabilities`) that is asked here.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(default)]
pub struct TaskListTakes {
    pub subtasks: bool,
    pub sections: bool,
    pub task_recurrence: bool,
    /// Its tasks can go to another list.
    pub move_between_projects: bool,
    pub task_time_of_day: bool,
    pub task_span: bool,
    pub task_assignment: TaskAssignment,
    pub recurrence: RepeatTakes,
}

/// What beside the form decides what is shown.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskFormGiven {
    /// What the list it is meant for keeps; none where that list is not known.
    pub takes: Option<TaskListTakes>,
    /// None for a new task.
    pub stored: Option<StoredTask>,
}

/// What of the stored task an editor shows beside the form.
#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct StoredTask {
    pub completed_at: Option<DateTime<Utc>>,
    /// What the list it is in keeps.
    pub takes: Option<TaskListTakes>,
}

#[derive(Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskFormShown {
    /// Why no other list can be chosen.
    pub list_locked: Option<Message>,
    pub sections: bool,
    /// How many people it can have.
    pub assignment: TaskAssignment,
    /// Those it has of whom it can have.
    pub assignees: Vec<TaskUser>,
    /// The list keeps a time of day.
    pub times: bool,
    /// An end can be chosen now.
    pub until: bool,
    /// When it is reminded of its deadline. Empty where it has none.
    pub reminder_days: Vec<ReminderDays>,
    /// None where the list keeps none, and the form has had none.
    pub repeat: Option<RepeatShown>,
    /// Instead: how it repeats where nobody but its provider can change that, and who can.
    pub repeat_to_read: Option<Message>,
    /// When it was done.
    pub completed: Option<Message>,
    /// The list keeps subtasks.
    pub subtasks: bool,
}

#[derive(Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ReminderDays {
    /// Before the deadline; none for what counts for all tasks.
    pub days: Option<i64>,
    pub label: Message,
}

/// A form an earlier task was filled into.
#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskFormFilled {
    pub form: TaskForm,
    /// Why it stays in its list, where the earlier task is in another.
    pub note: Option<Message>,
}

const DAYS_BEFORE: [i64; 6] = [1, 2, 3, 5, 7, 14];

/// A time of day as a form has it, to the minute.
pub(crate) mod minutes {
    use chrono::NaiveTime;
    use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};

    #[allow(clippy::ref_option)]
    pub fn serialize<S: Serializer>(time: &Option<NaiveTime>, to: S) -> Result<S::Ok, S::Error> {
        let text = time.map(|time| time.format("%H:%M").to_string());
        text.serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<NaiveTime>, D::Error> {
        let text = Option::<String>::deserialize(from)?;
        let text = text.filter(|text| !text.is_empty());
        let time = text.map(|text| {
            let time = NaiveTime::parse_from_str(&text, "%H:%M");
            time.or_else(|_| NaiveTime::parse_from_str(&text, "%H:%M:%S"))
        });
        time.transpose().map_err(D::Error::custom)
    }
}

impl Default for TaskListTakes {
    fn default() -> Self {
        Self {
            subtasks: true,
            sections: false,
            task_recurrence: true,
            move_between_projects: true,
            task_time_of_day: true,
            task_span: false,
            task_assignment: TaskAssignment::None,
            recurrence: RepeatTakes::default(),
        }
    }
}

impl TaskListTakes {
    /// What the list keeps of a repeat.
    fn repeats(&self) -> Cow<'_, RepeatTakes> {
        match self.task_recurrence {
            true => Cow::Borrowed(&self.recurrence),
            false => Cow::Owned(RepeatTakes::none(self.recurrence.on_demand)),
        }
    }

    /// What the list keeps of `rule`, the repeat of a task that is due on `day`: none of it,
    /// a plainer one, or all.
    pub(crate) fn kept_of(
        &self,
        rule: &TaskRecurrence,
        day: Option<NaiveDate>,
    ) -> Option<TaskRecurrence> {
        match recurrence_needs_extras(rule) {
            true => self.recurrence.on_demand.then(|| rule.clone()),
            false => self.repeats().kept_of(rule, day),
        }
    }

    /// `task` without the times and what of its repeat the list does not keep.
    #[must_use]
    pub fn held(&self, task: Task) -> Task {
        let day = task.scheduled_date.or(task.deadline_date);
        let rule = task.recurrence.as_ref();
        let time = |time: Option<NaiveTime>| time.filter(|_| self.task_time_of_day);
        Task {
            recurrence: rule.and_then(|rule| self.kept_of(rule, day)),
            scheduled_time: time(task.scheduled_time),
            scheduled_end_time: time(task.scheduled_end_time),
            deadline_time: time(task.deadline_time),
            ..task
        }
    }

    /// [`Self::held`] for a new one.
    #[must_use]
    pub fn held_new(&self, task: NewTask) -> NewTask {
        let day = task.scheduled_date.or(task.deadline_date);
        let rule = task.recurrence.as_ref();
        let time = |time: Option<NaiveTime>| time.filter(|_| self.task_time_of_day);
        NewTask {
            recurrence: rule.and_then(|rule| self.kept_of(rule, day)),
            scheduled_time: time(task.scheduled_time),
            scheduled_end_time: time(task.scheduled_end_time),
            deadline_time: time(task.deadline_time),
            ..task
        }
    }
}

impl TypedDay {
    fn of(day: Option<NaiveDate>, time: Option<NaiveTime>, until: Option<NaiveTime>) -> Self {
        let whole = |time: Option<NaiveTime>| time.and_then(whole_minutes);
        Self {
            day,
            time: whole(time),
            until: whole(until),
        }
    }

    /// Its day and times as they are saved.
    fn counts(&self) -> (Option<NaiveDate>, Option<NaiveTime>, Option<NaiveTime>) {
        let time = self.time.filter(|_| self.day.is_some());
        let until = self
            .until
            .filter(|until| time.is_some_and(|time| time < *until));
        (self.day, time, until)
    }
}

fn whole_minutes(time: NaiveTime) -> Option<NaiveTime> {
    NaiveTime::from_hms_opt(time.hour(), time.minute(), 0)
}

/// `typed`, or what was there where nobody typed anything else.
fn time_kept(typed: Option<NaiveTime>, was: Option<NaiveTime>) -> Option<NaiveTime> {
    match typed == was.and_then(whole_minutes) {
        true => was,
        false => typed,
    }
}

fn text_kept(typed: &str, was: Option<&str>) -> Option<String> {
    if typed == was.unwrap_or_default() {
        return was.map(ToOwned::to_owned);
    }
    let typed = typed.trim();
    (!typed.is_empty()).then(|| typed.to_owned())
}

/// The form of a task that is opened, or of a new one.
#[must_use]
pub fn task_form(on: TaskFormOn) -> TaskForm {
    match on {
        TaskFormOn::Task { task } => TaskForm::of(task),
        TaskFormOn::New {
            list_id,
            parent_id,
            title,
            day,
        } => TaskForm {
            title,
            list_id,
            section_id: None,
            parent_id,
            status: TaskStatus::Open,
            status_chosen: false,
            priority: TaskPriority::Medium,
            unimportant: TaskPriority::Medium,
            effort: TaskEffort::default(),
            planned: TypedDay::of(day, None, None),
            deadline: TypedDay::default(),
            deadline_reminder_days: None,
            description: String::new(),
            repeat: TaskRepeat::default(),
            had_repeat: false,
            unread_repeat: None,
            reminders: Vec::new(),
            color_label: None,
            assignees: Vec::new(),
            left_on: BTreeMap::new(),
        },
    }
}

impl TaskForm {
    fn of(task: Task) -> Self {
        Self {
            planned: TypedDay::of(
                task.scheduled_date,
                task.scheduled_time,
                task.scheduled_end_time,
            ),
            deadline: TypedDay::of(task.deadline_date, task.deadline_time, None),
            unimportant: normal_priority(Some(task.priority)),
            repeat: TaskRepeat::from(task.recurrence.as_ref()),
            had_repeat: task.recurrence.is_some(),
            unread_repeat: task.unread_repeat,
            title: task.title,
            list_id: task.list_id,
            section_id: task.section_id,
            parent_id: task.parent_id,
            status: task.status,
            status_chosen: false,
            priority: task.priority,
            effort: task.effort,
            deadline_reminder_days: task.deadline_reminder_days,
            description: task.description.unwrap_or_default(),
            reminders: task.reminders,
            color_label: task.color_label,
            assignees: task.assignees,
            left_on: BTreeMap::new(),
        }
    }

    /// A section and the people are those of a list, and so is a repeat only its provider can
    /// read: none of them goes along.
    fn go_to(&mut self, list_id: String) {
        if list_id == self.list_id {
            return;
        }
        let there = self.left_on.get(&list_id).cloned().unwrap_or_default();
        let left = std::mem::replace(&mut self.list_id, list_id);
        let had = LeftInList {
            section_id: std::mem::replace(&mut self.section_id, there.section_id),
            assignees: std::mem::replace(&mut self.assignees, there.assignees),
            unread_repeat: std::mem::replace(&mut self.unread_repeat, there.unread_repeat),
        };
        self.left_on.insert(left, had);
    }

    fn rank(&mut self, priority: TaskPriority) {
        self.priority = priority;
        if !priority.is_important() {
            self.unimportant = priority;
        }
    }

    /// The form after `change`.
    #[must_use]
    pub fn with(mut self, change: TaskFormChange) -> Self {
        match change {
            TaskFormChange::List { to } => self.go_to(to),
            TaskFormChange::Status { to } => {
                self.status = to;
                self.status_chosen = true;
            }
            TaskFormChange::Priority { to } => self.rank(to),
            TaskFormChange::Important { to } => {
                self.priority = match to {
                    true => TaskPriority::High,
                    false => self.unimportant,
                }
            }
            TaskFormChange::Time { to } => {
                self.planned.time = to;
                self.planned.until = self.planned.until.filter(|_| to.is_some());
            }
            TaskFormChange::NotPlanned => self.planned = TypedDay::default(),
            TaskFormChange::NoDeadline => {
                self.deadline = TypedDay::default();
                self.deadline_reminder_days = None;
            }
            TaskFormChange::Frequency { to, takes } => {
                self.repeat.turn(to, &takes.unwrap_or_default().repeats());
                self.had_repeat |= to.is_some();
            }
            TaskFormChange::Weekdays { to } => self.repeat.fall_on(to),
            TaskFormChange::Ends { to, today } => {
                let first = self.planned.day.or(self.deadline.day);
                self.repeat.end(to, first.unwrap_or(today));
            }
        }
        self
    }

    /// The form filled from an earlier task, all but its days, its status and its people:
    /// when it is due makes it a new one, and nobody hands work on without a word. It goes to
    /// the earlier one's list too, unless `stays`, as one does that was put somewhere, or is
    /// a subtask.
    #[must_use]
    pub fn filled(mut self, earlier: Task, stays: bool, lists: &[NamedHome]) -> TaskFormFilled {
        let stays = stays || self.parent_id.is_some();
        let goes = FilledGoes::of(&earlier.list_id, lists, stays);
        if goes == FilledGoes::There {
            self.go_to(earlier.list_id);
        }
        let note = goes.note("dialogs.task.prefillList", "list", &self.list_id, lists);
        self.rank(earlier.priority);
        let form = Self {
            title: earlier.title,
            description: earlier.description.unwrap_or_default(),
            effort: earlier.effort,
            color_label: earlier.color_label,
            reminders: earlier.reminders,
            repeat: TaskRepeat::from(earlier.recurrence.as_ref()),
            had_repeat: self.had_repeat || earlier.recurrence.is_some(),
            deadline_reminder_days: earlier.deadline_reminder_days,
            ..self
        };
        TaskFormFilled { form, note }
    }

    /// What an editor shows of the form.
    #[must_use]
    pub fn shown(&self, given: TaskFormGiven) -> TaskFormShown {
        let takes = given.takes.unwrap_or_default();
        let stays = given.stored.as_ref().is_some_and(|stored| {
            let from = stored.takes.as_ref();
            from.is_some_and(|from| !from.move_between_projects)
        });
        let locked = match (self.parent_id.is_some(), stays) {
            (true, _) => Some("subtaskListLocked"),
            (false, true) => Some("listMoveLocked"),
            (false, false) => None,
        };
        let done_at = given.stored.and_then(|stored| stored.completed_at);
        let done_at = done_at.filter(|_| self.status == TaskStatus::Completed);
        TaskFormShown {
            list_locked: locked.map(|why| key(format!("dialogs.task.{why}")).into()),
            sections: takes.sections,
            assignment: takes.task_assignment,
            assignees: held(takes.task_assignment, &self.assignees),
            times: takes.task_time_of_day,
            until: takes.task_time_of_day
                && takes.task_span
                && self.planned.day.is_some()
                && self.planned.time.is_some(),
            reminder_days: self.reminder_days(),
            repeat: self
                .shows_repeat(&takes)
                .then(|| self.repeat.shown(&takes.repeats())),
            repeat_to_read: self.unread_repeat.as_ref().map(|unread| {
                let Message(mut said) = unread_repeat_words(unread);
                said.push(key("dialogs.task.recurrence.keptByProvider"));
                Message(said)
            }),
            completed: done_at.map(|at| {
                let said = key("dialogs.task.fields.completedAt");
                said.with("date", at).into()
            }),
            subtasks: takes.subtasks,
        }
    }

    fn shows_repeat(&self, takes: &TaskListTakes) -> bool {
        self.unread_repeat.is_none() && (takes.task_recurrence || self.had_repeat)
    }

    fn reminder_days(&self) -> Vec<ReminderDays> {
        if self.deadline.day.is_none() {
            return Vec::new();
        }
        // One that was chosen elsewhere is offered too.
        let mut days = DAYS_BEFORE.to_vec();
        days.extend(self.deadline_reminder_days);
        days.sort_unstable();
        days.dedup();
        let of = |word: &str| key(format!("dialogs.task.fields.deadlineReminder.{word}"));
        let same_for_all = ReminderDays {
            days: None,
            label: of("default").into(),
        };
        let each = days.into_iter().map(|days| ReminderDays {
            days: Some(days),
            label: of("option")
                .with("count", u32::try_from(days).unwrap_or(0))
                .into(),
        });
        std::iter::once(same_for_all).chain(each).collect()
    }

    /// Whether something that was typed would be lost with the form: anything that is not as
    /// it was `opened`, or one of the `subtasks` it is still to make.
    #[must_use]
    pub fn is_changed(&self, opened: &Self, subtasks: &[String]) -> bool {
        // Not chosen it follows the subtasks, which are stored already.
        let is_status_changed = self.status_chosen && self.status != opened.status;
        let repeats = |form: &Self| (form.repeat.rule(), form.repeat.lacks_its_end());
        is_status_changed
            || self.typed() != opened.typed()
            || repeats(self) != repeats(opened)
            || subtasks.iter().any(|title| !title.trim().is_empty())
    }

    /// The form without what is not typed, or does not count, and without its repeat: that
    /// keeps what does not count by now.
    fn typed(&self) -> Self {
        let day = |typed: &TypedDay| {
            let (day, time, until) = typed.counts();
            TypedDay { day, time, until }
        };
        Self {
            status: TaskStatus::Open,
            status_chosen: false,
            unimportant: self.priority,
            planned: day(&self.planned),
            deadline: day(&self.deadline),
            repeat: TaskRepeat::default(),
            had_repeat: false,
            left_on: BTreeMap::new(),
            ..self.clone()
        }
    }

    /// Why it cannot be saved, with `subtasks` to be created below it.
    #[must_use]
    pub fn refused(&self, takes: &TaskListTakes, subtasks: &[String]) -> Option<Message> {
        let why = match () {
            () if self.title.trim().is_empty() => "titleRequired",
            () if self.list_id.is_empty() => "listRequired",
            () if !subtasks.is_empty() && !takes.subtasks => "subtasks.listNoSubtasks",
            () if self.shows_repeat(takes) && self.repeat.lacks_its_end() => {
                "recurrence.untilRequired"
            }
            () => return None,
        };
        Some(key(format!("dialogs.task.{why}")).into())
    }

    /// The task it makes of `task`. A field nobody touched stays as it was stored, and so
    /// does what its list does not keep and the form therefore does not show. Before that is
    /// lost in another list it is asked about ([`crate::task_questions::ask_lost`]).
    #[must_use]
    pub fn over(self, task: &Task, takes: &TaskListTakes) -> Task {
        let stays = self.list_id == task.list_id;
        let (day, time, until) = self.planned.counts();
        let (due, due_time, _) = self.deadline.counts();
        let recurrence = match self.repeat == TaskRepeat::from(task.recurrence.as_ref()) {
            true => task.recurrence.clone(),
            // One chosen on the way through another list does not count here.
            false => self.repeat.rule().filter(|_| self.unread_repeat.is_none()),
        };
        Task {
            title: text_kept(&self.title, Some(&task.title)).unwrap_or_default(),
            description: text_kept(&self.description, task.description.as_deref()),
            section_id: match takes.sections {
                true => self.section_id,
                false => task.section_id.clone().filter(|_| stays),
            },
            status: self.status,
            priority: self.priority,
            effort: self.effort,
            scheduled_date: day,
            scheduled_time: time_kept(time, task.scheduled_time),
            scheduled_end_time: time_kept(until, task.scheduled_end_time),
            deadline_date: due,
            deadline_time: time_kept(due_time, task.deadline_time),
            deadline_reminder_days: self.deadline_reminder_days.filter(|_| due.is_some()),
            // That it is lost in another list is asked about, unless one was chosen there.
            unread_repeat: task.unread_repeat.clone().filter(|_| recurrence.is_none()),
            recurrence,
            color_label: self.color_label,
            reminders: self.reminders,
            assignees: match self.assignees == task.assignees {
                true => self.assignees,
                false => held(takes.task_assignment, &self.assignees),
            },
            list_id: self.list_id,
            ..task.clone()
        }
    }

    /// The new task it is.
    #[must_use]
    pub fn as_new(self, takes: &TaskListTakes) -> NewTask {
        let (day, time, until) = self.planned.counts();
        let (due, due_time, _) = self.deadline.counts();
        NewTask {
            title: self.title.trim().to_owned(),
            description: text_kept(&self.description, None),
            status: self.status,
            priority: self.priority,
            effort: self.effort,
            scheduled_date: day,
            scheduled_time: time,
            scheduled_end_time: until,
            deadline_date: due,
            deadline_time: due_time,
            deadline_reminder_days: self.deadline_reminder_days.filter(|_| due.is_some()),
            recurrence: self.repeat.rule(),
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            parent_id: self.parent_id,
            section_id: self.section_id.filter(|_| takes.sections),
            color_label: self.color_label,
            reminders: self.reminders,
            sound: None,
            assignees: held(takes.task_assignment, &self.assignees),
            keep_what_landed: false,
            key: None,
        }
    }
}

/// Those of `people` a list with `mode` keeps: of several the first where it keeps one, as
/// Todoist's adapter does. Where it keeps nobody it shows nobody either, so whom another app
/// wrote there stays.
fn held(mode: TaskAssignment, people: &[TaskUser]) -> Vec<TaskUser> {
    let most = match mode {
        TaskAssignment::Single => 1,
        TaskAssignment::None | TaskAssignment::Multiple => people.len(),
    };
    people.iter().take(most).cloned().collect()
}

/// A section chosen for a task, and what is known of those of its list.
#[derive(Clone, Debug, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ChosenSection {
    /// Its id, empty for none.
    pub chosen: String,
    /// The one the task came with, where this is its list.
    pub own: Option<String>,
    pub listed: Vec<String>,
    /// Whether `listed` are all of them.
    pub is_whole: bool,
    /// Those the list had since it is looked at.
    pub seen: Vec<String>,
}

impl ChosenSection {
    /// Whether it is not in its list any more, as one deleted on another device. What is kept
    /// of a list may be older than its tasks, so the one a task came with is gone only where
    /// the list had it before.
    #[must_use]
    pub fn is_gone(&self) -> bool {
        let is_in = |ids: &[String]| ids.contains(&self.chosen);
        let is_known = !self.chosen.is_empty() && self.is_whole && !is_in(&self.listed);
        is_known && (self.own.as_ref() != Some(&self.chosen) || is_in(&self.seen))
    }
}

#[cfg(test)]
#[path = "task_form_tests.rs"]
mod tests;
