use serde_json::json;

use super::*;
use crate::message::spoken::say;

fn task(facts: serde_json::Value) -> Task {
    let mut task = json!({
        "id": "t", "list_id": "L", "title": "Bericht", "status": "open", "priority": "medium",
        "reminders": [], "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z",
    });
    let facts = facts.as_object().unwrap().clone();
    task.as_object_mut().unwrap().extend(facts);
    serde_json::from_value(task).expect("a task")
}

fn on(facts: serde_json::Value) -> TaskForm {
    task_form(TaskFormOn::Task { task: task(facts) })
}

fn new() -> TaskForm {
    task_form(TaskFormOn::New {
        list_id: "L".into(),
        parent_id: None,
        title: "Bericht".into(),
        day: NaiveDate::from_ymd_opt(2026, 12, 29),
    })
}

fn person(id: &str) -> TaskUser {
    serde_json::from_value(json!({ "id": id, "name": id.to_uppercase() })).unwrap()
}

fn ids(people: &[TaskUser]) -> Vec<&str> {
    people.iter().map(|person| person.id.as_str()).collect()
}

fn at(hour: u32, minute: u32) -> Option<NaiveTime> {
    NaiveTime::from_hms_opt(hour, minute, 0)
}

fn keeps_little() -> TaskListTakes {
    TaskListTakes {
        subtasks: false,
        task_recurrence: false,
        task_time_of_day: false,
        ..TaskListTakes::default()
    }
}

/// Another app writes seconds, spaces and days of the week in an order of its own.
fn odd() -> serde_json::Value {
    json!({
        "title": " Bericht ", "description": "Zeile\n", "section_id": "s",
        "scheduled_date": "2026-12-29", "scheduled_time": "14:00:30",
        "scheduled_end_time": "15:00:45", "deadline_date": "2026-12-31",
        "deadline_time": "09:30:15", "deadline_reminder_days": 10,
        "recurrence": {
            "frequency": "weekly", "interval": 2, "day_of_week": ["friday", "monday"],
            "placement": "backlog",
        },
        "assignees": [{ "id": "a", "name": "A" }, { "id": "b", "name": "B" }],
    })
}

#[test]
fn a_form_nobody_touched_changes_nothing() {
    let one = TaskListTakes {
        task_assignment: TaskAssignment::Single,
        ..TaskListTakes::default()
    };
    for takes in [TaskListTakes::default(), keeps_little(), one] {
        assert_eq!(on(odd()).over(&task(odd()), &takes), task(odd()));
        assert_eq!(
            on(json!({})).over(&task(json!({})), &takes),
            task(json!({}))
        );
    }
}

/// What another list does not keep of its repeat is asked about before it is lost.
#[test]
fn what_is_not_shown_stays_but_goes_to_no_other_list() {
    let mut form = on(odd());
    form.title = "Neu".into();
    form.section_id = None;
    let was = task(odd());
    let saved = form.clone().over(&was, &keeps_little());
    assert_eq!(saved.title, "Neu");
    assert_eq!(saved.section_id, was.section_id);
    let to = TaskFormChange::List { to: "M".into() };
    let moved = form.with(to).over(&was, &keeps_little());
    assert_eq!(moved.section_id, None);
    assert_eq!(moved.recurrence, was.recurrence);
}

/// Google and Todoist store no repeat, so none is offered there. One it has is shown, and
/// its field stays when it is ended.
#[test]
fn a_repeat_can_be_ended_where_the_list_keeps_none() {
    assert_eq!(shown(&new(), keeps_little()).repeat, None);
    let on_demand = on(odd());
    let it = shown(&on_demand, keeps_little()).repeat.unwrap();
    assert!(it.frequencies.iter().all(|it| it.kept));
    let mut plain = on_demand.clone();
    plain.repeat.placement = crate::RecurrencePlacement::Schedule;
    let it = shown(&plain, keeps_little()).repeat.unwrap();
    assert!(it.frequencies.iter().all(|it| !it.kept));
    assert!(it.on_demand.kept);

    let ends = |form: TaskForm| {
        form.with(TaskFormChange::Frequency {
            to: None,
            takes: Some(keeps_little()),
        })
    };
    let ended = ends(plain);
    assert!(shown(&ended, keeps_little()).repeat.is_some());
    assert_eq!(ended.over(&task(odd()), &keeps_little()).recurrence, None);
    let never = ends(new());
    assert_eq!(shown(&never, keeps_little()).repeat, None);
    assert!(!never.is_changed(&new(), &[]));
}

