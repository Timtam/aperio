use serde_json::json;

use super::*;
use crate::message::spoken::say;
use crate::question::Answers;
use crate::typed_times::TypedTime;
use crate::Reminder;

#[path = "event_form/series_tests.rs"]
mod of_a_series;
#[path = "event_form/zones_tests.rs"]
mod of_its_zones;

const BERLIN: &str = "Europe/Berlin";
const NEW_YORK: &str = "America/New_York";

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn at(text: &str) -> DateTime<Utc> {
    text.parse().unwrap()
}

fn event(facts: serde_json::Value) -> Event {
    let mut event = json!({
        "id": "e", "calendar_id": "home", "title": "Besprechung",
        "start": "2026-12-28T08:00:00Z", "end": "2026-12-28T09:00:00Z", "all_day": false,
        "reminders": [], "attendees": [], "tzid": BERLIN, "end_tzid": BERLIN,
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
    });
    let facts = facts.as_object().unwrap().clone();
    event.as_object_mut().unwrap().extend(facts);
    serde_json::from_value(event).expect("an event")
}

/// Mondays at nine in Berlin, from December 28 on.
fn mondays() -> Event {
    event(json!({
        "id": "s",
        "recurrence": { "rrule": "FREQ=WEEKLY;BYDAY=MO", "exceptions": [] },
    }))
}

/// Its second one.
fn second() -> Event {
    Event {
        start: at("2027-01-04T08:00:00Z"),
        end: at("2027-01-04T09:00:00Z"),
        ..mondays()
    }
}

fn before_start(minutes: i64) -> Reminder {
    let reminder = json!({
        "kind": { "type": "relative", "minutes_before": minutes }, "sound": null,
    });
    serde_json::from_value(reminder).unwrap()
}

fn placed(minutes: i64, attach: bool) -> PlacedReminder {
    PlacedReminder {
        reminder: before_start(minutes),
        attach,
    }
}

fn calendar(id: &str, name: &str) -> FormCalendar {
    FormCalendar {
        id: id.into(),
        name: name.into(),
        account_id: "local".into(),
        is_offered: true,
        end_zone: true,
        occurrence_zone: true,
        clears_zone: true,
        ..FormCalendar::default()
    }
}

fn calendars() -> Vec<FormCalendar> {
    vec![
        FormCalendar {
            default_reminders: vec![placed(15, true), placed(5, false)],
            signature: Some("Gruß, Ada".into()),
            ..calendar("home", "Privat")
        },
        FormCalendar {
            default_reminders: vec![placed(30, true)],
            signature: Some("Ada Lovelace, Analyse".into()),
            supports_scheduling: true,
            always_notifies_attendees: true,
            notifier_name: Some("iCloud".into()),
            invites_by_file: true,
            ..calendar("work", "Arbeit")
        },
        FormCalendar {
            read_only: true,
            is_offered: false,
            ..calendar("feed", "Feiertage")
        },
        FormCalendar {
            time_zones: CalendarZones::NoZone,
            ..calendar("plain", "Schlicht")
        },
    ]
}

fn given(on: EventFormOn) -> EventFormGiven {
    EventFormGiven {
        on,
        calendars: calendars(),
        device: Some(BERLIN.into()),
        today: day("2026-12-30"),
    }
}

fn stored(shown: Event) -> EventFormGiven {
    given(EventFormOn::Stored {
        shown,
        slot: None,
        series: None,
        is_scope_asked: false,
        knows_private: true,
    })
}

/// The second Monday, opened from its reminder.
fn of_series(series: Option<Event>) -> EventFormGiven {
    given(EventFormOn::Stored {
        shown: second(),
        slot: Some(second().start),
        series,
        is_scope_asked: false,
        knows_private: true,
    })
}

fn opened(given: &EventFormGiven, scope: EditScope) -> EventForm {
    EventForm::opened(given, "home", scope, &[])
}

fn new(given: &EventFormGiven) -> EventForm {
    EventForm::of_new(
        &NewEventIn {
            calendar_id: "home",
            title: "",
            day: Some(day("2026-12-31")),
            time: None,
            now: at("2026-12-30T10:10:00Z"),
        },
        given,
    )
}

fn german(message: &Message) -> String {
    say("de", message)
}

fn turn(form: &EventForm, change: EventFormChange, given: &EventFormGiven) -> EventFormTurn {
    match event_form_with(form, change, given, &Said::default()) {
        Step::Done(turn) => turn,
        other => panic!("{other:?}"),
    }
}

fn changed(form: &EventForm, change: EventFormChange, given: &EventFormGiven) -> EventForm {
    turn(form, change, given).form
}

fn answers(id: &str, choice: &str) -> Said {
    Said {
        answers: Answers::from([(id.to_owned(), choice.to_owned())]),
        go: false,
    }
}

fn typed(edge: ZoneEdge, part: TimePart, to: &str) -> EventFormChange {
    EventFormChange::Time {
        edge,
        part,
        to: to.into(),
    }
}

fn start_day(to: &str) -> EventFormChange {
    typed(ZoneEdge::Start, TimePart::Date, to)
}

fn start_time(to: &str) -> EventFormChange {
    typed(ZoneEdge::Start, TimePart::Time, to)
}

fn zone(edge: ZoneEdge, zone: Option<&str>) -> EventFormChange {
    EventFormChange::Zone {
        edge,
        pick: EdgePick::Zone {
            zone: zone.map(str::to_owned),
        },
    }
}

