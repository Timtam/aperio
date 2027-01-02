use chrono::Duration;
use serde_json::json;

use super::*;
use crate::message::spoken::say;
use crate::series_fixture::{at, text, texts, ID};

const BERLIN: &str = "Europe/Berlin";
const NEW_YORK: &str = "America/New_York";

/// Ten Mondays of half an hour from 3 August 2026, 10:00 in Berlin.
fn mondays() -> Event {
    let start = at("2026-08-03 08:00");
    let event = json!({
        "id": ID, "calendar_id": "c1", "title": "Standup", "etag": "new",
        "start": start, "end": start + Duration::minutes(30), "all_day": false,
        "tzid": BERLIN, "end_tzid": BERLIN,
        "recurrence": { "rrule": "FREQ=WEEKLY;COUNT=10", "exceptions": [] },
        "reminders": [], "attendees": [],
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
    });
    serde_json::from_value(event).unwrap()
}

/// The occurrence of `series` at `slot`, as a view shows it.
fn date(series: &Event, slot: &str) -> Event {
    let start = at(slot);
    Event {
        start,
        end: start + (series.end - series.start),
        etag: Some("old".into()),
        ..series.clone()
    }
}

/// The row its provider keeps for the occurrence at `slot`, an hour later.
fn moved(slot: &str) -> Event {
    let start = at(slot) + Duration::hours(1);
    Event {
        id: override_id(ID, at(slot)),
        start,
        end: start + Duration::minutes(30),
        recurrence: None,
        ..mondays()
    }
}

fn deleted(slot: &str) -> Event {
    Event {
        cancelled: true,
        ..moved(slot)
    }
}

/// `event` in its editor, nothing changed yet.
fn untouched(event: &Event) -> EditedEvent {
    let text = |it: &Option<String>| it.clone().unwrap_or_default();
    EditedEvent {
        calendar_id: event.calendar_id.clone(),
        title: event.title.clone(),
        location: text(&event.location),
        description: text(&event.description),
        start: event.start,
        end: event.end,
        all_day: event.all_day,
        tzid: event.tzid.clone(),
        end_tzid: event.end_tzid.clone(),
        typed_in: event.tzid.clone(),
        repeat: EditedRepeat {
            rrule: rule_of(event).map(str::to_owned),
            ..EditedRepeat::default()
        },
        color_label: event.color_label.clone(),
        reminders: event.reminders.clone(),
        attendees: event.attendees.clone(),
        notify: true,
        by_file: event.invites_by_file,
    }
}

fn at_time(edited: EditedEvent, start: &str) -> EditedEvent {
    let length = edited.end - edited.start;
    let start = at(start);
    EditedEvent {
        start,
        end: start + length,
        ..edited
    }
}

/// `edited` on the row `shown`, on a device in Berlin.
fn on<'a>(edited: &'a EditedEvent, shown: &'a Event, slot: Option<&str>) -> Editing<'a> {
    Editing {
        edited,
        shown,
        slot: slot.map(at),
        invites: false,
        ends_by_date: false,
        device: Zone::named(BERLIN).unwrap(),
    }
}

/// When `event` starts, its rule, and what is deleted of it.
fn repeats(event: &Event) -> (String, String, Vec<String>) {
    let EventRecurrence {
        rrule, exceptions, ..
    } = event.recurrence.clone().expect("it repeats");
    (text(event.start), rrule, texts(&exceptions))
}

/// Where its changed occurrences go with `saved`.
fn places(saved: &Rewritten) -> Vec<String> {
    let moved = saved.moved.iter();
    let moved = moved.map(|it| format!("{} -> {}", text(it.from), text(it.to)));
    moved.collect()
}

fn planned(series: &Event, rows: &[Event], cut: &str) -> SeriesSplitPlan {
    let rows: Vec<_> = rows.iter().map(Row::from).collect();
    let device = Zone::named(BERLIN).unwrap();
    plan_series_split(&series.into(), at(cut), &rows, device).unwrap()
}

