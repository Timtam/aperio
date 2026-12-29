//! Changing one task without its editor: planning it for a day or a time, back to the
//! backlog, its priority. What the task is then, and what is said of it.

use chrono::{NaiveDate, NaiveTime, Timelike};
use serde::Deserialize;

use crate::message::{key, Message, Sentence, Slot};
use crate::task_priority::PriorityScale;
use crate::{Task, TaskPriority, TaskStatus};

const MINUTES_PER_DAY: u32 = 24 * 60;

/// What is changed about a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum TaskChange {
    /// Plan it for this day, chosen anew: the time it had does not count any more.
    Plan {
        #[cfg_attr(feature = "ts-export", ts(type = "string"))]
        day: NaiveDate,
    },
    /// Put it on this day, at the time it had.
    PutOnDay {
        #[cfg_attr(feature = "ts-export", ts(type = "string"))]
        day: NaiveDate,
    },
    /// Put it on this minute of a day. A list that keeps whole days only takes the day.
    PutOnTime {
        #[cfg_attr(feature = "ts-export", ts(type = "string"))]
        day: NaiveDate,
        minute: u32,
    },
    /// Back to the backlog. It keeps its deadline: when it is due is another thing than
    /// when you meant to do it. A task that was done is open again.
    ToBacklog,
    /// Due on this day, at the time it was due. Its own day comes along where that is
    /// before it: it would stay behind.
    DueOn {
        #[cfg_attr(feature = "ts-export", ts(type = "string"))]
        day: NaiveDate,
    },
    /// Back to the backlog without its deadline, and open.
    Undate,
    /// Out of the future ones, before its day has come.
    BringBack,
    Priority {
        to: TaskPriority,
    },
}

/// How the priorities are shown, and whether the list keeps times.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChangedIn {
    pub scale: PriorityScale,
    pub keeps_times: bool,
}

impl TaskChange {
    /// `task` with the change made.
    pub fn made(self, task: &Task, at: ChangedIn) -> Task {
        let mut now = task.clone();
        match self {
            Self::Plan { day } => {
                now.scheduled_date = Some(day);
                now.scheduled_time = None;
                now.scheduled_end_time = None;
            }
            Self::PutOnDay { day } => now.scheduled_date = Some(day),
            Self::PutOnTime { day, minute } => {
                let minute = at.keeps_times.then_some(minute);
                now.scheduled_date = Some(day);
                now.scheduled_time = minute.and_then(clock);
                now.scheduled_end_time = minute.and_then(|minute| end_from(task, minute));
            }
            Self::ToBacklog => {
                now.scheduled_date = None;
                now.scheduled_time = None;
                now.scheduled_end_time = None;
                if now.status == TaskStatus::Completed {
                    now.status = TaskStatus::Open;
                    now.completed_at = None;
                }
            }
            Self::DueOn { day } => {
                now.deadline_date = Some(day);
                if stays_behind(task, day) {
                    now.scheduled_date = Some(day);
                }
            }
            Self::Undate => {
                now.scheduled_date = None;
                now.scheduled_time = None;
                now.scheduled_end_time = None;
                now.deadline_date = None;
                now.deadline_time = None;
                now.status = TaskStatus::Open;
                now.completed_at = None;
            }
            Self::BringBack => now.resurface_date = None,
            Self::Priority { to } => now.priority = to,
        }
        now
    }

    /// What is said once it is made. `was_so`: the task was like that already, so nothing
    /// was written. Then a word you gave is said all the same, as you hear nothing else;
    /// a drop where it stood and a level chosen again say nothing. A time the list does not
    /// keep is always said.
    pub fn words(self, task: &Task, at: ChangedIn, was_so: bool) -> Message {
        let said = |sentence: Sentence| Message::from(sentence.with("title", task.title.as_str()));
        let date = |day: NaiveDate| Slot::Date { date: day };
        match self {
            Self::PutOnDay { .. } | Self::Priority { .. } if was_so => Message::default(),
            Self::PutOnTime { .. } if was_so && at.keeps_times => Message::default(),
            Self::Plan { day } | Self::PutOnDay { day } => {
                said(key("actions.taskPlanned").with("date", date(day)))
            }
            Self::PutOnTime { day, minute } => match clock(minute).filter(|_| at.keeps_times) {
                Some(time) => said(
                    key("actions.taskPlannedAt")
                        .with("date", date(day))
                        .with("time", time),
                ),
                None => said(key("actions.taskPlannedDayOnly").with("date", date(day))),
            },
            Self::ToBacklog => said(key("actions.taskToBacklog")),
            Self::DueOn { day } => said(key(match stays_behind(task, day) {
                true => "dialogs.dayStartReview.deadlines.announceDeadlineAndPlanToday",
                false => "dialogs.dayStartReview.deadlines.announceDeadlineToday",
            })),
            Self::Undate => said(key("dialogs.dayStartReview.deadlines.announceBackToBacklog")),
            Self::BringBack => said(key("chipMenu.broughtToBacklog")),
            Self::Priority { to } => match at.scale {
                PriorityScale::Two if to.is_important() => said(key("chipMenu.importantSet")),
                PriorityScale::Two => said(key("chipMenu.importantCleared")),
                PriorityScale::Three => {
                    said(key("chipMenu.prioritySet").with("priority", priority_word(to)))
                }
            },
        }
    }
}

