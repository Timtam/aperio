//! What is asked about a task before something of it is gone: before it is deleted, and
//! before it comes into a list that does not keep its times or its repeat.

use chrono::NaiveTime;

use crate::message::{key, Message};
use crate::question::{Choices, Question, Sure};
use crate::recurrence_summary::task_repeat_words;
use crate::task_diff::same_rule;
use crate::task_form::TaskListTakes;
use crate::{NewTask, RecurrenceEnd, Task, TaskRecurrence};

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

/// Before `title` is deleted.
pub fn ask_deletion(title: &str) -> Question {
    let text = key("dialogs.confirm.deleteTaskMessage").with("title", title);
    Sure::to_delete(key("dialogs.confirm.deleteTaskTitle"), text)
}

/// Before a reminder called `title` is deleted that the device repeats.
pub fn ask_turns(title: &str) -> Question {
    let scope = |word: &str| key(format!("dialogs.taskDeleteScope.{word}"));
    TurnsGo::ask(scope("title"), scope("message").with("title", title))
        .or(TurnsGo::This.taking(scope("occurrence")))
        .or(TurnsGo::All.taking(scope("series")))
}

/// Whether a task goes into a list without what that does not keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WithoutLost;

impl Choices for WithoutLost {
    const QUESTION: &'static str = "lost";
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
    fn word(self) -> &'static str {
        match self {
            Self::Saved => "Save",
            Self::Moved => "Move",
            Self::Copied => "Copy",
        }
    }
}

/// What a list would lose of one task.
#[derive(Clone, Debug, PartialEq)]
pub struct Loss {
    /// How many times of day. Each counts only with its day.
    times: u32,
    repeat: Option<RepeatLoss>,
}

#[derive(Clone, Debug, PartialEq)]
enum RepeatLoss {
    Whole,
    /// Nobody here can read it, so it cannot be told to any list.
    Unread,
    Part {
        /// This one is left.
        rest: TaskRecurrence,
        /// It goes on for good there.
        loses_end: bool,
        /// It no longer names the day of its month.
        loses_day: bool,
    },
}

impl RepeatLoss {
    /// What is lost of `rule` where `held` is kept of it.
    fn of(rule: &TaskRecurrence, held: Option<TaskRecurrence>) -> Option<Self> {
        let Some(rest) = held else {
            return Some(Self::Whole);
        };
        if same_rule(&rest, rule) {
            return None;
        }
        Some(Self::Part {
            loses_end: has_end(rule) && !has_end(&rest),
            loses_day: rule.day_of_month.is_some() && rest.day_of_month.is_none(),
            rest,
        })
    }
}

fn has_end(rule: &TaskRecurrence) -> bool {
    let end = rule.end.as_ref();
    end.is_some_and(|end| *end != RecurrenceEnd::Never)
}

impl Loss {
    /// What `takes` does not keep of `task`.
    #[must_use]
    pub fn of(task: &Task, takes: &TaskListTakes) -> Self {
        let held = takes.held(task.clone());
        let planned = task.scheduled_date.and(task.scheduled_time);
        let due = task.deadline_date.and(task.deadline_time);
        let times = [(planned, held.scheduled_time), (due, held.deadline_time)];
        let loss = Self::between(times, task.recurrence.as_ref(), held.recurrence);
        let unread = task.unread_repeat.as_ref().map(|_| RepeatLoss::Unread);
        Self {
            repeat: loss.repeat.or(unread),
            ..loss
        }
    }

    /// [`Self::of`] `task` as it stands. A turn that is over does not repeat any more: the next
    /// one is a task of its own, which stays where it is.
    #[must_use]
    pub fn of_standing(task: &Task, takes: &TaskListTakes) -> Self {
        let loss = Self::of(task, takes);
        match task.status.is_over() {
            true => loss.of_times(),
            false => loss,
        }
    }