#[test]
fn what_is_typed_is_saved_without_its_edges() {
    let mut form = on(odd());
    form.title = "  Neu ".into();
    form.description = " \n ".into();
    form.planned.time = at(16, 0);
    let saved = form.over(&task(odd()), &TaskListTakes::default());
    assert_eq!(saved.title, "Neu");
    assert_eq!(saved.description, None);
    assert_eq!(saved.scheduled_time, at(16, 0));
    // It would end before it begins.
    assert_eq!(saved.scheduled_end_time, None);
    // Nobody touched this one.
    assert_eq!(saved.deadline_time, task(odd()).deadline_time);
}

#[test]
fn a_time_counts_only_with_its_day() {
    let mut form = on(odd());
    form.planned.day = None;
    form.deadline.day = None;
    let new = form.clone().as_new(&TaskListTakes::default());
    let times = (
        new.scheduled_time,
        new.scheduled_end_time,
        new.deadline_time,
    );
    assert_eq!(times, (None, None, None));
    assert_eq!(new.deadline_reminder_days, None);
    form.planned.day = NaiveDate::from_ymd_opt(2026, 12, 30);
    let new = form.as_new(&TaskListTakes::default());
    assert_eq!(new.scheduled_time, at(14, 0), "it stood there all the time");
}

#[test]
fn a_new_one_has_what_its_list_keeps() {
    let mut form = new();
    form.section_id = Some("s".into());
    form.repeat.frequency = Some(RecurrenceFrequency::Daily);
    form.assignees = vec![person("a"), person("b")];
    let bare = form.clone().as_new(&keeps_little());
    assert_eq!(bare.section_id, None);
    assert!(bare.recurrence.is_some(), "it is asked about");
    let full = TaskListTakes {
        sections: true,
        task_assignment: TaskAssignment::Single,
        ..TaskListTakes::default()
    };
    let full = form.as_new(&full);
    assert_eq!(full.section_id.as_deref(), Some("s"));
    assert!(full.recurrence.is_some());
    assert_eq!(ids(&full.assignees), ["a"]);
}

#[test]
fn another_list_has_other_people_and_other_sections() {
    let to = |list: &str| TaskFormChange::List { to: list.into() };
    let mut form = on(json!({ "section_id": "s" }));
    form.assignees = vec![person("a")];
    let same = form.clone().with(to("L"));
    assert_eq!(same, form, "nothing was chosen");
    let there = form.with(to("M"));
    assert_eq!(
        (ids(&there.assignees), there.section_id.as_deref()),
        (vec![], None)
    );
    let there = TaskForm {
        assignees: vec![person("m")],
        ..there
    };
    let back = there.with(to("L"));
    assert_eq!(
        (ids(&back.assignees), back.section_id.as_deref()),
        (vec!["a"], Some("s"))
    );
    assert_eq!(ids(&back.with(to("M")).assignees), ["m"]);
}

#[test]
fn not_important_any_more_it_has_what_it_had() {
    let important = |to| TaskFormChange::Important { to };
    let low = on(json!({ "priority": "low" })).with(important(true));
    assert_eq!(low.priority, TaskPriority::High);
    assert_eq!(low.with(important(false)).priority, TaskPriority::Low);
    let high = on(json!({ "priority": "high" }));
    assert_eq!(high.with(important(false)).priority, TaskPriority::Medium);
    let to = TaskPriority::Low;
    let chosen = new().with(TaskFormChange::Priority { to });
    let again = chosen.with(important(true)).with(important(false));
    assert_eq!(again.priority, TaskPriority::Low);
}

#[test]
fn what_hangs_on_a_field_goes_with_it() {
    let form = on(odd());
    let timeless = form.clone().with(TaskFormChange::Time { to: None });
    assert_eq!(
        (timeless.planned.time, timeless.planned.until),
        (None, None)
    );
    assert!(timeless.planned.day.is_some());
    let later = form.clone().with(TaskFormChange::Time { to: at(14, 30) });
    assert_eq!(later.planned.until, at(15, 0));
    let unplanned = form.clone().with(TaskFormChange::NotPlanned);
    assert_eq!(unplanned.planned, TypedDay::default());
    let endless = form.with(TaskFormChange::NoDeadline);
    assert_eq!(endless.deadline, TypedDay::default());
    assert_eq!(endless.deadline_reminder_days, None);
    let to = TaskStatus::Completed;
    let done = new().with(TaskFormChange::Status { to });
    assert_eq!((done.status, done.status_chosen), (to, true));
}

