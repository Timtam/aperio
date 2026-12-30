//! A series opened at one of its occurrences: how much of it is meant, and its zone
//! (DESIGN-event-time-zone.md, H8–H19, K8).

use super::*;
use crate::event_repeat::DayOffered;
use crate::{RecurrenceFrequency, Weekday};

const TOKYO: &str = "Asia/Tokyo";
const WAY_OUT: &str = "Ändern lässt sie sich unter „Ganze Serie“ oder „Diesen und alle folgenden“.";
const WHOLE: EditScope = EditScope::Series;
const TAIL: EditScope = EditScope::ThisAndFuture;
const ONLY: EditScope = EditScope::Occurrence;

fn series(rrule: &str, start: &str) -> Event {
    let start = at(start);
    Event {
        start,
        end: start + chrono::Duration::hours(1),
        ..event(json!({ "id": "s", "recurrence": { "rrule": rrule, "exceptions": [] } }))
    }
}

/// Mondays at half past four in Berlin since July: half past eleven the same Monday in Tokyo,
/// so nothing is asked. In winter they are an hour later there until they move with the series.
fn mondays_since_july() -> Event {
    series("FREQ=WEEKLY;BYDAY=MO", "2026-07-06T14:30:00Z")
}

const MONDAY_IN_WINTER: &str = "2026-12-07T15:30:00Z";

/// Mondays and Thursdays at nine in the evening in Berlin since November 2: the next day at
/// five in Tokyo, so it is asked which days count.
fn evenings() -> Event {
    series("FREQ=WEEKLY;BYDAY=MO,TH", "2026-11-02T20:00:00Z")
}

const MONDAY: &str = "2026-12-07T20:00:00Z";
const THURSDAY: &str = "2026-12-10T20:00:00Z";

/// `series` at `slot`, as from a reminder: how much of it is meant is chosen in the form. Its
/// calendar keeps no zone of an occurrence.
fn at_slot(series: &Event, slot: &str) -> EventFormGiven {
    let start = at(slot);
    let shown = Event {
        start,
        end: start + (series.end - series.start),
        ..series.clone()
    };
    changed_there(series, slot, shown)
}

/// `series` at `slot`, which the calendar has as `shown`.
fn changed_there(series: &Event, slot: &str, shown: Event) -> EventFormGiven {
    let mut given = given(EventFormOn::Stored {
        shown,
        slot: Some(at(slot)),
        series: Some(series.clone()),
        is_scope_asked: false,
        knows_private: true,
    });
    given.calendars[0].occurrence_zone = false;
    given
}

/// The row a calendar has of an occurrence it changed on its own.
fn own_row(series: &Event, slot: &str, start: &str) -> Event {
    let start = at(start);
    Event {
        id: format!("s::rid::{slot}"),
        recurrence: None,
        start,
        end: start + (series.end - series.start),
        ..series.clone()
    }
}

fn scoped(form: &EventForm, to: EditScope, given: &EventFormGiven) -> EventFormTurn {
    turn(form, EventFormChange::Scope { to }, given)
}

fn repeats(form: &EventForm, change: EventRepeatChange, given: &EventFormGiven) -> EventForm {
    changed(form, EventFormChange::Repeat { change }, given)
}

/// `form` in `zone`, where nothing is asked.
fn picked(form: &EventForm, name: &str, given: &EventFormGiven) -> EventFormTurn {
    turn(form, zone(ZoneEdge::Start, Some(name)), given)
}

fn asked(form: &EventForm, change: EventFormChange, given: &EventFormGiven) -> Question {
    match event_form_with(form, change, given, &Said::default()) {
        Step::Ask(question) => question,
        other => panic!("{other:?}"),
    }
}

/// `form` in `name`, its days as `choice` has them.
fn answered(form: &EventForm, name: &str, choice: &str, given: &EventFormGiven) -> EventFormTurn {
    let change = zone(ZoneEdge::Start, Some(name));
    match event_form_with(form, change, given, &answers("days", choice)) {
        Step::Done(turn) => turn,
        other => panic!("{other:?}"),
    }
}

/// Without what it does not say of its days.
fn on_days(form: &EventForm, given: &EventFormGiven) -> String {
    let rule = rule_shown(form, given).unwrap_or_default();
    let days = rule.split(';').find_map(|part| part.strip_prefix("BYDAY="));
    days.unwrap_or_default().to_owned()
}

fn fields_shown(form: &EventForm, given: &EventFormGiven) -> crate::event_repeat::EventRepeatShown {
    match event_form_shown(form, given).repeat {
        RepeatFieldShown::Fields { fields, .. } => fields,
        other => panic!("{other:?}"),
    }
}

/// "am 2."
fn day_of_month(form: &EventForm, given: &EventFormGiven) -> String {
    let days = fields_shown(form, given).days;
    let chosen = days.into_iter().find(|one: &DayOffered| one.is_chosen);
    german(&chosen.expect("one of them").words)
}

fn begins(form: &EventForm, given: &EventFormGiven) -> DateTime<Utc> {
    saved(form, given, &Said::default()).edited.start
}

mod all_of_it {
    use super::*;