    /// [`Self::of`] a new one.
    #[must_use]
    pub fn of_new(task: &NewTask, takes: &TaskListTakes) -> Self {
        let held = takes.held_new(task.clone());
        let planned = task.scheduled_date.and(task.scheduled_time);
        let due = task.deadline_date.and(task.deadline_time);
        let times = [(planned, held.scheduled_time), (due, held.deadline_time)];
        Self::between(times, task.recurrence.as_ref(), held.recurrence)
    }

    fn between(
        times: [(Option<NaiveTime>, Option<NaiveTime>); 2],
        rule: Option<&TaskRecurrence>,
        held: Option<TaskRecurrence>,
    ) -> Self {
        let lost = times
            .iter()
            .filter(|(had, held)| had.is_some() && held.is_none());
        let repeat = rule.and_then(|rule| RepeatLoss::of(rule, held));
        Self {
            times: u32::try_from(lost.count()).unwrap_or(u32::MAX),
            repeat,
        }
    }

    /// Without what is said of its repeat, where nobody changed that.
    #[must_use]
    pub fn of_times(self) -> Self {
        Self {
            repeat: None,
            ..self
        }
    }
}

/// Before a task that would lose `own` comes into `list`, and subtasks that would lose
/// `along` with it: its provider would drop that and say nothing. `None` where nothing is
/// lost.
#[must_use]
pub fn ask_lost(comes: Comes, list: &str, own: &Loss, along: &[Loss]) -> Option<Question> {
    let times = times_lost(list, own, along);
    let repeats = repeats_lost(list, own, along);
    let in_part = |of: &Loss| matches!(of.repeat, Some(RepeatLoss::Part { .. }));
    let word = comes.word();
    let (said, count) = match (&times, &repeats) {
        (None, None) => return None,
        (Some((_, count)), None) => ("timeLoss", *count),
        (None, Some(_)) if !in_part(own) && !along.iter().any(in_part) => ("repeatLoss", 1),
        (_, Some(_)) => ("loss", 1),
    };
    let of = |what: &str| key(format!("dialogs.task.{said}.{what}{word}")).with("count", count);
    let times = times.map(|(said, _)| said).unwrap_or_default();
    let why = times.then(repeats.unwrap_or_default());
    let text = why.then(of("title"));
    Some(WithoutLost::ask(of("title"), text).or(WithoutLost.choice(of("yes"))))
}

/// That `list` keeps whole days only, and how many times that costs.
fn times_lost(list: &str, own: &Loss, along: &[Loss]) -> Option<(Message, u32)> {
    let own = own.times;
    let timed: Vec<u32> = along
        .iter()
        .map(|of| of.times)
        .filter(|of| *of > 0)
        .collect();
    let below: u32 = timed.iter().sum();
    let subtasks = count(timed.len());
    let lost = |word: &str| key(format!("dialogs.task.timeLoss.{word}")).with("list", list);
    let lost = match (own, subtasks) {
        (0, 0) => return None,
        (own, 0) => lost("lost").with("count", own),
        // A planned time and the time of a deadline are two.
        (0, 1) if below > 1 => lost("lostOneSubtaskTimes"),
        (0, many) => lost("lostSubtasks").with("count", many),
        (_, many) => lost("lostBoth").with("count", many),
    };
    Some((lost.into(), own + below))
}

