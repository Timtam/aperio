use super::*;

use crate::calendar_window::tests::{at, event, group, repeating, week};
use crate::message::spoken::say;
use crate::message::words;

/// An event of an hour that is called `title`.
fn called(title: &str, id: &str, calendar: &str, start: &str) -> Event {
    Event {
        title: title.to_owned(),
        ..event(id, calendar, start)
    }
}

/// What is asked about the dentist of Tuesday 9 June, 10:00 in Berlin.
fn dentist() -> GroupingOf {
    GroupingOf {
        calendar_id: "work".to_owned(),
        event_id: "dentist".to_owned(),
        title: "Zahnarzt".to_owned(),
        start: at("2026-06-09T08:00:00Z"),
    }
}

/// The answer for the dentist, with `others` in the calendars too and "old" switched off.
fn asked(others: Vec<Event>, group: Option<EventGroup>) -> Grouping {
    let mut events = vec![called(
        "Zahnarzt",
        "dentist",
        "work",
        "2026-06-09T08:00:00Z",
    )];
    events.extend(others);
    let hidden = BTreeSet::from(["old".to_owned()]);
    let calendars = CalendarNames {
        names: [("work", "Arbeit"), ("home", "Privat"), ("old", "Früher")]
            .map(|(id, name)| (id.to_owned(), words(name).into()))
            .into(),
        hidden: &hidden,
    };
    grouping(&dentist(), "dentist", group, &week(events), &calendars)
}

fn said(rows: &[GroupingEvent]) -> Vec<String> {
    rows.iter().map(|row| say("de", &row.said)).collect()
}

#[test]
fn an_event_in_no_group_is_offered_what_else_its_day_shows() {
    let mut fair = event("fair", "home", "2026-06-07T22:00:00Z");
    (fair.all_day, fair.end) = (true, at("2026-06-10T22:00:00Z"));
    let answer = asked(
        vec![
            called("Einkauf", "shop", "home", "2026-06-09T15:30:00Z"),
            called("Chor", "choir", "old", "2026-06-09T17:00:00Z"),
            called("Morgen", "next", "home", "2026-06-10T08:00:00Z"),
            fair,
        ],
        None,
    );
    assert_eq!(
        said(&answer.candidates),
        [
            "fair, ganztägig, Privat",
            "Einkauf, 15:30, Privat",
            "Chor, 17:00, Früher (Kalender ausgeblendet)",
        ]
    );
    assert_eq!(
        say("de", &answer.said),
        "„Zahnarzt“ ist mit keinem anderen Termin gruppiert."
    );
    assert_eq!(say("de", &answer.hint), "Die übrigen Termine dieses Tages.");
    assert_eq!((answer.group_id, answer.suggested), (None, None));
    assert_eq!(answer.members, []);
}

#[test]
fn a_day_with_nothing_else_says_so() {
    let answer = asked(Vec::new(), None);
    assert_eq!(answer.candidates, []);
    assert_eq!(
        say("de", &answer.hint),
        "An diesem Tag liegt kein weiterer Termin."
    );
}

/// Naming one occurrence says it of the whole series, and it opens as the day shows it.
#[test]
fn a_series_is_offered_once_as_it_stands_on_the_day() {
    let hourly = repeating(
        event("pills", "home", "2026-06-08T06:00:00Z"),
        "FREQ=HOURLY;INTERVAL=6;COUNT=12",
    );
    let answer = asked(vec![hourly], None);
    let [row] = &answer.candidates[..] else {
        panic!("{:?}", answer.candidates);
    };
    assert_eq!(row.event_id, "pills");
    let first = row.occurrence.as_ref().map(|one| one.start);
    assert_eq!(first, Some(at("2026-06-09T00:00:00Z")));
    assert_eq!(say("de", &row.said), "pills, 00:00, Privat");
}

#[test]
fn a_copy_in_another_calendar_is_suggested() {
    let shop = || called("Einkauf", "shop", "home", "2026-06-09T08:00:00Z");
    let copy = || called(" zahnarzt", "copy", "home", "2026-06-09T08:00:00Z");
    let answer = asked(vec![shop(), copy()], None);
    let suggested = &answer.candidates[answer.suggested.unwrap()];
    assert_eq!(suggested.event_id, "copy");
    assert!(say("de", &answer.hint).starts_with("„ zahnarzt“ sieht nach derselben"));

    // One that is in the group already is no candidate any more.
    let both = group("g", &[("work", "dentist"), ("home", "copy")]);
    let answer = asked(vec![shop(), copy()], Some(both));
    assert_eq!(answer.suggested, None);
    assert_eq!(said(&answer.candidates), ["Einkauf, 08:00, Privat"]);
}

/// A member the day does not show was moved or deleted elsewhere: it is named by what it
/// was called, and there is nothing to open.
#[test]
fn a_group_names_its_members_as_they_are_called_now() {
    let members = [("work", "dentist"), ("home", "copy"), ("gone", "lost")];
    let mut held = group("g", &members);
    held.members[1].title = "Zahnarzt".to_owned();
    held.members[2].title = "Zahnarzt alt".to_owned();
    let copy = called("Zahnreinigung", "copy", "home", "2026-06-09T09:00:00Z");
    let answer = asked(vec![copy], Some(held));
    assert_eq!(answer.group_id.as_deref(), Some("g"));
    assert_eq!(
        say("de", &answer.said),
        "„Zahnarzt“ meint dieselbe Verabredung wie 2 weitere Termine."
    );
    assert_eq!(
        said(&answer.members),
        [
            "Zahnarzt in Arbeit",
            "Zahnreinigung in Privat",
            "Zahnarzt alt in gone",
        ]
    );
    let shown: Vec<_> = answer
        .members
        .iter()
        .map(|row| row.event.is_some())
        .collect();
    assert_eq!(shown, [true, true, false]);
}

/// Exchange gives an event a new id with every change.
#[test]
fn an_event_is_no_candidate_for_itself_under_its_new_id() {
    let events = vec![
        called("Zahnarzt", "renewed", "work", "2026-06-09T08:00:00Z"),
        called("Zahnarzt", "copy", "home", "2026-06-09T08:00:00Z"),
    ];
    let calendars = CalendarNames {
        names: HashMap::new(),
        hidden: &BTreeSet::new(),
    };
    let answer = grouping(&dentist(), "renewed", None, &week(events), &calendars);
    assert_eq!(answer.event_id, "renewed");
    let ids: Vec<_> = answer.candidates.iter().map(|row| &row.event_id).collect();
    assert_eq!(ids, ["copy"]);
    assert_eq!(answer.suggested, Some(0));
}
