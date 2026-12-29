use super::*;

use serde_json::json;

use crate::{Calendar, EventGroupMember};

const ROOM: &str = "https://example.webex.com/meet/j.doe";

pub(crate) fn at(text: &str) -> DateTime<Utc> {
    text.parse().expect("an instant")
}

/// An event of an hour.
pub(crate) fn event(id: &str, calendar: &str, start: &str) -> Event {
    let start = at(start);
    serde_json::from_value(json!({
        "id": id,
        "calendar_id": calendar,
        "title": id,
        "description": null,
        "location": null,
        "start": start,
        "end": start + chrono::Duration::hours(1),
        "all_day": false,
        "recurrence": null,
        "reminders": [],
        "attendees": [],
        "color_label": null,
        "etag": null,
        "created_at": start,
        "updated_at": start,
    }))
    .expect("an event")
}

pub(crate) fn repeating(mut event: Event, rrule: &str) -> Event {
    event.recurrence = Some(crate::EventRecurrence {
        rrule: rrule.to_owned(),
        exceptions: Vec::new(),
    });
    event
}

fn at_link(mut event: Event, link: &str) -> Event {
    event.location = Some(link.to_owned());
    event
}

pub(crate) fn group(id: &str, members: &[(&str, &str)]) -> EventGroup {
    let member = |(calendar, event): &(&str, &str)| EventGroupMember {
        calendar_id: (*calendar).to_owned(),
        event_id: (*event).to_owned(),
        title: String::new(),
        starts_at: String::new(),
        added_at: String::new(),
    };
    EventGroup {
        id: id.to_owned(),
        created_at: String::new(),
        updated_at: String::new(),
        members: members.iter().map(member).collect(),
    }
}

/// The week from Monday 8 June 2026 in Berlin.
pub(crate) fn week(events: Vec<Event>) -> EventsInView {
    EventsInView::of(
        events,
        Zone::named("Europe/Berlin").expect("tzdata knows it"),
        at("2026-06-07T22:00:00Z"),
        at("2026-06-14T21:59:59.999Z"),
    )
}

/// Each day with the ids of its rows.
fn days(window: &CalendarWindow) -> Vec<(String, Vec<&str>)> {
    let id = |row: &DayRow| window.events[window.shown[row.shown].event].id.as_str();
    window
        .days
        .iter()
        .map(|day| (day.day.to_string(), day.rows.iter().map(id).collect()))
        .collect()
}

fn day<'a>(text: &str, ids: &[&'a str]) -> (String, Vec<&'a str>) {
    (text.to_owned(), ids.to_vec())
}

#[test]
fn a_series_stands_on_each_of_its_days_and_crosses_once() {
    let daily = repeating(
        event("daily", "work", "2026-06-01T07:00:00Z"),
        "FREQ=DAILY;COUNT=9",
    );
    let window = week(vec![event("lunch", "home", "2026-06-08T10:00:00Z"), daily])
        .with_groups(Vec::new(), None);
    assert_eq!(
        days(&window),
        [
            day("2026-06-08", &["daily", "lunch"]),
            day("2026-06-09", &["daily"]),
        ],
    );
    assert_eq!(window.events.len(), 2);
    let row = &window.days[0].rows[0];
    assert_eq!((row.from_minute, row.to_minute), (9 * 60, 10 * 60));
    assert_eq!(row.day_of_event, None);
}

#[test]
fn an_event_of_several_days_stands_on_those_in_view() {
    let mut vacation = event("vacation", "home", "2026-06-05T22:00:00Z");
    vacation.end = at("2026-06-09T22:00:00Z");
    vacation.all_day = true;
    let window = week(vec![vacation]).with_groups(Vec::new(), None);
    assert_eq!(
        days(&window),
        [
            day("2026-06-08", &["vacation"]),
            day("2026-06-09", &["vacation"]),
        ],
    );
    let which = window.days[0].rows[0].day_of_event;
    assert_eq!(which, Some(DayOfEvent { day: 3, of: 4 }));
    // All its days, for a bar that shows where it goes on.
    let all = window.shown[0].days;
    assert_eq!(all.first.to_string(), "2026-06-06");
    assert_eq!(all.last.to_string(), "2026-06-09");
}

