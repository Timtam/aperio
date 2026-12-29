use super::*;

use serde_json::{json, Value};

use crate::{EventGroup, EventGroupMember, EventsInView, TaskUser};

/// Berlin, Monday 3 August 2026, in summer time.
fn at(clock: &str) -> DateTime<Utc> {
    on("2026-08-03", clock)
}

fn on(day: &str, clock: &str) -> DateTime<Utc> {
    format!("{day}T{clock}:00+02:00")
        .parse()
        .expect("an instant")
}

fn berlin() -> Zone {
    Zone::named("Europe/Berlin").expect("tzdata knows it")
}

fn with(mut row: Value, fields: Value) -> Value {
    let given = fields.as_object().expect("fields").clone();
    row.as_object_mut().expect("a row").extend(given);
    row
}

fn event(id: &str, start: DateTime<Utc>, end: DateTime<Utc>, fields: Value) -> Event {
    let row = json!({
        "id": id,
        "calendar_id": "cal",
        "title": id,
        "description": null,
        "location": null,
        "start": start,
        "end": end,
        "all_day": false,
        "recurrence": null,
        "reminders": [],
        "attendees": [],
        "color_label": null,
        "etag": null,
        "created_at": start,
        "updated_at": start,
    });
    serde_json::from_value(with(row, fields)).expect("an event")
}

pub(crate) fn task(id: &str, fields: Value) -> Task {
    let row = json!({
        "id": id,
        "list_id": "list",
        "title": id,
        "description": null,
        "status": "open",
        "priority": "medium",
        "effort": "medium",
        "scheduled_date": null,
        "scheduled_time": null,
        "deadline_date": null,
        "deadline_time": null,
        "recurrence": null,
        "parent_id": null,
        "section_id": null,
        "color_label": null,
        "reminders": [],
        "assignees": [],
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z",
        "completed_at": null,
        "etag": null,
    });
    serde_json::from_value(with(row, fields)).expect("a task")
}

pub(crate) fn person(id: &str) -> TaskUser {
    serde_json::from_value(json!({ "id": id, "name": id, "email": null })).expect("a person")
}

fn calendar(fields: Value) -> Calendar {
    let row = json!({
        "id": "cal",
        "name": "Work",
        "color": null,
        "read_only": false,
        "default_sound": null,
    });
    serde_json::from_value(with(row, fields)).expect("a calendar")
}

#[derive(Default)]
struct Given {
    events: Vec<Event>,
    groups: Vec<EventGroup>,
    calendars: Vec<Calendar>,
    labels: Vec<ColorLabel>,
    tasks: Vec<Task>,
    me: Option<TaskUser>,
    limit: Option<usize>,
}

impl Given {
    /// What comes next in the week from `now`.
    fn at(self, now: DateTime<Utc>) -> Vec<UpcomingItem> {
        let until = now + Duration::days(7);
        let view = EventsInView::of(self.events, berlin(), now, until);
        let outlook = Outlook {
            now,
            until,
            device: berlin(),
            language: CollationLanguage::German,
            limit: self.limit.unwrap_or(20),
            labels: &self.labels,
        };
        let shown = view.still_to_come(now).with_groups(self.groups, None);
        let lists = vec![ListedTasks {
            tasks: self.tasks,
            me: self.me,
        }];
        outlook.of(&shown, &self.calendars, lists).items
    }
}

fn events(events: Vec<Event>) -> Given {
    Given {
        events,
        ..Given::default()
    }
}

fn tasks(tasks: Vec<Task>) -> Given {
    Given {
        tasks,
        ..Given::default()
    }
}

fn ids(items: &[UpcomingItem]) -> Vec<&str> {
    items.iter().map(|item| item.id.as_str()).collect()
}

fn timed(id: &str, from: &str, to: &str) -> Event {
    event(id, at(from), at(to), json!({}))
}

