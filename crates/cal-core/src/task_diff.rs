//! Which fields of a task a change touches, and that change laid over another
//! copy of the same task: what a change that waits is kept as
//! ([`crate::operation`]), so that it can be sent later over what somebody else
//! changed meanwhile.
//!
//! The twin of [`crate::event_diff`], with its two rules: texts compare as the
//! editors save them, trimmed and with an empty text the same as none, and
//! reminders by their kinds. Beyond it:
//!
//! - the moment a task was completed goes with its status, and the series id
//!   Aperio keeps goes with the repeat: neither is a change of its own;
//! - people compare by their id, in any order: their names are the provider's;
//! - line breaks compare whichever way they are written, since a server may
//!   answer with the other one;
//! - repeats compare by what they say: a repeat that never ends reads back
//!   without an end, weekdays come in any order, and a day of the month counts
//!   only for a monthly one;
//! - a time counts only with its day, and an end only with its start: the
//!   planning dialogs leave the time of a task taken off its day, and most
//!   providers keep none.
//!
//! What no editor changes is no field: ids, version tags and time stamps, which
//! several providers do not even keep.

use chrono::NaiveTime;
use serde::Serialize;

use crate::event_diff::same_reminders;
use crate::signatures::same_text;
use crate::{
    RecurrenceEnd, RecurrenceFrequency, RecurrencePlacement, Task, TaskEffort, TaskPriority,
    TaskRecurrence, TaskStatus, Weekday,
};

/// A field of a task an edit can change. It is written as its
/// [`token`](Self::token).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum TaskField {
    Title,
    Description,
    /// The status, and when it was completed.
    Status,
    Priority,
    Effort,
    ScheduledDate,
    ScheduledTime,
    ScheduledEnd,
    DeadlineDate,
    DeadlineTime,
    DeadlineReminder,
    /// The repeat, and the series Aperio counts its turns by.
    Recurrence,
    Resurface,
    Parent,
    Section,
    Color,
    Reminders,
    Sound,
    Assignees,
}

impl TaskField {
    /// Every field, in [`changed_task_fields`] order.
    pub const ALL: [Self; 19] = [
        Self::Title,
        Self::Description,
        Self::Status,
        Self::Priority,
        Self::Effort,
        Self::ScheduledDate,
        Self::ScheduledTime,
        Self::ScheduledEnd,
        Self::DeadlineDate,
        Self::DeadlineTime,
        Self::DeadlineReminder,
        Self::Recurrence,
        Self::Resurface,
        Self::Parent,
        Self::Section,
        Self::Color,
        Self::Reminders,
        Self::Sound,
        Self::Assignees,
    ];

    /// The fields of [`unfit_times`], in its two halves.
    const PLANNED: [Self; 3] = [Self::ScheduledDate, Self::ScheduledTime, Self::ScheduledEnd];

    const DUE: [Self; 2] = [Self::DeadlineDate, Self::DeadlineTime];

