use std::collections::BTreeSet;

use cal_core::live_activity::LiveTriggerKey;
use cal_core::ItemKind;
use cal_core::SoundConfig;
use chrono::{DateTime, Duration, Local, NaiveTime, SubsecRound, TimeZone, Timelike, Utc};
use host_core::reminders::Trigger;

use super::*;
use crate::calls::reminders::{planned, ringing};

/// A week, in minutes.
const WEEK: u32 = 10_080;

fn at(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, day, hour, minute, 0)
        .unwrap()
}

/// A reminder of an event that rings at `fire`, for its occurrence at `start`.
fn trigger(calendar: &str, fire: DateTime<Utc>, start: DateTime<Utc>) -> Trigger {
    Trigger {
        item_id: "ev".into(),
        item_kind: ItemKind::Event,
        container_id: calendar.into(),
        title: "Standup".into(),
        body: Default::default(),
        trigger_at: fire,
        relevant_until: start + Duration::minutes(15),
        start,
        all_day: false,
        sound: SoundConfig::default(),
        absolute: false,
        was: None,
    }
}

/// Twins of one reminder, the same item and time reached twice, are one entry
/// of the list. It counts as taken over where the plan took either of them, or
/// it would ring beside the activity.
#[test]
fn a_reminder_is_absorbed_when_the_plan_took_its_twin() {
    let (fire, start) = (at(9, 9, 50), at(9, 10, 0));
    let twins = ["first", "second"].map(|calendar| trigger(calendar, fire, start));
    let second = BTreeSet::from([LiveTriggerKey {
        item_id: "ev".into(),
        calendar_id: "second".into(),
        occurrence_start: start,
        fire_at: fire,
    }]);
    let list = planned(twins.into(), at(9, 8, 0), &second);
    let [only] = &list[..] else {
        panic!("{list:?}");
    };
    assert_eq!(only.reminder.container_id, "first");
    assert!(only.absorbed);
}

/// A reminder at a fixed time rings from every occurrence of its series; the
/// list names the first that is not over when it rings.
#[test]
fn a_reminder_at_a_fixed_time_names_an_occurrence_that_is_not_over() {
    let found = [8, 9, 10].map(|day| trigger("cal", at(9, 8, 30), at(day, 9, 0)));
    let list: Vec<_> = ringing(found.into(), at(8, 12, 0)).collect();
    let starts: Vec<_> = list.iter().map(|t| t.start).collect();
    assert_eq!(starts, [at(9, 9, 0)]);
}

fn instant(of: &Value) -> DateTime<Utc> {
    of.as_str().unwrap().parse().unwrap()
}

/// Each reminder of `list` by its item and moment.
fn keys(list: &Value) -> Vec<(String, DateTime<Utc>)> {
    let list = list.as_array().unwrap().iter();
    list.map(|r| {
        (
            r["item_id"].as_str().unwrap().to_string(),
            instant(&r["trigger_at"]),
        )
    })
    .collect()
}

/// The plan and the list come from one scan, and a section's signal names an
/// entry of that very list, which says so itself.
#[test]
fn the_plan_names_reminders_of_its_own_list() {
    let (_dir, host) = open_host();
    let calendar = make_calendar(&host);
    // In an hour, on the minute: its reminder is still to come, and well within
    // the two hours one may lead by.
    let start = Utc::now() + Duration::hours(1);
    let start = start.with_second(0).unwrap().with_nanosecond(0).unwrap();
    let mut request = new_event(&calendar, "Standup");
    request["location"] = json!("Raum 2.14");
    request["start"] = json!(start);
    request["end"] = json!(start + Duration::minutes(30));
    request["reminders"] =
        json!([{ "kind": { "type": "relative", "minutes_before": 15 }, "sound": null }]);
    let created = host
        .ask("create_event", json!({ "request": request }))
        .unwrap();
    let plan = |hidden: Value| {
        host.ask(
            "live_activity_plan",
            json!({ "horizon_minutes": WEEK, "hidden_calendars": hidden }),
        )
        .unwrap()
    };
    let plain = host
        .ask("upcoming_reminders", json!({ "horizon_minutes": WEEK }))
        .unwrap();
    let absorbed = |answer: &Value| -> Vec<Value> {
        let list = answer["reminders"].as_array().unwrap().iter();
        list.filter(|r| r["absorbed"] == true).cloned().collect()
    };

    let answer = plan(json!([]));
    assert_eq!(keys(&answer["reminders"]), keys(&plain), "{answer}");
    let chains = answer["plan"]["chains"].as_array().unwrap();
    assert_eq!(chains.len(), 1, "{answer}");
    let first = &chains[0]["sections"][0];
    assert_eq!(first["event"]["title"], "Standup");
    assert_eq!(first["event"]["location"], "Raum 2.14");
    let taken = absorbed(&answer);
    let [entry] = &taken[..] else {
        panic!("{answer}");
    };
    assert_eq!(entry["item_id"], created["id"]);
    let signal = &first["signal"][0];
    assert_eq!(signal["item_id"], entry["item_id"]);
    assert_eq!(signal["calendar_id"], entry["container_id"]);
    assert_eq!(
        instant(&signal["occurrence_start"]),
        instant(&entry["start"])
    );
    assert_eq!(instant(&signal["fire_at"]), instant(&entry["trigger_at"]));
    assert_eq!(instant(&signal["fire_at"]), start - Duration::minutes(15));

    // A calendar hidden on this device opens no activity. Its reminder stays in
    // the list: leaving it out is the frontend's.
    let hidden = plan(json!([calendar]));
    assert_eq!(hidden["plan"]["chains"], json!([]));
    assert_eq!(absorbed(&hidden), Vec::<Value>::new());
    assert_eq!(keys(&hidden["reminders"]), keys(&plain));
}

