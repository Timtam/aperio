use serde_json::{json, Value};

use super::*;
use crate::message::spoken::say;

/// The rows of the fixture under `section`.
fn cases(section: &str) -> Vec<Value> {
    let fixture = include_str!("../tests/fixtures/settings.json");
    let doc: Value = serde_json::from_str(fixture).expect("the fixture is JSON");
    let rows = doc[section].as_array().expect("a section holds rows");
    assert!(!rows.is_empty(), "{section}");
    rows.clone()
}

/// What a row stores; a key with `null` is not stored.
fn stored(prefs: &Value) -> Stored {
    let texts = prefs.as_object().expect("texts by their keys").iter();
    texts
        .filter_map(|(key, text)| Some((key.clone(), text.as_str()?.to_owned())))
        .collect()
}

fn holding(texts: &[(&str, &str)]) -> Stored {
    let texts = texts.iter();
    texts
        .map(|(key, text)| (key.to_string(), text.to_string()))
        .collect()
}

/// A number of the fixture; one that is not finite is spelled out and travels as `null`.
fn number(value: &Value) -> Option<f64> {
    value.as_f64()
}

/// `change` as a frontend sends it.
fn change(set: &str, to: Value) -> SettingChange {
    serde_json::from_value(json!({ "set": set, "to": to })).expect("a change")
}

#[test]
fn parse_int_reads_like_javascript() {
    assert_eq!(js_parse_int("12abc"), Some(12.0));
    assert_eq!(js_parse_int("1e2"), Some(1.0));
    assert_eq!(js_parse_int("0x10"), Some(0.0));
    assert_eq!(js_parse_int(" \u{00A0}\u{FEFF}7"), Some(7.0));
    assert_eq!(js_parse_int("+4"), Some(4.0));
    assert_eq!(js_parse_int("-5"), Some(-5.0));
    assert_eq!(js_parse_int("+-5"), None);
    assert_eq!(js_parse_int(""), None);
    assert_eq!(js_parse_int("\u{0663}"), None);
    // NEL is not JavaScript whitespace.
    assert_eq!(js_parse_int("\u{0085}7"), None);
}

#[test]
fn round_takes_a_half_towards_positive_infinity() {
    assert_eq!(js_round(14.5), 15.0);
    assert_eq!(js_round(-14.5), -14.0);
    assert_eq!(js_round(0.499_999_999_999_999_94), 0.0);
    assert_eq!(js_round(2.4), 2.0);
}

#[test]
fn array_index_keys_come_first_in_ascending_order() {
    let entry = |id: &str| TaskListOverrideEntry {
        list_id: id.into(),
        settings: TaskListOverride {
            cascade: Some(true),
            ..TaskListOverride::default()
        },
    };
    let ids: Vec<String> = js_key_order(vec![
        entry("b"),
        entry("12"),
        entry("007"),
        entry("7"),
        entry("4294967295"),
        entry("a"),
        entry("0"),
    ])
    .into_iter()
    .map(|e| e.list_id)
    .collect();
    assert_eq!(ids, ["0", "7", "12", "b", "007", "4294967295", "a"]);
}

#[test]
fn a_repeated_key_keeps_its_first_place_and_its_last_value() {
    let read = read_list_overrides(Some(
        r#"{"a":{"cascade":true},"b":{"autoDate":false},"a":{"cascade":false}}"#,
    ));
    assert_eq!(read[0].list_id, "a");
    assert_eq!(read[0].settings.cascade, Some(false));
    assert_eq!(read[1].list_id, "b");
}

#[test]
fn every_stored_text_reads_as_it_did() {
    for case in cases("read") {
        let read = Settings::read(&stored(&case["input"]["prefs"]));
        let read = serde_json::to_value(&read).unwrap();
        for (name, expected) in case["expect"].as_object().unwrap() {
            assert_eq!(&read[name], expected, "{}: {name}", case["name"]);
        }
    }
}

#[test]
fn the_view_the_pickers_and_the_language_read_as_they_did() {
    let nothing = Settings::default();
    assert_eq!(nothing.week_starts_on, 1);
    assert!(nothing.week_numbers && nothing.show_cancelled_events && !nothing.start_on_today);
    assert!(nothing.show_hidden_calendar_targets && nothing.show_hidden_task_list_targets);
    assert_eq!(
        (nothing.time_step_minutes, nothing.refresh_minutes),
        (15, 5)
    );
    assert_eq!(nothing.language, LanguageChoice::System);

    let set = Settings::read(&holding(&[
        ("view.weekStart", "0"),
        ("view.weekNumbers", "false"),
        ("view.startOnToday", "true"),
        ("view.showCancelledEvents", "false"),
        ("pickers.showHiddenCalendarTargets", "false"),
        ("pickers.showHiddenTaskListTargets", "false"),
        ("editor.timeStepMinutes", "30"),
        ("sync.intervalMinutes", "60"),
        ("locale", "en"),
    ]));
    assert_eq!(set.week_starts_on, 0);
    assert!(!set.week_numbers && !set.show_cancelled_events && set.start_on_today);
    assert!(!set.show_hidden_calendar_targets && !set.show_hidden_task_list_targets);
    assert_eq!((set.time_step_minutes, set.refresh_minutes), (30, 60));
    assert_eq!(set.language, LanguageChoice::En);

    // What nobody can choose is as if nothing was set.
    let odd = Settings::read(&holding(&[
        ("view.weekStart", "7"),
        ("editor.timeStepMinutes", "7"),
        ("sync.intervalMinutes", "often"),
        ("locale", "fr"),
    ]));
    assert_eq!(odd, nothing);
}