    /// The word a stored change names it by.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Description => "description",
            Self::Status => "status",
            Self::Priority => "priority",
            Self::Effort => "effort",
            Self::ScheduledDate => "scheduled-date",
            Self::ScheduledTime => "scheduled-time",
            Self::ScheduledEnd => "scheduled-end",
            Self::DeadlineDate => "deadline-date",
            Self::DeadlineTime => "deadline-time",
            Self::DeadlineReminder => "deadline-reminder",
            Self::Recurrence => "recurrence",
            Self::Resurface => "resurface",
            Self::Parent => "parent",
            Self::Section => "section",
            Self::Color => "color",
            Self::Reminders => "reminders",
            Self::Sound => "sound",
            Self::Assignees => "assignees",
        }
    }

    /// Whether two copies of a task say the same here.
    pub fn same(self, a: &Task, b: &Task) -> bool {
        match self {
            Self::Title => same_text(Some(&a.title), Some(&b.title)),
            Self::Description => same_text(a.description.as_deref(), b.description.as_deref()),
            Self::Status => a.status == b.status,
            Self::Priority => a.priority == b.priority,
            Self::Effort => a.effort == b.effort,
            Self::ScheduledDate => a.scheduled_date == b.scheduled_date,
            Self::ScheduledTime => planned_time(a) == planned_time(b),
            Self::ScheduledEnd => planned_end(a) == planned_end(b),
            Self::DeadlineDate => a.deadline_date == b.deadline_date,
            Self::DeadlineTime => due_time(a) == due_time(b),
            Self::DeadlineReminder => a.deadline_reminder_days == b.deadline_reminder_days,
            Self::Recurrence => {
                a.recurrence.as_ref().map(plain) == b.recurrence.as_ref().map(plain)
                    && a.unread_repeat == b.unread_repeat
            }
            Self::Resurface => a.resurface_date == b.resurface_date,
            Self::Parent => a.parent_id == b.parent_id,
            Self::Section => a.section_id == b.section_id,
            Self::Color => a.color_label == b.color_label,
            Self::Reminders => same_reminders(&a.reminders, &b.reminders),
            Self::Sound => a.sound == b.sound,
            Self::Assignees => people(a) == people(b),
        }
    }

    /// Whether a task says nothing here: it stands as one of which only the name was
    /// ever told.
    pub(crate) fn is_blank(self, task: &Task) -> bool {
        match self {
            Self::Title => task.title.trim().is_empty(),
            Self::Description => same_text(task.description.as_deref(), None),
            Self::Status => task.status == TaskStatus::Open,
            Self::Priority => task.priority == TaskPriority::Medium,
            Self::Effort => task.effort == TaskEffort::Medium,
            Self::ScheduledDate => task.scheduled_date.is_none(),
            Self::ScheduledTime => planned_time(task).is_none(),
            Self::ScheduledEnd => planned_end(task).is_none(),
            Self::DeadlineDate => task.deadline_date.is_none(),
            Self::DeadlineTime => due_time(task).is_none(),
            Self::DeadlineReminder => task.deadline_reminder_days.is_none(),
            Self::Recurrence => !task.repeats(),
            Self::Resurface => task.resurface_date.is_none(),
            Self::Parent => task.parent_id.is_none(),
            Self::Section => task.section_id.is_none(),
            Self::Color => task.color_label.is_none(),
            Self::Reminders => task.reminders.is_empty(),
            Self::Sound => task.sound.is_none(),
            Self::Assignees => task.assignees.is_empty(),
        }
    }

    /// Write what `from` says here into `onto`.
    fn take(self, from: &Task, onto: &mut Task) {
        match self {
            Self::Title => onto.title.clone_from(&from.title),
            Self::Description => onto.description.clone_from(&from.description),
            Self::Status => {
                onto.status = from.status;
                onto.completed_at = from.completed_at;
            }
            Self::Priority => onto.priority = from.priority,
            Self::Effort => onto.effort = from.effort,
            Self::ScheduledDate => {
                onto.scheduled_date = from.scheduled_date;
                onto.moved_from.scheduled = from.moved_from.scheduled;
            }
            Self::ScheduledTime => onto.scheduled_time = from.scheduled_time,
            Self::ScheduledEnd => onto.scheduled_end_time = from.scheduled_end_time,
            Self::DeadlineDate => {
                onto.deadline_date = from.deadline_date;
                onto.moved_from.deadline = from.moved_from.deadline;
            }
            Self::DeadlineTime => onto.deadline_time = from.deadline_time,
            Self::DeadlineReminder => onto.deadline_reminder_days = from.deadline_reminder_days,
            Self::Recurrence => {
                onto.recurrence.clone_from(&from.recurrence);
                onto.unread_repeat.clone_from(&from.unread_repeat);
                onto.series_id.clone_from(&from.series_id);
                onto.moved_from = from.moved_from;
            }
            Self::Resurface => onto.resurface_date = from.resurface_date,
            Self::Parent => onto.parent_id.clone_from(&from.parent_id),
            Self::Section => onto.section_id.clone_from(&from.section_id),
            Self::Color => onto.color_label.clone_from(&from.color_label),
            Self::Reminders => onto.reminders.clone_from(&from.reminders),
            Self::Sound => onto.sound.clone_from(&from.sound),
            Self::Assignees => onto.assignees.clone_from(&from.assignees),
        }
    }
}