#[test]
fn an_event_is_next_until_it_is_over() {
    let meeting = || events(vec![timed("meeting", "10:00", "11:00")]);
    assert_eq!(ids(&meeting().at(at("10:15"))), ["meeting"]);
    assert!(meeting().at(at("11:00")).is_empty());

    let all_day = || {
        let (from, to) = (at("00:00"), on("2026-08-04", "00:00"));
        events(vec![event("trip", from, to, json!({ "all_day": true }))])
    };
    let items = all_day().at(at("23:59"));
    assert_eq!(ids(&items), ["trip"]);
    assert!(items[0].untimed);
    assert!(all_day().at(on("2026-08-04", "00:01")).is_empty());
}

/// Neither what was called off nor a date the series left out comes next.
#[test]
fn a_cancelled_appointment_does_not_come() {
    let off = event(
        "off",
        at("10:00"),
        at("11:00"),
        json!({ "cancelled": true }),
    );
    assert!(events(vec![off.clone()]).at(at("07:00")).is_empty());

    // Its copy in another calendar, which still takes place, comes nevertheless.
    let on = timed("on", "10:00", "11:00");
    let member = |event: &Event| EventGroupMember {
        calendar_id: event.calendar_id.clone(),
        event_id: event.id.clone(),
        title: String::new(),
        starts_at: String::new(),
        added_at: String::new(),
    };
    let group = EventGroup {
        id: "g".into(),
        created_at: String::new(),
        updated_at: String::new(),
        members: vec![member(&off), member(&on)],
    };
    let both = Given {
        groups: vec![group],
        ..events(vec![off, on])
    };
    assert_eq!(ids(&both.at(at("07:00"))), ["on"]);
}

/// Each with a name of its own, the one that is on among them.
#[test]
fn a_series_comes_with_each_of_its_dates() {
    let daily = json!({ "recurrence": { "rrule": "FREQ=DAILY;COUNT=3", "exceptions": [] } });
    let work = event("work", at("10:00"), at("15:30"), daily);
    let items = events(vec![work]).at(at("13:00"));
    assert_eq!(
        ids(&items),
        [
            "work@2026-08-03T08:00:00.000Z",
            "work@2026-08-04T08:00:00.000Z",
            "work@2026-08-05T08:00:00.000Z",
        ],
    );
    assert_eq!((items[0].at, items[0].until), (at("10:00"), at("15:30")));
}

/// One was booked for half an hour, its copy for two: the one that is over does not stand
/// for both.
#[test]
fn copies_are_one_line_for_as_long_as_one_goes_on() {
    let member = |calendar: &str, event: &str| {
        json!({
            "calendar_id": calendar,
            "event_id": event,
            "title": "",
            "starts_at": "",
            "added_at": "",
        })
    };
    let group = json!({
        "id": "g",
        "created_at": "",
        "updated_at": "",
        "members": [member("work", "short"), member("home", "long")],
    });
    let given = || Given {
        groups: vec![serde_json::from_value(group.clone()).expect("a group")],
        ..events(vec![
            event(
                "short",
                at("09:00"),
                at("09:30"),
                json!({ "calendar_id": "work" }),
            ),
            event(
                "long",
                at("09:00"),
                at("11:00"),
                json!({ "calendar_id": "home" }),
            ),
        ])
    };
    assert_eq!(given().at(at("07:00")).len(), 1);
    assert_eq!(ids(&given().at(at("10:15"))), ["long"]);
}

/// A trip is one line, not one a day.
#[test]
fn an_event_of_several_days_comes_once() {
    let (from, to) = (on("2026-08-01", "00:00"), on("2026-08-06", "00:00"));
    let trip = event("trip", from, to, json!({ "all_day": true }));
    let items = events(vec![trip]).at(at("07:00"));
    assert_eq!(ids(&items), ["trip"]);
    assert_eq!((items[0].at, items[0].until), (from, to));
}