fn fields(form: &EventForm) -> String {
    let TypedTimes { start, end, .. } = &form.times;
    format!("{} {} – {} {}", start.date, start.time, end.date, end.time)
}

fn saved(form: &EventForm, given: &EventFormGiven, said: &Said) -> FormToSave {
    event_form_to_save(form, given, said).expect("nothing stands against it")
}

fn refusal(form: &EventForm, given: &EventFormGiven) -> String {
    match event_form_to_save(form, given, &Said::default()) {
        Err(Halt::Refused(why)) => german(&why),
        other => panic!("{other:?}"),
    }
}

fn rule_shown(form: &EventForm, given: &EventFormGiven) -> Option<String> {
    match event_form_shown(form, given).repeat {
        RepeatFieldShown::Fields { repeat, .. } => repeat.rrule,
        other => panic!("{other:?}"),
    }
}

fn read(form: &EventForm, given: &EventFormGiven) -> Option<String> {
    match event_form_shown(form, given).repeat {
        RepeatFieldShown::ToRead { text } => Some(german(&text)),
        RepeatFieldShown::Unsaid => None,
        RepeatFieldShown::Fields { .. } => panic!("it can be changed"),
    }
}

mod a_new_event {
    use super::*;

    #[test]
    fn has_an_hour_and_what_its_calendar_gives_it() {
        let given = given(EventFormOn::New);
        let form = new(&given);
        assert_eq!(fields(&form), "2026-12-31 09:00 – 2026-12-31 10:00");
        assert_eq!(form.reminders, [placed(15, true)]);
        assert_eq!(
            signature_in(&form.description).as_deref(),
            Some("Gruß, Ada")
        );
        let typed = EventForm {
            title: "Kaffee".into(),
            ..form
        };
        let saves = saved(&typed, &given, &Said::default());
        assert_eq!(saves.edited.start, at("2026-12-31T08:00:00Z"));
        assert_eq!(saves.edited.tzid.as_deref(), Some(BERLIN));
        assert!(saves.use_calendar_defaults);
        assert_eq!(saves.edited.reminders, [], "they come from the calendar");
        assert_eq!(saves.private_reminders, Some(Vec::new()));
    }

    #[test]
    fn has_those_of_another_calendar_there() {
        let given = given(EventFormOn::New);
        let to = |id: &str| EventFormChange::Calendar { to: id.into() };
        let form = changed(&new(&given), to("work"), &given);
        assert_eq!(form.reminders, [placed(30, true)]);
        let signature = signature_in(&form.description);
        assert_eq!(signature.as_deref(), Some("Ada Lovelace, Analyse"));
        let back = changed(&form, to("home"), &given);
        assert_eq!(back, new(&given), "nothing was chosen");
    }

    #[test]
    fn keeps_what_was_chosen_in_another_calendar() {
        let given = given(EventFormOn::New);
        let mut form = new(&given);
        form.description = "Ohne Gruß".into();
        let to = vec![placed(60, true)];
        let form = changed(&form, EventFormChange::Reminders { to }, &given);
        let to = EventFormChange::Calendar { to: "work".into() };
        let form = changed(&form, to, &given);
        assert_eq!(form.reminders, [placed(60, true)]);
        assert_eq!(form.description, "Ohne Gruß", "it was taken out");
        let named = EventForm {
            title: "Kaffee".into(),
            ..form
        };
        let saves = saved(&named, &given, &Said::default());
        assert!(!saves.use_calendar_defaults);
        assert_eq!(saves.edited.reminders, [before_start(60)]);
    }

    #[test]
    fn is_not_saved_without_what_it_needs() {
        let given = given(EventFormOn::New);
        let form = new(&given);
        assert_eq!(refusal(&form, &given), "Bitte gib einen Titel ein.");
        let form = EventForm {
            title: "Kaffee".into(),
            ..form
        };
        let nowhere = EventForm {
            calendar_id: String::new(),
            ..form.clone()
        };
        assert_eq!(refusal(&nowhere, &given), "Bitte wähle einen Kalender.");
        let half = changed(&form, start_day("2026-12-"), &given);
        assert_eq!(refusal(&half, &given), "Das angegebene Datum ist ungültig.");
    }

    #[test]
    fn is_not_saved_at_a_time_its_clock_skips() {
        let given = given(EventFormOn::New);
        let form = EventForm {
            title: "Kaffee".into(),
            ..new(&given)
        };
        let form = changed(&form, start_day("2027-03-28"), &given);
        let skipped = turn(&form, start_time("02:30"), &given);
        let gap = "02:30 gibt es am 28. März 2027 in Berlin nicht: Die Uhren werden vorgestellt. \
                   Wähle eine andere Uhrzeit.";
        assert_eq!(german(&skipped.said), gap);
        let shown = event_form_shown(&skipped.form, &given);
        assert_eq!(shown.start.gap.as_ref().map(german).as_deref(), Some(gap));
        assert_eq!(refusal(&skipped.form, &given), gap);
    }
}

mod an_event_that_is_stored {
    use super::*;