#[test]
fn an_occurrence_alone_is_what_the_editor_says() {
    let series = Event {
        color_hex: Some("#112233".into()),
        ..mondays()
    };
    let shown = date(&series, "2026-08-10 08:00");
    let edited = EditedEvent {
        title: "  Planung ".into(),
        location: "  ".into(),
        description: " mit Kaffee ".into(),
        ..at_time(untouched(&shown), "2026-08-11 12:00")
    };
    let event = on(&edited, &shown, Some("2026-08-10 08:00")).occurrence();
    assert_eq!(event.title, "Planung");
    assert_eq!(event.location, None);
    assert_eq!(event.description.as_deref(), Some("mit Kaffee"));
    assert_eq!(text(event.start), "2026-08-11 12:00");
    assert_eq!(event.recurrence, None);
    assert_eq!(event.color_hex.as_deref(), Some("#112233"));

    // Another label brings its own colour.
    let edited = EditedEvent {
        color_label: Some(ColorLabelId("red".into())),
        ..edited
    };
    let event = on(&edited, &shown, Some("2026-08-10 08:00")).occurrence();
    assert_eq!(event.color_hex, None);
}

#[test]
fn a_new_title_moves_nothing_of_the_series() {
    let mut series = mondays();
    series.recurrence.as_mut().unwrap().exceptions = vec![at("2026-08-17 08:00")];
    let shown = date(&series, "2026-08-24 08:00");
    let edited = EditedEvent {
        title: "Planung".into(),
        ..untouched(&shown)
    };
    let saved = on(&edited, &shown, Some("2026-08-24 08:00"));
    let saved = saved.whole(&series, &[]).unwrap();
    assert_eq!(saved.event.title, "Planung");
    assert_eq!(repeats(&saved.event), repeats(&series));
    assert_eq!(saved.moved, []);
}

/// What somebody else changed since the view was read is not undone by a save that did not
/// touch it, and what both changed is seen.
#[test]
fn what_you_left_alone_is_what_the_series_has_by_now() {
    let series = Event {
        title: "Neuer Titel".into(),
        location: Some("Raum 2".into()),
        attendees: vec!["Ada@Example.org".into()],
        ..mondays()
    };
    let shown = Event {
        title: "Standup".into(),
        location: Some("Raum 1".into()),
        attendees: vec!["ada@example.org".into()],
        ..date(&series, "2026-08-10 08:00")
    };
    let edited = EditedEvent {
        location: "Raum 3".into(),
        ..untouched(&shown)
    };
    let editing = on(&edited, &shown, Some("2026-08-10 08:00"));
    let Rewritten { event, opened, .. } = editing.whole(&series, &[]).unwrap();
    assert_eq!(event.title, "Neuer Titel");
    assert_eq!(opened.title, "Neuer Titel");
    assert_eq!(event.location.as_deref(), Some("Raum 3"));
    assert_eq!(opened.location.as_deref(), Some("Raum 1"));
    assert_eq!(event.attendees, series.attendees);
    assert_eq!(event.etag.as_deref(), Some("old"));
    assert_eq!(opened.etag.as_deref(), Some("old"));

    // A changed occurrence has texts of its own: those of its editor are meant.
    let shown = Event {
        title: "Ausnahme".into(),
        ..moved("2026-08-10 08:00")
    };
    let mut edited = untouched(&shown);
    edited.repeat.rrule = rule_of(&series).map(str::to_owned);
    let editing = on(&edited, &shown, Some("2026-08-10 08:00"));
    let saved = editing.whole(&series, &[]).unwrap();
    assert_eq!(saved.event.title, "Ausnahme");
    assert_eq!(saved.event.etag.as_deref(), Some("new"));
}

#[test]
fn a_series_moves_with_the_date_of_the_occurrence_that_was_edited() {
    let series = mondays();
    let rows = [moved("2026-08-17 08:00"), deleted("2026-08-31 08:00")];
    let shown = date(&series, "2026-08-24 08:00");
    // From Monday to Wednesday, an hour later.
    let edited = at_time(untouched(&shown), "2026-08-26 09:00");
    let editing = on(&edited, &shown, Some("2026-08-24 08:00"));
    let saved = editing.whole(&series, &rows).unwrap();
    let (start, rrule, gone) = repeats(&saved.event);
    assert_eq!(start, "2026-08-05 09:00");
    assert_eq!(rrule, "FREQ=WEEKLY;COUNT=10");
    assert_eq!(gone, ["2026-09-02 09:00"]);
    assert_eq!(saved.opened.start, series.start);
}

