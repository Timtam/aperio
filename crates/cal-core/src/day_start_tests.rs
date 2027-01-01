use serde_json::{json, Value};

use super::*;
use crate::message::spoken::say;
use crate::TaskStatus;

const ME: &str = "me";

fn day(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 5, day).unwrap()
}

/// The day of all these.
fn today() -> NaiveDate {
    day(20)
}

fn task(id: &str, facts: Value) -> Task {
    let mut task = json!({
        "id": id, "list_id": "L", "title": id, "status": "open", "priority": "medium",
        "reminders": [], "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z",
    });
    let facts = facts.as_object().unwrap().clone();
    task.as_object_mut().unwrap().extend(facts);
    serde_json::from_value(task).expect("a task")
}

fn planned(id: &str, on: u32) -> Task {
    let task = task(id, json!({}));
    Task {
        scheduled_date: Some(day(on)),
        ..task
    }
}

fn due(id: &str, on: u32) -> Task {
    let task = task(id, json!({}));
    Task {
        deadline_date: Some(day(on)),
        ..task
    }
}

impl Task {
    fn below(self, above: &str) -> Self {
        let parent_id = Some(above.to_owned());
        Self { parent_id, ..self }
    }

    fn and_due(self, on: u32) -> Self {
        let deadline_date = Some(day(on));
        Self {
            deadline_date,
            ..self
        }
    }

    fn now(self, status: TaskStatus) -> Self {
        Self { status, ..self }
    }

    fn at(self, list: &str) -> Self {
        let list_id = list.to_owned();
        Self { list_id, ..self }
    }

    fn of(mut self, who: &str) -> Self {
        let who = json!({ "id": who, "name": format!("Name of {who}"), "email": null });
        self.assignees.push(serde_json::from_value(who).unwrap());
        self
    }

    fn daily(self) -> Self {
        let rule = json!({ "frequency": "daily", "interval": 1 });
        let recurrence = Some(serde_json::from_value(rule).unwrap());
        Self { recurrence, ..self }
    }

    fn weekly(self) -> Self {
        let rule = json!({ "frequency": "weekly", "interval": 1 });
        let recurrence = Some(serde_json::from_value(rule).unwrap());
        Self { recurrence, ..self }
    }

    fn leaving(self) -> Self {
        let pending = Some(crate::operation::PendingMark::Deleting);
        Self { pending, ..self }
    }
}

type Lists = HashMap<String, DayStartList>;

/// The lists L, asking, and those that carry to today (T) and to the backlog (B), and two
/// more of which the tasks stay on their own (T1, B1).
fn lists() -> Lists {
    use CarryOverDefault::{Ask, Backlog, Today};
    let of = |(name, carry_over, coupled): (&str, _, _)| {
        let list = DayStartList {
            me: Some(ME.to_owned()),
            coupled,
            carry_over,
            moves_turns: true,
            read_only: false,
        };
        (name.to_owned(), list)
    };
    let all = [
        ("L", Ask, true),
        ("L1", Ask, false),
        ("T", Today, true),
        ("T1", Today, false),
        ("B", Backlog, true),
        ("B1", Backlog, false),
    ];
    all.into_iter().map(of).collect()
}

fn ids<'a>(tasks: impl IntoIterator<Item = &'a Task>) -> Vec<&'a str> {
    tasks.into_iter().map(|task| &*task.id).collect()
}

fn owned(tasks: Vec<&Task>) -> Vec<String> {
    tasks.into_iter().map(|task| task.id.clone()).collect()
}

fn overdue(tasks: &[Task]) -> Vec<String> {
    owned(DayStart::of(tasks, &lists(), today()).overdue())
}

fn slipped(tasks: &[Task]) -> Vec<String> {
    owned(DayStart::of(tasks, &lists(), today()).slipped())
}

