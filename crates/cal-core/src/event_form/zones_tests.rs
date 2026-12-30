//! The clocks the times of an event are on, and the zones a save writes
//! (DESIGN-event-time-zone.md, E1–E11, H1–H10; DESIGN-series-time-zone.md, 134a–141a).

use super::*;
use crate::event_repeat::RepeatEnds;
use crate::event_zone_form::EdgeClock;
use crate::save_question::OnUtc;
use crate::{RecurrenceFrequency, Weekday};

const HERE: &str = "Auf diesem Gerät (Berlin)";

fn series(rrule: &str, start: &str, zone: Option<&str>) -> Event {
    let start = at(start);
    Event {
        start,
        end: start + chrono::Duration::hours(1),
        tzid: zone.map(str::to_owned),
        end_tzid: zone.map(str::to_owned),
        ..event(json!({ "id": "s", "recurrence": { "rrule": rrule, "exceptions": [] } }))
    }
}

/// Sundays and Wednesdays at half past eleven in the evening on UTC: the next day here.
fn on_utc() -> Event {
    series("FREQ=WEEKLY;BYDAY=SU,WE", "2026-11-22T23:30:00Z", None)
}

fn titled(given: &EventFormGiven) -> EventForm {
    EventForm {
        title: "Kaffee".into(),
        ..new(given)
    }
}

fn picked(form: &EventForm, edge: ZoneEdge, name: &str, given: &EventFormGiven) -> EventFormTurn {
    turn(form, zone(edge, Some(name)), given)
}

fn repeats(form: &EventForm, change: EventRepeatChange, given: &EventFormGiven) -> EventFormTurn {
    turn(form, EventFormChange::Repeat { change }, given)
}

fn how_often(frequency: RecurrenceFrequency) -> EventRepeatChange {
    EventRepeatChange::Frequency(Some(frequency))
}

fn into(form: &EventForm, calendar: &str, given: &EventFormGiven) -> EventForm {
    let to = calendar.into();
    changed(form, EventFormChange::Calendar { to }, given)
}

fn all_day(form: &EventForm, to: bool, given: &EventFormGiven) -> EventForm {
    changed(form, EventFormChange::AllDay { to }, given)
}

fn zones(form: &EventForm, given: &EventFormGiven) -> [Option<String>; 2] {
    let edited = saved(form, given, &Said::default()).edited;
    [edited.tzid, edited.end_tzid]
}

fn both(zone: &str) -> [Option<String>; 2] {
    [Some(zone.into()), Some(zone.into())]
}

/// The name of the start's time, as its field has it.
fn start_label(form: &EventForm, given: &EventFormGiven) -> String {
    german(&event_form_shown(form, given).start.time_label.into())
}

fn asked(form: &EventForm, given: &EventFormGiven) -> Question {
    match event_form_to_save(form, given, &Said::default()) {
        Err(Halt::Ask(question)) => question,
        other => panic!("{other:?}"),
    }
}

fn labels(question: &Question) -> Vec<String> {
    let choices = question.choices.iter();
    choices.map(|choice| german(&choice.label)).collect()
}

mod a_single {
    use super::*;

    #[test]
    fn takes_its_end_along_until_that_goes_alone() {
        let given = given(EventFormOn::New);
        let form = picked(&titled(&given), ZoneEdge::Start, NEW_YORK, &given);
        let said = german(&form.said);
        let begins = "Zeitzone Beginn: New York. Zeitzone Ende ebenfalls New York. Die Uhrzeiten \
                      bleiben wie getippt und gelten jetzt auf dieser Uhr:";
        assert!(said.starts_with(begins), "{said}");
        assert_eq!(zones(&form.form, &given), both(NEW_YORK));
        assert_eq!(fields(&form.form), fields(&new(&given)));
        let end = picked(&form.form, ZoneEdge::End, "Europe/London", &given);
        let said = german(&end.said);
        assert!(said.starts_with("Zeitzone Ende: London. "), "{said}");
        assert!(!said.contains("ebenfalls"), "{said}");
        // Five in New York is after the end in London, which would be before its start.
        let form = picked(&end.form, ZoneEdge::Start, BERLIN, &given).form;
        let apart = [Some(BERLIN.into()), Some("Europe/London".into())];
        assert_eq!(zones(&form, &given), apart);
    }