/// Begun on a Monday, repeated on Wednesdays, and the Monday is deleted: other apps would
/// show it again on its new day.
#[test]
fn a_first_date_beside_its_rule_stays_deleted() {
    let begun = "2026-08-03 08:00";
    for (as_row, calendar) in [(false, "c1"), (true, "c1"), (false, "c2")] {
        let mut series = mondays();
        let repeat = series.recurrence.as_mut().unwrap();
        repeat.rrule = "FREQ=WEEKLY;BYDAY=WE".into();
        let rows = if as_row {
            vec![deleted(begun)]
        } else {
            repeat.exceptions = vec![at(begun)];
            Vec::new()
        };
        let slot = "2026-08-05 08:00";
        let shown = date(&series, slot);
        let edited = EditedEvent {
            calendar_id: calendar.into(),
            ..at_time(untouched(&shown), "2026-08-06 08:00")
        };
        let saved = on(&edited, &shown, Some(slot)).whole(&series, &rows);
        let (start, rrule, gone) = repeats(&saved.unwrap().event);
        assert_eq!(start, "2026-08-04 08:00");
        assert_eq!(rrule, "FREQ=WEEKLY;BYDAY=TH");
        assert_eq!(gone, ["2026-08-04 08:00"], "{as_row} {calendar}");
    }
}

#[test]
fn a_rule_that_cannot_move_is_refused_in_words() {
    let mut series = mondays();
    series.recurrence.as_mut().unwrap().rrule = "FREQ=MONTHLY;BYDAY=1MO".into();
    let edited = at_time(untouched(&series), "2026-08-05 08:00");
    let refused = on(&edited, &series, None).whole(&series, &[]).unwrap_err();
    let said = say("de", &refused.into());
    assert!(
        said.starts_with("„Standup\" lässt sich als ganze Serie nicht"),
        "{said}"
    );

    let slot = "2026-09-07 08:00";
    let shown = date(&series, slot);
    let edited = at_time(untouched(&shown), "2026-09-09 08:00");
    let plan = planned(&series, &[], slot);
    let cut = Cut {
        series: &series,
        rows: &[],
        at: at(slot),
        plan: &plan,
    };
    let refused = on(&edited, &shown, Some(slot)).rest(&cut).unwrap_err();
    let said = say("de", &refused.into());
    assert!(
        said.starts_with("„Standup\" lässt sich ab hier nicht"),
        "{said}"
    );
}

#[test]
fn in_another_calendar_a_series_has_its_real_deletions() {
    let mut series = mondays();
    // As Exchange lists them: both the changed and the deleted one.
    let exceptions = vec![at("2026-08-17 08:00"), at("2026-08-31 08:00")];
    series.recurrence.as_mut().unwrap().exceptions = exceptions;
    let rows = [moved("2026-08-17 08:00")];
    let there = |edited| EditedEvent {
        calendar_id: "c2".into(),
        ..edited
    };
    let edited = there(untouched(&series));
    let saved = on(&edited, &series, None).whole(&series, &rows).unwrap();
    assert_eq!(saved.event.calendar_id, "c2");
    assert_eq!(repeats(&saved.event).2, ["2026-08-31 08:00"]);
    assert_eq!(saved.opened.calendar_id, "c1");
    // At another time of day as well.
    let edited = there(at_time(untouched(&series), "2026-08-03 10:00"));
    let saved = on(&edited, &series, None).whole(&series, &rows).unwrap();
    assert_eq!(repeats(&saved.event).2, ["2026-08-31 10:00"]);
}

#[test]
fn the_rest_of_a_series_is_one_of_its_own() {
    let series = Event {
        organizer: Some("chef@firma.de".into()),
        ..mondays()
    };
    let rows = [deleted("2026-08-31 08:00")];
    let slot = "2026-08-24 08:00";
    let plan = planned(&series, &rows, slot);
    let cut = Cut {
        series: &series,
        rows: &rows,
        at: at(slot),
        plan: &plan,
    };
    let shown = date(&series, slot);
    let edited = at_time(untouched(&shown), "2026-08-25 08:00");
    let rest = on(&edited, &shown, Some(slot)).rest(&cut).unwrap();
    let (start, rrule, gone) = repeats(&rest);
    assert_eq!(start, "2026-08-25 08:00");
    assert_eq!(rrule, "FREQ=WEEKLY;COUNT=7");
    assert_eq!(gone, ["2026-09-01 08:00"]);
    assert_eq!(rest.organizer, series.organizer);

    // A rule that was set counts from the first of the series, as the field showed it (121).
    let mut edited = untouched(&shown);
    edited.repeat.rrule = Some("FREQ=WEEKLY;COUNT=5".into());
    edited.repeat.set = Some(RuleSet {
        at: shown.start,
        all_day: false,
    });
    let rest = on(&edited, &shown, Some(slot)).rest(&cut).unwrap();
    assert_eq!(repeats(&rest).1, "FREQ=WEEKLY;COUNT=2");
    // And one that was cleared leaves a single event.
    edited.repeat.rrule = None;
    let rest = on(&edited, &shown, Some(slot)).rest(&cut).unwrap();
    assert_eq!(rest.recurrence, None);
}