/// Asked about, to today, to the backlog; a task that only goes along stands in brackets.
fn carried(tasks: &[Task], lists: &Lists) -> [String; 3] {
    let carried = DayStart::of(tasks, lists, today()).carried();
    let named = |carries: Vec<Carry>| {
        let name = |carry: Carry| match carry.is_own {
            true => carry.task.id.clone(),
            false => format!("({})", carry.task.id),
        };
        carries.into_iter().map(name).collect::<Vec<_>>().join(" ")
    };
    [
        ids(carried.ask).join(" "),
        named(carried.to_today),
        named(carried.to_backlog),
    ]
}

fn goes(tasks: &[Task]) -> [String; 3] {
    carried(tasks, &lists())
}

use TaskStatus::{Cancelled, Completed, InProgress};

#[test]
fn only_a_deadline_that_has_passed_is_overdue() {
    let tasks = [due("a", 19), due("b", 20), due("c", 21), planned("d", 10)];
    assert_eq!(overdue(&tasks), ["a"]);
    let tasks = [
        due("done", 10).now(Completed),
        due("off", 10).now(Cancelled),
        due("begun", 10).now(InProgress),
        due("goes", 10).leaving(),
    ];
    assert_eq!(overdue(&tasks), ["begun"]);
}

#[test]
fn of_a_project_its_tasks_come_up() {
    let open = [due("p", 10), task("c", json!({})).below("p")];
    assert_eq!(overdue(&open), [""; 0]);
    let below_done = [
        due("p", 10),
        task("c", json!({})).below("p").now(Completed),
        task("g", json!({})).below("c"),
    ];
    assert_eq!(overdue(&below_done), [""; 0]);
    let over = [
        due("p", 10),
        task("c", json!({})).below("p").now(Completed),
        task("d", json!({})).below("p").now(Cancelled),
        task("e", json!({})).below("p").leaving(),
    ];
    assert_eq!(overdue(&over), ["p"]);
    let own = [task("p", json!({})), due("c", 10).below("p")];
    assert_eq!(overdue(&own), ["c"]);
}

#[test]
fn what_others_have_is_left_to_them() {
    let tasks = [
        due("mine", 10).of(ME),
        due("nobody's", 10),
        due("theirs", 10).of("other"),
        due("ours", 10).of("other").of(ME),
    ];
    assert_eq!(overdue(&tasks), ["mine", "nobody's", "ours"]);
    // Who you are there is not known.
    let mut lists = lists();
    lists.get_mut("L").unwrap().me = None;
    let day = DayStart::of(&tasks, &lists, today());
    assert_eq!(day.overdue().len(), 4);
}

#[test]
fn a_day_that_has_passed_is_slipped_unless_the_deadline_has_too() {
    let tasks = [
        planned("a", 19),
        planned("b", 20),
        planned("c", 21),
        task("d", json!({})),
        planned("late", 10).and_due(15),
        planned("still", 10).and_due(25),
        planned("today", 19).and_due(20),
        planned("done", 10).now(Completed),
    ];
    assert_eq!(slipped(&tasks), ["a", "still", "today"]);
    // A project is asked about by its day, not by its deadline.
    let project = [
        planned("p", 10).and_due(15),
        task("c", json!({})).below("p"),
    ];
    assert_eq!(slipped(&project), ["p"]);
}

#[test]
fn a_task_below_a_slipped_one_goes_with_it_where_its_list_says_so() {
    let family = |list: &str| {
        [
            planned("g", 10).at(list),
            task("p", json!({})).at(list).below("g"),
            planned("c", 10).at(list).below("p"),
        ]
    };
    assert_eq!(slipped(&family("L")), ["g"]);
    assert_eq!(slipped(&family("L1")), ["g", "c"]);
    // Its own list decides, and one above it that did not slip hides nothing.
    let other = [
        planned("p", 10).at("L"),
        planned("c", 10).at("L1").below("p"),
    ];
    assert_eq!(slipped(&other), ["p", "c"]);
    let ahead = [planned("p", 20), planned("c", 10).below("p")];
    assert_eq!(slipped(&ahead), ["c"]);
    let theirs = [planned("p", 10).of("other"), planned("c", 10).below("p")];
    assert_eq!(slipped(&theirs), ["c"]);
    assert_eq!(slipped(&[planned("c", 10).below("gone")]), ["c"]);
}

