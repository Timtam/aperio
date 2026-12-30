//! What was typed meanwhile must outlive a meeting made or removed beside it.

use serde_json::json;

use super::*;
use crate::override_id;

const LINK: &str = "https://example.webex.com/meet/m-1";
const BLOCK: &str = "Beitreten: https://example.webex.com/meet/m-1\nPasswort: abc";

/// A text of an event with the lines of the meeting under it.
fn with_block(text: &str) -> String {
    format!("{text}\n\n{BLOCK}")
}

#[test]
fn a_place_follows_the_event_where_nobody_typed_one() {
    assert_eq!(place_with_link("", None, Some(LINK)), LINK);
    assert_eq!(place_with_link(LINK, Some(LINK), None), "");
    assert_eq!(place_with_link("Raum 3", None, Some(LINK)), "Raum 3");
    assert_eq!(place_with_link("Raum 3", Some(LINK), None), "Raum 3");
}

#[test]
fn a_description_is_that_of_the_event_where_nobody_typed() {
    let agenda = with_block("Agenda");
    assert_eq!(text_with_link("", None, Some(BLOCK)), BLOCK);
    let put = text_with_link("Agenda", Some("Agenda"), Some(&agenda));
    assert_eq!(put, agenda);
    let taken = text_with_link(&agenda, Some(&agenda), Some("Agenda"));
    assert_eq!(taken, "Agenda");
}

#[test]
fn the_lines_of_a_meeting_come_under_a_text_typed_meanwhile() {
    let agenda = with_block("Agenda");
    let put = |typed: &str| text_with_link(typed, Some("Agenda"), Some(&agenda));
    assert_eq!(put("Agenda\nPunkt 1\n"), with_block("Agenda\nPunkt 1"));
    // Emptied meanwhile: the lines alone.
    assert_eq!(put(" "), BLOCK);
    // More is to follow the space.
    assert_eq!(put("Agenda mit "), with_block("Agenda mit "));
}

#[test]
fn the_lines_of_a_meeting_go_out_of_a_text_typed_meanwhile() {
    let agenda = with_block("Agenda");
    let taken = |typed: &str| text_with_link(typed, Some(&agenda), Some("Agenda"));
    let typed = format!("Agenda\nPunkt 1\n\n{BLOCK}\n\nPS");
    assert_eq!(taken(&typed), "Agenda\nPunkt 1\n\nPS");
    // A line just begun above them stays begun.
    let begun = format!("Agenda \nPunkt\n\n\n{BLOCK}");
    assert_eq!(taken(&begun), "Agenda \nPunkt\n");
    // Each goes once, however often it was typed.
    assert_eq!(taken(&with_block("Passwort: abc")), "Passwort: abc");
    let of_provider = with_block("Agenda").replace('\n', "\r\n");
    let taken = text_with_link(&with_block("Neu"), Some(&of_provider), Some("Agenda"));
    assert_eq!(taken, "Neu");
}

#[test]
fn a_typed_text_stays_where_the_event_had_no_such_lines() {
    let typed = "Agenda\n\n\n\nneu ";
    assert_eq!(text_with_link(typed, Some("Agenda"), Some("Agenda")), typed);
}

fn series() -> Event {
    let at = "2026-12-14T09:00:00Z";
    let event = json!({
        "id": "ev-1", "calendar_id": "work", "title": "Standup", "description": "Agenda",
        "start": at, "end": at, "all_day": false, "reminders": [], "attendees": [],
        "recurrence": { "rrule": "FREQ=WEEKLY", "exceptions": [] },
        "created_at": at, "updated_at": at,
    });
    serde_json::from_value(event).unwrap()
}

fn slot() -> DateTime<Utc> {
    "2026-12-21T09:00:00Z".parse().unwrap()
}

/// One occurrence, as its provider keeps it, with `change` made to it.
fn occurrence(description: &str) -> Event {
    Event {
        id: override_id("ev-1", slot()),
        recurrence: None,
        description: Some(description.into()),
        ..series()
    }
}

fn linked(event: Event) -> Event {
    Event {
        location: Some(LINK.into()),
        ..event
    }
}

/// An editor on `shown`, one occurrence of its series or the series itself.
fn given(shown: Event, is_occurrence: bool) -> EventFormGiven {
    let on = EventFormOn::Stored {
        shown,
        slot: is_occurrence.then(slot),
        series: is_occurrence.then(series),
        is_scope_asked: false,
        knows_private: true,
    };
    EventFormGiven {
        on,
        calendars: Vec::new(),
        device: None,
        today: slot().date_naive(),
    }
}

/// The places shown and of the series, after `saved` came back.
fn places(given: &EventFormGiven, saved: Event, of_series: bool) -> (String, Option<String>) {
    let form = EventForm::opened(given, "work", EditScope::Occurrence, &[]);
    let linked = event_form_linked(&form, &saved, of_series, given);
    let EventFormOn::Stored { series, .. } = &linked.on else {
        panic!()
    };
    let of_series = series.as_ref().and_then(|series| series.location.clone());
    (linked.form.location, of_series)
}

#[test]
fn an_occurrence_without_texts_of_its_own_shows_the_link_of_its_series() {
    let both = (LINK.to_owned(), Some(LINK.to_owned()));
    assert_eq!(
        places(&given(series(), true), linked(series()), false),
        both
    );
    let alone = places(&given(series(), false), linked(series()), false);
    assert_eq!(alone, (LINK.to_owned(), None));
}

#[test]
fn the_link_of_one_occurrence_stays_out_of_its_series() {
    let given = given(series(), true);
    let saved = linked(occurrence("Agenda"));
    assert_eq!(
        places(&given, saved.clone(), false),
        (LINK.to_owned(), None)
    );

    // Nor does a save that reaches the series put it there.
    let form = EventForm::opened(&given, "work", EditScope::ThisAndFuture, &[]);
    let EventFormLinked { mut form, on } = event_form_linked(&form, &saved, false, &given);
    form.description = "Agenda, neu".into();
    let given = EventFormGiven { on, ..given };
    let texts = |held: &EventForm| {
        let form = Form {
            held,
            given: &given,
        };
        (form.texts(), form.opened_on().unwrap().location)
    };
    let of_series = (("".to_owned(), "Agenda, neu".to_owned()), None);
    assert_eq!(texts(&form), of_series);
    form.scope = EditScope::Occurrence;
    let of_one = (LINK.to_owned(), "Agenda, neu".to_owned());
    assert_eq!(texts(&form), (of_one, Some(LINK.to_owned())));
}

#[test]
fn a_link_taken_from_the_whole_series_goes_from_both() {
    let on = given(linked(series()), true);
    // The occurrence comes back, though the meeting was that of all.
    let given = EventFormGiven {
        on: EventFormOn::Stored {
            shown: linked(series()),
            slot: Some(slot()),
            series: Some(linked(series())),
            is_scope_asked: false,
            knows_private: true,
        },
        ..on
    };
    let gone = places(&given, occurrence("Agenda"), true);
    assert_eq!(gone, (String::new(), None));
}

#[test]
fn an_occurrence_keeps_texts_of_its_own_when_its_series_is_saved() {
    let own = linked(occurrence("Nur heute"));
    let given = given(own, false);
    let (place, _) = places(&given, series(), false);
    assert_eq!(place, LINK);
}