/// The shift of Sunday night ends on Monday, the first day in view.
#[test]
fn an_occurrence_that_began_before_runs_into_the_view() {
    let mut shift = event("shift", "work", "2026-06-06T20:00:00Z");
    shift.end = at("2026-06-07T04:00:00Z");
    let shift = repeating(shift, "FREQ=DAILY;COUNT=2");
    let window = week(vec![shift]).with_groups(Vec::new(), None);
    assert_eq!(days(&window), [day("2026-06-08", &["shift"])]);
    let row = &window.days[0].rows[0];
    assert_eq!((row.from_minute, row.to_minute), (0, 6 * 60));
    assert_eq!(row.day_of_event, Some(DayOfEvent { day: 2, of: 2 }));
}

/// A read may hand over more than was asked for: a series without an
/// occurrence here, an event of the week before.
#[test]
fn what_shows_nothing_here_does_not_cross() {
    let over = repeating(
        event("over", "work", "2026-05-01T07:00:00Z"),
        "FREQ=DAILY;COUNT=2",
    );
    let before = event("before", "work", "2026-06-05T07:00:00Z");
    let here = event("here", "work", "2026-06-10T07:00:00Z");
    let view = week(vec![over, before, here]);
    assert_eq!(view.members(), [("work".to_owned(), "here".to_owned())]);
    let window = view.with_groups(Vec::new(), None);
    assert_eq!(days(&window), [day("2026-06-10", &["here"])]);
    assert_eq!((window.events.len(), window.shown.len()), (1, 1));
}

#[test]
fn the_copies_of_an_appointment_are_one_row_a_day() {
    let rule = "FREQ=DAILY;COUNT=2";
    let window = week(vec![
        repeating(event("a", "work", "2026-06-08T07:00:00Z"), rule),
        repeating(event("b", "home", "2026-06-08T07:00:00Z"), rule),
    ])
    .with_groups(
        vec![group("g", &[("work", "a"), ("home", "b"), ("off", "c")])],
        None,
    );
    assert_eq!(
        days(&window),
        [day("2026-06-08", &["a"]), day("2026-06-09", &["a"])],
    );
    let row = &window.days[1].rows[0];
    assert_eq!(row.group_id.as_deref(), Some("g"));
    assert_eq!(row.other_members, 2);
    assert_eq!(row.calendar_ids, ["work", "home", "off"]);
    assert!(!row.diverged);
}

#[test]
fn copies_that_disagree_keep_a_row_each() {
    let window = week(vec![
        event("a", "work", "2026-06-08T07:00:00Z"),
        event("b", "home", "2026-06-08T08:00:00Z"),
    ])
    .with_groups(vec![group("g", &[("work", "a"), ("home", "b")])], None);
    assert_eq!(days(&window), [day("2026-06-08", &["a", "b"])]);
    assert!(window.days[0].rows.iter().all(|row| row.diverged));
}

/// By event, not by row: each of a series' days offers the same.
#[test]
fn each_event_in_view_says_what_its_row_offers() {
    use crate::row_offers::EventOffer;

    let feed: Calendar = serde_json::from_value(json!({
        "id": "feed", "name": "Feed", "color": null, "read_only": true, "default_sound": null
    }))
    .unwrap();
    let daily = event("a", "work", "2026-06-08T07:00:00Z");
    let window = week(vec![
        repeating(daily, "FREQ=DAILY;COUNT=3"),
        event("holiday", "feed", "2026-06-09T07:00:00Z"),
    ])
    .with_groups(vec![group("g", &[("work", "a"), ("off", "c")])], None);
    assert!(window.offers.is_empty());
    let window = window.with_offers([ListedCalendar {
        calendar: &feed,
        is_birthdays: false,
    }]);
    let firsts: Vec<_> = window.offers.iter().map(|offers| offers.can[0]).collect();
    assert_eq!(firsts, [EventOffer::Edit, EventOffer::View]);
    let of = |offer| {
        window
            .offers
            .iter()
            .map(move |offers| offers.can.contains(&offer))
    };
    assert!(of(EventOffer::ManageGroup).eq([true, false]));
    assert!(of(EventOffer::Group).eq([false, true]));
}