#[test]
fn what_is_due_today_is_put_on_today() {
    let tasks = [
        due("a", 20),
        due("there", 20).now(InProgress),
        planned("b", 20).and_due(20),
        planned("later", 25).and_due(20),
        planned("before", 19).and_due(20),
        due("done", 20).now(Completed),
        due("p", 20),
        task("c", json!({})).below("p"),
        due("theirs", 20).of("other"),
    ];
    let lists = lists();
    let day = DayStart::of(&tasks, &lists, today());
    assert_eq!(ids(day.to_pin()), ["a", "there", "later", "before"]);
}

#[test]
fn each_list_says_where_its_tasks_go() {
    let tasks = [
        planned("b", 10).at("B"),
        planned("t", 10).at("T"),
        planned("a", 10).at("L"),
        planned("t2", 19).at("T"),
        planned("late", 10).and_due(15).at("T"),
        planned("unknown", 10).at("elsewhere"),
    ];
    assert_eq!(goes(&tasks), ["a unknown", "t t2", "b"]);
}

#[test]
fn what_is_below_goes_along() {
    let tasks = |list: &str| {
        [
            planned("p", 10).at(list),
            task("c", json!({})).at(list).below("p"),
            task("d", json!({})).at(list).below("p").now(Completed),
            task("g", json!({})).at(list).below("d"),
            task("theirs", json!({})).at(list).below("p").of("other"),
            task("mine", json!({})).at(list).below("theirs"),
        ]
    };
    assert_eq!(goes(&tasks("T")), ["", "p (c) (g) (mine)", ""]);
    assert_eq!(goes(&tasks("B")), ["", "", "p (c) (g) (mine)"]);
    assert_eq!(goes(&tasks("T1")), ["", "p", ""]);
    assert_eq!(goes(&tasks("L")), ["p", "", ""]);
    let tasks = tasks("T");
    let lists = lists();
    let day = DayStart::of(&tasks, &lists, today());
    let all = day.along(&tasks[0], true);
    assert_eq!(ids(all), ["c", "theirs", "g", "mine"]);
}

#[test]
fn the_one_above_decides() {
    // Of its own it would be asked about, or go to the backlog.
    for list in ["L1", "B1"] {
        let tasks = [
            planned("p", 10).at("T"),
            planned("c", 10).at(list).below("p"),
            task("g", json!({})).at(list).below("c"),
        ];
        assert_eq!(goes(&tasks), ["", "p (c) (g)", ""]);
    }
}

#[test]
fn what_is_due_today_never_goes_to_the_backlog() {
    let tasks = [
        planned("a", 19).at("B1"),
        planned("b", 19).and_due(20).at("B1"),
        planned("r", 19).at("B"),
        due("c", 20).at("B").below("r"),
        task("d", json!({})).at("B").below("r"),
        planned("there", 20).and_due(20).at("B").below("r"),
        // Asked about, it still can go where you want it.
        planned("asked", 19).and_due(20),
    ];
    assert_eq!(goes(&tasks), ["asked", "b (c)", "a r (d)"]);
}

#[test]
fn a_turn_that_cannot_be_moved_alone_is_asked_about() {
    let mut lists = lists();
    for list in lists.values_mut() {
        list.moves_turns = false;
    }
    let tasks = [
        // Its series has a turn today: it can go there.
        planned("daily", 17).at("T").daily(),
        planned("weekly", 14).at("T").weekly(),
        planned("shelved", 17).at("B").daily(),
        planned("once", 17).at("B"),
    ];
    assert_eq!(carried(&tasks, &lists), ["weekly shelved", "daily", "once"]);
    let [daily, weekly, ..] = &tasks;
    assert_eq!(day_for(daily, today(), false), Some(today()));
    assert_eq!(day_for(weekly, today(), false), Some(day(21)));
    assert_eq!(day_for(weekly, today(), true), Some(today()));
    let once = planned("once", 17);
    assert_eq!(day_for(&once, today(), false), Some(today()));
}