    #[test]
    fn moves_the_occurrence_that_is_open_as_the_rest() {
        let given = at_slot(&mondays_since_july(), MONDAY_IN_WINTER);
        let form = opened(&given, WHOLE);
        let turn = picked(&form, TOKYO, &given);
        assert_eq!(fields(&turn.form), "2026-12-07 23:30 – 2026-12-08 00:30");
        let said = german(&turn.said);
        let ends = "Der Termin beginnt jetzt am Montag, 7. Dezember, 23:30 auf dieser Uhr.";
        assert!(said.ends_with(ends), "{said}");
        let edited = saved(&turn.form, &given, &Said::default()).edited;
        assert_eq!(edited.start, at("2026-12-07T14:30:00Z"));
        assert_eq!(edited.end, at("2026-12-07T15:30:00Z"));
        assert_eq!(edited.tzid.as_deref(), Some(TOKYO));
        assert_eq!(edited.end_tzid.as_deref(), Some(TOKYO));
        // Nobody moved it.
        assert_eq!(edited.repeat.occurrence_start, Some(edited.start));
    }

    #[test]
    fn is_asked_about_its_own_first_day() {
        let given = at_slot(&evenings(), MONDAY);
        let form = opened(&given, WHOLE);
        let question = asked(&form, zone(ZoneEdge::Start, Some(TOKYO)), &given);
        assert!(question.leaves_first);
        let text = german(&question.text);
        let start = "fällt der Beginn der Serie auf Dienstag, 3. November 2026, 05:00";
        assert!(text.contains(start), "{text}");
        let rule = answered(&form, TOKYO, "rule", &given);
        assert_eq!(fields(&rule.form), "2026-12-07 05:00 – 2026-12-07 06:00");
        let moved = "Der Termin beginnt jetzt am Montag, 7. Dezember, 05:00 auf dieser Uhr.";
        let said = german(&rule.said);
        assert!(said.contains(moved), "{said}");
        assert_eq!(on_days(&rule.form, &given), "MO,TH");
        assert_eq!(begins(&rule.form, &given), at("2026-12-06T20:00:00Z"));

        let now = answered(&form, TOKYO, "now", &given);
        assert_eq!(fields(&now.form), "2026-12-08 05:00 – 2026-12-08 06:00");
        let said = german(&now.said);
        assert!(!said.contains("beginnt jetzt"), "{said}");
        assert_eq!(on_days(&now.form, &given), "TU,FR");
        let edited = saved(&now.form, &given, &Said::default()).edited;
        assert_eq!(edited.start, at(MONDAY));
        let answer = edited.repeat.answer.unwrap();
        assert_eq!(answer.series.rrule, "FREQ=WEEKLY;BYDAY=TU,FR");
    }

    /// Read against where the occurrence was, the series would begin on a Monday there, and
    /// the fields would take its rule back a day.
    #[test]
    fn names_its_days_from_where_it_was_put() {
        let late = series("FREQ=WEEKLY;BYDAY=MO,TH", "2026-07-06T15:30:00Z");
        let given = at_slot(&late, "2026-12-07T16:30:00Z");
        let form = answered(&opened(&given, WHOLE), TOKYO, "now", &given).form;
        assert_eq!(fields(&form), "2026-12-08 00:30 – 2026-12-08 01:30");
        assert_eq!(on_days(&form, &given), "TU,FR");
    }

    #[test]
    fn moves_its_rule_with_a_changed_occurrence_too() {
        let mondays = mondays_since_july();
        let own = own_row(&mondays, MONDAY_IN_WINTER, MONDAY_IN_WINTER);
        let given = changed_there(&mondays, MONDAY_IN_WINTER, own);
        let form = picked(&opened(&given, WHOLE), "Europe/London", &given).form;
        assert_eq!(on_days(&form, &given), "MO");
        let form = changed(&form, start_day("2026-12-08"), &given);
        assert_eq!(on_days(&form, &given), "TU");
    }

    #[test]
    fn says_its_days_from_its_start_and_not_from_a_changed_occurrence() {
        // Both were moved from Monday to Wednesday. A rule that stays is not named.
        let weekly = series("FREQ=WEEKLY", "2026-07-06T14:30:00Z");
        let own = own_row(&weekly, MONDAY_IN_WINTER, "2026-12-09T15:30:00Z");
        let given = changed_there(&weekly, MONDAY_IN_WINTER, own);
        let said = german(&picked(&opened(&given, WHOLE), "Europe/London", &given).said);
        assert!(!said.contains("Wiederholt sich"), "{said}");

        let own = own_row(&evenings(), MONDAY, "2026-12-09T20:00:00Z");
        let given = changed_there(&evenings(), MONDAY, own);
        let now = answered(&opened(&given, WHOLE), TOKYO, "now", &given);
        let said = german(&now.said);
        let days = "Wiederholt sich jeden Dienstag und Freitag.";
        assert!(said.ends_with(days), "{said}");

        // Its end is spelled anew there, and its one day is that of its start.
        let until = series("FREQ=WEEKLY;UNTIL=20270301T225959Z", "2026-11-02T20:00:00Z");
        let own = own_row(&until, MONDAY, "2026-12-09T20:00:00Z");
        let given = changed_there(&until, MONDAY, own);
        let said = german(&picked(&opened(&given, WHOLE), TOKYO, &given).said);
        let days = "Wiederholt sich jeden Dienstag.";
        assert!(said.ends_with(days), "{said}");
    }