#[test]
fn an_event_is_shown_in_the_colour_it_has_in_the_calendar() {
    let labels = json!([
        { "id": "red", "name": "Red", "hex": "#ff0000" },
        { "id": "blue", "name": "Blue", "hex": "#0000ff" },
    ]);
    let colour = |calendar_fields: Value, fields: Value| {
        let given = Given {
            calendars: vec![calendar(calendar_fields)],
            labels: serde_json::from_value(labels.clone()).expect("labels"),
            ..events(vec![event("e", at("10:00"), at("11:00"), fields)])
        };
        given.at(at("07:00")).remove(0).color
    };
    let native = json!({ "color": { "hex": "#00ff00", "source": "native" } });
    let bound = with(native.clone(), json!({ "color_label": "blue" }));
    let own = json!({ "color_label": "red", "color_hex": "#123456" });
    assert_eq!(colour(bound.clone(), own).as_deref(), Some("#ff0000"));
    let provided = json!({ "color_hex": "#123456" });
    assert_eq!(colour(bound.clone(), provided).as_deref(), Some("#123456"));
    assert_eq!(colour(bound, json!({})).as_deref(), Some("#0000ff"));
    assert_eq!(colour(native, json!({})).as_deref(), Some("#00ff00"));
    assert_eq!(colour(json!({}), json!({})), None);
}

#[test]
fn a_task_comes_at_its_time_or_stands_its_whole_day() {
    let given = || {
        tasks(vec![
            task(
                "timed",
                json!({ "scheduled_date": "2026-08-03", "scheduled_time": "14:30:00" }),
            ),
            task("untimed", json!({ "scheduled_date": "2026-08-03" })),
        ])
    };
    let items = given().at(at("07:00"));
    assert_eq!(ids(&items), ["timed", "untimed"]);
    let when = |item: &UpcomingItem| (item.at, item.until, item.untimed);
    assert_eq!(when(&items[0]), (at("14:30"), at("14:30"), false));
    let whole_day = (at("00:00"), on("2026-08-04", "00:00"), true);
    assert_eq!(when(&items[1]), whole_day);
    // Nobody waits for half past two any more.
    assert_eq!(ids(&given().at(at("20:00"))), ["untimed"]);
}

#[test]
fn only_what_is_open_and_near_comes() {
    let planned = |id: &str, day: &str, status: &str| {
        task(id, json!({ "scheduled_date": day, "status": status }))
    };
    let items = tasks(vec![
        planned("done", "2026-08-04", "completed"),
        planned("off", "2026-08-04", "cancelled"),
        planned("far", "2026-08-20", "open"),
        planned("open", "2026-08-05", "open"),
        planned("begun", "2026-08-05", "in_progress"),
    ])
    .at(at("07:00"));
    let states: Vec<_> = items.iter().map(|it| (it.id.as_str(), it.status)).collect();
    let (open, begun) = (Some(TaskStatus::Open), Some(TaskStatus::InProgress));
    assert_eq!(states, [("begun", begun), ("open", open)]);
}

#[test]
fn what_somebody_else_has_to_do_is_not_yours() {
    let given = |me: Option<&str>| Given {
        me: me.map(person),
        ..tasks(
            [
                ("theirs", vec!["ana"]),
                ("mine", vec!["toni"]),
                ("shared", vec!["ana", "toni"]),
                ("nobody", vec![]),
            ]
            .into_iter()
            .map(|(id, people)| {
                let people: Vec<_> = people.into_iter().map(person).collect();
                task(
                    id,
                    json!({ "scheduled_date": "2026-08-04", "assignees": people }),
                )
            })
            .collect(),
        )
    };
    assert_eq!(
        ids(&given(Some("toni")).at(at("07:00"))),
        ["mine", "nobody", "shared"]
    );
    // Where nobody is known to be you, everything stays.
    assert_eq!(given(None).at(at("07:00")).len(), 4);
}

/// A later turn only shows what will come; the one it is on is what you check off.
#[test]
fn only_the_turn_a_task_is_on_can_be_checked_off() {
    let daily = json!({
        "scheduled_date": "2026-08-04",
        "recurrence": { "frequency": "daily", "interval": 1 },
    });
    let given = Given {
        limit: Some(2),
        ..tasks(vec![task("daily", daily)])
    };
    let items = given.at(at("07:00"));
    assert_eq!(ids(&items), ["daily", "daily occ 2026-08-05"]);
    assert_eq!((items[0].completable, items[1].completable), (true, false));
    let meeting = events(vec![timed("meeting", "10:00", "11:00")]).at(at("07:00"));
    assert!(!meeting[0].completable);
}