/// A task for `days` from today at noon, which no change of the clocks is near.
fn task_with(host: &Opened, days: i64, reminder: Value) -> Value {
    let list = json!({ "name": "R" });
    let list = id_of(&host.ask("create_task_list", list).unwrap());
    let day = (Local::now() + Duration::days(days)).format("%Y-%m-%d");
    let task = json!({
        "title": "Ring me", "description": null, "status": "open", "priority": "medium",
        "scheduled_date": day.to_string(), "scheduled_time": "12:00:00",
        "deadline_date": null, "deadline_time": null, "recurrence": null, "parent_id": null,
        "color_label": null, "reminders": [{ "kind": reminder, "sound": null }], "sound": null
    });
    host.ask(
        "create_task",
        json!({ "list_id": list, "task": task, "asked": { "by": "you" } }),
    )
    .unwrap()
}

/// "At the next start of the app" is asked for whenever it opens, shown, and
/// handed back.
#[test]
fn a_reminder_at_the_next_start_rings_once() {
    let (_dir, host) = open_host();
    let task = task_with(&host, -1, json!({ "type": "app_start" }));
    let due = || {
        host.ask("app_start_reminders", json!({ "hidden_calendars": [] }))
            .unwrap()
    };
    let first = due();
    assert_eq!(first.as_array().unwrap().len(), 1, "{first}");
    assert_eq!(first[0]["item_id"], task["id"]);
    assert_eq!(first[0]["item_kind"], "task");
    // What was shown goes back as it came.
    host.ask("mark_app_start_rung", json!({ "rung": first }))
        .unwrap();
    assert_eq!(due(), json!([]));
}

/// Its memory knows it by the day.
#[test]
fn one_of_a_whole_day_rings_once_too() {
    let (_dir, host) = open_host();
    let mut request = new_event(&make_calendar(&host), "Anniversary");
    let today = Local::now().date_naive().and_time(NaiveTime::MIN);
    let start = today.and_local_timezone(Local).unwrap() - Duration::days(1);
    request["start"] = json!(start.with_timezone(&Utc));
    request["end"] = json!((start + Duration::days(1)).with_timezone(&Utc));
    request["all_day"] = json!(true);
    request["reminders"] = json!([{ "kind": { "type": "app_start" }, "sound": null }]);
    host.ask("create_event", json!({ "request": request }))
        .unwrap();
    let due = || {
        host.ask("app_start_reminders", json!({ "hidden_calendars": [] }))
            .unwrap()
    };
    let first = due();
    assert_eq!(first.as_array().unwrap().len(), 1, "{first}");
    host.ask("mark_app_start_rung", json!({ "rung": first }))
        .unwrap();
    assert_eq!(due(), json!([]));
}

#[test]
fn upcoming_reminders_end_at_the_horizon() {
    let (_dir, host) = open_host();
    let reminder = json!({ "type": "relative", "minutes_before": 15 });
    let task = id_of(&task_with(&host, 1, reminder));
    let within = |minutes: u32| -> Vec<String> {
        let asked = json!({ "horizon_minutes": minutes });
        let list = host.ask("upcoming_reminders", asked).unwrap();
        keys(&list).into_iter().map(|(item, _)| item).collect()
    };
    assert_eq!(within(WEEK), [task]);
    assert_eq!(within(1), Vec::<String>::new());
}