/// The fields of `edit` that differ from `before`, in the order of
/// [`TaskField`].
pub fn changed_task_fields(edit: &Task, before: &Task) -> Vec<TaskField> {
    TaskField::ALL
        .into_iter()
        .filter(|field| !field.same(edit, before))
        .collect()
}

/// `row` with what `from` says in `fields`; everything else, the id and the
/// version tag included, stays the row's.
///
/// A time the row kept without its day says nothing, so it does not come back
/// with a day it was never meant for: the day brings its own times, or none.
pub fn with_task_fields(row: &Task, from: &Task, fields: &[TaskField]) -> Task {
    let mut out = row.clone();
    for field in fields.iter().chain(brought_times(row, fields)) {
        field.take(from, &mut out);
    }
    let brings = |field| fields.contains(&field);
    if brings(TaskField::DeadlineDate)
        && !brings(TaskField::ScheduledDate)
        && !brings(TaskField::Recurrence)
    {
        crate::spawn::is_due_otherwise(&mut out, row);
    }
    out
}

/// `row` as it stands by now, with what changed from `before` to `edit`. What was written
/// into it since `before` was read stays, where the edit says nothing of it. A day and its
/// times go together: where the two halves do not fit, they are the edit's.
pub fn laid_over(row: &Task, edit: &Task, before: &Task) -> Task {
    let mut out = with_task_fields(row, edit, &changed_task_fields(edit, before));
    for field in unfit_times(&out) {
        field.take(edit, &mut out);
    }
    out
}

/// The times that come with the days `fields` give `row`, which had none.
pub(crate) fn brought_times(row: &Task, fields: &[TaskField]) -> &'static [TaskField] {
    let planned = row.scheduled_date.is_none() && fields.contains(&TaskField::ScheduledDate);
    let due = row.deadline_date.is_none() && fields.contains(&TaskField::DeadlineDate);
    match (planned, due) {
        (true, true) => &[
            TaskField::ScheduledTime,
            TaskField::ScheduledEnd,
            TaskField::DeadlineTime,
        ],
        (true, false) => &[TaskField::ScheduledTime, TaskField::ScheduledEnd],
        (false, true) => &[TaskField::DeadlineTime],
        (false, false) => &[],
    }
}

/// `task` as a source with one date per task gives it back: the planned day, or
/// where there is none the deadline as one (`TaskCapabilities::one_task_date`).
#[must_use]
pub fn on_one_date(mut task: Task) -> Task {
    if task.scheduled_date.is_none() {
        task.scheduled_date = task.deadline_date;
        task.scheduled_time = task.deadline_time.filter(|_| task.deadline_date.is_some());
        task.scheduled_end_time = None;
    }
    task.deadline_date = None;
    task.deadline_time = None;
    task
}

/// The day and times of `task` that do not fit together: those it is planned for,
/// those it is due, or both. Each of the two stands for itself. A time needs its
/// day, and a block an end after its start. A change laid over another copy may
/// break that where each side changed one half.
pub(crate) fn unfit_times(task: &Task) -> Vec<TaskField> {
    let planned = task.scheduled_date.is_some() || task.scheduled_time.is_none();
    let block = task
        .scheduled_end_time
        .is_none_or(|end| task.scheduled_time.is_some_and(|start| start < end));
    let due = task.deadline_date.is_some() || task.deadline_time.is_none();
    let mut unfit = Vec::new();
    if !(planned && block) {
        unfit.extend(TaskField::PLANNED);
    }
    if !due {
        unfit.extend(TaskField::DUE);
    }
    unfit
}

/// Whether saving `edit` over `before` completes a turn of a repeating task:
/// the next turn comes with it (DESIGN §9.12), so the two belong together.
pub fn completes_a_turn(edit: &Task, before: &Task) -> bool {
    edit.status == TaskStatus::Completed
        && before.status != TaskStatus::Completed
        && (edit.repeats() || before.repeats())
}

/// The time a task is planned for: none without its day.
pub(crate) fn planned_time(task: &Task) -> Option<NaiveTime> {
    task.scheduled_time
        .filter(|_| task.scheduled_date.is_some())
}