    #[test]
    fn is_saved_as_it_was_where_nothing_changed() {
        let event = event(json!({
            "start": "2026-12-28T08:00:42Z", "location": "Raum 1", "description": "Zeile",
            "tzid": NEW_YORK, "end_tzid": NEW_YORK,
        }));
        let given = stored(event.clone());
        let form = opened(&given, EditScope::Series);
        assert_eq!(fields(&form), "2026-12-28 03:00 – 2026-12-28 04:00");
        let shown = event_form_shown(&form, &given);
        let label = |sentence: &crate::message::Sentence| german(&sentence.clone().into());
        assert_eq!(label(&shown.start.time_label), "Startzeit (New York)");
        assert_eq!(shown.times_notes.len(), 1);
        assert_eq!(
            label(&shown.times_notes[0].label),
            "Auf diesem Gerät (Berlin)"
        );
        let here = "Montag, 28. Dezember, 09:00 bis 10:00";
        assert_eq!(german(&shown.times_notes[0].text), here);
        let FormToSave { edited, .. } = saved(&form, &given, &Said::default());
        assert_eq!([edited.start, edited.end], [event.start, event.end]);
        assert_eq!(edited.tzid, event.tzid);
        assert_eq!(edited.typed_in.as_deref(), Some(NEW_YORK));
        assert!(!event_form_changed(&form, &form, &given, false).is_changed);
    }

    #[test]
    fn is_as_it_was_once_everything_is_taken_back() {
        let given = stored(event(json!({})));
        let form = opened(&given, EditScope::Series);
        let is_changed = |now: &EventForm| event_form_changed(now, &form, &given, false).is_changed;
        let time = |to: &str| EventFormChange::Time {
            edge: ZoneEdge::Start,
            part: TimePart::Time,
            to: to.into(),
        };
        let was = form.times.start.time.clone();
        let reminders = |to: Vec<PlacedReminder>| EventFormChange::Reminders { to };
        let more = [form.reminders.clone(), vec![placed(1, true)]].concat();
        for [there, back] in [
            [time("03:20"), time(&was)],
            [true, false].map(|to| EventFormChange::AllDay { to }),
            [reminders(more), reminders(form.reminders.clone())],
            ["Asia/Tokyo", BERLIN].map(|to| zone(ZoneEdge::Start, Some(to))),
        ] {
            let said = format!("{there:?}");
            let there = changed(&form, there, &given);
            assert!(is_changed(&there), "{said}");
            let back = changed(&there, back, &given);
            assert!(!is_changed(&back), "{said}: {back:?}");
        }
        assert!(event_form_changed(&form, &form, &given, true).is_changed);
    }

    #[test]
    fn shows_the_reminders_of_its_calendar_and_leaves_them_there() {
        let given = stored(event(json!({})));
        let private = [before_start(1)];
        let form = EventForm::opened(&given, "home", EditScope::Series, &private);
        assert_eq!(form.reminders, [placed(15, true), placed(1, false)]);
        let saves = saved(&form, &given, &Said::default());
        assert_eq!(saves.edited.reminders, []);
        assert_eq!(saves.private_reminders.as_deref(), Some(&private[..]));
        assert!(!saves.use_calendar_defaults, "it exists already");
        // Whole days are reminded of in days.
        let all_day = changed(&form, EventFormChange::AllDay { to: true }, &given);
        assert_eq!(all_day.reminders.len(), 2);
        assert_ne!(all_day.reminders[0], placed(15, true));
        assert_eq!(all_day.reminders[1], placed(1, false));
    }

    #[test]
    fn says_nothing_of_reminders_nobody_could_read() {
        let mut given = stored(event(json!({})));
        if let EventFormOn::Stored { knows_private, .. } = &mut given.on {
            *knows_private = false;
        }
        let form = opened(&given, EditScope::Series);
        assert_eq!(
            saved(&form, &given, &Said::default()).private_reminders,
            None
        );
        let to = vec![placed(1, false)];
        let form = changed(&form, EventFormChange::Reminders { to }, &given);
        let saves = saved(&form, &given, &Said::default());
        assert_eq!(saves.private_reminders, Some(vec![before_start(1)]));
    }

    #[test]
    fn of_whole_days_keeps_them() {
        let event = event(json!({
            "all_day": true, "start": "2026-12-27T23:00:00Z", "end": "2026-12-29T23:00:00Z",
            "tzid": null, "end_tzid": null,
        }));
        let given = stored(event.clone());
        let form = opened(&given, EditScope::Series);
        assert_eq!(fields(&form), "2026-12-28 00:00 – 2026-12-29 00:00");
        assert_eq!(event_form_shown(&form, &given).start.zone, None);
        let FormToSave { edited, .. } = saved(&form, &given, &Said::default());
        assert_eq!([edited.start, edited.end], [event.start, event.end]);
    }

    #[test]
    fn says_when_its_invitation_can_go_out() {
        let event = event(json!({
            "calendar_id": "work", "attendees": ["kim@example.com"], "invites_by_file": true,
        }));
        let given = stored(event);
        let form = opened(&given, EditScope::Series);
        assert!(event_form_shown(&form, &given).sends_invitation);
        let and_typed = |form: &EventForm, is_guest_typed| {
            let opened = opened(&given, EditScope::Series);
            let changed = event_form_changed(form, &opened, &given, is_guest_typed);
            changed.sends_later.map(|why| german(&why))
        };
        let later = |form: &EventForm| and_typed(form, false);
        assert_eq!(later(&form), None);
        let to = vec![placed(1, true)];
        let reminds = changed(&form, EventFormChange::Reminders { to }, &given);
        let only = "Speichere zuerst. Danach verschickst du die Einladung mit \
                    „Einladung verschicken …“.";
        assert_eq!(later(&reminds).as_deref(), Some(only));
        let elsewhere = EventForm {
            location: "Raum 2".into(),
            ..form.clone()
        };
        let offers = "Speichere zuerst. Danach bietet Aperio an, die Einladung mit dem neuen \
                      Stand zu verschicken.";
        assert_eq!(and_typed(&form, true).as_deref(), Some(offers));
        assert_eq!(later(&elsewhere).as_deref(), Some(offers));
    }
}