/// It has no turn today that it could go to.
#[test]
fn a_series_that_has_ended_is_asked_about() {
    let mut lists = lists();
    for list in lists.values_mut() {
        list.moves_turns = false;
    }
    let ending = |id, end: Value| {
        let mut task = planned(id, 17).at("T").daily();
        let rule = task.recurrence.as_mut().unwrap();
        rule.end = serde_json::from_value(end).unwrap();
        task
    };
    let turns = |turns| json!({ "type": "after", "occurrences": turns });
    let until = |date| json!({ "type": "on_date", "date": date });
    // From the 17th to the 20th there are four.
    let tasks = [
        ending("three", turns(3)),
        ending("four", turns(4)),
        ending("before", until(day(19))),
        ending("today", until(today())),
    ];
    assert_eq!(carried(&tasks, &lists), ["three before", "four today", ""]);
    assert_eq!(day_for(&tasks[0], today(), false), None);
}

#[test]
fn nothing_of_a_list_that_is_only_to_read_is_decided() {
    let mut lists = lists();
    lists.get_mut("T").unwrap().read_only = true;
    let tasks = [
        due("late", 10).at("T"),
        planned("slipped", 10).at("T"),
        due("due", 20).at("T"),
        planned("planned", 20).at("T"),
    ];
    let day = DayStart::of(&tasks, &lists, today());
    assert!(day.overdue().is_empty() && day.slipped().is_empty() && day.to_pin().is_empty());
    let reminded = day.reminded(&Settings::default());
    assert_eq!(ids(reminded.due_today), ["due"]);
    assert_eq!(ids(reminded.untimed), ["planned"]);
}

#[test]
fn parents_in_a_circle_come_to_an_end() {
    let tasks = [
        planned("a", 10).at("T").below("b"),
        planned("b", 20).at("T").below("a"),
        task("c", json!({})).at("T").below("b"),
    ];
    assert_eq!(goes(&tasks), ["", "a (b) (c)", ""]);
    assert_eq!(slipped(&[planned("x", 10).below("x")]), ["x"]);
}

/// The groups of `tasks`: planned for today, due today, due soon.
fn reminded(tasks: &[Task], settings: &Settings) -> [String; 3] {
    let lists = lists();
    let reminded = DayStart::of(tasks, &lists, today()).reminded(settings);
    let soon = reminded.due_soon.iter();
    let soon: Vec<_> = soon
        .map(|(task, in_)| format!("{} {in_}", task.id))
        .collect();
    [
        ids(reminded.untimed).join(" "),
        ids(reminded.due_today).join(" "),
        soon.join(" "),
    ]
}

fn within(days: u32) -> Settings {
    Settings {
        remind_untimed_today: true,
        remind_deadline_arrived: true,
        remind_deadline_countdown: true,
        deadline_countdown_days: days,
        ..Settings::default()
    }
}

#[test]
fn a_task_is_reminded_of_once() {
    let timed = task(
        "timed",
        json!({ "scheduled_date": "2026-05-20", "scheduled_time": "09:00:00" }),
    );
    let tasks = [
        planned("u", 20),
        timed,
        planned("both", 20).and_due(20),
        planned("soon", 20).and_due(22),
        due("d", 20),
        due("c", 22),
        due("far", 24),
        due("late", 19),
        planned("done", 20).now(Completed),
        planned("theirs", 20).of("other"),
        due("p", 21),
        task("below", json!({})).below("p"),
    ];
    let all = within(3);
    assert_eq!(reminded(&tasks, &all), ["u soon", "both d", "c 2"]);
    let without = |change: fn(&mut Settings)| {
        let mut settings = all.clone();
        change(&mut settings);
        reminded(&tasks, &settings)
    };
    assert_eq!(
        without(|set| set.remind_deadline_arrived = false),
        ["u both soon", "", "c 2"]
    );
    assert_eq!(
        without(|set| set.remind_untimed_today = false),
        ["", "both d", "soon 2 c 2"]
    );
    assert_eq!(
        without(|set| set.remind_deadline_countdown = false),
        ["u soon", "both d", ""]
    );
}