    #[test]
    fn has_no_zone_where_its_calendar_cannot_store_the_one_here() {
        let mut given = given(EventFormOn::New);
        given.calendars[0].time_zones = CalendarZones::Only(vec![NEW_YORK.into()]);
        let saves = saved(&titled(&given), &given, &Said::default());
        assert_eq!([saves.edited.tzid, saves.edited.end_tzid], [None, None]);
        assert_eq!(saves.on_utc, None);
        // One that repeats goes on UTC, which the save asks about.
        let weekly = how_often(RecurrenceFrequency::Weekly);
        let form = repeats(&titled(&given), weekly, &given).form;
        assert!(event_form_shown(&form, &given).is_zone_refused);
        let saves = saved(&form, &given, &Said::default());
        let on_utc = OnUtc {
            zone: BERLIN.into(),
            waits: false,
        };
        assert_eq!(saves.on_utc, Some(on_utc));
        assert_eq!(saves.edited.tzid, None);
    }

    #[test]
    fn cannot_end_elsewhere_where_its_calendar_keeps_no_such_zone() {
        let mut given = given(EventFormOn::New);
        given.calendars[0].end_zone = false;
        let form = picked(&titled(&given), ZoneEdge::Start, "Europe/London", &given).form;
        let form = picked(&form, ZoneEdge::End, NEW_YORK, &given).form;
        let why = "Dieser Kalender behält für das Ende keine eigene Zeitzone. Wähle für Beginn \
                   und Ende dieselbe Zeitzone oder einen anderen Kalender.";
        assert_eq!(refusal(&form, &given), why);
        let notes = event_form_shown(&form, &given).times_notes;
        assert!(notes.iter().any(|note| german(&note.text) == why));
    }

    #[test]
    fn that_is_stored_without_a_zone_stays_without_one() {
        let given = stored(event(json!({ "tzid": null, "end_tzid": null })));
        let mut form = opened(&given, EditScope::Series);
        form.title = "Anders".into();
        assert_eq!(zones(&form, &given), [None, None]);
        assert_eq!(start_label(&form, &given), "Startzeit");
    }

    #[test]
    fn can_begin_and_end_on_two_clocks() {
        let flight = event(json!({ "end": "2026-12-28T17:00:00Z", "end_tzid": NEW_YORK }));
        let given = stored(flight.clone());
        let form = opened(&given, EditScope::Series);
        assert_eq!(fields(&form), "2026-12-28 09:00 – 2026-12-28 12:00");
        let shown = event_form_shown(&form, &given);
        assert_eq!(german(&shown.start.time_label.into()), "Startzeit");
        assert_eq!(german(&shown.end.time_label.into()), "Endzeit (New York)");
        let edited = saved(&form, &given, &Said::default()).edited;
        assert_eq!([edited.start, edited.end], [flight.start, flight.end]);
        assert_eq!(
            [edited.tzid, edited.end_tzid],
            [flight.tzid, flight.end_tzid]
        );
    }

    #[test]
    fn can_go_without_a_zone_where_its_calendar_takes_one_away() {
        let there = event(json!({ "tzid": NEW_YORK, "end_tzid": NEW_YORK }));
        let mut given = stored(there.clone());
        let form = opened(&given, EditScope::Series);
        let without = changed(&form, zone(ZoneEdge::Start, None), &given);
        assert_eq!(fields(&without), "2026-12-28 09:00 – 2026-12-28 10:00");
        assert_eq!(start_label(&without, &given), "Startzeit");
        let edited = saved(&without, &given, &Said::default()).edited;
        assert_eq!([edited.start, edited.end], [there.start, there.end]);
        assert_eq!([edited.tzid, edited.end_tzid], [None, None]);

        given.calendars[0].clears_zone = false;
        let none = zone(ZoneEdge::Start, None);
        let kept = event_form_with(&form, none, &given, &Said::default());
        assert!(matches!(kept, Step::Refused { .. }), "{kept:?}");
    }

    #[test]
    fn in_a_zone_its_calendar_keeps_only_shows_it() {
        let there = event(json!({
            "tzid": NEW_YORK, "end_tzid": NEW_YORK, "zones_read_only": true,
        }));
        let given = stored(there);
        let form = opened(&given, EditScope::Series);
        let shown = event_form_shown(&form, &given);
        for edge in [shown.start, shown.end] {
            let zone = edge.zone.expect("it is shown");
            assert_eq!(zone.list, None);
            let text = german(&zone.zone.into());
            assert!(text.starts_with("New York"), "{text}");
        }
        assert_eq!(zones(&form, &given), both(NEW_YORK));
    }
}

mod one_that_is_only_read {
    use super::*;