mod an_event_that_is_only_read {
    use super::*;

    #[test]
    fn says_why_and_is_saved_as_it_came() {
        let event = event(json!({ "calendar_id": "feed", "title": "" }));
        let given = stored(event.clone());
        let form = opened(&given, EditScope::Series);
        let shown = event_form_shown(&form, &given);
        assert!(shown.is_to_read && shown.is_calendar_to_read && shown.is_view_only);
        let hint = german(&shown.hint.unwrap().into());
        assert!(
            hint.starts_with("Dieser Kalender lässt sich nicht bearbeiten"),
            "{hint}"
        );
        assert_eq!(
            shown.repeat,
            RepeatFieldShown::ToRead {
                text: event_text("recurrence.none").into(),
            }
        );
        let FormToSave { edited, .. } = saved(&form, &given, &Said::default());
        assert_eq!(edited.title, "", "nobody is asked for one");
        assert_eq!(edited.start, event.start);
    }

    #[test]
    fn can_be_somebody_elses_meeting() {
        let mut given = stored(event(json!({
            "calendar_id": "work", "organized_elsewhere": true, "attendees": ["kim@example.com"],
            "recurrence": { "rrule": "FREQ=WEEKLY;BYDAY=MO", "exceptions": [] },
        })));
        given.calendars[1].invitations_reply_only = true;
        given.calendars[1].supports_event_color = true;
        let form = opened(&given, EditScope::Series);
        let shown = event_form_shown(&form, &given);
        assert!(
            shown.is_to_read && !shown.is_view_only,
            "it can be answered"
        );
        assert!(!shown.has_color && !shown.asks_to_notify && shown.ways.is_empty());
        assert_eq!(shown.notice, None);
        assert_eq!(read(&form, &given).as_deref(), Some("jeden Montag"));
    }

    #[test]
    fn is_a_files_one_until_its_calendar_is_known_to_take_it() {
        let given = of_file(Some("robin@example.com"), Some("FREQ=WEEKLY;BYDAY=MO"));
        let form = opened(&given, EditScope::Series);
        assert!(event_form_shown(&form, &given).is_to_read);
        assert_eq!(read(&form, &given).as_deref(), Some("jeden Montag"));
        let waits = refusal(&form, &given);
        assert!(waits.contains("„Privat“"), "{waits}");
        let becomes = |to| changed(&form, EventFormChange::Becomes { to }, &given);
        assert!(event_form_shown(&becomes(ImportedAs::Invitation), &given).is_to_read);
        let without = becomes(ImportedAs::SetAside);
        assert!(!event_form_shown(&without, &given).is_to_read);
        assert_eq!(without.attendees, [""; 0]);
        let typed = EventForm {
            title: "Meine Tagung".into(),
            ..without
        };
        let to = ImportedAs::Invitation;
        let theirs = changed(&typed, EventFormChange::Becomes { to }, &given);
        assert_eq!(theirs.title, "Tagung", "it is what the file says again");
        assert_eq!(theirs.attendees.len(), 2);
        let once = of_file(Some("robin@example.com"), None);
        let form = opened(&once, EditScope::Series);
        assert_eq!(read(&form, &once).as_deref(), Some("Keine"));
    }
}

/// From Monday, 11 January 2027 on.
fn of_file(organizer: Option<&str>, rrule: Option<&str>) -> EventFormGiven {
    let item = json!({
        "uid": "u", "title": "Tagung", "description": null, "location": null,
        "start": "2027-01-11T08:00:00Z", "end": "2027-01-11T09:00:00Z", "all_day": false,
        "recurrence": rrule.map(|rrule| json!({ "rrule": rrule, "exceptions": [] })),
        "tzid": BERLIN, "end_tzid": BERLIN, "reminders": [],
        "attendees": ["kim@example.com", "robin@example.com"], "organizer": organizer,
    });
    let item = serde_json::from_value(item).expect("an event of a file");
    given(EventFormOn::File { item })
}

mod an_event_of_a_file {
    use super::*;

    #[test]
    fn keeps_the_guests_you_changed_in_every_calendar_that_takes_it_alike() {
        let given = of_file(None, None);
        let form = opened(&given, EditScope::Series);
        let mine = ["kim@example.com", "ada@example.com"];
        let to = mine.map(String::from).to_vec();
        let form = changed(&form, EventFormChange::Guests { to }, &given);
        let into = |form: &EventForm, calendar: &str, taken: ImportedAs| {
            let to = calendar.into();
            let form = changed(form, EventFormChange::Calendar { to }, &given);
            assert_eq!(form.becomes, None, "not known there yet");
            changed(&form, EventFormChange::Becomes { to: taken }, &given)
        };
        let there = into(&form, "work", ImportedAs::New);
        assert_eq!(there.attendees, mine);
        let aside = into(&there, "plain", ImportedAs::SetAside);
        assert_eq!(aside.attendees, [""; 0]);
        let to = vec!["ada@example.com".into()];
        let aside = changed(&aside, EventFormChange::Guests { to }, &given);
        let aside = into(&aside, "home", ImportedAs::SetAside);
        assert_eq!(aside.attendees, ["ada@example.com"]);
        let back = into(&aside, "work", ImportedAs::New);
        assert_eq!(back.attendees, ["kim@example.com", "robin@example.com"]);
    }