#[test]
fn a_task_can_say_itself_how_long_before() {
    let own = |id: &str, on: u32, days: i64| Task {
        deadline_reminder_days: Some(days),
        ..due(id, on)
    };
    let tasks = [
        own("long", 25, 7),
        own("short", 23, 1),
        own("one", 21, 1),
        own("none", 22, 0),
        own("less", 22, -2),
        due("as set", 23),
    ];
    let [.., soon] = reminded(&tasks, &within(3));
    assert_eq!(soon, "long 5 one 1 none 2 less 2 as set 3");
}

#[test]
fn what_comes_up_is_counted() {
    let tasks = [
        due("late", 10),
        planned("asked", 10),
        planned("goes", 10).at("T"),
        planned("u", 20),
        due("d", 20),
        due("c", 21),
        due("later", 25),
    ];
    let lists = lists();
    let on = |date, carries| DayStart::of(&tasks, &lists, date).comes_up(&within(3), carries);
    assert_eq!(on(today(), true), 5);
    assert_eq!(
        on(today(), false),
        6,
        "what does not go by itself is asked about"
    );
    // On a day still ahead, by what it is until then.
    assert_eq!(on(day(22), true), 6);
    let quiet = Settings {
        remind_untimed_today: false,
        remind_deadline_arrived: false,
        remind_deadline_countdown: false,
        ..within(3)
    };
    let day = DayStart::of(&tasks, &lists, today());
    assert_eq!(day.comes_up(&quiet, true), 2);
}

#[test]
fn the_review_says_why_a_task_is_there() {
    let one = [due("late", 10), planned("slipped", 11), planned("u", 20)];
    let other = [due("c", 22), due("c1", 21), due("d", 20)];
    let lists = lists();
    let accounts = [
        DayStart::of(&one, &lists, today()),
        DayStart::of(&other, &lists, today()),
    ];
    let review = DayStartReview::of(&accounts, &within(3));
    let rows = |rows: &[ReviewRow]| -> Vec<(String, String)> {
        let row = |row: &ReviewRow| (row.task.id.clone(), say("de", &row.why));
        rows.iter().map(row).collect()
    };
    let is = |id: &str, why: &str| (id.to_owned(), why.to_owned());
    assert_eq!(
        rows(&review.overdue),
        [is("late", "Deadline war am 10. Mai 2026")]
    );
    assert_eq!(
        rows(&review.slipped),
        [is("slipped", "Eingeplant für 11. Mai 2026")]
    );
    let groups = review.reminders.iter();
    let groups: Vec<_> = groups
        .map(|group| (say("de", &group.summary), rows(&group.rows)))
        .collect();
    assert_eq!(
        groups,
        [
            (
                "1 Aufgabe für heute geplant".to_owned(),
                vec![is("u", "Für heute geplant")]
            ),
            (
                "1 Aufgabe ist heute fällig".to_owned(),
                vec![is("d", "Deadline heute")]
            ),
            (
                "2 Aufgaben mit baldiger Deadline".to_owned(),
                vec![
                    is("c", "Deadline in 2 Tagen"),
                    is("c1", "Deadline in 1 Tag")
                ]
            ),
        ]
    );
}

#[test]
fn every_sentence_has_its_text() {
    let place = [CarryTo::Today, CarryTo::Tomorrow, CarryTo::Backlog];
    let mut said: Vec<Sentence> = place.iter().map(|to| to.said("Kartons")).collect();
    for to in [CarryTo::Today, CarryTo::Backlog] {
        said.extend([to.by_itself(2), to.to_take_back(2)]);
    }
    use DecidedForAll::{Backlog, Done, Today};
    said.extend([Done, Today, Backlog].map(|act| act.said(2)));
    said.extend([taken_back_words(0), taken_back_words(2), pinned_words(2)]);
    said.push(next_turn_words());
    let mut said: Vec<Message> = said.into_iter().map(Message::from).collect();
    let notice = DayStartNotice::of(2);
    said.extend([notice.title, notice.body]);
    for language in ["de", "en"] {
        for message in &said {
            let text = say(language, message);
            assert!(!text.contains("dialogs."), "{text}");
        }
    }
}