    fn shown(event: Event) -> (EventForm, EventFormShown) {
        let given = stored(Event {
            calendar_id: "feed".into(),
            ..event
        });
        let form = opened(&given, EditScope::Series);
        let shown = event_form_shown(&form, &given);
        (form, shown)
    }

    #[test]
    fn is_on_its_own_clocks_and_says_when_it_is_here() {
        let (form, shown) = shown(event(json!({ "tzid": NEW_YORK, "end_tzid": NEW_YORK })));
        assert_eq!(fields(&form), "2026-12-28 03:00 – 2026-12-28 04:00");
        for edge in [&shown.start, &shown.end] {
            let zone = edge.zone.as_ref().unwrap();
            // There is nothing to do about it, so no reason is given either.
            let text = german(&zone.zone.clone().into());
            assert_eq!(text, "New York, Amerika, UTC−05:00");
            assert_eq!(zone.list, None);
        }
        let [note] = &shown.times_notes[..] else {
            panic!("{:?}", shown.times_notes);
        };
        assert_eq!(german(&note.label.clone().into()), HERE);
        let here = "Montag, 28. Dezember, 09:00 bis 10:00";
        assert_eq!(german(&note.text), here);
    }

    #[test]
    fn is_on_utc_where_it_repeats_without_a_zone() {
        let (form, shown) = shown(on_utc());
        assert_eq!(fields(&form), "2026-11-22 23:30 – 2026-11-23 00:30");
        let label = german(&shown.start.time_label.clone().into());
        assert_eq!(label, "Startzeit (UTC)");
        let here = german(&shown.times_notes[0].text);
        assert!(here.starts_with("Montag, 23. November, 00:30"), "{here}");
    }

    #[test]
    fn has_no_zone_where_it_is_all_day() {
        let (_, shown) = shown(event(json!({
            "all_day": true, "start": "2026-12-27T23:00:00Z", "end": "2026-12-28T23:00:00Z",
            "tzid": null, "end_tzid": null,
        })));
        assert_eq!((shown.start.zone, shown.times_notes), (None, Vec::new()));
    }
}

mod one_occurrence {
    use super::*;

    fn wednesdays() -> Event {
        let rule = "FREQ=WEEKLY;BYDAY=WE;UNTIL=20261231T045959Z";
        series(rule, "2026-11-04T14:00:00Z", Some(NEW_YORK))
    }

    /// November 25, chosen before the form opened.
    fn of(series: Event, shown: impl FnOnce(Event) -> Event) -> EventFormGiven {
        let slot = at("2026-11-25T14:00:00Z");
        let row = Event {
            start: slot,
            end: slot + chrono::Duration::hours(1),
            ..series.clone()
        };
        given(EventFormOn::Stored {
            shown: shown(row),
            slot: Some(slot),
            series: Some(series),
            is_scope_asked: true,
            knows_private: true,
        })
    }

    #[test]
    fn can_have_a_zone_of_its_own() {
        let given = of(wednesdays(), |row| row);
        let form = opened(&given, EditScope::Occurrence);
        assert_eq!(fields(&form), "2026-11-25 09:00 – 2026-11-25 10:00");
        let form = picked(&form, ZoneEdge::Start, "Europe/London", &given).form;
        assert_eq!(fields(&form), "2026-11-25 14:00 – 2026-11-25 15:00");
        let said = "jeden Mittwoch, letzter Termin am 30. Dezember 2026. Ändern lässt sie sich \
                    unter „Ganze Serie“ oder „Diesen und alle folgenden“.";
        assert_eq!(read(&form, &given).as_deref(), Some(said));
        assert_eq!(zones(&form, &given), both("Europe/London"));
    }

    #[test]
    fn shows_the_zone_of_its_series_where_it_can_have_none() {
        let mut given = of(wednesdays(), |row| row);
        given.calendars[0].occurrence_zone = false;
        let form = opened(&given, EditScope::Occurrence);
        let shown = event_form_shown(&form, &given);
        let why = "New York, Amerika, UTC−05:00. Dieser Kalender speichert für einen einzelnen \
                   Termin keine eigene Zeitzone; ändern lässt sie sich unter „Ganze Serie“ oder \
                   „Diesen und alle folgenden“.";
        for edge in [shown.start, shown.end] {
            let zone = edge.zone.unwrap();
            assert_eq!(zone.list, None);
            assert_eq!(german(&zone.zone.into()), why);
        }
        assert_eq!(zones(&form, &given), both(NEW_YORK));
        // In another calendar it is an event of its own.
        let there = into(&form, "work", &given);
        let shown = event_form_shown(&there, &given);
        assert!(shown.start.zone.unwrap().list.is_some());
    }