    #[test]
    fn says_its_rule_where_the_fields_cannot() {
        let last_workday = "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1";
        let said = |rrule: Option<&str>| {
            let given = of_file(None, rrule);
            match event_form_shown(&opened(&given, EditScope::Series), &given).repeat {
                RepeatFieldShown::Fields { beyond, text, .. } => (beyond, german(&text)),
                other => panic!("{other:?}"),
            }
        };
        let (note, text) = said(Some(last_workday));
        let note = note.expect("the fields name the last Monday");
        assert_eq!(german(&note.label.into()), "Genaue Wiederholung");
        assert_eq!(german(&note.text), text);
        assert_ne!(text, "");
        // And in words also where they can, or where it does not repeat.
        let (note, text) = said(Some("FREQ=WEEKLY;BYDAY=MO;UNTIL=20270201T080000Z"));
        assert_eq!(note, None);
        assert!(text.contains("Montag") && text.contains("2027"), "{text}");
        assert_eq!(said(None), (None, "Keine".into()));
    }
}

mod a_series {
    use super::*;

    #[test]
    fn moves_its_rule_with_its_start() {
        let given = stored(mondays());
        let form = opened(&given, EditScope::Series);
        assert_eq!(
            rule_shown(&form, &given).as_deref(),
            Some("FREQ=WEEKLY;BYDAY=MO")
        );
        let form = changed(&form, start_day("2026-12-29"), &given);
        assert_eq!(
            rule_shown(&form, &given).as_deref(),
            Some("FREQ=WEEKLY;BYDAY=TU")
        );
        let edited = saved(&form, &given, &Said::default()).edited;
        assert_eq!(edited.repeat.rrule.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO"));
        assert_eq!(
            edited.repeat.set, None,
            "the save moves it as the fields do"
        );
    }

    #[test]
    fn names_its_days_from_where_they_were_chosen() {
        let given = stored(mondays());
        let form = opened(&given, EditScope::Series);
        let form = changed(&form, start_day("2026-12-29"), &given);
        let days = vec![crate::Weekday::Tuesday, crate::Weekday::Thursday];
        let change = EventRepeatChange::Weekdays(days);
        let form = changed(&form, EventFormChange::Repeat { change }, &given);
        let both = Some("FREQ=WEEKLY;BYDAY=TU,TH");
        assert_eq!(rule_shown(&form, &given).as_deref(), both);
        assert_eq!(form.set.map(|set| set.at), Some(at("2026-12-29T08:00:00Z")));
        let form = changed(&form, start_day("2026-12-30"), &given);
        let moved = Some("FREQ=WEEKLY;BYDAY=WE,FR");
        assert_eq!(rule_shown(&form, &given).as_deref(), moved);
    }

    #[test]
    fn moves_from_one_of_its_occurrences_too() {
        let given = of_series(Some(mondays()));
        let form = opened(&given, EditScope::Series);
        let form = changed(&form, start_day("2027-01-05"), &given);
        assert_eq!(
            rule_shown(&form, &given).as_deref(),
            Some("FREQ=WEEKLY;BYDAY=TU")
        );
        let to = EditScope::ThisAndFuture;
        let form = changed(&form, EventFormChange::Scope { to }, &given);
        assert_eq!(
            rule_shown(&form, &given).as_deref(),
            Some("FREQ=WEEKLY;BYDAY=TU")
        );
    }

    #[test]
    fn is_shown_beside_one_occurrence_and_not_changed_there() {
        let given = of_series(Some(mondays()));
        let form = opened(&given, EditScope::Occurrence);
        let said = "jeden Montag. Ändern lässt sie sich unter „Ganze Serie“ oder \
                    „Diesen und alle folgenden“.";
        assert_eq!(read(&form, &given).as_deref(), Some(said));
        let shown = event_form_shown(&form, &given);
        let offered: Vec<_> = shown
            .scope
            .offered
            .iter()
            .map(|one| one.is_chosen)
            .collect();
        assert_eq!(offered, [true, false, false]);
        // A rule that was changed under another scope stays there.
        let to = EditScope::Series;
        let whole = changed(&form, EventFormChange::Scope { to }, &given);
        let change = EventRepeatChange::Interval(2);
        let whole = changed(&whole, EventFormChange::Repeat { change }, &given);
        let to = EditScope::Occurrence;
        let one = turn(&whole, EventFormChange::Scope { to }, &given);
        let left = "Die geänderte Wiederholung gilt hier nicht.";
        assert_eq!(german(&one.said), left);
        assert_eq!(read(&one.form, &given).as_deref(), Some(said));
    }

    #[test]
    fn that_could_not_be_read_leaves_its_occurrence() {
        let given = of_series(None);
        let form = opened(&given, EditScope::Occurrence);
        let shown = event_form_shown(&form, &given);
        assert!(shown.scope.offered.is_empty() && shown.scope.note.is_some());
        assert_eq!(
            saved(&form, &given, &Said::default()).edited.start,
            second().start
        );
        let whole = EventForm {
            scope: EditScope::Series,
            ..form
        };
        let why = "Die Serie konnte nicht geladen werden. Versuche es noch einmal, oder \
                   bearbeite nur diesen Termin.";
        assert_eq!(refusal(&whole, &given), why);
    }

    #[test]
    fn that_repeats_no_more_is_an_event_like_any_other() {
        let single = Event {
            recurrence: None,
            ..mondays()
        };
        let given = given(EventFormOn::Stored {
            shown: single.clone(),
            slot: Some(second().start),
            series: Some(single),
            is_scope_asked: false,
            knows_private: true,
        });
        let form = opened(&given, EditScope::Occurrence);
        assert_eq!(event_form_shown(&form, &given).scope, ScopeShown::default());
    }
}

mod another_zone {
    use super::*;