#[test]
fn from_its_first_occurrence_on_it_is_the_whole_series() {
    // The first two are deleted, so the third is the first one anybody sees.
    let series = mondays();
    let rows = [deleted("2026-08-03 08:00"), deleted("2026-08-10 08:00")];
    let slot = "2026-08-17 08:00";
    let plan = planned(&series, &rows, slot);
    assert_eq!(plan.kind, SplitKind::Whole);
    let cut = Cut {
        series: &series,
        rows: &rows,
        at: at(slot),
        plan: &plan,
    };
    let shown = date(&series, slot);
    let edited = at_time(untouched(&shown), "2026-08-18 08:00");
    let saved = on(&edited, &shown, Some(slot))
        .from_its_first(&cut)
        .unwrap();
    let (start, rrule, gone) = repeats(&saved.event);
    assert_eq!(start, "2026-08-18 08:00");
    assert_eq!(rrule, "FREQ=WEEKLY;COUNT=8");
    assert_eq!(gone, [""; 0]);
    assert_eq!(text(saved.was.start), slot);
    assert_eq!(saved.opened.start, series.start);
    assert_eq!(saved.event.id, ID);
}

/// From Berlin to New York, where it stays at ten o'clock: six hours later.
fn to_new_york(edited: EditedEvent, series: &Event, start: &str) -> EditedEvent {
    let stored = series.recurrence.clone().unwrap();
    let there = |slot: &DateTime<Utc>| *slot + Duration::hours(6);
    EditedEvent {
        tzid: Some(NEW_YORK.into()),
        end_tzid: Some(NEW_YORK.into()),
        typed_in: Some(NEW_YORK.into()),
        repeat: EditedRepeat {
            rrule: Some(stored.rrule.clone()),
            exceptions: Some(stored.exceptions.iter().map(there).collect()),
            clock: Some(PickedZone {
                tzid: Some(NEW_YORK.into()),
            }),
            answer: Some(ZoneAnswer {
                series: TailZoneAnswer {
                    start: at(start),
                    rrule: stored.rrule,
                    moved_minutes: 0,
                },
                exceptions: stored.exceptions.iter().map(there).collect(),
            }),
            occurrence_start: Some(edited.start + Duration::hours(6)),
            set: Some(RuleSet {
                at: at(start),
                all_day: false,
            }),
        },
        start: edited.start + Duration::hours(6),
        end: edited.end + Duration::hours(6),
        ..edited
    }
}

#[test]
fn a_series_goes_to_its_new_zone_once() {
    let mut series = mondays();
    series.recurrence.as_mut().unwrap().exceptions = vec![at("2026-08-31 08:00")];
    let shown = date(&series, "2026-08-24 08:00");
    let edited = to_new_york(untouched(&shown), &series, "2026-08-03 14:00");
    let editing = on(&edited, &shown, Some("2026-08-24 08:00"));
    let saved = editing.whole(&series, &[]).unwrap();
    let (start, rrule, gone) = repeats(&saved.event);
    assert_eq!(start, "2026-08-03 14:00");
    assert_eq!(rrule, "FREQ=WEEKLY;COUNT=10");
    assert_eq!(gone, ["2026-08-31 14:00"]);
    assert_eq!(saved.event.tzid.as_deref(), Some(NEW_YORK));
    assert_eq!(saved.moved, []);
    let rows = [moved("2026-08-17 08:00")];
    let saved = editing.whole(&series, &rows).unwrap();
    assert_eq!(places(&saved), ["2026-08-17 08:00 -> 2026-08-17 14:00"]);

    // And to a Tuesday after that. Its changed occurrence is none of its deletions.
    let edited = EditedEvent {
        start: edited.start + Duration::days(1),
        end: edited.end + Duration::days(1),
        ..edited
    };
    let rows = [moved("2026-08-17 08:00")];
    let editing = on(&edited, &shown, Some("2026-08-24 08:00"));
    let saved = editing.whole(&series, &rows).unwrap();
    let (start, _, gone) = repeats(&saved.event);
    assert_eq!(start, "2026-08-04 14:00");
    assert_eq!(gone, ["2026-09-01 14:00"]);
    assert_eq!(places(&saved), ["2026-08-17 08:00 -> 2026-08-18 14:00"]);
}