#[test]
fn an_end_counts_from_the_day_it_is_planned_for() {
    let day = |day| NaiveDate::from_ymd_opt(2026, 12, day);
    let until = |form: TaskForm| {
        let mut form = form;
        form.repeat.frequency = Some(RecurrenceFrequency::Daily);
        let (to, today) = (RepeatEnds::OnDate, day(1).unwrap());
        form.with(TaskFormChange::Ends { to, today }).repeat.until
    };
    let planned = on(json!({ "scheduled_date": "2026-12-05", "deadline_date": "2026-12-20" }));
    assert_eq!(until(planned), day(14));
    assert_eq!(until(on(json!({ "deadline_date": "2026-12-20" }))), day(29));
    assert_eq!(until(on(json!({}))), day(10));
}

fn lists() -> [NamedHome; 3] {
    [("L", false), ("M", false), ("R", true)].map(|(id, read_only)| NamedHome {
        id: id.into(),
        name: format!("Liste {id}"),
        read_only,
    })
}

#[test]
fn an_earlier_task_fills_all_but_when_and_who() {
    let mut earlier = task(odd());
    earlier.list_id = "M".into();
    earlier.status = TaskStatus::Completed;
    earlier.priority = TaskPriority::Low;
    let mut form = new();
    form.assignees = vec![person("l")];
    let TaskFormFilled { form, note } = form.filled(earlier, false, &lists());
    assert_eq!(note, None);
    assert_eq!(
        (form.title.as_str(), form.list_id.as_str()),
        (" Bericht ", "M")
    );
    assert_eq!(form.planned.day, NaiveDate::from_ymd_opt(2026, 12, 29));
    assert_eq!(form.planned.time, None);
    assert_eq!(form.deadline, TypedDay::default());
    assert_eq!(form.status, TaskStatus::Open);
    assert_eq!(form.unimportant, TaskPriority::Low);
    assert!(form.repeat.rule().is_some());
    // Whoever is in the one list is not in the other.
    assert!(form.assignees.is_empty());
    let back = form.with(TaskFormChange::List { to: "L".into() });
    assert_eq!(ids(&back.assignees), ["l"]);
}

#[test]
fn one_that_was_put_somewhere_stays_there() {
    let in_list = |list: &str| task(json!({ "list_id": list }));
    let goes = |form: TaskForm, earlier, stays| {
        let filled = form.filled(earlier, stays, &lists());
        let note = filled.note.map(|note| say("de", &note));
        (filled.form.list_id, note)
    };
    assert_eq!(goes(new(), in_list("M"), true), ("L".into(), None));
    let subtask = TaskForm {
        parent_id: Some("p".into()),
        ..new()
    };
    assert_eq!(goes(subtask, in_list("M"), false), ("L".into(), None));
    let (list, note) = goes(new(), in_list("R"), false);
    assert_eq!(list, "L");
    assert_eq!(
        note.unwrap(),
        "„Liste R“ nimmt keine neuen Aufgaben an. Die Aufgabe kommt in „Liste L“."
    );
}

fn shown(form: &TaskForm, takes: TaskListTakes) -> TaskFormShown {
    form.shown(TaskFormGiven {
        takes: Some(takes),
        stored: None,
    })
}

#[test]
fn a_field_is_there_where_the_list_keeps_it() {
    let form = on(odd());
    let little = shown(&form, keeps_little());
    assert!(!little.times && !little.until && !little.subtasks && !little.sections);
    assert_eq!(shown(&new(), keeps_little()).repeat, None);
    // Whom another app wrote there is not shown, and not taken away.
    assert_eq!(ids(&little.assignees), ["a", "b"]);
    let spans = TaskListTakes {
        task_span: true,
        ..TaskListTakes::default()
    };
    assert!(shown(&form, spans.clone()).until);
    let timeless = form.clone().with(TaskFormChange::Time { to: None });
    assert!(!shown(&timeless, spans).until);
    let plain = form.shown(TaskFormGiven {
        takes: None,
        stored: None,
    });
    assert!(plain.times && plain.subtasks && plain.repeat.is_some());
}