/// The end of the time planned: none without its start.
fn planned_end(task: &Task) -> Option<NaiveTime> {
    task.scheduled_end_time
        .filter(|_| planned_time(task).is_some())
}

/// The time a task is due: none without its day.
pub(crate) fn due_time(task: &Task) -> Option<NaiveTime> {
    task.deadline_time.filter(|_| task.deadline_date.is_some())
}

/// A repeat without what says nothing: read back it may be missing.
fn plain(rule: &TaskRecurrence) -> TaskRecurrence {
    let in_order = |mut days: Vec<Weekday>| {
        days.sort_by_key(|day| *day as u8);
        days.dedup();
        days
    };
    let weekdays = rule
        .day_of_week
        .clone()
        .filter(|days| rule.frequency == RecurrenceFrequency::Weekly && !days.is_empty());
    TaskRecurrence {
        // Every nought days is a rule of its own only in the backlog: back at
        // once.
        interval: match rule.placement {
            RecurrencePlacement::Schedule => rule.interval.max(1),
            RecurrencePlacement::Backlog => rule.interval,
        },
        day_of_week: weekdays.map(in_order),
        day_of_month: rule
            .day_of_month
            .filter(|_| rule.frequency == RecurrenceFrequency::Monthly),
        end: rule.end.clone().filter(|end| *end != RecurrenceEnd::Never),
        fixed_dates: rule.fixed_dates.clone().filter(|dates| !dates.is_empty()),
        ..rule.clone()
    }
}

/// Whether two rules say the same.
pub fn same_rule(a: &TaskRecurrence, b: &TaskRecurrence) -> bool {
    plain(a) == plain(b)
}

/// Whether two rules come to the same days, however each of them ends.
pub fn same_but_for_the_end(a: &TaskRecurrence, b: &TaskRecurrence) -> bool {
    let endless = |rule| TaskRecurrence {
        end: None,
        ..plain(rule)
    };
    endless(a) == endless(b)
}