    /// Mondays and Thursdays at one in the night are Sundays and Wednesdays in New York.
    fn nights() -> Event {
        let recurrence = json!({ "rrule": "FREQ=WEEKLY;BYDAY=MO,TH", "exceptions": [] });
        Event {
            recurrence: serde_json::from_value(recurrence).unwrap(),
            start: at("2026-12-28T00:00:00Z"),
            end: at("2026-12-28T01:00:00Z"),
            ..mondays()
        }
    }

    #[test]
    fn keeps_a_series_on_its_days() {
        let given = stored(mondays());
        let form = opened(&given, EditScope::Series);
        let turn = turn(&form, zone(ZoneEdge::Start, Some(NEW_YORK)), &given);
        assert_eq!(
            german(&turn.said),
            "Zeitzone Beginn: New York. Zeitzone Ende ebenfalls New York. Die Serie beginnt zum \
             selben Zeitpunkt: Montag, 28. Dezember, 03:00 bis 04:00 auf dieser Uhr."
        );
        let edited = saved(&turn.form, &given, &Said::default()).edited;
        assert_eq!(edited.start, mondays().start);
        assert_eq!(edited.tzid.as_deref(), Some(NEW_YORK));
        assert!(edited.repeat.answer.is_some() && edited.repeat.clock.is_some());
    }

    #[test]
    fn asks_which_days_count_where_they_part() {
        let given = stored(nights());
        let form = opened(&given, EditScope::Series);
        let pick = || zone(ZoneEdge::Start, Some(NEW_YORK));
        let step = event_form_with(&form, pick(), &given, &Said::default());
        let Step::Ask(question) = step else {
            panic!("it is another day there: {step:?}");
        };
        assert_eq!(german(&question.title), "Welcher Wochentag soll gelten?");
        assert_eq!(
            german(&question.text),
            "In New York fällt der Beginn auf Sonntag, 27. Dezember, 19:00; die Regel sagt \
             jeden Montag und Donnerstag."
        );
        let labels: Vec<_> = question
            .choices
            .iter()
            .map(|one| german(&one.label))
            .collect();
        assert_eq!(
            labels,
            [
                "Jeden Montag und Donnerstag, wie die Regel sagt (Termine liegen danach einen Tag später)",
                "Jeden Mittwoch und Sonntag, wo die Termine jetzt liegen",
            ]
        );
        assert_eq!(
            question.leave.map(|label| german(&label)).as_deref(),
            Some("Zeitzone nicht ändern")
        );
        let now = event_form_with(&form, pick(), &given, &answers("days", "now"));
        let Step::Done(now) = now else { panic!() };
        assert_eq!(fields(&now.form), "2026-12-27 19:00 – 2026-12-27 20:00");
        assert_eq!(
            now.form.repeat.rrule.as_deref(),
            Some("FREQ=WEEKLY;BYDAY=SU,WE")
        );
        assert!(
            german(&now.said).ends_with("Wiederholt sich jeden Mittwoch und Sonntag."),
            "{}",
            german(&now.said)
        );
        let rule = event_form_with(&form, pick(), &given, &answers("days", "rule"));
        let Step::Done(rule) = rule else { panic!() };
        assert_eq!(fields(&rule.form), "2026-12-28 19:00 – 2026-12-28 20:00");
        let moved = "Die Serie beginnt jetzt am Montag, 28. Dezember, 19:00 auf dieser Uhr.";
        assert!(german(&rule.said).contains(moved), "{}", german(&rule.said));
    }

    #[test]
    fn of_a_series_does_not_count_for_one_occurrence() {
        let given = of_series(Some(mondays()));
        let form = opened(&given, EditScope::Series);
        let there = changed(&form, zone(ZoneEdge::Start, Some(NEW_YORK)), &given);
        assert!(there.answered.is_some() && there.unanswered.is_some());
        assert_eq!(fields(&there), "2027-01-04 03:00 – 2027-01-04 04:00");
        let to = EditScope::Occurrence;
        let one = turn(&there, EventFormChange::Scope { to }, &given);
        // Its zone counts for that one as well: its calendar keeps one for it.
        assert_eq!(fields(&one.form), "2027-01-04 03:00 – 2027-01-04 04:00");
        assert_eq!(one.form.answered, None);
        let said = german(&one.said);
        assert!(
            said.contains("Die Antworten zur Zeitzone gelten hier nicht"),
            "{said}"
        );
    }