/// Its provider keeps one under a slot before the first, which the series has no longer.
#[test]
fn a_series_moves_with_what_was_changed_of_it() {
    let mut series = mondays();
    series.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=MO".into();
    let edited = EditedEvent {
        start: series.start + Duration::days(1),
        end: series.end + Duration::days(1),
        ..untouched(&series)
    };
    let rows = ["2026-07-27 08:00", "2026-08-17 08:00", "2026-08-24 08:00"];
    let mut rows = rows.map(moved);
    rows[2].cancelled = true;
    let saved = on(&edited, &series, None).whole(&series, &rows).unwrap();
    let (start, rrule, gone) = repeats(&saved.event);
    assert_eq!(
        (start.as_str(), rrule.as_str()),
        ("2026-08-04 08:00", "FREQ=WEEKLY;BYDAY=TU")
    );
    assert_eq!(gone, ["2026-08-25 08:00"]);
    let along = [
        "2026-08-17 08:00 -> 2026-08-18 08:00",
        "2026-08-24 08:00 -> 2026-08-25 08:00",
    ];
    assert_eq!(places(&saved), along);

    let elsewhere = EditedEvent {
        calendar_id: "c2".into(),
        ..edited
    };
    let saved = on(&elsewhere, &series, None).whole(&series, &rows);
    assert_eq!(saved.unwrap().moved, []);
}

/// On its days in summer and in winter.
#[test]
fn a_series_made_all_day_after_a_new_zone_keeps_its_deletions() {
    let mut series = mondays();
    series.recurrence = Some(EventRecurrence::new(
        "FREQ=WEEKLY".into(),
        vec![at("2026-08-31 08:00"), at("2026-12-07 09:00")],
    ));
    let edited = EditedEvent {
        all_day: true,
        tzid: None,
        end_tzid: None,
        start: at("2026-08-02 22:00"),
        end: at("2026-08-03 22:00"),
        ..to_new_york(untouched(&series), &series, "2026-08-03 14:00")
    };
    let saved = on(&edited, &series, None).whole(&series, &[]).unwrap();
    let (start, _, gone) = repeats(&saved.event);
    assert_eq!(start, "2026-08-02 22:00");
    assert_eq!(gone, ["2026-08-30 22:00", "2026-12-06 23:00"]);
}

#[test]
fn the_rest_goes_to_its_new_zone_alone() {
    let series = mondays();
    let slot = "2026-08-24 08:00";
    let plan = planned(&series, &[], slot);
    let cut = Cut {
        series: &series,
        rows: &[],
        at: at(slot),
        plan: &plan,
    };
    let shown = date(&series, slot);
    let edited = to_new_york(untouched(&shown), &series, "2026-08-24 14:00");
    let rest = on(&edited, &shown, Some(slot)).rest(&cut).unwrap();
    let (start, rrule, _) = repeats(&rest);
    assert_eq!(start, "2026-08-24 14:00");
    assert_eq!(rrule, "FREQ=WEEKLY;COUNT=7");
    assert_eq!(rest.tzid.as_deref(), Some(NEW_YORK));
}

#[test]
fn a_repeat_that_was_just_switched_on_ends_through_the_day_typed() {
    let single = Event {
        recurrence: None,
        ..mondays()
    };
    let mut edited = untouched(&single);
    edited.repeat.rrule = Some("FREQ=DAILY;UNTIL=20260810T235959Z".into());
    let saved = on(&edited, &single, None).whole(&single, &[]).unwrap();
    let rrule = saved.event.recurrence.unwrap().rrule;
    let end = settled_end(
        "FREQ=DAILY;UNTIL=20260810T235959Z",
        single.start,
        false,
        Some(BERLIN),
    );
    assert_eq!(rrule, end);

    // 20:00 in New York, where the occurrence of 10 August is at midnight in UTC: read on
    // that clock, the text of the day would leave it out.
    let start = at("2026-08-04 00:00");
    let settled = |rule: &str| settled_end(rule, start, false, Some(NEW_YORK));
    let days = "FREQ=DAILY;UNTIL=20260810T235959Z";
    assert_eq!(settled(days), "FREQ=DAILY;UNTIL=20260811T035959Z");
    // The end of one that repeats by the hour is a moment, and so is one with another time.
    for kept in [
        "FREQ=HOURLY;UNTIL=20260810T235959Z",
        "FREQ=DAILY;UNTIL=20260810T080000Z",
        "FREQ=DAILY;COUNT=3",
    ] {
        assert_eq!(settled(kept), kept);
    }
    assert_eq!(settled_end(days, start, true, None), days);
}