#[test]
fn a_refresh_waits_at_least_a_minute_and_at_most_a_day() {
    assert_eq!(refresh_minutes(None), 5);
    assert_eq!(refresh_minutes(Some(" 30 ")), 30);
    assert_eq!(refresh_minutes(Some("0")), 1);
    assert_eq!(refresh_minutes(Some("100000")), 1440);
}

#[test]
fn a_list_has_its_own_and_for_the_rest_what_every_list_has() {
    for case in cases("effective") {
        let settings = Settings::read(&stored(&case["input"]["prefs"]));
        let list = settings.of_list(case["input"]["listId"].as_str().unwrap());
        let list = json!({
            "cascade": list.cascade,
            "autoDate": list.auto_date,
            "carryOverDefault": list.carry_over_default,
        });
        assert_eq!(list, case["expect"], "{}", case["name"]);
    }
}

#[test]
fn the_days_before_a_deadline_are_held_to_what_can_be_set() {
    for case in cases("countdownWrite") {
        let days = SettingChange::DeadlineCountdownDays(number(&case["input"]["value"]));
        let set = Settings::default().with(&days).deadline_countdown_days;
        assert_eq!(json!(set), case["expect"], "{}", case["name"]);
    }
}

#[test]
fn the_hours_shown_are_whole_or_half_ones_in_order() {
    for case in cases("dayWindowWrite") {
        let input = &case["input"];
        let hours = day_window_to_store(number(&input["start"]), number(&input["end"]));
        let hours = json!({
            "start": hours.start_min.to_string(),
            "end": hours.end_min.to_string(),
        });
        assert_eq!(hours, case["expect"], "{}", case["name"]);
    }
}

#[test]
fn every_day_window_edit_row_holds() {
    for case in cases("dayWindowEdit") {
        let input = &case["input"];
        let edge = match input["edge"].as_str() {
            Some("start") => DayWindowEdge::Start,
            Some("end") => DayWindowEdge::End,
            other => panic!("an edge, not {other:?}"),
        };
        let got = day_window_edit(
            number(&input["start"]),
            number(&input["end"]),
            edge,
            number(&input["value"]),
        );
        assert_eq!(
            json!({
                "start": got.start_min,
                "end": got.end_min,
                "moved": got.moved.map(|e| match e {
                    DayWindowEdge::Start => "start",
                    DayWindowEdge::End => "end",
                }),
            }),
            case["expect"],
            "{}",
            case["name"]
        );
    }
}

#[test]
fn the_hours_shown_are_written_so_that_they_read_in_order_on_the_way() {
    for case in cases("dayWindowWrites") {
        let input = &case["input"];
        let written = day_window_writes(
            input["storedStart"].as_str(),
            input["storedEnd"].as_str(),
            number(&input["start"]),
            number(&input["end"]),
        );
        let written = written.iter().map(|(key, text)| match *key {
            DAY_START_MIN => json!(["start", text]),
            _ => json!(["end", text]),
        });
        assert_eq!(
            json!(written.collect::<Vec<_>>()),
            case["expect"],
            "{}",
            case["name"]
        );
    }
}

#[test]
fn what_a_list_has_of_its_own_is_stored_in_its_place() {
    for case in cases("overrideUpdate") {
        let input = &case["input"];
        let mut stored = Stored::new();
        if let Some(text) = input["stored"].as_str() {
            stored.insert(LIST_OVERRIDES.into(), text.into());
        }
        let own = json!({ "listId": input["listId"], "own": input["override"] });
        for (key, text) in writes(&stored, &change("listOverride", own)) {
            stored.insert(key.into(), text);
        }
        let text = stored.get(LIST_OVERRIDES).map_or("{}", String::as_str);
        assert_eq!(json!(text), case["expect"], "{}", case["name"]);
    }
}