    #[test]
    fn waits_for_a_start_that_was_moved() {
        let given = stored(mondays());
        let form = opened(&given, EditScope::Series);
        let moved = changed(&form, start_time("10:00"), &given);
        let shown = event_form_shown(&moved, &given);
        let waits = shown.start.zone.unwrap().waits.expect("it is not saved");
        let why = "Zeitzone Beginn nicht geändert: Speichere zuerst den geänderten Beginn, dann \
                   wähle die Zeitzone.";
        assert_eq!(german(&waits.into()), why);
        let pick = zone(ZoneEdge::Start, Some(NEW_YORK));
        let Step::Refused { why: said } = event_form_with(&moved, pick, &given, &Said::default())
        else {
            panic!("nothing is chosen");
        };
        assert_eq!(german(&said), why);
    }

    #[test]
    fn is_not_saved_where_its_calendar_keeps_none() {
        let mut given = given(EventFormOn::New);
        given.calendars.push(FormCalendar {
            time_zones: CalendarZones::Only(vec![BERLIN.into()]),
            ..calendar("berlin", "Nur Berlin")
        });
        let form = EventForm {
            title: "Kaffee".into(),
            ..new(&given)
        };
        let there = changed(&form, zone(ZoneEdge::Start, Some(NEW_YORK)), &given);
        let to = EventFormChange::Calendar {
            to: "berlin".into(),
        };
        let there = changed(&there, to, &given);
        let why = "Dieser Kalender kann die Zeitzone New York nicht speichern. Wähle eine andere \
                   Zeitzone oder einen anderen Kalender.";
        assert_eq!(refusal(&there, &given), why);
        let shown = event_form_shown(&there, &given);
        assert!(shown
            .times_notes
            .iter()
            .any(|note| german(&note.text) == why));
    }
}

mod an_earlier_event {
    use super::*;

    fn earlier() -> Event {
        event(json!({
            "id": "old", "calendar_id": "work", "title": "Runde", "location": "Raum 3",
            "description": "Wie immer", "attendees": ["kim@example.com"],
            "start": "2026-11-02T08:00:00Z", "end": "2026-11-02T10:30:00Z",
            "reminders": [{ "kind": { "type": "relative", "minutes_before": 45 }, "sound": null }],
            "recurrence": {
                "rrule": "FREQ=WEEKLY;BYDAY=MO;UNTIL=20270201T080000Z",
                "exceptions": ["2026-11-09T08:00:00Z"],
            },
        }))
    }

    #[test]
    fn lends_everything_but_its_day() {
        let given = given(EventFormOn::New);
        let EventFormFilled { form, note } =
            event_form_filled(&new(&given), &earlier(), false, &given);
        assert_eq!(note, None);
        assert_eq!(form.calendar_id, "work");
        assert_eq!(fields(&form), "2026-12-31 09:00 – 2026-12-31 11:30");
        assert_eq!(form.location, "Raum 3");
        assert!(form.description.starts_with("Wie immer"));
        let signature = signature_in(&form.description);
        assert_eq!(signature.as_deref(), Some("Ada Lovelace, Analyse"));
        assert_eq!(form.reminders, [placed(45, true)]);
        assert!(!form.notify, "nobody decided to write to them");
        let rule = form.repeat.rrule.as_deref();
        assert_eq!(rule, Some("FREQ=WEEKLY;BYDAY=MO;UNTIL=20270201T235959Z"));
    }

    #[test]
    fn brings_no_signature_back_that_was_taken_out() {
        let given = given(EventFormOn::New);
        let mut form = new(&given);
        assert!(signature_in(&form.description).is_some());
        form.description = String::new();
        let form = event_form_filled(&form, &earlier(), false, &given).form;
        assert_eq!(form.description, "Wie immer");
        let to = EventFormChange::Calendar { to: "home".into() };
        assert_eq!(changed(&form, to, &given).description, "Wie immer");
    }

    #[test]
    fn says_why_it_goes_elsewhere() {
        let given = given(EventFormOn::New);
        let of = |calendar: &str| Event {
            calendar_id: calendar.into(),
            ..earlier()
        };
        let note = |calendar: &str, stays| {
            let filled = event_form_filled(&new(&given), &of(calendar), stays, &given);
            assert_eq!(filled.form.calendar_id, "home");
            filled.note.map(|note| german(&note))
        };
        assert_eq!(
            note("feed", false).as_deref(),
            Some("„Feiertage“ nimmt keine neuen Termine an. Der Termin kommt in „Privat“.")
        );
        assert!(note("gone", false).is_some());
        assert_eq!(note("work", true), None, "you chose where it is");
    }

    #[test]
    fn that_is_over_lends_no_repeat() {
        let given = given(EventFormOn::New);
        let mut over = earlier();
        over.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY;UNTIL=20261229T080000Z".into();
        let filled = event_form_filled(&new(&given), &over, false, &given);
        assert_eq!(filled.form.repeat.rrule, None);
    }

    #[test]
    fn of_whole_days_lends_how_many() {
        let given = given(EventFormOn::New);
        let days = event(json!({
            "all_day": true, "start": "2026-11-01T23:00:00Z", "end": "2026-11-04T23:00:00Z",
            "tzid": null, "end_tzid": null,
        }));
        let filled = event_form_filled(&new(&given), &days, false, &given);
        assert!(filled.form.all_day);
        let days = filled.form.times.days().unwrap();
        assert_eq!(days, [day("2026-12-31"), day("2027-01-02")]);
        assert_eq!(filled.form.reminders_from, RemindersFrom::Calendar);
    }