    #[test]
    fn leaves_a_changed_occurrence_at_its_time() {
        let mut daily = series("FREQ=DAILY", "2026-07-01T08:00:00Z");
        daily.recurrence.as_mut().unwrap().exceptions = vec![at("2026-12-08T09:00:00Z")];
        let slot = "2026-12-07T09:00:00Z";
        let given = changed_there(&daily, slot, own_row(&daily, slot, "2026-12-07T09:30:00Z"));
        let turn = picked(&opened(&given, WHOLE), TOKYO, &given);
        assert_eq!(fields(&turn.form), "2026-12-07 18:30 – 2026-12-07 19:30");
        let said = german(&turn.said);
        assert!(!said.contains("beginnt jetzt"), "{said}");
        assert_eq!(begins(&turn.form, &given), at("2026-12-07T09:30:00Z"));
    }

    #[test]
    fn has_its_own_zones_where_an_occurrence_has_others() {
        let flight = Event {
            end_tzid: Some(NEW_YORK.into()),
            ..mondays_since_july()
        };
        let own = Event {
            tzid: Some(TOKYO.into()),
            end_tzid: Some(TOKYO.into()),
            ..own_row(&flight, MONDAY_IN_WINTER, MONDAY_IN_WINTER)
        };
        let given = changed_there(&flight, MONDAY_IN_WINTER, own);
        let form = opened(&given, WHOLE);
        let end = event_form_shown(&form, &given).end.zone.unwrap();
        let button = german(&end.button.into());
        assert!(button.starts_with("Zeitzone Ende: New York"), "{button}");
        // An end that was apart stays where its start goes elsewhere.
        let form = picked(&form, "Europe/London", &given).form;
        let edited = saved(&form, &given, &Said::default()).edited;
        assert_eq!(edited.tzid.as_deref(), Some("Europe/London"));
        assert_eq!(edited.end_tzid.as_deref(), Some(NEW_YORK));
    }

    #[test]
    fn has_an_answer_and_a_day_you_typed_since() {
        let given = at_slot(&evenings(), MONDAY);
        let form = answered(&opened(&given, WHOLE), TOKYO, "rule", &given).form;
        let zone = event_form_shown(&form, &given).start.zone.unwrap();
        assert_eq!(zone.waits, None, "the answer put it there, not you");
        let form = changed(&form, start_day("2026-12-14"), &given);
        let edited = saved(&form, &given, &Said::default()).edited;
        assert_eq!(edited.start, at("2026-12-13T20:00:00Z"));
        let put = Some(at("2026-12-06T20:00:00Z"));
        assert_eq!(edited.repeat.occurrence_start, put);
        // One you moved before waits for the save.
        let form = changed(&opened(&given, WHOLE), start_day("2026-12-14"), &given);
        let zone = event_form_shown(&form, &given).start.zone.unwrap();
        assert!(zone.waits.is_some());
    }

    #[test]
    fn of_days_that_gets_times_is_in_the_zone_here() {
        let days = Event {
            all_day: true,
            start: at("2026-11-01T23:00:00Z"),
            end: at("2026-11-02T23:00:00Z"),
            tzid: None,
            end_tzid: None,
            ..evenings()
        };
        let given = at_slot(&days, "2026-12-06T23:00:00Z");
        let form = opened(&given, WHOLE);
        let form = changed(&form, EventFormChange::AllDay { to: false }, &given);
        let form = changed(&form, start_time("09:00"), &given);
        let edited = saved(&form, &given, &Said::default()).edited;
        assert!(!edited.all_day);
        assert_eq!(edited.start, at("2026-12-07T08:00:00Z"));
        assert_eq!(edited.tzid.as_deref(), Some(BERLIN));
        assert_eq!(edited.end_tzid.as_deref(), Some(BERLIN));
    }

    #[test]
    fn that_repeats_again_is_asked_about_when_it_is_saved() {
        let given = at_slot(&evenings(), MONDAY);
        let form = repeats(
            &opened(&given, WHOLE),
            EventRepeatChange::Frequency(None),
            &given,
        );
        let form = picked(&form, TOKYO, &given).form;
        let weekly = Some(RecurrenceFrequency::Weekly);
        let form = repeats(&form, EventRepeatChange::Frequency(weekly), &given);
        let days = vec![Weekday::Monday, Weekday::Thursday];
        let form = repeats(&form, EventRepeatChange::Weekdays(days), &given);
        let Err(Halt::Ask(question)) = event_form_to_save(&form, &given, &Said::default()) else {
            panic!("its days part there");
        };
        let text = german(&question.text);
        let start = "fällt der Beginn der Serie auf Dienstag, 3. November 2026, 05:00";
        assert!(text.contains(start), "{text}");
        let edited = saved(&form, &given, &answers("days", "rule")).edited;
        assert_eq!(edited.tzid.as_deref(), Some(TOKYO));
        assert!(edited.repeat.answer.is_some());
    }
}