/// The appointment on Thursday uses the same room; Tuesday's meeting has no
/// entry of its own there.
#[test]
fn a_meeting_leaves_only_the_day_its_appointment_stands_on() {
    let window = week(vec![
        at_link(event("tue", "acc::meetings", "2026-06-09T07:00:00Z"), ROOM),
        at_link(event("thu", "acc::meetings", "2026-06-11T07:00:00Z"), ROOM),
        at_link(event("entry", "work", "2026-06-11T07:00:00Z"), ROOM),
    ])
    .with_groups(Vec::new(), None);
    assert_eq!(
        days(&window),
        [day("2026-06-09", &["tue"]), day("2026-06-11", &["entry"])],
    );
}

#[test]
fn a_grouped_meeting_is_counted_by_the_row_of_its_appointment() {
    let events = || {
        vec![
            at_link(event("m", "acc::meetings", "2026-06-11T07:00:00Z"), ROOM),
            at_link(event("entry", "work", "2026-06-11T07:00:00Z"), ROOM),
        ]
    };
    let ids = |pairs: Vec<(&Event, &Event)>| {
        pairs
            .iter()
            .map(|(meeting, event)| (meeting.id.clone(), event.id.clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(week(events()).meetings_to_group(&[], &[])),
        [("m".to_owned(), "entry".to_owned())],
    );
    let groups = vec![group("g", &[("acc::meetings", "m"), ("work", "entry")])];
    assert!(week(events()).meetings_to_group(&groups, &[]).is_empty());
    let window = week(events()).with_groups(groups, None);
    assert_eq!(days(&window), [day("2026-06-11", &["entry"])]);
    assert_eq!(window.days[0].rows[0].other_members, 1);
}

/// A group is made of whole series, so the meeting of one of its days is not
/// grouped with it, whichever row is read first.
#[test]
fn a_changed_occurrence_is_no_appointment_of_its_own() {
    let slot = "2026-06-11T07:00:00Z";
    let id = crate::override_id("series", at(slot));
    let changed = at_link(event(&id, "work", slot), ROOM);
    let series = repeating(
        event("series", "work", "2026-06-10T07:00:00Z"),
        "FREQ=DAILY",
    );
    let view = week(vec![
        changed,
        at_link(series, ROOM),
        at_link(event("m", "acc::meetings", slot), ROOM),
    ]);
    assert!(view.meetings_to_group(&[], &[]).is_empty());
}

/// Two that look alike are offered on their day, but not where somebody said they are two,
/// nor where nobody knows whether somebody did.
#[test]
fn two_that_look_alike_are_named_on_their_day() {
    let view = || {
        let copies = [("a", "work"), ("b", "home")].map(|(id, calendar)| {
            let mut copy = event(id, calendar, "2026-06-08T07:00:00Z");
            copy.title = "Standup".into();
            repeating(copy, "FREQ=DAILY;COUNT=2")
        });
        let mut events = vec![event("early", "work", "2026-06-08T06:00:00Z")];
        events.extend(copies);
        week(events)
    };
    let pairs = |groups, declines: Option<&[SuggestionDecline]>| {
        let window = view().with_groups(groups, declines);
        let named = |at: usize| window.events[window.shown[at].event].id.clone();
        let days = window.days.iter();
        let pairs = days.map(|day| day.look_alike.map(|(one, two)| [named(one), named(two)]));
        pairs.collect::<Vec<_>>()
    };
    let both = Some(["a".to_owned(), "b".to_owned()]);
    assert_eq!(pairs(Vec::new(), Some(&[])), [both.clone(), both]);
    assert_eq!(pairs(Vec::new(), None), [None, None]);
    let declined = SuggestionDecline::new(("home", "b"), ("work", "a"), "2026-06-01T00:00:00Z");
    assert_eq!(pairs(Vec::new(), Some(&[declined])), [None, None]);
    let grouped = group("g", &[("work", "a"), ("home", "b")]);
    assert_eq!(pairs(vec![grouped], Some(&[])), [None, None]);
}