/// Which occurrences it has is not known here, but each of its deletions goes along.
#[test]
fn a_rule_nobody_can_read_loses_no_deletion() {
    let mut series = mondays();
    let gone = ["2026-08-10 08:00", "2026-10-26 09:00"];
    series.recurrence = Some(EventRecurrence::new(
        "RSCALE=GREGORIAN;FREQ=WEEKLY;BYDAY=MO".into(),
        gone.map(at).to_vec(),
    ));
    let edited = at_time(untouched(&series), "2026-08-03 09:00");
    let saved = on(&edited, &series, None).whole(&series, &[]).unwrap();
    let later = ["2026-08-10 09:00", "2026-10-26 10:00"];
    assert_eq!(repeats(&saved.event).2, later);

    let first = "2026-08-03 08:00";
    let shown = date(&series, first);
    let edited = at_time(untouched(&shown), "2026-08-03 09:00");
    let plan = planned(&series, &[], first);
    let cut = Cut {
        series: &series,
        rows: &[],
        at: at(first),
        plan: &plan,
    };
    let editing = on(&edited, &shown, Some(first));
    let saved = editing.from_its_first(&cut).unwrap();
    assert_eq!(repeats(&saved.event).2, later);
}

/// One its provider keeps as a cancelled row, and does not name among the exceptions.
#[test]
fn a_rule_nobody_can_read_loses_no_cancelled_row() {
    let mut series = mondays();
    series.recurrence = Some(EventRecurrence::new(
        "RSCALE=GREGORIAN;FREQ=WEEKLY;BYDAY=MO".into(),
        vec![at("2026-08-24 08:00")],
    ));
    let rows = [deleted("2026-08-10 08:00")];
    let edited = at_time(untouched(&series), "2026-08-03 09:00");
    let saved = on(&edited, &series, None).whole(&series, &rows).unwrap();
    let later = ["2026-08-10 09:00", "2026-08-24 09:00"];
    assert_eq!(repeats(&saved.event).2, later);
}

/// At the last Monday on its own clock, which eight o'clock in Berlin would leave out.
#[test]
fn a_series_of_days_that_gets_a_time_ends_at_the_last_of_them() {
    let days = Event {
        start: at("2026-08-02 22:00"),
        end: at("2026-08-03 22:00"),
        all_day: true,
        tzid: None,
        end_tzid: None,
        recurrence: Some(EventRecurrence::new(
            "FREQ=WEEKLY;BYDAY=MO;UNTIL=20270614".into(),
            Vec::new(),
        )),
        ..mondays()
    };
    let edited = EditedEvent {
        all_day: false,
        start: at("2026-08-03 08:00"),
        end: at("2026-08-03 09:00"),
        ..untouched(&days)
    };
    let saved = on(&edited, &days, None).whole(&days, &[]).unwrap();
    let (_, rrule, _) = repeats(&saved.event);
    assert_eq!(rrule, "FREQ=WEEKLY;BYDAY=MO;UNTIL=20270614T080000Z");
}

#[test]
fn it_stands_where_it_was_whichever_midnight_names_its_day() {
    let days = |start: &str| Event {
        start: at(start),
        end: at(start) + Duration::days(1),
        all_day: true,
        tzid: None,
        end_tzid: None,
        ..mondays()
    };
    let was = days("2026-08-03 00:00");
    assert!(stands_where_it_was(&was, &days("2026-08-02 22:00")));
    assert!(!stands_where_it_was(&was, &days("2026-08-04 00:00")));
    let timed = mondays();
    assert!(stands_where_it_was(&timed, &timed));
    let elsewhere = Event {
        end_tzid: Some(NEW_YORK.into()),
        ..timed.clone()
    };
    assert!(!stands_where_it_was(&timed, &elsewhere));
}