mod another_part_of_it {
    use super::*;

    /// Every Monday on the clock of Tokyo, chosen for the whole series.
    fn mondays_in_tokyo() -> (EventFormGiven, EventForm) {
        let given = at_slot(&mondays_since_july(), MONDAY_IN_WINTER);
        let form = picked(&opened(&given, WHOLE), TOKYO, &given).form;
        (given, form)
    }

    /// Mondays and Thursdays that became Tuesdays and Fridays there.
    fn evenings_in_tokyo() -> (EventFormGiven, EventForm) {
        let given = at_slot(&evenings(), MONDAY);
        let form = answered(&opened(&given, WHOLE), TOKYO, "now", &given).form;
        (given, form)
    }

    /// The rest is a series of its own (K8): the zone applies there as well, and only the
    /// answer goes.
    #[test]
    fn keeps_the_zone_for_the_rest_without_its_answers() {
        let (given, form) = mondays_in_tokyo();
        let rest = scoped(&form, TAIL, &given);
        assert_eq!(fields(&rest.form), "2026-12-08 00:30 – 2026-12-08 01:30");
        assert_eq!(
            german(&rest.said),
            "Die Antworten zur Zeitzone gelten hier nicht; die Zeiten stehen wieder wie vorher: \
             Dienstag, 8. Dezember, 00:30 bis 01:30."
        );
        let whole = scoped(&rest.form, WHOLE, &given);
        assert_eq!(german(&whole.said), "", "nothing was answered for the rest");
        assert_eq!(fields(&whole.form), fields(&rest.form));
        // The save answers it anew, once.
        let edited = saved(&whole.form, &given, &Said::default()).edited;
        assert_eq!(edited.start, at("2026-12-07T14:30:00Z"));
        assert_eq!(edited.repeat.occurrence_start, Some(edited.start));
    }

    #[test]
    fn says_why_the_zone_does_not_count_for_one() {
        let (given, form) = mondays_in_tokyo();
        let one = scoped(&form, ONLY, &given);
        assert_eq!(fields(&one.form), "2026-12-07 16:30 – 2026-12-07 17:30");
        assert_eq!(
            german(&one.said),
            "Zeitzone Beginn und Ende: Berlin. Die Antworten zur Zeitzone gelten hier nicht; die \
             Zeiten stehen wieder wie vorher: Montag, 7. Dezember, 16:30 bis 17:30. Die gewählte \
             Zeitzone Tokyo gilt hier nicht. Dieser Kalender speichert für einen einzelnen Termin \
             keine eigene Zeitzone."
        );
    }

    #[test]
    fn has_the_rule_of_before() {
        let (given, form) = evenings_in_tokyo();
        assert_eq!(on_days(&form, &given), "TU,FR");
        let rest = scoped(&form, TAIL, &given).form;
        assert_eq!(on_days(&rest, &given), "MO,TH");
        let whole = scoped(&rest, WHOLE, &given).form;
        assert_eq!(on_days(&whole, &given), "MO,TH");
        for (form, start) in [
            (
                &whole,
                "der Beginn der Serie auf Dienstag, 3. November 2026",
            ),
            (&rest, "der Beginn auf Dienstag, 8. Dezember, 05:00"),
        ] {
            let asks = event_form_to_save(form, &given, &Said::default());
            let Err(Halt::Ask(question)) = asks else {
                panic!("the answer is gone");
            };
            let text = german(&question.text);
            assert!(text.contains(start), "{text}");
        }
        let edited = saved(&rest, &given, &answers("days", "now")).edited;
        let rule = edited.repeat.answer.unwrap().series.rrule;
        assert_eq!(rule, "FREQ=WEEKLY;BYDAY=TU,FR");
    }

    #[test]
    fn has_the_days_of_before_where_it_is_all_day_by_now() {
        let (given, form) = evenings_in_tokyo();
        let form = changed(&form, EventFormChange::AllDay { to: true }, &given);
        let rest = scoped(&form, TAIL, &given);
        assert_eq!(rest.form.times.start.date, "2026-12-07");
        assert_eq!(
            german(&rest.said),
            "Die Antworten zur Zeitzone gelten hier nicht; die Tage stehen wieder wie vorher: \
             Montag, 7. Dezember."
        );
    }

    #[test]
    fn has_what_was_deleted_of_before() {
        let mut deleted = mondays_since_july();
        deleted.recurrence.as_mut().unwrap().exceptions = vec![at("2026-12-14T15:30:00Z")];
        let given = at_slot(&deleted, MONDAY_IN_WINTER);
        let form = picked(&opened(&given, WHOLE), TOKYO, &given).form;
        let form = scoped(&scoped(&form, TAIL, &given).form, WHOLE, &given).form;
        let edited = saved(&form, &given, &Said::default()).edited;
        let moved = edited.repeat.answer.unwrap().exceptions;
        assert_eq!(moved, [at("2026-12-14T14:30:00Z")], "it moved once");
    }