#[test]
fn a_day_starts_once_and_not_before_its_time() {
    let at = |hour, minute| today().and_hms_opt(hour, minute, 0).unwrap();
    let due = |begun: DaysBegun, trigger: &str, wall: NaiveDateTime| {
        begun.due(trigger, wall.and_utc(), wall, day(18))
    };
    let new = DaysBegun::default();
    let whole = DayStartDue {
        pin: true,
        carry: true,
        review: true,
    };
    let none = DayStartDue::default();
    assert_eq!(due(new, "00:00", at(0, 0)), whole);
    assert_eq!(due(new, "08:00", at(7, 59)), none);
    assert_eq!(due(new, "08:00", at(8, 0)), whole);
    // It must not stay silent over a setting that makes no sense.
    assert_eq!(due(new, "later", at(0, 0)), whole);
    let of = |date| DaysBegun {
        pinned: Some(date),
        reviewed: Some(date),
        put_off: None,
    };
    assert_eq!(due(of(today()), "00:00", at(9, 0)), none);
    assert_eq!(due(of(day(19)), "00:00", at(9, 0)), whole);
}

#[test]
fn with_the_app_it_starts_on_the_day_that_was_opened() {
    let wall = today().and_hms_opt(9, 0, 0).unwrap();
    let due = |begun: DaysBegun, opened| begun.due("app-start", wall.and_utc(), wall, opened);
    let before = DaysBegun {
        pinned: Some(day(19)),
        reviewed: Some(day(19)),
        put_off: None,
    };
    assert!(due(before, today()).is_any());
    assert!(!due(before, day(19)).is_any(), "it has run since yesterday");
    let begun = DaysBegun {
        pinned: Some(today()),
        reviewed: Some(today()),
        put_off: None,
    };
    assert!(!due(begun, today()).is_any());
}

#[test]
fn a_phone_rings_only_at_a_time_that_was_chosen() {
    assert_eq!(rings_at("06:00"), NaiveTime::from_hms_opt(6, 0, 0));
    for never in ["app-start", "00:00", "later"] {
        assert_eq!(rings_at(never), None, "{never}");
    }
}

#[test]
fn a_review_that_was_put_off_comes_later() {
    let wall = today().and_hms_opt(9, 0, 0).unwrap();
    let until = wall.and_utc() + Duration::hours(4);
    let mut begun = DaysBegun::default();
    let whole = begun.due("00:00", wall.and_utc(), wall, today());
    assert!(!begun.has_rung("00:00"));
    // The day began, and its review is open.
    begun.over(whole, today(), wall.and_utc());
    let said = begun.put_off(wall.and_utc());
    assert_eq!(say("de", &said), "Erinnerung für 4 Stunden verschoben.");
    let due = |begun: &DaysBegun, at| begun.due("00:00", at, wall, today());
    assert!(!due(&begun, wall.and_utc()).is_any());
    let later = due(&begun, until);
    assert!(later.review);
    assert!(!later.pin && !later.carry, "what it did by itself it did");
    assert!(begun.has_rung("00:00"));
    // As long as the day is being written it can be put off again.
    let mut again = begun;
    again.put_off(until);
    again.over(later, today(), until);
    assert!(again.is_put_off(until));
    begun.over(later, today(), until);
    assert!(!due(&begun, until).is_any());
    assert!(!begun.has_rung("00:00"));
}

#[test]
fn a_review_put_off_past_midnight_comes_with_the_app_too() {
    let night = today().and_hms_opt(21, 0, 0).unwrap();
    let mut begun = DaysBegun {
        pinned: Some(today()),
        reviewed: Some(today()),
        put_off: None,
    };
    begun.put_off(night.and_utc());
    let due = |hours| {
        let wall = night + Duration::hours(hours);
        begun.due("app-start", wall.and_utc(), wall, today())
    };
    assert!(!due(3).is_any(), "the app was not opened on that day");
    let comes = due(4);
    assert!(comes.review && comes.carry, "it is another day's");
}
