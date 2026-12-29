use chrono::{Duration, Utc};

use super::*;

/// Aperio's own calendars and lists, with an hour that is on in each calendar and a task
/// for today in the list.
fn a_day(host: &Opened) -> [String; 2] {
    let now = Utc::now();
    let calendars = ["Shown", "Hidden"].map(|name| {
        let calendar = id_of(
            &host
                .ask("create_calendar", json!({ "name": name }))
                .unwrap(),
        );
        let mut event = new_event(&calendar, name);
        event["start"] = json!(now - Duration::minutes(30));
        event["end"] = json!(now + Duration::minutes(30));
        events::create(host, event);
        calendar
    });
    let list = id_of(
        &host
            .ask("create_task_list", json!({ "name": "List" }))
            .unwrap(),
    );
    let mut task = tasks::new_task("Task");
    task["scheduled_date"] = json!(now.date_naive());
    let task = json!({ "list_id": list, "task": task, "asked": { "by": "you" } });
    host.ask("create_task", task).unwrap();
    calendars
}

#[test]
fn what_comes_next_leaves_out_the_calendars_hidden_here() {
    let (_dir, host) = open_host();
    let [_, hidden] = a_day(&host);
    let titles = |hidden: Value, limit: usize| {
        let asked = json!({
            "hidden_calendars": hidden,
            "days": 7,
            "limit": limit,
            "device": "UTC",
            "language": "de",
        });
        let upcoming = host.ask("upcoming_items", asked).unwrap();
        let items = upcoming["items"].as_array().unwrap();
        let title = |item: &Value| item["title"].as_str().unwrap().to_owned();
        items.iter().map(title).collect::<Vec<_>>()
    };
    assert_eq!(titles(json!([]), 9), ["Hidden", "Shown", "Task"]);
    assert_eq!(titles(json!([hidden]), 9), ["Shown", "Task"]);
    assert_eq!(titles(json!([hidden]), 1), ["Shown"]);
}

#[test]
fn what_is_left_today_counts_every_calendar_and_list() {
    let (_dir, host) = open_host();
    a_day(&host);
    let left = host.ask("left_today", json!({ "device": "UTC" })).unwrap();
    assert_eq!(left, json!(3));
}