    #[test]
    fn takes_back_every_answer_but_not_the_last_zone() {
        let (given, form) = mondays_in_tokyo();
        let form = picked(&form, NEW_YORK, &given).form;
        assert_eq!(fields(&form), "2026-12-07 10:30 – 2026-12-07 11:30");
        let rest = scoped(&form, TAIL, &given).form;
        assert_eq!(fields(&rest), "2026-12-07 10:30 – 2026-12-07 11:30");
        assert_eq!(rest.answered, None);
    }

    #[test]
    fn is_on_the_clocks_it_is_stored_on() {
        // Drawn before the series went to Berlin.
        let mut given = at_slot(&evenings(), MONDAY);
        if let EventFormOn::Stored { shown, .. } = &mut given.on {
            shown.tzid = Some(NEW_YORK.into());
            shown.end_tzid = Some(NEW_YORK.into());
        }
        let form = opened(&given, ONLY);
        assert_eq!(fields(&form), "2026-12-07 15:00 – 2026-12-07 16:00");
        let whole = scoped(&form, WHOLE, &given).form;
        assert_eq!(fields(&whole), "2026-12-07 21:00 – 2026-12-07 22:00");
        let one = scoped(&whole, ONLY, &given);
        assert_eq!(
            german(&one.said),
            "Zeitzone Beginn und Ende: New York. Die Zeiten stehen jetzt auf dieser Uhr: Montag, \
             7. Dezember, 15:00 bis 16:00."
        );
        assert_eq!(one.form, form, "as it was opened");
    }

    #[test]
    fn has_a_rule_changed_for_the_other() {
        let given = at_slot(&evenings(), THURSDAY);
        let days = || {
            EventRepeatChange::Weekdays(vec![Weekday::Monday, Weekday::Thursday, Weekday::Friday])
        };
        for (first, second) in [(WHOLE, TAIL), (TAIL, WHOLE)] {
            let form = repeats(&opened(&given, first), days(), &given);
            assert_eq!(on_days(&form, &given), "MO,TH,FR");
            let form = scoped(&form, second, &given).form;
            assert_eq!(on_days(&form, &given), "MO,TH,FR");
            // It moves by the days its start moved since.
            let form = changed(&form, start_day("2026-12-11"), &given);
            assert_eq!(on_days(&form, &given), "TU,FR,SA");
            let form = scoped(&form, first, &given).form;
            assert_eq!(on_days(&form, &given), "TU,FR,SA");
        }
    }

    #[test]
    fn moves_the_rule_with_a_day_typed_for_one() {
        let given = at_slot(&evenings(), THURSDAY);
        let form = changed(&opened(&given, ONLY), start_day("2026-12-11"), &given);
        let said = format!("jeden Montag und Donnerstag. {WAY_OUT}");
        assert_eq!(read(&form, &given), Some(said), "its save leaves that");
        assert_eq!(on_days(&scoped(&form, TAIL, &given).form, &given), "TU,FR");
    }

    #[test]
    fn says_once_that_a_changed_rule_does_not_count_for_one() {
        let given = at_slot(&evenings(), THURSDAY);
        let form = changed(&opened(&given, TAIL), start_day("2026-12-11"), &given);
        let days = [Weekday::Tuesday, Weekday::Wednesday, Weekday::Friday];
        let days = EventRepeatChange::Weekdays(days.to_vec());
        let form = repeats(&form, days, &given);
        let one = scoped(&form, ONLY, &given);
        let left = "Die geänderte Wiederholung gilt hier nicht.";
        assert_eq!(german(&one.said), left);
        let form = changed(&one.form, start_day("2026-12-12"), &given);
        let back = scoped(&form, TAIL, &given);
        assert_eq!(german(&back.said), "");
        assert_eq!(on_days(&back.form, &given), "WE,TH,SA", "a day later");
        // It is said without a time as well.
        let half = changed(&back.form, start_time(""), &given);
        assert_eq!(german(&scoped(&half, ONLY, &given).said), left);
    }

    #[test]
    fn says_nothing_of_a_rule_that_is_the_stored_one() {
        let given = at_slot(&evenings(), THURSDAY);
        let form = opened(&given, TAIL);
        let stored = vec![Weekday::Monday, Weekday::Thursday];
        let more = [&stored[..], &[Weekday::Wednesday]].concat();
        let form = repeats(&form, EventRepeatChange::Weekdays(more), &given);
        let form = repeats(&form, EventRepeatChange::Weekdays(stored), &given);
        assert_eq!(german(&scoped(&form, ONLY, &given).said), "");
        // Nor where only an answer moved it, which goes.
        let (given, form) = evenings_in_tokyo();
        let said = german(&scoped(&form, ONLY, &given).said);
        assert!(!said.contains("Die geänderte Wiederholung"), "{said}");
    }

    #[test]
    fn says_zones_and_rule_together() {
        let given = at_slot(&mondays_since_july(), MONDAY_IN_WINTER);
        let days = EventRepeatChange::Weekdays(vec![Weekday::Monday, Weekday::Tuesday]);
        let form = repeats(&opened(&given, WHOLE), days, &given);
        let form = picked(&form, TOKYO, &given).form;
        let one = scoped(&form, ONLY, &given);
        let said = german(&one.said);
        let begins = "Zeitzone Beginn und Ende: Berlin. Die Antworten zur Zeitzone gelten hier";
        assert!(said.starts_with(begins), "{said}");
        let ends = "Die geänderte Wiederholung gilt hier nicht.";
        assert!(said.ends_with(ends), "{said}");
        let read = read(&one.form, &given);
        assert_eq!(read, Some(format!("jeden Montag. {WAY_OUT}")));
    }