/// What becomes of the repeats in `list`.
fn repeats_lost(list: &str, own: &Loss, along: &[Loss]) -> Option<Message> {
    let lost = |word: &str| key(format!("dialogs.task.repeatLoss.{word}")).with("list", list);
    let own = own.repeat.as_ref().map(|lose| match lose {
        RepeatLoss::Whole => lost("whole").into(),
        RepeatLoss::Unread => lost("unread").into(),
        RepeatLoss::Part {
            rest,
            loses_end,
            loses_day,
        } => {
            let said = match (loses_end, has_end(rest)) {
                (true, _) => "partNoEnd",
                (false, true) => "partSameEnd",
                (false, false) => "part",
            };
            let words = task_repeat_words(rest).unwrap_or_default();
            let said = Message::from(lost(said).with("rest", words));
            let day = loses_day.then(|| Message::from(key("dialogs.task.repeatLoss.partNoDay")));
            said.then(day.unwrap_or_default())
        }
    });
    let below = along.iter().filter(|of| of.repeat.is_some()).count();
    let below = (below > 0).then(|| lost("below").with("count", count(below)));
    match (own, below) {
        (None, None) => None,
        (own, below) => {
            let own = own.unwrap_or_default();
            Some(own.then(below.map(Message::from).unwrap_or_default()))
        }
    }
}