    #[test]
    fn that_was_changed_is_in_its_own_zone() {
        let tokyo = Some("Asia/Tokyo".to_owned());
        let given = of(wednesdays(), |row| Event {
            id: "s::rid::2026-11-25T14:00:00Z".into(),
            recurrence: None,
            tzid: tokyo.clone(),
            end_tzid: tokyo.clone(),
            ..row
        });
        let form = opened(&given, EditScope::Occurrence);
        assert_eq!(start_label(&form, &given), "Startzeit (Tokyo)");
        assert_eq!(zones(&form, &given), both("Asia/Tokyo"));
    }

    #[test]
    fn of_days_that_gets_a_time_is_in_the_zone_here() {
        let days = Event {
            all_day: true,
            tzid: None,
            end_tzid: None,
            ..wednesdays()
        };
        let given = of(days, |row| Event {
            start: at("2026-11-24T23:00:00Z"),
            end: at("2026-11-25T23:00:00Z"),
            ..row
        });
        let form = opened(&given, EditScope::Occurrence);
        assert_eq!(event_form_shown(&form, &given).start.zone, None);
        let form = all_day(&form, false, &given);
        assert_eq!(zones(&form, &given), both(BERLIN));
    }
}

mod a_series {
    use super::*;

    #[test]
    fn is_on_its_own_clock() {
        let given = stored(on_utc());
        let form = opened(&given, EditScope::Series);
        assert_eq!(fields(&form), "2026-11-22 23:30 – 2026-11-23 00:30");
        let shown = event_form_shown(&form, &given);
        let button = german(&shown.start.zone.unwrap().button.into());
        assert_eq!(button, "Zeitzone Beginn: UTC (ohne Sommerzeit)");
        let form = changed(&form, start_time("22:00"), &given);
        let edited = saved(&form, &given, &Said::default()).edited;
        assert_eq!(edited.start, at("2026-11-22T22:00:00Z"));
        assert_eq!([edited.tzid, edited.end_tzid], [None, None]);
    }

    #[test]
    fn says_where_its_times_go_once_it_repeats_no_more() {
        let given = stored(on_utc());
        let form = opened(&given, EditScope::Series);
        let once = repeats(&form, EventRepeatChange::Frequency(None), &given);
        assert_eq!(fields(&once.form), "2026-11-23 00:30 – 2026-11-23 01:30");
        assert_eq!(
            german(&once.said),
            "Keine Wiederholung. Die Zeiten stehen jetzt auf der Uhr dieses Geräts: Montag, 23. \
             November, 00:30 bis 01:30."
        );
        let again = how_often(RecurrenceFrequency::Daily);
        let again = repeats(&once.form, again, &given);
        assert_eq!(fields(&again.form), fields(&form));
        // One in a zone stays there.
        let there = series("FREQ=WEEKLY", "2026-11-23T14:00:00Z", Some(NEW_YORK));
        let given = stored(there);
        let form = opened(&given, EditScope::Series);
        let once = repeats(&form, EventRepeatChange::Frequency(None), &given);
        assert_eq!(german(&once.said), "");
        assert_eq!(fields(&once.form), "2026-11-23 09:00 – 2026-11-23 10:00");
    }

    #[test]
    fn that_an_event_becomes_goes_on_utc_where_it_can_have_no_zone() {
        let mut given = stored(event(json!({ "tzid": null, "end_tzid": null })));
        given.calendars[0].time_zones = CalendarZones::Only(vec![NEW_YORK.into()]);
        let form = opened(&given, EditScope::Series);
        let weekly = how_often(RecurrenceFrequency::Weekly);
        let weekly = repeats(&form, weekly, &given);
        assert_eq!(
            german(&weekly.said),
            "Zeitzone Beginn: UTC. Die Zeiten stehen jetzt auf dieser Uhr: Montag, 28. Dezember, \
             08:00 bis 09:00."
        );
        let saves = saved(&weekly.form, &given, &Said::default());
        assert!(saves.on_utc.is_some_and(|on_utc| !on_utc.waits));
        assert_eq!(saves.edited.start, form_start(&given));
    }

    fn form_start(given: &EventFormGiven) -> DateTime<Utc> {
        given.shown().unwrap().start
    }