    #[test]
    fn has_its_times_back_on_the_clock_of_the_rule_that_comes_back() {
        let utc = Event {
            tzid: None,
            end_tzid: None,
            ..series("FREQ=WEEKLY;BYDAY=SU,WE", "2026-11-22T23:30:00Z")
        };
        let given = at_slot(&utc, "2026-11-25T23:30:00Z");
        let form = answered(&opened(&given, WHOLE), TOKYO, "now", &given).form;
        let form = repeats(&form, EventRepeatChange::Frequency(None), &given);
        let rest = scoped(&form, TAIL, &given);
        assert_eq!(fields(&rest.form), "2026-11-26 08:30 – 2026-11-26 09:30");
        assert_eq!(
            german(&rest.said),
            "Die Antworten zur Zeitzone gelten hier nicht; die Zeiten stehen wieder wie vorher: \
             Donnerstag, 26. November, 08:30 bis 09:30."
        );
    }

    /// Without a time the fields show the rule as it is, and what is added there counts from
    /// the start of before.
    #[test]
    fn keeps_its_days_while_a_time_is_typed() {
        let given = at_slot(&evenings(), THURSDAY);
        let form = changed(&opened(&given, TAIL), start_day("2026-12-11"), &given);
        let form = changed(&form, start_time(""), &given);
        assert_eq!(on_days(&form, &given), "MO,TH");
        let days = [Weekday::Monday, Weekday::Thursday, Weekday::Saturday];
        let days = EventRepeatChange::Weekdays(days.to_vec());
        let form = repeats(&form, days, &given);
        let form = changed(&form, start_time("21:00"), &given);
        assert_eq!(on_days(&form, &given), "TU,FR,SU");
    }
}

mod the_day_of_its_month {
    use super::*;

    fn monthly(change: EventForm, given: &EventFormGiven) -> EventForm {
        let monthly = Some(RecurrenceFrequency::Monthly);
        repeats(&change, EventRepeatChange::Frequency(monthly), given)
    }

    fn every_other(form: &EventForm, given: &EventFormGiven) -> EventForm {
        repeats(form, EventRepeatChange::Interval(2), given)
    }

    /// The series began on November 2, this one is on December 10.
    #[test]
    fn is_that_of_the_start_of_what_is_meant() {
        let given = at_slot(&evenings(), THURSDAY);
        let whole = monthly(opened(&given, WHOLE), &given);
        assert_eq!(day_of_month(&whole, &given), "am 2.");
        let whole = every_other(&whole, &given);
        assert_eq!(day_of_month(&whole, &given), "am 2.");
        let rest = scoped(&whole, TAIL, &given).form;
        assert_eq!(day_of_month(&rest, &given), "am 10.");
    }

    #[test]
    fn stays_while_a_time_is_typed() {
        for (scope, day) in [(WHOLE, "am 2."), (TAIL, "am 10.")] {
            for edge in [ZoneEdge::Start, ZoneEdge::End] {
                let given = at_slot(&evenings(), THURSDAY);
                let half = typed(edge, TimePart::Time, "");
                let half = changed(&opened(&given, scope), half, &given);
                let form = monthly(half, &given);
                assert_eq!(day_of_month(&form, &given), day);
                let form = every_other(&form, &given);
                assert_eq!(day_of_month(&form, &given), day);
                let form = changed(&form, typed(edge, TimePart::Time, "22:30"), &given);
                assert_eq!(day_of_month(&form, &given), day);
            }
        }
    }

    #[test]
    fn moves_with_a_day_typed_for_one() {
        let monthly = series("FREQ=MONTHLY", "2026-11-02T20:00:00Z");
        let given = at_slot(&monthly, "2026-12-02T20:00:00Z");
        let form = changed(&opened(&given, ONLY), start_day("2026-12-03"), &given);
        let said = format!("jeden Monat am 2. {WAY_OUT}");
        assert_eq!(read(&form, &given), Some(said));
        let rest = every_other(&scoped(&form, TAIL, &given).form, &given);
        assert_eq!(day_of_month(&rest, &given), "am 3.");
        let edited = saved(&rest, &given, &Said::default()).edited;
        let set = edited.repeat.set.map(|set| set.at);
        assert_eq!(set, Some(at("2026-12-03T20:00:00Z")));
    }