#[test]
fn a_list_that_keeps_its_finished_tasks_in_sight_is_named_until_it_does_not() {
    let shown = |list: &str, shown: bool| {
        let to = json!({ "listId": list, "shown": shown });
        change("finishedInCalendar", to)
    };
    let mut stored = holding(&[(FINISHED_IN_CALENDAR, r#"{"L2":true,"L1":false}"#)]);
    let mut set = |change: &SettingChange| {
        for (key, text) in writes(&stored, change) {
            stored.insert(key.into(), text);
        }
        stored[FINISHED_IN_CALENDAR].clone()
    };
    // Off as it was: nothing to write.
    assert_eq!(set(&shown("L1", false)), r#"{"L2":true,"L1":false}"#);
    assert_eq!(set(&shown("L1", true)), r#"{"L1":true,"L2":true}"#);
    assert_eq!(set(&shown("L2", false)), r#"{"L1":true}"#);
    assert_eq!(set(&shown("L1", false)), "{}");
    // No text the lists could be read from: none.
    let odd = Settings::read(&holding(&[(FINISHED_IN_CALENDAR, "[1]")]));
    assert!(odd.finished_in_calendar.is_empty());
}

/// One change of every setting, each to something else than what is the default.
fn one_of_each() -> Vec<SettingChange> {
    [
        ("cascadeEnabled", json!(false)),
        ("autoDate", json!(false)),
        ("autoSelfAssign", json!(false)),
        ("visualEffortSizing", json!(false)),
        ("priorityScale", json!("two")),
        ("remindUntimedToday", json!(false)),
        ("remindDeadlineArrived", json!(false)),
        ("remindDeadlineCountdown", json!(false)),
        ("deadlineCountdownDays", json!(7)),
        ("checkoffMode", json!("cycle")),
        ("carryOverDefault", json!("today")),
        ("dayStartTrigger", json!("06:00")),
        (
            "listOverride",
            json!({ "listId": "L1", "own": { "autoDate": true } }),
        ),
        (
            "finishedInCalendar",
            json!({ "listId": "L1", "shown": true }),
        ),
        ("dayViewMode", json!("list")),
        ("dayStartMin", json!(420)),
        ("dayEndMin", json!(1200)),
        ("weekStartsOn", json!(0)),
        ("weekNumbers", json!(false)),
        ("startOnToday", json!(true)),
        ("showCancelledEvents", json!(false)),
        ("showHiddenCalendarTargets", json!(false)),
        ("showHiddenTaskListTargets", json!(false)),
        ("timeStepMinutes", json!(5)),
        ("refreshMinutes", json!(60)),
        ("language", json!("de")),
    ]
    .map(|(set, to)| change(set, to))
    .to_vec()
}

#[test]
fn every_setting_is_stored_under_its_own_key_and_reads_back() {
    let changes = one_of_each();
    let mut stored = Stored::new();
    let mut settings = Settings::default();
    for change in &changes {
        settings = settings.with(change);
        let written = writes(&stored, change);
        assert_eq!(written.len(), 1, "{change:?}: {written:?}");
        for (key, text) in written {
            assert!(stored.insert(key.into(), text).is_none(), "{key} twice");
        }
        assert_eq!(Settings::read(&stored), settings, "{change:?}");
    }
    // Every key has its change, and what is set already is not written again.
    assert_eq!(stored.len(), SPELLED.len());
    for change in &changes {
        assert_eq!(writes(&stored, change), [], "{change:?}");
    }
}

#[test]
fn what_is_the_default_already_is_not_stored() {
    let nothing = Stored::new();
    assert_eq!(writes(&nothing, &change("weekNumbers", json!(true))), []);
    assert_eq!(writes(&nothing, &change("dayEndMin", json!(1440))), []);
    let empty = json!({ "listId": "L1", "own": {} });
    assert_eq!(writes(&nothing, &change("listOverride", empty)), []);
}

#[test]
fn what_cannot_be_set_leaves_everything_as_it_is() {
    let nothing = Stored::new();
    for change in [
        change("weekStartsOn", json!(7)),
        change("timeStepMinutes", json!(7)),
    ] {
        assert_eq!(Settings::default().with(&change), Settings::default());
        assert_eq!(writes(&nothing, &change), [], "{change:?}");
    }
    let odd = change("dayStartTrigger", json!("07:00"));
    assert_eq!(Settings::default().with(&odd).day_start_trigger, "00:00");
}

#[test]
fn an_end_of_the_hours_shown_that_moves_along_is_said() {
    let hours = Settings::default()
        .with(&change("dayStartMin", json!(420)))
        .with(&change("dayEndMin", json!(1080)));
    let said = |set: &str, to: u32| say("de", &hours.besides(&change(set, json!(to))));
    assert_eq!(said("dayStartMin", 480), "");
    assert_eq!(said("dayStartMin", 1200), "Endzeit auf 20:30 angepasst");
    assert_eq!(said("dayStartMin", 1410), "Endzeit auf 24:00 angepasst");
    assert_eq!(said("dayEndMin", 300), "Startzeit auf 04:30 angepasst");
    assert_eq!(
        say("de", &hours.besides(&change("weekNumbers", json!(false)))),
        ""
    );
}

#[test]
fn what_is_set_now_is_among_what_is_offered() {
    let offered = setting_choices(&Settings::default());
    assert_eq!(offered.countdown_days, [1, 2, 3, 5, 7, 14]);
    assert_eq!(offered.refresh_minutes, [1, 5, 15, 30, 60, 240]);

    let own = Settings::default()
        .with(&change("deadlineCountdownDays", json!(4)))
        .with(&change("refreshMinutes", json!(1000)));
    let offered = setting_choices(&own);
    assert_eq!(offered.countdown_days, [1, 2, 3, 4, 5, 7, 14]);
    assert_eq!(offered.refresh_minutes, [1, 5, 15, 30, 60, 240, 1000]);
}