    #[test]
    fn is_moved_as_often_as_a_zone_was_chosen() {
        let there = series("FREQ=WEEKLY;BYDAY=MO", "2026-11-23T08:00:00Z", Some(BERLIN));
        let given = stored(there);
        let form = opened(&given, EditScope::Series);
        let form = picked(&form, ZoneEdge::Start, NEW_YORK, &given).form;
        let form = picked(&form, ZoneEdge::Start, "America/Chicago", &given).form;
        let answer = saved(&form, &given, &Said::default()).edited.repeat.answer;
        assert_eq!(answer.unwrap().series.moved_minutes, -420);
        // Without a zone there is nothing to answer.
        let as_it_was = opened(&given, EditScope::Series);
        let edited = saved(&as_it_was, &given, &Said::default()).edited;
        assert!(edited.repeat.answer.is_none() && edited.repeat.clock.is_none());
    }

    #[test]
    fn is_asked_from_its_end_as_well() {
        let given = stored(on_utc());
        let form = opened(&given, EditScope::Series);
        let pick = || zone(ZoneEdge::End, Some(BERLIN));
        let now = event_form_with(&form, pick(), &given, &answers("days", "now"));
        let Step::Done(now) = now else { panic!() };
        let said = german(&now.said);
        let begins = "Zeitzone Ende: Berlin. Zeitzone Beginn ebenfalls Berlin. ";
        assert!(said.starts_with(begins), "{said}");
        let edited = saved(&now.form, &given, &Said::default()).edited;
        let rule = edited.repeat.answer.unwrap().series.rrule;
        assert_eq!(rule, "FREQ=WEEKLY;BYDAY=MO,TH");
    }

    #[test]
    fn keeps_an_end_chosen_apart() {
        let there = series(
            "FREQ=WEEKLY;BYDAY=MO",
            "2026-11-23T14:00:00Z",
            Some(NEW_YORK),
        );
        let given = stored(there);
        let form = opened(&given, EditScope::Series);
        let form = picked(&form, ZoneEdge::End, "Europe/London", &given).form;
        let form = picked(&form, ZoneEdge::Start, NEW_YORK, &given).form;
        let form = changed(&form, start_time("10:00"), &given);
        let edited = saved(&form, &given, &Said::default()).edited;
        assert_eq!(edited.start, at("2026-11-23T15:00:00Z"));
        assert_eq!(edited.tzid.as_deref(), Some(NEW_YORK));
        assert_eq!(edited.end_tzid.as_deref(), Some("Europe/London"));
    }

    #[test]
    fn says_what_its_rule_does_not_let_it_do() {
        let of = |rrule: &str| {
            stored(Event {
                recurrence: series(rrule, "2026-11-22T23:30:00Z", None).recurrence,
                ..on_utc()
            })
        };
        let pick = || zone(ZoneEdge::Start, Some(BERLIN));
        // The fourth Sunday is no Monday that could be named.
        let given = of("FREQ=MONTHLY;BYDAY=4SU");
        let form = opened(&given, EditScope::Series);
        let Step::Ask(question) = event_form_with(&form, pick(), &given, &Said::default()) else {
            panic!("it can stay on its Sundays");
        };
        let labels = labels(&question);
        assert!(
            labels.len() == 1 && labels[0].contains("wie die Regel sagt"),
            "{labels:?}"
        );
        let text = german(&question.text);
        let refused = "Die Tage, wo die Termine jetzt liegen, gehen nicht: ";
        assert!(text.contains(refused), "{text}");
        // A rule with hours of its own moves nowhere.
        let given = of("FREQ=DAILY;BYHOUR=23");
        let form = opened(&given, EditScope::Series);
        let Step::Refused { why } = event_form_with(&form, pick(), &given, &Said::default()) else {
            panic!("nothing is left to choose");
        };
        assert_eq!(
            german(&why),
            "Zeitzone Beginn nicht geändert, denn die Serie lässt sich so nicht verschieben: ihre \
             Regel legt eigene Uhrzeiten fest."
        );
    }

    #[test]
    fn keeps_the_name_of_a_zone_that_is_chosen_again() {
        let kiev = "Europe/Kiev";
        let there = series("FREQ=WEEKLY;BYDAY=MO", "2026-11-23T07:00:00Z", Some(kiev));
        let given = stored(there);
        let form = opened(&given, EditScope::Series);
        let again = EventFormChange::Zone {
            edge: ZoneEdge::Start,
            pick: EdgePick::Unchanged,
        };
        let again = turn(&form, again, &given);
        assert_eq!(
            german(&again.said),
            "Zeitzone Beginn nicht geändert: Europe/Kiev (nicht in Aperios Liste)."
        );
        assert_eq!(zones(&again.form, &given), both(kiev));
    }
}