    /// Half past eleven in the evening on UTC is the next day here.
    #[test]
    fn is_read_on_the_clock_of_the_series() {
        let monthly = Event {
            tzid: None,
            end_tzid: None,
            ..series("FREQ=MONTHLY", "2026-11-02T23:30:00Z")
        };
        let given = at_slot(&monthly, "2026-12-02T23:30:00Z");
        let form = opened(&given, ONLY);
        let said = format!("jeden Monat am 2. {WAY_OUT}");
        assert_eq!(read(&form, &given), Some(said));
        let rest = every_other(&scoped(&form, TAIL, &given).form, &given);
        assert_eq!(day_of_month(&rest, &given), "am 2.");
        // Nor does the line go to another day where days get times.
        let days = Event {
            all_day: true,
            start: at("2026-12-01T23:00:00Z"),
            end: at("2026-12-02T23:00:00Z"),
            ..monthly
        };
        let given = at_slot(&days, "2026-12-01T23:00:00Z");
        let form = opened(&given, ONLY);
        let line = read(&form, &given);
        assert_eq!(line, Some(format!("jeden Monat am 2. {WAY_OUT}")));
        let timed = changed(&form, EventFormChange::AllDay { to: false }, &given);
        assert_eq!(read(&timed, &given), line);
    }
}

mod the_rest_of_it {
    use super::*;

    #[test]
    fn is_a_series_of_its_own_in_another_zone() {
        let mut deleted = evenings();
        deleted.recurrence.as_mut().unwrap().exceptions = vec![at("2026-12-14T20:00:00Z")];
        let given = at_slot(&deleted, MONDAY);
        let form = opened(&given, TAIL);
        let question = asked(&form, zone(ZoneEdge::Start, Some(TOKYO)), &given);
        let text = german(&question.text);
        let start = "fällt der Beginn auf Dienstag, 8. Dezember, 05:00";
        assert!(text.contains(start), "{text}");

        let now = answered(&form, TOKYO, "now", &given).form;
        assert_eq!(on_days(&now, &given), "TU,FR");
        let edited = saved(&now, &given, &Said::default()).edited;
        assert_eq!(edited.start, at(MONDAY));
        let answer = edited.repeat.answer.unwrap();
        assert_eq!(answer.series.start, at(MONDAY));

        // Mondays and Thursdays there: the first one is Sunday evening here.
        let rule = answered(&form, TOKYO, "rule", &given).form;
        let edited = saved(&rule, &given, &Said::default()).edited;
        assert_eq!(edited.start, at("2026-12-06T20:00:00Z"));
        assert_eq!(on_days(&rule, &given), "MO,TH");
    }

    #[test]
    fn has_the_zones_of_its_series() {
        let ends = Event {
            end_tzid: Some("Europe/London".into()),
            ..evenings()
        };
        let mut given = at_slot(&ends, MONDAY);
        if let EventFormOn::Stored { shown, .. } = &mut given.on {
            shown.end_tzid = Some(BERLIN.into());
        }
        let form = answered(&opened(&given, TAIL), TOKYO, "now", &given).form;
        let edited = saved(&form, &given, &Said::default()).edited;
        assert_eq!(edited.end_tzid.as_deref(), Some("Europe/London"));
    }

    #[test]
    fn has_a_zone_chosen_for_one() {
        let mut given = at_slot(&evenings(), MONDAY);
        given.calendars[0].occurrence_zone = true;
        let form = picked(&opened(&given, ONLY), "Europe/London", &given).form;
        let rest = scoped(&form, TAIL, &given);
        assert_eq!(german(&rest.said), "");
        assert_eq!(fields(&rest.form), "2026-12-07 20:00 – 2026-12-07 21:00");
        let one = scoped(&rest.form, ONLY, &given);
        assert_eq!(german(&one.said), "");
        // Both days are the same on either clock: nothing is asked.
        let edited = saved(&rest.form, &given, &Said::default()).edited;
        assert_eq!(edited.start, at(MONDAY));
        assert_eq!(edited.tzid.as_deref(), Some("Europe/London"));
    }

    /// The first occurrence went from Monday to Tuesday on its own, which has no rule.
    #[test]
    fn names_a_new_rule_from_where_it_begins() {
        let slot = "2026-11-02T20:00:00Z";
        let own = own_row(&evenings(), slot, "2026-11-03T20:00:00Z");
        let given = changed_there(&evenings(), slot, own);
        let form = scoped(&opened(&given, ONLY), TAIL, &given).form;
        let days = EventRepeatChange::Weekdays(vec![Weekday::Friday]);
        let form = repeats(&form, days, &given);
        assert_eq!(on_days(&form, &given), "FR");
        let edited = saved(&form, &given, &Said::default()).edited;
        assert_eq!(edited.repeat.set.map(|set| set.at), Some(edited.start));
    }
}

/// What its provider says of its repeat is not known (H18).
#[test]
fn a_changed_occurrence_says_nothing_of_the_repeat_once_only_it_is_meant() {
    let slot = "2026-11-12T20:00:00Z";
    let mut given = changed_there(
        &evenings(),
        slot,
        own_row(&evenings(), slot, "2026-11-12T23:30:00Z"),
    );
    if let EventFormOn::Stored {
        series,
        is_scope_asked,
        ..
    } = &mut given.on
    {
        *series = None;
        *is_scope_asked = true;
    }
    let form = opened(&given, ONLY);
    let shown = event_form_shown(&form, &given);
    assert_eq!(shown.repeat, RepeatFieldShown::Unsaid);
    assert!(shown.scope.offered.is_empty() && shown.scope.chosen.is_some());
}

