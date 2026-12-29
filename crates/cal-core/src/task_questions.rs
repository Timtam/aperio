//! What is asked about a task before something of it is gone: before it is deleted, and
//! before it comes into a list that keeps whole days only, where its times would be lost.

use crate::message::{key, Message, Sentence};
use crate::question::{Choices, Question};
use crate::{NewTask, Task};

/// How much of a reminder the device itself repeats is deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnsGo {
    /// This one: it goes on with the next.
    This,
    /// This one and all after it. What is done stays in the device's history.
    All,
}

impl Choices for TurnsGo {
    const QUESTION: &'static str = "turns";
    const ALL: &'static [Self] = &[Self::This, Self::All];

    fn id(self) -> &'static str {
        match self {
            Self::This => "this",
            Self::All => "all",
        }
    }
}

/// Whether a task is to be deleted at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sure;

impl Choices for Sure {
    const QUESTION: &'static str = "sure";
    const ALL: &'static [Self] = &[Self];

    fn id(self) -> &'static str {
        "yes"
    }
}

/// Before `title` is deleted.
pub fn ask_deletion(title: &str) -> Question {
    let text = key("dialogs.confirm.deleteTaskMessage").with("title", title);
    Sure::ask(key("dialogs.confirm.deleteTaskTitle"), text)
        .or(Sure.taking(key("dialogs.confirm.confirm")))
}

/// Before a reminder called `title` is deleted that the device repeats.
pub fn ask_turns(title: &str) -> Question {
    let scope = |word: &str| key(format!("dialogs.taskDeleteScope.{word}"));
    TurnsGo::ask(scope("title"), scope("message").with("title", title))
        .or(TurnsGo::This.taking(scope("occurrence")))
        .or(TurnsGo::All.taking(scope("series")))
}

/// Whether a task goes without its times into a list that keeps whole days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WithoutTimes;

impl Choices for WithoutTimes {
    const QUESTION: &'static str = "times";
    const ALL: &'static [Self] = &[Self];

    fn id(self) -> &'static str {
        "without"
    }
}

/// How a task comes into the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comes {
    Saved,
    Moved,
    Copied,
}

impl Comes {
    fn title(self) -> Sentence {
        key(match self {
            Self::Saved => "dialogs.task.timeLoss.titleSave",
            Self::Moved => "dialogs.task.timeLoss.titleMove",
            Self::Copied => "dialogs.task.timeLoss.titleCopy",
        })
    }

    fn yes(self) -> Sentence {
        key(match self {
            Self::Saved => "dialogs.task.timeLoss.yesSave",
            Self::Moved => "dialogs.task.timeLoss.yesMove",
            Self::Copied => "dialogs.task.timeLoss.yesCopy",
        })
    }
}

/// How many times of day a task has. Each counts only with its day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Times(u32);

impl Times {
    fn count(planned: bool, due: bool) -> Self {
        Self(u32::from(planned) + u32::from(due))
    }
}

impl From<&Task> for Times {
    fn from(task: &Task) -> Self {
        let planned = task.scheduled_date.and(task.scheduled_time);
        let due = task.deadline_date.and(task.deadline_time);
        Self::count(planned.is_some(), due.is_some())
    }
}

impl From<&NewTask> for Times {
    fn from(task: &NewTask) -> Self {
        let planned = task.scheduled_date.and(task.scheduled_time);
        let due = task.deadline_date.and(task.deadline_time);
        Self::count(planned.is_some(), due.is_some())
    }
}