/// The rule is still on the clock it was on, while its times went to another one.
mod a_save_that_settles_the_zone {
    use super::*;

    /// It repeated no more, went to Berlin, and repeats again.
    fn back_again(given: &EventFormGiven, time: Option<&str>) -> EventForm {
        let form = opened(given, EditScope::Series);
        let form = repeats(&form, EventRepeatChange::Frequency(None), given).form;
        let mut form = picked(&form, ZoneEdge::Start, BERLIN, given).form;
        if let Some(time) = time {
            form = changed(&form, start_time(time), given);
        }
        let form = repeats(&form, how_often(RecurrenceFrequency::Weekly), given).form;
        let days = vec![Weekday::Sunday, Weekday::Wednesday];
        repeats(&form, EventRepeatChange::Weekdays(days), given).form
    }

    #[test]
    fn asks_for_the_days_and_can_leave_the_zone() {
        let given = stored(on_utc());
        let form = back_again(&given, None);
        let question = asked(&form, &given);
        assert_eq!(german(&question.title), "Welcher Wochentag soll gelten?");
        assert_eq!(question.leave, None, "it is called off as any save");
        assert_eq!(labels(&question).len(), 3);
        assert!(labels(&question).contains(&"Zeitzone nicht ändern".to_owned()));

        let now = saved(&form, &given, &answers("days", "now")).edited;
        assert_eq!(now.start, on_utc().start);
        assert_eq!([now.tzid, now.end_tzid], both(BERLIN));
        let rule = now.repeat.answer.unwrap().series.rrule;
        assert_eq!(rule, "FREQ=WEEKLY;BYDAY=MO,TH");

        let stays = saved(&form, &given, &answers("days", "keep")).edited;
        assert_eq!(stays.start, on_utc().start);
        assert_eq!(stays.tzid, None);
        let rule = stays.repeat.rrule;
        assert_eq!(rule.as_deref(), Some("FREQ=WEEKLY;BYDAY=SU,WE"));
    }

    #[test]
    fn leaves_the_zone_where_the_start_was_moved_too() {
        let given = stored(on_utc());
        let form = back_again(&given, Some("01:30"));
        let question = asked(&form, &given);
        assert_eq!(german(&question.title), "Ohne neue Zeitzone speichern?");
        let text = german(&question.text);
        assert!(text.contains("Ohne sie bleibt die Serie auf UTC"), "{text}");
        let edited = saved(&form, &given, &answers("keep-zone", "yes")).edited;
        assert_eq!(edited.start, at("2026-11-23T00:30:00Z"));
        assert_eq!(edited.tzid, None);
    }

    #[test]
    fn is_refused_where_neither_zone_can_be() {
        let days = Event {
            all_day: true,
            start: at("2026-11-22T23:00:00Z"),
            end: at("2026-11-23T23:00:00Z"),
            ..series("FREQ=WEEKLY;BYDAY=MO", "2026-11-22T23:00:00Z", None)
        };
        let mut given = stored(days);
        given.calendars[1].time_zones = CalendarZones::Only(vec![NEW_YORK.into()]);
        let form = all_day(&opened(&given, EditScope::Series), false, &given);
        let form = into(&form, "work", &given);
        assert_eq!(start_label(&form, &given), "Startzeit (UTC)");
        let why = refusal(&form, &given);
        let begins = "Die neue Zeitzone Beginn kann erst gelten, wenn der geänderte Beginn \
                      gespeichert ist. Auf Berlin lässt er sich nicht speichern: dieser Kalender \
                      kann diese Zeitzone nicht speichern.";
        assert!(why.starts_with(begins), "{why}");
        // The way the question before UTC names: days, the other calendar, then times.
        let form = all_day(&opened(&given, EditScope::Series), true, &given);
        let form = into(&into(&form, "work", &given), "home", &given);
        let form = all_day(&form, false, &given);
        assert_eq!(zones(&form, &given), both(BERLIN));
    }
}

/// It is a day, which no zone and no time moves (141a).
mod an_end_you_typed {
    use super::*;

    const TENTH: &str = "FREQ=DAILY;UNTIL=20261110T235959Z";

    fn through(form: &EventForm, to: &str, given: &EventFormGiven) -> EventForm {
        let on_date = EventRepeatChange::Ends(RepeatEnds::OnDate);
        let form = repeats(form, on_date, given).form;
        repeats(&form, EventRepeatChange::Until(day(to)), given).form
    }