/// The holiday of six weeks is true, and stands in front of nothing.
#[test]
fn what_has_no_time_stands_where_it_ends() {
    let days = |id: &str, from: &str, to: &str| {
        event(
            id,
            on(from, "00:00"),
            on(to, "00:00"),
            json!({ "all_day": true }),
        )
    };
    let given = Given {
        tasks: vec![task("anytime", json!({ "scheduled_date": "2026-08-03" }))],
        ..events(vec![
            days("holiday", "2026-07-20", "2026-08-31"),
            days("birthday", "2026-08-03", "2026-08-04"),
            timed("today", "15:00", "16:00"),
            event(
                "tomorrow",
                on("2026-08-04", "09:00"),
                on("2026-08-04", "10:00"),
                json!({}),
            ),
        ])
    };
    let items = given.at(at("07:00"));
    let expected = ["today", "birthday", "anytime", "tomorrow", "holiday"];
    assert_eq!(ids(&items), expected);
}

/// By its start, the block of working hours would win over every meeting inside it.
#[test]
fn what_is_on_stands_where_it_ends() {
    let given = || {
        events(vec![
            timed("work", "10:00", "16:00"),
            timed("inside", "13:00", "14:00"),
            timed("later", "15:00", "15:30"),
        ])
    };
    assert_eq!(ids(&given().at(at("13:30"))), ["inside", "later", "work"]);
    assert_eq!(ids(&given().at(at("14:01"))), ["later", "work"]);
}

/// Both stand at two o'clock then: the one that ends and the one that begins.
#[test]
fn of_two_at_the_same_moment_the_one_that_is_on_comes_first() {
    let given = events(vec![
        timed("after", "14:00", "15:00"),
        timed("first", "13:00", "14:00"),
    ]);
    let items = given.at(at("13:45"));
    assert_eq!(ids(&items), ["first", "after"]);
    // What draws them later does so by the rank, which knows no clock.
    assert_eq!((items[0].rank, items[1].rank), (1, 0));
}

#[test]
fn an_appointment_comes_before_a_task_of_the_same_moment() {
    let nine = json!({ "scheduled_date": "2026-08-03", "scheduled_time": "09:00:00" });
    let given = Given {
        tasks: vec![task("a task", nine)],
        limit: Some(2),
        ..events(vec![
            timed("meeting 10", "09:00", "10:00"),
            timed("meeting 9", "09:00", "10:00"),
        ])
    };
    // By their titles as a person reads them, and no more than there is room for.
    assert_eq!(ids(&given.at(at("07:00"))), ["meeting 9", "meeting 10"]);
}

#[test]
fn what_is_left_of_a_day_is_counted() {
    let left = |now: DateTime<Utc>| {
        let events = vec![
            timed("over", "08:00", "09:00"),
            timed("on", "09:00", "12:00"),
            event(
                "off",
                at("14:00"),
                at("15:00"),
                json!({ "cancelled": true }),
            ),
            event("night", on("2026-08-02", "22:00"), at("11:00"), json!({})),
            event(
                "tomorrow",
                on("2026-08-04", "09:00"),
                on("2026-08-04", "10:00"),
                json!({}),
            ),
        ];
        let view = EventsInView::of(events, berlin(), now, now + Duration::hours(25));
        let shown = view.still_to_come(now).with_groups(Vec::new(), None);
        // One whose time has passed is not done yet.
        let nine = json!({ "scheduled_date": "2026-08-03", "scheduled_time": "09:00:00" });
        let theirs = json!({ "scheduled_date": "2026-08-03", "assignees": [person("ana")] });
        let lists = vec![ListedTasks {
            tasks: vec![
                task("nine", nine),
                task("theirs", theirs),
                task("undated", json!({})),
            ],
            me: Some(person("toni")),
        }];
        left_today(now, berlin(), &shown, lists)
    };
    assert_eq!(left(at("10:00")), 3);
    assert_eq!(left(at("12:00")), 1);
}