/// Before a task with the times `own` comes into `list`, and subtasks with those of `along`
/// with it. The list keeps whole days only: its provider would drop the times and say
/// nothing. `None` where there are none.
pub fn ask_times(comes: Comes, list: &str, own: Times, along: &[Times]) -> Option<Question> {
    let Times(own) = own;
    let timed: Vec<u32> = along.iter().map(|of| of.0).filter(|of| *of > 0).collect();
    let below: u32 = timed.iter().sum();
    let subtasks = u32::try_from(timed.len()).unwrap_or(u32::MAX);
    let lost = |word: &str| key(format!("dialogs.task.timeLoss.{word}")).with("list", list);
    let lost = match (own, subtasks) {
        (0, 0) => return None,
        (own, 0) => lost("lost").with("count", own),
        // A planned time and the time of a deadline are two.
        (0, 1) if below > 1 => lost("lostOneSubtaskTimes"),
        (0, many) => lost("lostSubtasks").with("count", many),
        (_, many) => lost("lostBoth").with("count", many),
    };
    let title = comes.title().with("count", own + below);
    let text = Message::from(lost).then(title.clone());
    let yes = comes.yes().with("count", own + below);
    Some(WithoutTimes::ask(title, text).or(WithoutTimes.choice(yes)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::message::spoken::say;

    fn task(facts: serde_json::Value) -> Task {
        let mut task = json!({
            "id": "t", "list_id": "l", "title": "Kartons", "status": "open",
            "priority": "medium", "reminders": [], "subtasks": [],
            "created_at": "2026-06-01T00:00:00Z", "updated_at": "2026-06-01T00:00:00Z",
        });
        let facts = facts.as_object().expect("facts").clone();
        task.as_object_mut().expect("an object").extend(facts);
        serde_json::from_value(task).expect("a task")
    }

    fn day_only() -> Task {
        task(json!({ "scheduled_date": "2026-06-20" }))
    }

    fn timed() -> Task {
        task(json!({ "scheduled_date": "2026-06-20", "scheduled_time": "09:00:00" }))
    }

    fn twice() -> Task {
        task(json!({
            "scheduled_date": "2026-06-20", "scheduled_time": "09:00:00",
            "deadline_date": "2026-06-30", "deadline_time": "12:00:00",
        }))
    }

    fn asks(task: &Task, along: &[Task]) -> Option<(String, String, String)> {
        let along: Vec<Times> = along.iter().map(Times::from).collect();
        let asked = ask_times(Comes::Moved, "Arbeit", task.into(), &along)?;
        let words = |message: &Message| say("de", message);
        let [yes] = &asked.choices[..] else {
            panic!("one answer: {asked:?}");
        };
        assert!(!yes.destructive);
        Some((words(&asked.title), words(&asked.text), words(&yes.label)))
    }

    #[test]
    fn nothing_is_asked_where_no_time_is_lost() {
        assert_eq!(asks(&day_only(), &[day_only()]), None);
        // A time without its day is none.
        assert_eq!(
            asks(&task(json!({ "scheduled_time": "09:00:00" })), &[]),
            None
        );
    }

    #[test]
    fn it_says_whose_times_are_lost() {
        let (title, text, yes) = asks(&timed(), &[]).unwrap();
        assert_eq!(title, "Ohne Uhrzeit verschieben?");
        assert_eq!(yes, "Ohne Uhrzeit verschieben");
        assert_eq!(
            text,
            "„Arbeit“ speichert nur ganze Tage: Die Uhrzeit der Aufgabe ginge dort verloren. Ohne \
             Uhrzeit verschieben?"
        );
        let text = |task: &Task, along: &[Task]| asks(task, along).unwrap().1;
        assert!(text(&twice(), &[]).contains("Die Uhrzeiten der Aufgabe gingen"));
        assert!(text(&day_only(), &[timed()]).contains("Die Uhrzeit einer Unteraufgabe ginge"));
        assert!(text(&day_only(), &[twice()]).contains("Die Uhrzeiten einer Unteraufgabe gingen"));
        assert!(text(&day_only(), &[timed(), day_only(), timed()])
            .contains("Die Uhrzeiten von 2 Unteraufgaben gingen"));
        assert!(text(&timed(), &[timed()]).contains("der Aufgabe und einer Unteraufgabe"));
        assert_eq!(
            asks(&timed(), &[timed()]).unwrap().0,
            "Ohne Uhrzeiten verschieben?"
        );
    }

    #[test]
    fn a_deletion_is_asked_about_and_so_is_how_much_of_a_reminder_goes() {
        let asked = ask_deletion("Kartons");
        assert!(say("de", &asked.text).contains("Kartons"));
        assert!(asked.choices.iter().all(|choice| choice.destructive));
        let asked = ask_turns("Kartons");
        let ids: Vec<_> = asked.choices.iter().map(|choice| &*choice.id).collect();
        assert_eq!(ids, ["this", "all"]);
        for choice in &asked.choices {
            assert!(!say("en", &choice.label).is_empty());
        }
    }
}
