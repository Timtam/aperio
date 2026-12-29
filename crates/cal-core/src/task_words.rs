//! What a list says of a task's day.

use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;

use crate::message::{key, Message, Slot};
use crate::{is_task_deferred, TaskStatus};

/// What is read of a task, by the field names of [`crate::Task`]: a whole one will do.
#[derive(Debug, Clone, Deserialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct DatedTask {
    pub status: TaskStatus,
    pub completed_at: Option<DateTime<Utc>>,
    pub resurface_date: Option<NaiveDate>,
    pub scheduled_date: Option<NaiveDate>,
    pub deadline_date: Option<NaiveDate>,
}

/// The one day that matters of `task` on the day `today`: once it is done, when that was;
/// while it waits to come back, when it does; else the day it is planned on, and only
/// without one when it is due.
pub fn task_day_words(task: &DatedTask, today: NaiveDate) -> Message {
    let done = task.completed_at;
    if let Some(at) = done.filter(|_| task.status == TaskStatus::Completed) {
        return key("views.tasks.completedAt").with("date", vec![at]).into();
    }
    let returns = task.resurface_date;
    let returns = returns.filter(|_| is_task_deferred(task.resurface_date, today));
    let days = [
        (returns, "views.tasks.resurfacesOn"),
        (task.scheduled_date, "views.tasks.dueScheduled"),
        (task.deadline_date, "views.tasks.dueDeadline"),
    ];
    let mut days = days.into_iter();
    let day = days.find_map(|(day, on)| Some(key(on).with("date", Slot::Date { date: day? })));
    day.unwrap_or_else(|| key("views.tasks.dueNone")).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::spoken::say;

    #[test]
    fn a_task_names_the_day_that_matters() {
        let day = |day| NaiveDate::from_ymd_opt(2026, 5, day);
        let today = day(10).unwrap();
        // Everything there is to say of a day, and one after the other falls away.
        let mut task = DatedTask {
            status: TaskStatus::Completed,
            completed_at: Some("2026-05-09T12:00:00Z".parse().unwrap()),
            resurface_date: day(11),
            scheduled_date: day(12),
            deadline_date: day(13),
        };
        let mut said = Vec::new();
        for falls_away in [
            |task: &mut DatedTask| task.status = TaskStatus::Open,
            // It is back.
            |task: &mut DatedTask| task.resurface_date = NaiveDate::from_ymd_opt(2026, 5, 10),
            |task: &mut DatedTask| task.scheduled_date = None,
            |task: &mut DatedTask| task.deadline_date = None,
            |_: &mut DatedTask| (),
        ] {
            said.push(say("de", &task_day_words(&task, today)));
            falls_away(&mut task);
        }
        let expected = [
            "Erledigt: 9. Mai 2026",
            "Taucht auf: 11. Mai 2026",
            "Geplant: 12. Mai 2026",
            "Fällig: 13. Mai 2026",
            "Ohne Datum",
        ];
        assert_eq!(said, expected);
    }
}