/// Choosing what is chosen is no change (H11).
#[test]
fn the_same_part_and_the_same_repeat_again_change_nothing() {
    let given = at_slot(&evenings(), MONDAY);
    let form = answered(&opened(&given, WHOLE), TOKYO, "now", &given).form;
    let again = scoped(&form, WHOLE, &given);
    assert_eq!(
        (again.form, german(&again.said)),
        (form.clone(), String::new())
    );
    let weekly = Some(RecurrenceFrequency::Weekly);
    let again = repeats(&form, EventRepeatChange::Frequency(weekly), &given);
    assert_eq!(again, form);
}

/// A scope alone is nothing to save, also where its times are shown on another clock.
#[test]
fn another_part_of_it_is_no_change() {
    let mut nights = mondays_since_july();
    (nights.tzid, nights.end_tzid) = (None, None);
    let given = at_slot(&nights, MONDAY_IN_WINTER);
    let form = opened(&given, ONLY);
    let there = |now: &EventForm| event_form_changed(now, &form, &given, false);
    let whole = scoped(&form, WHOLE, &given).form;
    assert_ne!(whole.times, form.times);
    assert!(!there(&whole).is_changed);
    assert!(!there(&scoped(&whole, ONLY, &given).form).is_changed);
    let moved = changed(&whole, start_day("2026-12-08"), &given);
    assert!(there(&moved).is_changed);
}

/// Chosen while the time is still typed, it is the day the series begins on so far.
#[test]
fn its_days_are_those_of_the_start_it_had_while_that_is_half_typed() {
    let given = stored(series("FREQ=MONTHLY", "2026-07-06T14:30:00Z"));
    let form = opened(&given, WHOLE);
    let form = changed(&form, start_day("2026-07-08"), &given);
    let half = changed(&form, start_time(""), &given);
    let days = fields_shown(&half, &given).days;
    let sixth = days
        .iter()
        .position(|day| german(&day.words).contains("6."));
    let day = days[sixth.expect("the day it began on")].clone();
    let chosen = repeats(&half, EventRepeatChange::Day(day.day), &given);
    let whole = changed(&chosen, start_time("16:30"), &given);
    assert_eq!(
        rule_shown(&whole, &given).as_deref(),
        Some("FREQ=MONTHLY;BYMONTHDAY=8")
    );
}

/// Its fields show the last Monday, or the day of its start: that is not what it says.
#[test]
fn a_rule_the_fields_cannot_hold_stays_where_you_choose_what_is_chosen() {
    for rrule in [
        "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
        "FREQ=MONTHLY;BYMONTHDAY=1,15",
    ] {
        let mut series = evenings();
        series.recurrence.as_mut().unwrap().rrule = rrule.into();
        let given = stored(series);
        let form = opened(&given, WHOLE);
        let monthly = Some(RecurrenceFrequency::Monthly);
        let again = repeats(&form, EventRepeatChange::Frequency(monthly), &given);
        assert_eq!(again, form, "{rrule}");
        let other = repeats(&form, EventRepeatChange::Interval(2), &given);
        assert_ne!(other.repeat.rrule.as_deref(), Some(rrule));
    }
}

/// A rule shown as none stands beside it, and one that cannot move with its start is to be
/// chosen again: both go by choosing what the field has already.
#[test]
fn what_is_chosen_counts_again_where_its_rule_is_not_told_by_it() {
    let hourly = stored(series("FREQ=HOURLY", "2026-07-06T14:30:00Z"));
    let form = opened(&hourly, WHOLE);
    assert_eq!(rule_shown(&form, &hourly).as_deref(), Some("FREQ=HOURLY"));
    let gone = repeats(&form, EventRepeatChange::Frequency(None), &hourly);
    assert_eq!(rule_shown(&gone, &hourly), None);

    let last = "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1";
    let given = stored(series(last, "2026-07-31T14:30:00Z"));
    let form = changed(&opened(&given, WHOLE), start_day("2026-07-30"), &given);
    assert_eq!(rule_shown(&form, &given).as_deref(), Some(last));
    let monthly = Some(RecurrenceFrequency::Monthly);
    let again = repeats(&form, EventRepeatChange::Frequency(monthly), &given);
    let rule = rule_shown(&again, &given).expect("a rule");
    assert!(rule.starts_with("FREQ=MONTHLY") && rule != last, "{rule}");
}

/// Your answer goes to one occurrence or to the series: what says so stands where neither is
/// meant, before anybody answers.
#[test]
fn an_answer_is_not_taken_for_all_following_ones() {
    let series = evenings();
    let without_rule = Event {
        recurrence: None,
        ..series.clone()
    };
    for series in [&series, &without_rule] {
        let given = at_slot(series, THURSDAY);
        let note = |scope| event_form_shown(&opened(&given, scope), &given).answer_note;
        let said = german(&note(TAIL).expect("a note").into());
        assert!(said.starts_with("Eine Antwort geht an"), "{said}");
        assert_eq!([note(ONLY), note(WHOLE)], [None, None]);
    }
    let whole = stored(series);
    let shown = event_form_shown(&opened(&whole, TAIL), &whole);
    assert_eq!(shown.answer_note, None);
}