/// Reminders its provider is not told of are Aperio's to ring: whoever plans
/// them looks again as soon as they are set.
#[test]
fn private_reminders_are_planned_as_soon_as_they_are_set() {
    let (_dir, host) = open_host();
    let request = new_event(&make_calendar(&host), "Walk");
    let event = host
        .ask("create_event", json!({ "request": request }))
        .unwrap();
    host.noticed();
    let reminder = json!({ "kind": { "type": "relative", "minutes_before": 60 }, "sound": null });
    let set = json!({
        "calendar_id": event["calendar_id"], "event_id": event["id"],
        "reminders": [reminder], "title": "Walk", "starts_at": event["start"]
    });
    host.ask("set_event_local_reminders", set).unwrap();
    assert_eq!(host.noticed(), ["reminders"]);
}

fn opens(host: &Opened, tap: Value) -> Value {
    let asked = json!({ "tap": tap, "device": "UTC" });
    host.ask("tap_opens", asked).unwrap()
}

/// By the reminder's own tap, as the notification carries it.
#[test]
fn a_reminder_opens_its_date_of_the_series() {
    let (_dir, host) = open_host();
    let calendar = json!({ "name": "Work" });
    let calendar = id_of(&host.ask("create_calendar", calendar).unwrap());
    let start = (Utc::now() + Duration::days(1)).trunc_subsecs(0);
    let mut event = new_event(&calendar, "Standup");
    event["start"] = json!(start);
    event["end"] = json!(start + Duration::minutes(15));
    event["recurrence"] = json!({ "rrule": "FREQ=DAILY", "exceptions": [] });
    event["reminders"] = json!([{ "kind": { "type": "relative", "minutes_before": 5 } }]);
    let event = events::create(&host, event);

    let listed = json!({ "horizon_minutes": WEEK });
    let listed = host.ask("upcoming_reminders", listed).unwrap();
    let second = &listed[1];
    assert_eq!(instant(&second["start"]), start + Duration::days(1));
    let opened = opens(&host, second["tap"].clone());
    assert_eq!(opened["kind"], "event");
    assert_eq!(opened["event"]["id"], event["id"]);
    assert_eq!(instant(&opened["occurrence"]), start + Duration::days(1));
    assert_eq!(opened["scope"], Value::Null);
}

#[test]
fn a_task_opens_from_its_list_and_what_is_gone_says_so() {
    let (_dir, host) = open_host();
    let list = id_of(
        &host
            .ask("create_task_list", json!({ "name": "List" }))
            .unwrap(),
    );
    let task =
        json!({ "list_id": list, "task": tasks::new_task("Report"), "asked": { "by": "you" } });
    host.ask("create_task", task).unwrap();
    let task = &host.ask("get_tasks", json!({ "list_id": list })).unwrap()[0];
    let tap = |id: &Value| json!({ "kind": "task", "task_id": id, "list_id": list });
    let opened = opens(&host, tap(&task["id"]));
    assert_eq!(opened["task"]["title"], "Report");

    let nobody = json!("nobody");
    let event = json!({
        "kind": "event",
        "event_id": nobody,
        "calendar_id": "local-default",
        "start": Utc::now(),
    });
    let birthday = json!({
        "kind": "event",
        "event_id": "aperio-birthday:nobody:2026",
        "calendar_id": "aperio-birthdays:nobody",
        "start": Utc::now(),
    });
    for gone in [tap(&nobody), event, birthday] {
        assert_eq!(opens(&host, gone.clone())["kind"], "gone", "{gone}");
    }
    for itself in ["day_start", "pending_changes"] {
        let tap = json!({ "kind": itself });
        assert_eq!(opens(&host, tap.clone()), tap);
    }
}

/// It is made when its calendar is read, and has no row of its own.
#[test]
fn a_birthday_opens_from_its_calendar() {
    let (_dir, host) = open_host();
    let book = contacts::make_book(&host);
    let ada = contacts::new_contact("Ada", Some("1990-06-15"));
    contacts::make_contact(&host, &book, ada);
    let calendars = host.ask("list_calendars", json!({})).unwrap();
    let mut calendars = calendars.as_array().unwrap().iter().map(id_of);
    let calendar = calendars.find(|id| id.starts_with("aperio-birthdays:"));
    let calendar = calendar.unwrap();
    let birthday = &host.ask("get_events", covering_range(&calendar)).unwrap()[0];
    let tap = json!({
        "kind": "event",
        "event_id": birthday["id"],
        "calendar_id": calendar,
        "start": birthday["start"],
    });
    let opened = opens(&host, tap);
    assert_eq!(opened["event"], *birthday);
    for open in ["occurrence", "shown_occurrence", "scope"] {
        assert_eq!(opened[open], Value::Null, "{open}");
    }
}