/// A repeat only its provider can read is shown and kept, and cannot be changed here. In
/// another list one can be chosen instead.
#[test]
fn a_repeat_nobody_can_read_is_only_shown() {
    let task = task(json!({ "unread_repeat": { "as": "said", "text": "every 3rd workday" } }));
    let form = TaskForm::of(task.clone());
    let takes = TaskListTakes::default;
    let field = shown(&form, takes());
    assert_eq!(field.repeat, None);
    let read = field.repeat_to_read.unwrap();
    assert_eq!(
        say("de", &read),
        "Wiederholt sich: every 3rd workday. Ändern lässt sich das nur dort, wo die Aufgabe \
         herkommt."
    );
    let same = form.clone().over(&task, &takes());
    assert_eq!(crate::task_diff::changed_task_fields(&same, &task), []);

    let there = form.with(TaskFormChange::List { to: "M".into() });
    let field = shown(&there, takes());
    assert!(field.repeat.is_some() && field.repeat_to_read.is_none());
    let unchosen = there.clone().over(&task, &takes());
    assert_eq!(
        unchosen.unread_repeat, task.unread_repeat,
        "it is asked about"
    );
    let daily = json!({ "frequency": "daily", "interval": 1, "end": { "type": "never" } });
    let daily: TaskRecurrence = serde_json::from_value(daily).unwrap();
    let chosen = TaskForm {
        repeat: TaskRepeat::from(Some(&daily)),
        ..there
    };
    let moved = chosen.clone().over(&task, &takes());
    assert_eq!(moved.recurrence, Some(daily));
    assert_eq!(moved.unread_repeat, None);
    let back = chosen.with(TaskFormChange::List {
        to: task.list_id.clone(),
    });
    let same = back.over(&task, &takes());
    assert_eq!(same.unread_repeat, task.unread_repeat);
    assert_eq!(same.recurrence, None);
}

#[test]
fn a_list_that_cannot_be_changed_says_why() {
    let why = |form: &TaskForm, moves| {
        let from = TaskListTakes {
            move_between_projects: moves,
            ..TaskListTakes::default()
        };
        let stored = StoredTask {
            completed_at: None,
            takes: Some(from),
        };
        let shown = form.shown(TaskFormGiven {
            takes: None,
            stored: Some(stored),
        });
        shown.list_locked.map(|why| say("de", &why))
    };
    assert_eq!(why(&on(json!({})), true), None);
    assert!(why(&on(json!({})), false)
        .unwrap()
        .starts_with("Diese Quelle kann"));
    let subtask = on(json!({ "parent_id": "p" }));
    assert!(why(&subtask, false)
        .unwrap()
        .starts_with("Unteraufgaben leben"));
}

#[test]
fn the_days_before_a_deadline_have_the_chosen_one_among_them() {
    let takes = TaskListTakes::default;
    assert_eq!(shown(&new(), takes()).reminder_days, []);
    let days = shown(&on(odd()), takes()).reminder_days;
    let labels: Vec<_> = days.iter().map(|it| say("de", &it.label)).collect();
    assert_eq!(labels[..2], ["Standard (global)", "1 Tag vorher"]);
    let days: Vec<_> = days.into_iter().filter_map(|it| it.days).collect();
    assert_eq!(days, [1, 2, 3, 5, 7, 10, 14]);
}

#[test]
fn a_done_one_says_since_when() {
    let done = on(json!({ "status": "completed" }));
    let said = |form: &TaskForm| {
        let completed_at = "2026-12-24T18:00:00Z".parse().ok();
        let shown = form.shown(TaskFormGiven {
            takes: None,
            stored: Some(StoredTask {
                completed_at,
                takes: None,
            }),
        });
        shown.completed.map(|said| say("de", &said))
    };
    assert_eq!(
        said(&done).unwrap(),
        "Erledigt am 24. Dezember 2026 um 18:00"
    );
    let to = TaskStatus::Open;
    assert_eq!(said(&done.with(TaskFormChange::Status { to })), None);
}