    #[test]
    fn of_whole_days_ends_as_shown_once_it_has_times_again() {
        let on_utc = EventFormGiven {
            device: Some("UTC".into()),
            ..given(EventFormOn::New)
        };
        let days = event(json!({
            "calendar_id": "plain", "all_day": true, "tzid": null, "end_tzid": null,
            "start": "2026-11-02T00:00:00Z", "end": "2026-11-05T00:00:00Z",
        }));
        let filled = event_form_filled(&new(&on_utc), &days, false, &on_utc);
        let timed = changed(&filled.form, EventFormChange::AllDay { to: false }, &on_utc);
        let [_, end] = timed.times.moments(false, crate::Zone::UTC);
        let TypedTime { date, time, .. } = &timed.times.end;
        assert_eq!(end, Some(at(&format!("{date}T{time}:00Z"))));
        assert_eq!(date, "2027-01-02");
    }
}

mod its_guests {
    use super::*;

    fn guests(form: &EventForm, given: &EventFormGiven) -> EventFormTurn {
        let to = vec!["kim@example.com".into()];
        turn(form, EventFormChange::Guests { to }, given)
    }

    #[test]
    fn are_told_by_whoever_does_that() {
        let given = given(EventFormOn::New);
        let to = EventFormChange::Calendar { to: "work".into() };
        let form = changed(&new(&given), to, &given);
        let with_kim = guests(&form, &given);
        let told = "iCloud informiert die Teilnehmer über jede Änderung.";
        assert_eq!(german(&with_kim.said), told);
        let shown = event_form_shown(&with_kim.form, &given);
        assert_eq!(
            shown.notice.map(|said| german(&said)).as_deref(),
            Some(told)
        );
        let ways: Vec<_> = shown
            .ways
            .iter()
            .map(|way| (way.way, way.is_chosen))
            .collect();
        assert_eq!(
            ways,
            [
                (InvitationWay::Provider, true),
                (InvitationWay::File, false)
            ]
        );
        let to = InvitationWay::File;
        let by_file = changed(&with_kim.form, EventFormChange::Way { to }, &given);
        assert_eq!(event_form_shown(&by_file, &given).notice, None);
    }

    /// Whoever organizes it is part of it anyway.
    #[test]
    fn are_apart_from_the_organizer() {
        let me = |given: &mut EventFormGiven| {
            let work = given.calendars.iter_mut().find(|it| it.id == "work");
            work.unwrap().organizer = Some("me@work.example".into());
        };
        let organizer = |form: &EventForm, given| event_form_shown(form, given).organizer;
        let mut given = given(EventFormOn::New);
        me(&mut given);
        let to = |id: &str| EventFormChange::Calendar { to: id.into() };
        assert_eq!(organizer(&new(&given), &given), None);
        let at_work = changed(&new(&given), to("work"), &given);
        assert_eq!(organizer(&at_work, &given).unwrap(), "me@work.example");

        // Another calendar of the account can be who invites, until it goes elsewhere.
        let mut given = stored(event(json!({
            "calendar_id": "home", "organizer": "family@group.example",
        })));
        me(&mut given);
        let form = opened(&given, EditScope::Series);
        assert_eq!(organizer(&form, &given).unwrap(), "family@group.example");
        let moved = changed(&form, to("work"), &given);
        assert_eq!(organizer(&moved, &given).unwrap(), "me@work.example");
    }

    #[test]
    fn hear_of_a_cancellation_only_after_you_said_so() {
        let given = stored(event(json!({
            "calendar_id": "work", "attendees": ["kim@example.com"],
        })));
        let form = opened(&given, EditScope::Series);
        let to = || EventFormChange::Way {
            to: InvitationWay::File,
        };
        let Step::Ask(question) = event_form_with(&form, to(), &given, &Said::default()) else {
            panic!("iCloud cancels it for them");
        };
        assert_eq!(german(&question.title), "Einladung selbst verschicken?");
        assert!(question.then.is_some(), "it is the last one");
        let agreed = event_form_with(&form, to(), &given, &answers("sure", "yes"));
        let Step::Done(agreed) = agreed else { panic!() };
        assert_eq!(agreed.form.way, Some(InvitationWay::File));
    }

    #[test]
    fn are_invited_as_you_chose_in_every_calendar_that_can() {
        let mut given = given(EventFormOn::New);
        given.calendars.push(FormCalendar {
            supports_scheduling: true,
            invites_by_file: true,
            ..calendar("exchange", "Büro")
        });
        given.calendars.push(FormCalendar {
            supports_scheduling: true,
            ..calendar("shared", "Team")
        });
        let into = |form: &EventForm, id: &str| {
            let to = EventFormChange::Calendar { to: id.into() };
            turn(form, to, &given)
        };
        let chosen = |form: &EventForm| {
            let ways = event_form_shown(form, &given).ways;
            ways.iter().find(|way| way.is_chosen).map(|way| way.way)
        };
        let form = into(&new(&given), "work").form;
        let to = InvitationWay::File;
        let form = changed(
            &guests(&form, &given).form,
            EventFormChange::Way { to },
            &given,
        );
        let there = into(&form, "exchange");
        assert_eq!(chosen(&there.form), Some(InvitationWay::File));
        let there = into(&there.form, "shared");
        assert_eq!(chosen(&there.form), None, "there is nothing to choose");
        let back = into(&there.form, "work");
        assert_eq!(chosen(&back.form), Some(InvitationWay::File));
    }
}