    fn until(form: &EventForm, given: &EventFormGiven) -> Option<NaiveDate> {
        match event_form_shown(form, given).repeat {
            RepeatFieldShown::Fields { repeat, .. } => repeat.until,
            other => panic!("{other:?}"),
        }
    }

    fn until_label(form: &EventForm, given: &EventFormGiven) -> String {
        match event_form_shown(form, given).repeat {
            RepeatFieldShown::Fields { until_label, .. } => german(&until_label.into()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn is_the_same_day_in_a_new_series_whatever_changes() {
        let given = given(EventFormOn::New);
        let daily = how_often(RecurrenceFrequency::Daily);
        let form = repeats(&titled(&given), daily, &given).form;
        let form = picked(&form, ZoneEdge::Start, NEW_YORK, &given).form;
        let form = changed(&form, start_day("2026-11-03"), &given);
        let form = through(&form, "2026-11-10", &given);
        assert_eq!(until_label(&form, &given), "Ende-Datum (New York)");
        let late = changed(&form, start_time("19:00"), &given);
        let elsewhere = picked(&late, ZoneEdge::Start, "Pacific/Honolulu", &given).form;
        for form in [form, late, elsewhere] {
            assert_eq!(until(&form, &given), Some(day("2026-11-10")));
            let rule = saved(&form, &given, &Said::default()).edited.repeat.rrule;
            assert_eq!(rule.as_deref(), Some(TENTH));
        }
    }

    #[test]
    fn is_the_same_day_for_an_event_that_becomes_a_series() {
        for ends_by_date in [false, true] {
            let mut given = stored(event(json!({
                "start": "2026-11-03T00:00:00Z", "end": "2026-11-03T01:00:00Z",
                "tzid": null, "end_tzid": null,
            })));
            given.calendars[0].ends_by_date = ends_by_date;
            let form = opened(&given, EditScope::Series);
            let form = repeats(&form, how_often(RecurrenceFrequency::Daily), &given).form;
            let form = through(&form, "2026-11-10", &given);
            let form = picked(&form, ZoneEdge::Start, NEW_YORK, &given).form;
            assert_eq!(until(&form, &given), Some(day("2026-11-10")));
            let rule = saved(&form, &given, &Said::default()).edited.repeat.rrule;
            assert_eq!(rule.as_deref(), Some(TENTH));
        }
    }

    fn of_a_file(until: &str, start: &str) -> EventFormGiven {
        let end = at(start) + chrono::Duration::hours(1);
        let item = serde_json::from_value(json!({
            "title": "Abendrunde", "start": start, "end": end, "all_day": false,
            "recurrence": { "rrule": format!("FREQ=DAILY;UNTIL={until}"), "exceptions": [] },
            "tzid": NEW_YORK, "end_tzid": NEW_YORK, "reminders": [], "attendees": [],
        }));
        given(EventFormOn::File {
            item: item.expect("an event of a file"),
        })
    }

    /// Outlook writes the instant of the last one, Google the last second of its day.
    #[test]
    fn of_a_file_is_read_as_a_day_there() {
        let evening = "2026-11-03T00:00:00Z";
        for (end, last) in [
            ("20261111T000000Z", "2026-11-10"),
            ("20261111T045959Z", "2026-11-10"),
            // A second before the one on the 10th.
            ("20261110T235959Z", "2026-11-09"),
        ] {
            let given = of_a_file(end, evening);
            let form = opened(&given, EditScope::Series);
            assert_eq!(until(&form, &given), Some(day(last)), "{end}");
            // The time does not move it either.
            let form = changed(&form, start_time("10:00"), &given);
            assert_eq!(until(&form, &given), Some(day(last)), "{end}");
            let rule = saved(&form, &given, &Said::default()).edited.repeat.rrule;
            let day = last.replace('-', "");
            assert_eq!(rule, Some(format!("FREQ=DAILY;UNTIL={day}T235959Z")));
        }
    }

    #[test]
    fn of_a_stored_series_is_the_last_day_on_its_clock() {
        let rule = "FREQ=DAILY;UNTIL=20261111T045959Z";
        let evening = series(rule, "2026-11-03T00:00:00Z", Some(NEW_YORK));
        let given = stored(evening.clone());
        let form = opened(&given, EditScope::Series);
        assert_eq!(until(&form, &given), Some(day("2026-11-10")));
        assert_eq!(until_label(&form, &given), "Ende-Datum (New York)");
        let as_it_was = saved(&form, &given, &Said::default()).edited.repeat;
        assert_eq!(as_it_was.rrule.as_deref(), Some(rule), "to the letter");
        // A single one names it on that clock as well.
        let slot = at("2026-11-05T00:00:00Z");
        let shown = Event {
            start: slot,
            end: slot + chrono::Duration::hours(1),
            ..evening.clone()
        };
        let mut given = super::given(EventFormOn::Stored {
            shown,
            slot: Some(slot),
            series: Some(evening),
            is_scope_asked: false,
            knows_private: true,
        });
        given.calendars[0].occurrence_zone = false;
        let form = opened(&given, EditScope::Occurrence);
        let line = read(&form, &given);
        let begins = "jeden Tag, letzter Termin am 10. November 2026.";
        assert!(
            line.as_deref().is_some_and(|line| line.starts_with(begins)),
            "{line:?}"
        );
        let half = changed(&form, start_time("18:30"), &given);
        assert_eq!(read(&half, &given), line, "it is that of the series");
        // Typed at half past seven, it is that day there, also after "only this one".
        let to = EditScope::ThisAndFuture;
        let rest = changed(&form, EventFormChange::Scope { to }, &given);
        let rest = changed(&rest, start_time("19:30"), &given);
        let rest = through(&rest, "2026-11-12", &given);
        let to = EditScope::Occurrence;
        let one = changed(&rest, EventFormChange::Scope { to }, &given);
        assert_eq!(read(&one, &given), line);
        let to = EditScope::ThisAndFuture;
        let rest = changed(&one, EventFormChange::Scope { to }, &given);
        assert_eq!(until(&rest, &given), Some(day("2026-11-12")));
    }
}

mod a_time_the_clock_skips {
    use super::*;

    fn on_days(form: &EventForm, given: &EventFormGiven) -> String {
        let rule = rule_shown(form, given).unwrap_or_default();
        let days = rule.split(';').find_map(|part| part.strip_prefix("BYDAY="));
        days.unwrap_or_default().to_owned()
    }

    #[test]
    fn moves_the_rule_to_the_day_its_field_shows() {
        // Saturdays at half past two in New York, on the Sunday the clocks go forward.
        let there = "2026-02-28T07:30:00Z";
        let given = stored(series("FREQ=WEEKLY;BYDAY=SA", there, Some(NEW_YORK)));
        let form = opened(&given, EditScope::Series);
        let skipped = turn(&form, start_day("2026-03-08"), &given);
        let said = german(&skipped.said);
        assert!(
            said.starts_with("02:30 gibt es am 8. März 2026 in New York"),
            "{said}"
        );
        assert_eq!(on_days(&skipped.form, &given), "SU");
        let days = EventRepeatChange::Weekdays(vec![Weekday::Sunday, Weekday::Monday]);
        let form = repeats(&skipped.form, days, &given).form;
        let form = changed(&form, start_time("03:30"), &given);
        assert_eq!(on_days(&form, &given), "MO,SU");
        let form = changed(&form, start_day("2026-03-09"), &given);
        assert_eq!(on_days(&form, &given), "MO,TU");
    }

    #[test]
    fn at_midnight_is_still_on_the_day_shown() {
        // On March 27 the clocks of Nuuk go from eleven in the evening to midnight.
        let there = "2027-03-05T01:30:00Z";
        let given = stored(series("FREQ=WEEKLY;BYDAY=TH", there, Some("America/Nuuk")));
        let form = opened(&given, EditScope::Series);
        let form = changed(&form, start_day("2027-03-27"), &given);
        assert!(event_form_shown(&form, &given).start.gap.is_some());
        assert_eq!(on_days(&form, &given), "SA");
        let days = EventRepeatChange::Weekdays(vec![Weekday::Saturday, Weekday::Sunday]);
        let form = repeats(&form, days, &given).form;
        let form = changed(&form, start_time("22:30"), &given);
        assert_eq!(on_days(&form, &given), "SA,SU");
    }
}

#[test]
fn a_form_goes_to_a_frontend_and_back() {
    let given = stored(on_utc());
    let form = opened(&given, EditScope::Series);
    let text = serde_json::to_string(&form).unwrap();
    assert_eq!(serde_json::from_str::<EventForm>(&text).unwrap(), form);
    assert!(matches!(form.times.start_clock, EdgeClock::Zone { .. }));
    let args = json!([{ "time_zones": "none" }, BERLIN]).to_string();
    let zone = crate::rule_call::call_rule("zone_of_new", &args);
    assert_eq!(zone.as_deref(), Ok("null"));
}