/// A level by its name.
pub fn priority_word(priority: TaskPriority) -> Sentence {
    key(match priority {
        TaskPriority::Low => "dialogs.task.priority.low",
        TaskPriority::Medium => "dialogs.task.priority.medium",
        TaskPriority::High => "dialogs.task.priority.high",
    })
}

/// Its own day would be over once it is due on `day`.
fn stays_behind(task: &Task, day: NaiveDate) -> bool {
    task.scheduled_date.is_some_and(|planned| planned < day)
}

fn clock(minute: u32) -> Option<NaiveTime> {
    NaiveTime::from_hms_opt(minute / 60, minute % 60, 0)
}

/// Where the block of `task` ends that is put on `minute`: a block moves as one and stays
/// as long as it was. `None` where it has none, or would end on the next day: a block
/// belongs to one day, and half of it is not what was put there.
fn end_from(task: &Task, minute: u32) -> Option<NaiveTime> {
    let of_day = |time: NaiveTime| time.hour() * 60 + time.minute();
    let (start, end) = (task.scheduled_time?, task.scheduled_end_time?);
    let length = of_day(end)
        .checked_sub(of_day(start))
        .filter(|length| *length > 0)?;
    let end = minute + length;
    (end < MINUTES_PER_DAY).then(|| clock(end))?
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::message::spoken::say;

    fn task(facts: serde_json::Value) -> Task {
        let mut task = json!({
            "id": "t", "list_id": "l", "title": "Kartons", "status": "open",
            "priority": "low", "reminders": [], "subtasks": [],
            "created_at": "2026-06-01T00:00:00Z", "updated_at": "2026-06-01T00:00:00Z",
        });
        task.as_object_mut()
            .unwrap()
            .extend(facts.as_object().unwrap().clone());
        serde_json::from_value(task).expect("a task")
    }

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, day).unwrap()
    }

    fn at(hour: u32, minute: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(hour, minute, 0)
    }

    const TIMES: ChangedIn = ChangedIn {
        scale: PriorityScale::Three,
        keeps_times: true,
    };
    const DAYS: ChangedIn = ChangedIn {
        keeps_times: false,
        ..TIMES
    };

    fn block() -> Task {
        task(json!({
            "scheduled_date": "2026-06-20",
            "scheduled_time": "09:00:00",
            "scheduled_end_time": "10:30:00",
            "deadline_date": "2026-06-30",
        }))
    }

    #[test]
    fn a_day_chosen_anew_drops_the_time_and_one_it_is_put_on_keeps_it() {
        let planned = TaskChange::Plan { day: day(22) }.made(&block(), TIMES);
        assert_eq!(planned.scheduled_date, Some(day(22)));
        assert_eq!(
            (planned.scheduled_time, planned.scheduled_end_time),
            (None, None)
        );
        let put = TaskChange::PutOnDay { day: day(22) }.made(&block(), TIMES);
        assert_eq!(put.scheduled_date, Some(day(22)));
        assert_eq!(
            (put.scheduled_time, put.scheduled_end_time),
            (at(9, 0), at(10, 30))
        );
    }

    #[test]
    fn a_block_put_on_a_time_stays_as_long_as_it_was() {
        let to = |minute| TaskChange::PutOnTime {
            day: day(20),
            minute,
        };
        let later = to(14 * 60 + 15).made(&block(), TIMES);
        assert_eq!(
            (later.scheduled_time, later.scheduled_end_time),
            (at(14, 15), at(15, 45))
        );
        // It would end on the next day.
        let late = to(23 * 60).made(&block(), TIMES);
        assert_eq!(
            (late.scheduled_time, late.scheduled_end_time),
            (at(23, 0), None)
        );
        let point = to(60).made(&task(json!({ "scheduled_time": "09:00:00" })), TIMES);
        assert_eq!(
            (point.scheduled_time, point.scheduled_end_time),
            (at(1, 0), None)
        );
    }

    #[test]
    fn a_list_of_whole_days_takes_only_the_day_and_that_is_said() {
        let change = TaskChange::PutOnTime {
            day: day(22),
            minute: 615,
        };
        let put = change.made(&block(), DAYS);
        assert_eq!(
            (put.scheduled_date, put.scheduled_time),
            (Some(day(22)), None)
        );
        assert_eq!(put.scheduled_end_time, None);
        let said = say("de", &change.words(&block(), DAYS, false));
        assert!(said.contains("speichert nur ganze Tage"), "{said}");
        assert_eq!(
            say("de", &change.words(&block(), TIMES, false)),
            "„Kartons“ für 22. Juni 2026 um 10:15 eingeplant."
        );
    }

    #[test]
    fn back_in_the_backlog_it_keeps_its_deadline_and_is_open_again() {
        let done = Task {
            status: TaskStatus::Completed,
            completed_at: Some("2026-06-22T08:00:00Z".parse().unwrap()),
            ..block()
        };
        let back = TaskChange::ToBacklog.made(&done, TIMES);
        assert_eq!((back.scheduled_date, back.scheduled_time), (None, None));
        assert_eq!(back.scheduled_end_time, None);
        assert_eq!(back.deadline_date, Some(day(30)));
        assert_eq!((back.status, back.completed_at), (TaskStatus::Open, None));
        let begun = Task {
            status: TaskStatus::InProgress,
            ..block()
        };
        let back = TaskChange::ToBacklog.made(&begun, TIMES);
        assert_eq!(back.status, TaskStatus::InProgress);
    }

    #[test]
    fn a_new_deadline_keeps_its_time_and_takes_a_day_along_that_is_over() {
        let due = task(json!({
            "scheduled_date": "2026-06-18", "scheduled_time": "09:00:00",
            "deadline_date": "2026-06-20", "deadline_time": "14:00:00",
        }));
        let change = TaskChange::DueOn { day: day(22) };
        let now = change.made(&due, TIMES);
        assert_eq!(
            (now.deadline_date, now.deadline_time),
            (Some(day(22)), at(14, 0))
        );
        assert_eq!(
            (now.scheduled_date, now.scheduled_time),
            (Some(day(22)), at(9, 0))
        );
        let said = |task: &Task| say("de", &change.words(task, TIMES, false));
        assert_eq!(
            said(&due),
            "„Kartons\" ist jetzt heute fällig und für heute eingeplant."
        );
        for planned in [None, Some(day(22)), Some(day(25))] {
            let own = Task {
                scheduled_date: planned,
                scheduled_time: None,
                ..due.clone()
            };
            assert_eq!(change.made(&own, TIMES).scheduled_date, planned);
            assert_eq!(said(&own), "„Kartons\" ist jetzt heute fällig.");
        }
    }

    #[test]
    fn a_task_without_a_day_and_a_deadline_is_open() {
        let begun = Task {
            status: TaskStatus::InProgress,
            deadline_time: at(14, 0),
            ..block()
        };
        let now = TaskChange::Undate.made(&begun, TIMES);
        let days = (now.scheduled_date, now.deadline_date);
        assert_eq!(days, (None, None));
        let times = [now.scheduled_time, now.scheduled_end_time, now.deadline_time];
        assert_eq!(times, [None; 3]);
        assert_eq!(now.status, TaskStatus::Open);
        let said = say("de", &TaskChange::Undate.words(&begun, TIMES, false));
        assert_eq!(said, "„Kartons\" zurück in Backlog.");
    }

    #[test]
    fn a_priority_is_said_in_the_levels_that_are_shown() {
        let two = ChangedIn {
            scale: PriorityScale::Two,
            ..TIMES
        };
        let said = |to, at| {
            let change = TaskChange::Priority { to };
            assert_eq!(change.made(&block(), at).priority, to);
            say("de", &change.words(&block(), at, false))
        };
        assert!(said(TaskPriority::High, TIMES).contains("Hoch"));
        assert!(said(TaskPriority::High, two).contains("als wichtig markiert"));
        assert!(said(TaskPriority::Medium, two).contains("nicht mehr wichtig"));
    }

    #[test]
    fn what_was_so_already_is_said_only_where_you_gave_a_word_for_it() {
        let says = |change: TaskChange| !change.words(&block(), TIMES, true).0.is_empty();
        assert!(says(TaskChange::Plan { day: day(20) }));
        assert!(says(TaskChange::ToBacklog));
        assert!(!says(TaskChange::PutOnDay { day: day(20) }));
        assert!(!says(TaskChange::Priority {
            to: TaskPriority::Low
        }));
        let at_nine = TaskChange::PutOnTime {
            day: day(20),
            minute: 9 * 60,
        };
        assert!(!says(at_nine));
        // The time you gave is dropped, whatever day it stood on.
        let said = say("de", &at_nine.words(&block(), DAYS, true));
        assert!(said.contains("nur ganze Tage"), "{said}");
    }
}