#[test]
fn what_is_missing_is_named_before_anything_is_saved() {
    let refused = |form: &TaskForm, takes: &TaskListTakes, below: &[String]| {
        form.refused(takes, below).map(|why| say("de", &why))
    };
    let below = ["Teil".to_owned()];
    let takes = TaskListTakes::default();
    assert_eq!(refused(&new(), &takes, &below), None);
    assert_eq!(refused(&new(), &keeps_little(), &[]), None);
    let why = refused(&new(), &keeps_little(), &below).unwrap();
    assert!(why.starts_with("Die gewählte Liste unterstützt keine Unteraufgaben"));
    let nameless = TaskForm {
        title: "  ".into(),
        ..new()
    };
    let why = refused(&nameless, &takes, &[]).unwrap();
    assert_eq!(why, "Bitte gib einen Titel ein.");
    let nowhere = TaskForm {
        list_id: String::new(),
        ..new()
    };
    let why = refused(&nowhere, &takes, &[]).unwrap();
    assert_eq!(why, "Bitte wähle eine Liste.");
    // Cleared by hand, it would go on for ever without a word.
    let mut endless = new();
    endless.repeat.frequency = Some(RecurrenceFrequency::Daily);
    endless.repeat.ends = RepeatEnds::OnDate;
    let why = refused(&endless, &takes, &[]).unwrap();
    assert!(why.starts_with("Bitte wähle, an welchem Tag die Wiederholung endet"));
    assert_eq!(refused(&endless, &keeps_little(), &[]), None);
}

#[test]
fn a_form_crosses_with_its_times_to_the_minute() {
    let form = on(odd());
    let crossed = serde_json::to_value(&form).unwrap();
    assert_eq!(crossed["planned"]["time"], "14:00");
    let mut typed = crossed.clone();
    typed["planned"]["time"] = json!("");
    typed["deadline"]["time"] = json!("08:05:00");
    let back: TaskForm = serde_json::from_value(crossed).unwrap();
    assert_eq!(back, form);
    let typed: TaskForm = serde_json::from_value(typed).unwrap();
    assert_eq!((typed.planned.time, typed.deadline.time), (None, at(8, 5)));
}

/// Closing the editor then asks.
#[test]
fn something_is_lost_with_what_was_typed_alone() {
    let opened = on(odd());
    let changed = |form: TaskForm| form.is_changed(&opened, &[]);
    assert!(!changed(opened.clone()));
    let with = |change: TaskFormChange| opened.clone().with(change);

    // Through every list and back, and a day without its times.
    let away = with(TaskFormChange::List { to: "M".into() });
    assert!(changed(away.clone()));
    assert!(!changed(away.with(TaskFormChange::List { to: "L".into() })));
    let status = |status, status_chosen| TaskForm {
        status,
        status_chosen,
        ..opened.clone()
    };
    assert!(changed(status(TaskStatus::Completed, true)));
    assert!(
        !changed(status(TaskStatus::Completed, false)),
        "its subtasks'"
    );
    assert!(!changed(status(TaskStatus::Open, true)), "chosen as it was");

    // To an end on a date and back: the date stays beside it.
    let mut daily = opened.clone();
    daily.repeat.frequency = Some(RecurrenceFrequency::Daily);
    daily.repeat.ends = RepeatEnds::Never;
    let mut ends = daily.clone();
    ends.repeat.until = NaiveDate::from_ymd_opt(2027, 1, 31);
    assert!(!ends.is_changed(&daily, &[]));
    ends.repeat.ends = RepeatEnds::OnDate;
    assert!(ends.is_changed(&daily, &[]));
    ends.repeat.until = None;
    assert!(ends.is_changed(&daily, &[]), "it has to be named yet");

    let fresh = new();
    let mut other = fresh.clone();
    other.deadline.time = at(9, 0);
    other.repeat.interval = 3;
    assert!(!other.is_changed(&fresh, &[]), "neither counts by itself");
    other.repeat.frequency = Some(RecurrenceFrequency::Daily);
    assert!(other.is_changed(&fresh, &[]));

    assert!(!fresh.is_changed(&fresh, &["  ".into()]));
    assert!(fresh.is_changed(&fresh, &["Zahlen holen".into()]));
}

#[test]
fn a_section_is_gone_once_its_list_had_it() {
    let list = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
    let gone = |chosen: &str, own: Option<&str>, listed: &[&str], seen: &[&str]| ChosenSection {
        chosen: chosen.into(),
        own: own.map(str::to_owned),
        listed: list(listed),
        is_whole: true,
        seen: list(seen),
    };
    assert!(gone("s1", None, &["s2"], &[]).is_gone());
    assert!(!gone("s1", None, &["s1"], &[]).is_gone());
    assert!(!gone("", None, &["s1"], &[]).is_gone());
    // The task is newer than what is kept of its list.
    assert!(!gone("s1", Some("s1"), &[], &[]).is_gone());
    assert!(gone("s1", Some("s1"), &[], &["s1"]).is_gone());
    // The list was never read as a whole.
    let unread = ChosenSection {
        is_whole: false,
        ..gone("s1", None, &["s2"], &["s1"])
    };
    assert!(!unread.is_gone());
}