fn count(of: usize) -> u32 {
    u32::try_from(of).unwrap_or(u32::MAX)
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
        let days = TaskListTakes {
            task_time_of_day: false,
            ..TaskListTakes::default()
        };
        asks_for(&days, task, along)
    }

    fn asks_for(
        takes: &TaskListTakes,
        task: &Task,
        along: &[Task],
    ) -> Option<(String, String, String)> {
        let along: Vec<Loss> = along.iter().map(|it| Loss::of(it, takes)).collect();
        let asked = ask_lost(Comes::Moved, "Arbeit", &Loss::of(task, takes), &along)?;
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

    fn repeating(rule: serde_json::Value, facts: serde_json::Value) -> Task {
        let mut task = task(facts);
        task.scheduled_date = task.scheduled_date.or("2026-06-15".parse().ok());
        task.recurrence = serde_json::from_value(rule).expect("a rule");
        task
    }

    /// Every list but the device's keeps what Aperio goes on with by itself; of the others
    /// some keep none, and some a part.
    #[test]
    fn it_says_what_becomes_of_a_repeat() {
        let none = TaskListTakes {
            task_recurrence: false,
            ..TaskListTakes::default()
        };
        let weekly = json!({ "frequency": "weekly", "interval": 2, "day_of_week": ["monday"] });
        let weekly = repeating(weekly, json!({}));
        let (title, text, yes) = asks_for(&none, &weekly, &[]).unwrap();
        assert_eq!(title, "Ohne Wiederholung verschieben?");
        assert_eq!(yes, "Ohne Wiederholung verschieben");
        assert_eq!(
            text,
            "„Arbeit“ speichert diese Wiederholung nicht: Die Aufgabe würde sich dort nicht mehr \
             wiederholen. Ohne Wiederholung verschieben?"
        );
        let on_demand = json!({
            "frequency": "weekly", "interval": 2, "anchor": "from_completion"
        });
        let on_demand = repeating(on_demand, json!({}));
        assert_eq!(asks_for(&none, &on_demand, &[]), None);
        // One nobody can read goes nowhere, whatever a list keeps.
        let mut unread = repeating(json!(null), json!({}));
        unread.unread_repeat = Some(crate::types::UnreadRepeat::Unsaid);
        let asked = asks_for(&TaskListTakes::default(), &unread, &[]);
        let (_, text, _) = asked.expect("a question");
        assert!(
            text.starts_with("Diese Wiederholung kann Aperio nicht übertragen"),
            "{text}"
        );
        let mut device = TaskListTakes::default();
        device.recurrence.on_demand = false;
        assert_eq!(asks_for(&device, &weekly, &[]), None);
        assert!(asks_for(&device, &on_demand, &[]).is_some());

        // The fifteenth is a Monday: that it falls on one says its day.
        let mut plain = TaskListTakes::default();
        plain.recurrence.weekly_byday = false;
        plain.recurrence.count = false;
        assert_eq!(asks_for(&plain, &weekly, &[]), None);
        let twice = json!({
            "frequency": "weekly", "interval": 1, "day_of_week": ["monday", "friday"],
            "end": { "type": "after", "occurrences": 4 },
        });
        let twice = repeating(twice, json!({}));
        let (title, text, yes) = asks_for(&plain, &twice, &[]).unwrap();
        assert_eq!(title, "Trotzdem verschieben?");
        assert_eq!(yes, "Trotzdem verschieben");
        assert_eq!(
            text,
            "„Arbeit“ speichert diese Wiederholung nur zum Teil. Übrig bliebe dort: wöchentlich, \
             ohne Ende. Trotzdem verschieben?"
        );
        let (ending, endless) = (
            json!({ "type": "on_date", "date": "2027-06-20" }),
            json!({ "type": "never" }),
        );
        plain.recurrence.monthly_day_of_month = false;
        for (end, left) in [
            (ending, "monatlich, mit demselben Ende"),
            (endless, "monatlich"),
        ] {
            let monthly = json!({
                "frequency": "monthly", "interval": 1, "day_of_month": 20, "end": end,
            });
            let text = asks_for(&plain, &repeating(monthly, json!({})), &[]);
            let left = format!(
                "Übrig bliebe dort: {left}. Der feste Tag im Monat fiele weg. Trotzdem verschieben?"
            );
            assert!(
                text.as_ref().is_some_and(|it| it.1.ends_with(&left)),
                "{text:?}"
            );
        }
        let text = asks_for(&none, &day_only(), &[weekly.clone(), weekly.clone()]);
        let text = text.unwrap().1;
        assert!(
            text.contains("Die Wiederholungen von 2 Unteraufgaben gingen"),
            "{text}"
        );
        let both = TaskListTakes {
            task_time_of_day: false,
            ..none
        };
        let timed = repeating(
            json!({ "frequency": "daily", "interval": 1 }),
            json!({ "scheduled_date": "2026-06-20", "scheduled_time": "09:00:00" }),
        );
        let (title, text, _) = asks_for(&both, &timed, &[]).unwrap();
        assert_eq!(title, "Trotzdem verschieben?");
        assert!(text.contains("Die Uhrzeit der Aufgabe ginge"), "{text}");
        assert!(text.contains("nicht mehr wiederholen"), "{text}");
        for comes in [Comes::Saved, Comes::Copied] {
            let asked = ask_lost(comes, "Arbeit", &Loss::of(&timed, &both), &[]).unwrap();
            assert!(!say("en", &asked.title).is_empty());
        }
    }

    /// What is agreed to goes without exactly what was asked about.
    #[test]
    fn a_task_is_held_as_its_list_keeps_it() {
        let takes = TaskListTakes::default();
        let weekly = json!({ "frequency": "weekly", "interval": 2, "day_of_week": ["monday"] });
        let task = repeating(weekly, json!({ "scheduled_time": "09:00:00" }));
        assert_eq!(takes.held(task.clone()), task);
        let none = TaskListTakes {
            task_recurrence: false,
            task_time_of_day: false,
            ..takes
        };
        let held = none.held(task.clone());
        assert_eq!((held.recurrence, held.scheduled_time), (None, None));
        let new = none.held_new(NewTask::copy_of(&task));
        assert_eq!((new.recurrence, new.scheduled_time), (None, None));
        assert_eq!(Loss::of(&task, &none).of_times().repeat, None);
    }

    /// A turn that is over repeats no more, whatever it is moved along with.
    #[test]
    fn an_old_turn_loses_no_repeat() {
        let none = TaskListTakes {
            task_recurrence: false,
            ..TaskListTakes::default()
        };
        let weekly = json!({ "frequency": "weekly", "interval": 2, "day_of_week": ["monday"] });
        for (status, asks) in [("open", true), ("completed", false), ("cancelled", false)] {
            let task = repeating(weekly.clone(), json!({ "status": status }));
            let loss = Loss::of_standing(&task, &none);
            let asked = ask_lost(Comes::Moved, "Arbeit", &loss, &[]);
            assert_eq!(asked.is_some(), asks, "{status}");
        }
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