fn people(task: &Task) -> std::collections::BTreeSet<&str> {
    task.assignees
        .iter()
        .map(|person| person.id.as_str())
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::change::Item;
    use crate::{
        ColorLabelId, Reminder, ReminderKind, SoundConfig, SoundSource, TaskPriority, TaskUser,
        UnreadRepeat,
    };
    use chrono::{NaiveDate, TimeZone, Utc};

    pub(crate) fn task(id: &str) -> Task {
        let then = Utc.with_ymd_and_hms(2026, 12, 1, 8, 0, 0).unwrap();
        Task {
            id: id.into(),
            list_id: "list".into(),
            title: "Bins out".into(),
            description: None,
            status: TaskStatus::Open,
            priority: TaskPriority::Medium,
            effort: Default::default(),
            scheduled_date: None,
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: None,
            deadline_time: None,
            deadline_reminder_days: None,
            recurrence: None,
            unread_repeat: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            assignees: Vec::new(),
            created_at: then,
            updated_at: then,
            completed_at: None,
            etag: Some("1".into()),
            pending: None,
            was: None,
            original_left_in: None,
            left_out: Vec::new(),
        }
    }

    pub(crate) fn weekly() -> TaskRecurrence {
        TaskRecurrence {
            frequency: RecurrenceFrequency::Weekly,
            interval: 1,
            day_of_week: None,
            day_of_month: None,
            fixed_dates: None,
            end: None,
            anchor: Default::default(),
            placement: Default::default(),
        }
    }

    pub(crate) fn person(id: &str) -> TaskUser {
        TaskUser {
            id: id.into(),
            name: id.to_uppercase(),
            email: None,
        }
    }

    pub(crate) fn day(d: u32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(2026, 12, d)
    }

    pub(crate) fn at(h: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(h, 0, 0)
    }

    fn before_start(minutes: u32) -> Reminder {
        Reminder {
            kind: ReminderKind::Relative {
                minutes_before: minutes.into(),
            },
            sound: None,
        }
    }

    /// Everything a task can say, in every field.
    fn full() -> Task {
        Task {
            title: "Bins in".into(),
            description: Some("Both".into()),
            status: TaskStatus::Completed,
            completed_at: Some(Utc.with_ymd_and_hms(2026, 12, 2, 9, 0, 0).unwrap()),
            priority: TaskPriority::High,
            effort: crate::TaskEffort::Large,
            scheduled_date: day(3),
            scheduled_time: at(9),
            scheduled_end_time: at(10),
            deadline_date: day(4),
            deadline_time: at(18),
            deadline_reminder_days: Some(2),
            recurrence: Some(weekly()),
            series_id: Some("series".into()),
            resurface_date: day(5),
            moved_from: Default::default(),
            parent_id: Some("parent".into()),
            section_id: Some("section".into()),
            color_label: Some(ColorLabelId::new("red")),
            reminders: vec![before_start(10)],
            sound: Some(SoundConfig {
                source: SoundSource::Silent,
                volume: 50,
            }),
            assignees: vec![person("a")],
            ..task("t")
        }
    }

    #[test]
    fn every_field_is_seen_and_taken() {
        let (plain, full) = (task("t"), full());
        assert_eq!(changed_task_fields(&full, &plain), TaskField::ALL);
        assert_eq!(changed_task_fields(&plain, &plain), []);
        for field in TaskField::ALL {
            // A time counts only with its day, and an end with its start.
            let mut plain = plain.clone();
            match field {
                TaskField::ScheduledTime => plain.scheduled_date = full.scheduled_date,
                TaskField::ScheduledEnd => {
                    plain.scheduled_date = full.scheduled_date;
                    plain.scheduled_time = full.scheduled_time;
                }
                TaskField::DeadlineTime => plain.deadline_date = full.deadline_date,
                _ => {}
            }
            let one = with_task_fields(&plain, &full, &[field]);
            // A day brings its times along where there was none.
            let with = match field {
                TaskField::ScheduledDate => {
                    vec![field, TaskField::ScheduledTime, TaskField::ScheduledEnd]
                }
                TaskField::DeadlineDate => vec![field, TaskField::DeadlineTime],
                _ => vec![field],
            };
            assert_eq!(changed_task_fields(&one, &plain), with, "{field:?}");
        }
        assert_eq!(with_task_fields(&plain, &full, &TaskField::ALL), full);
    }

    /// A day that moves leaves the task the times it has there.
    #[test]
    fn a_day_that_moves_leaves_the_times() {
        let (full, mut row) = (full(), full());
        row.scheduled_date = row.scheduled_date.map(|day| day + chrono::Days::new(1));
        row.deadline_date = row.deadline_date.map(|day| day + chrono::Days::new(1));
        let mut from = full.clone();
        (from.scheduled_time, from.scheduled_end_time) = (None, None);
        from.deadline_time = None;
        let moves = [TaskField::ScheduledDate, TaskField::DeadlineDate];
        assert_eq!(with_task_fields(&row, &from, &moves), full);
    }

    /// The planning dialogs take the day and leave the time.
    #[test]
    fn a_time_without_its_day_says_nothing() {
        let full = full();
        let mut left = full.clone();
        (left.scheduled_date, left.deadline_date) = (None, None);
        let mut without = left.clone();
        (without.scheduled_time, without.scheduled_end_time) = (None, None);
        without.deadline_time = None;
        assert_eq!(changed_task_fields(&left, &without), []);
        let gone = [
            TaskField::ScheduledDate,
            TaskField::ScheduledTime,
            TaskField::ScheduledEnd,
            TaskField::DeadlineDate,
            TaskField::DeadlineTime,
        ];
        assert_eq!(changed_task_fields(&left, &full), gone);
        assert_eq!(changed_task_fields(&full, &left), gone);
        // An end without its start is none either.
        let mut no_start = full.clone();
        no_start.scheduled_time = None;
        let mut no_block = no_start.clone();
        no_block.scheduled_end_time = None;
        assert_eq!(changed_task_fields(&no_start, &no_block), []);
    }

    /// Back in the backlog at once is another rule than a day later.
    #[test]
    fn a_backlog_repeat_of_nought_days_is_its_own() {
        let backlog = |interval| {
            let mut out = task("t");
            out.recurrence = Some(TaskRecurrence {
                interval,
                placement: RecurrencePlacement::Backlog,
                ..weekly()
            });
            out
        };
        let changed = changed_task_fields(&backlog(0), &backlog(1));
        assert_eq!(changed, [TaskField::Recurrence]);
        assert_eq!(changed_task_fields(&backlog(0), &backlog(0)), []);
    }

    #[test]
    fn each_word_names_its_field() {
        for field in TaskField::ALL {
            assert_eq!(Task::field_of(field.token()), Some(field));
            assert_eq!(serde_json::json!(field), field.token());
        }
        assert_eq!(Task::field_of("colour"), None);
    }

    /// The row's id, version tag and time stamps stay, whatever the change was
    /// made from.
    #[test]
    fn the_row_keeps_what_no_edit_changes() {
        let mut row = task("t|new");
        row.etag = Some("2".into());
        row.updated_at = Utc.with_ymd_and_hms(2026, 12, 9, 8, 0, 0).unwrap();
        let laid = with_task_fields(&row, &full(), &TaskField::ALL);
        assert_eq!((laid.id, laid.etag), (row.id, row.etag));
        assert_eq!(laid.updated_at, row.updated_at);
        assert_eq!(laid.list_id, row.list_id);
    }

    #[test]
    fn an_edit_changes_what_it_says_and_leaves_what_came_meanwhile() {
        let before = Task {
            scheduled_date: day(3),
            scheduled_time: at(9),
            ..task("t")
        };
        let edit = Task {
            title: "Bins in".into(),
            ..before.clone()
        };
        let row = Task {
            scheduled_date: day(5),
            priority: TaskPriority::High,
            ..before.clone()
        };
        let saved = laid_over(&row, &edit, &before);
        assert_eq!(
            saved,
            Task {
                title: "Bins in".into(),
                ..row
            }
        );
    }

    /// It went to the backlog while its editor stood open.
    #[test]
    fn a_time_brings_its_day_where_that_has_gone_meanwhile() {
        let before = Task {
            scheduled_date: day(3),
            ..task("t")
        };
        let edit = Task {
            scheduled_time: at(9),
            ..before.clone()
        };
        let saved = laid_over(&task("t"), &edit, &before);
        assert_eq!(
            (saved.scheduled_date, saved.scheduled_time),
            (day(3), at(9))
        );
    }

    #[test]
    fn a_done_date_and_a_series_id_are_no_change_of_their_own() {
        let mut edit = task("t");
        edit.completed_at = Some(Utc.with_ymd_and_hms(2026, 12, 2, 9, 0, 0).unwrap());
        edit.series_id = Some("series".into());
        edit.etag = None;
        assert_eq!(changed_task_fields(&edit, &task("t")), []);
    }

    #[test]
    fn texts_and_people_compare_as_they_are_kept() {
        let mut a = task("t");
        a.title = " Bins out ".into();
        a.description = Some("one\r\ntwo\n".into());
        a.assignees = vec![person("a"), person("b")];
        let mut b = task("t");
        b.description = Some("one\ntwo".into());
        b.assignees = vec![person("b"), person("a")];
        b.assignees[0].name = "Bea".into();
        assert_eq!(changed_task_fields(&a, &b), []);
        b.description = Some(String::new());
        a.description = None;
        b.assignees.pop();
        assert_eq!(changed_task_fields(&a, &b), [TaskField::Assignees]);
    }

    /// An editor writes a repeat whole; a source leaves out what says nothing.
    #[test]
    fn a_repeat_compares_by_what_it_says() {
        let repeats = |change: fn(&mut TaskRecurrence)| {
            let mut rule = weekly();
            change(&mut rule);
            let mut out = task("t");
            out.recurrence = Some(rule);
            out
        };
        let plain = repeats(|_| ());
        let same: [fn(&mut TaskRecurrence); 5] = [
            |rule| rule.end = Some(RecurrenceEnd::Never),
            |rule| rule.interval = 0,
            |rule| rule.day_of_week = Some(Vec::new()),
            |rule| rule.day_of_month = Some(3),
            |rule| rule.fixed_dates = Some(Vec::new()),
        ];
        for change in same {
            let edit = repeats(change);
            assert_eq!(changed_task_fields(&edit, &plain), [], "{edit:?}");
        }
        let other: [fn(&mut TaskRecurrence); 6] = [
            |rule| rule.end = Some(RecurrenceEnd::After { occurrences: 3 }),
            |rule| rule.interval = 2,
            |rule| rule.day_of_week = Some(vec![Weekday::Friday]),
            |rule| rule.frequency = RecurrenceFrequency::Daily,
            |rule| rule.anchor = crate::RecurrenceAnchor::FromCompletion,
            |rule| rule.fixed_dates = Some(vec![crate::MonthDay { month: 4, day: 1 }]),
        ];
        for change in other {
            let edit = repeats(change);
            let changed = changed_task_fields(&edit, &plain);
            assert_eq!(changed, [TaskField::Recurrence], "{edit:?}");
        }
        assert_eq!(
            changed_task_fields(&plain, &task("t")),
            [TaskField::Recurrence]
        );
        let on = |days: &[Weekday]| {
            let mut out = plain.clone();
            out.recurrence.as_mut().unwrap().day_of_week = Some(days.to_vec());
            out
        };
        let (mo, fr) = (Weekday::Monday, Weekday::Friday);
        assert_eq!(changed_task_fields(&on(&[mo, fr]), &on(&[fr, mo, fr])), []);
        let monthly = |day| {
            let mut out = plain.clone();
            let rule = out.recurrence.as_mut().unwrap();
            rule.frequency = RecurrenceFrequency::Monthly;
            rule.day_of_month = day;
            out
        };
        assert_eq!(
            changed_task_fields(&monthly(Some(3)), &monthly(None)),
            [TaskField::Recurrence]
        );
    }

    #[test]
    fn a_source_with_one_date_gives_a_deadline_back_as_the_day() {
        let mut due = task("t");
        due.deadline_date = day(4);
        due.deadline_time = at(18);
        let back = on_one_date(due.clone());
        assert_eq!((back.scheduled_date, back.deadline_date), (day(4), None));
        assert_eq!((back.scheduled_time, back.deadline_time), (at(18), None));
        due.scheduled_date = day(3);
        due.scheduled_time = at(9);
        due.scheduled_end_time = at(10);
        let back = on_one_date(due);
        assert_eq!((back.scheduled_date, back.deadline_date), (day(3), None));
        assert_eq!(back.scheduled_time, at(9));
        assert_eq!(back.scheduled_end_time, at(10));
        assert_eq!(on_one_date(task("t")), task("t"));
    }

    #[test]
    fn a_time_needs_its_day_and_a_block_its_start() {
        let times_fit = |row: &Task| unfit_times(row).is_empty();
        let mut row = task("t");
        assert!(times_fit(&row));
        row.scheduled_time = at(9);
        assert!(!times_fit(&row), "a time without its day");
        row.scheduled_date = day(3);
        assert!(times_fit(&row));
        row.scheduled_end_time = at(9);
        assert!(!times_fit(&row), "an end that is no later");
        row.scheduled_end_time = at(10);
        assert!(times_fit(&row));
        row.scheduled_time = None;
        assert!(!times_fit(&row), "an end without its start");
        let mut due = task("t");
        due.deadline_time = at(18);
        assert!(!times_fit(&due));
        due.deadline_date = day(4);
        assert!(times_fit(&due));
    }

    #[test]
    fn only_a_completed_repeat_completes_a_turn() {
        let open = task("t");
        let mut done = task("t");
        done.status = TaskStatus::Completed;
        assert!(!completes_a_turn(&done, &open), "no repeat");
        let mut repeats = open.clone();
        repeats.recurrence = Some(weekly());
        assert!(completes_a_turn(&done, &repeats));
        let mut unread = open.clone();
        unread.unread_repeat = Some(UnreadRepeat::Unsaid);
        assert!(completes_a_turn(&done, &unread), "nobody can read it");
        assert!(!completes_a_turn(&repeats, &open), "still open");
        done.recurrence = Some(weekly());
        assert!(completes_a_turn(&done, &open), "the repeat came with it");
        assert!(!completes_a_turn(&done, &done.clone()), "done before");
    }
}
