use serde_json::{json, Value};

use super::*;
use crate::message::spoken::say;
use crate::{CalendarZones, Error, EventZoneCalendar};

const BERLIN: &str = "Europe/Berlin";
const NEW_YORK: &str = "America/New_York";

fn event(title: &str, fields: Value) -> ImportedEvent {
    let mut event = json!({
        "uid": title,
        "title": title,
        "start": "2026-11-18T13:00:00Z",
        "end": "2026-11-18T14:00:00Z",
        "all_day": false,
    });
    let all = event.as_object_mut().unwrap();
    all.extend(fields.as_object().unwrap().clone());
    serde_json::from_value(event).unwrap()
}

fn on(title: &str, start: &str, end: &str) -> ImportedEvent {
    event(title, json!({"tzid": start, "end_tzid": end}))
}

fn invitation() -> ImportedEvent {
    let fields = json!({
        "organizer": "Erika@example.org",
        "attendees": ["erika@example.org", "lea@example.org"],
    });
    event("Besprechung", fields)
}

/// One that has the UID of `title`.
fn there(title: &str) -> Event {
    let row = json!({
        "id": "e1",
        "calendar_id": "c1",
        "title": "Anders benannt",
        "start": "2026-11-18T13:00:00Z",
        "end": "2026-11-18T14:00:00Z",
        "all_day": false,
        "reminders": [],
        "attendees": [],
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z",
        "ical_uid": format!(" {title} "),
    });
    serde_json::from_value(row).unwrap()
}

fn storing(time_zones: CalendarZones, end_zone: bool) -> Target {
    Target {
        name: "Arbeit".into(),
        zones: EventZoneCalendar {
            time_zones,
            end_zone,
            ..EventZoneCalendar::default()
        },
        ..Target::default()
    }
}

fn arbeit() -> Target {
    storing(CalendarZones::Every, true)
}

fn only_berlin() -> Target {
    storing(CalendarZones::Only(vec![BERLIN.into()]), true)
}

fn looked(
    events: &[ImportedEvent],
    target: &Target,
    invitations: InvitationImport,
    holds: Holds<'_>,
) -> FileIntoCalendar {
    let into = IntoWhich {
        target,
        invitations,
        own: Some("mailto:ich@example.org"),
    };
    look_into(events, &into, holds)
}

fn plain(events: &[ImportedEvent], target: &Target, holds: Holds<'_>) -> FileIntoCalendar {
    looked(events, target, InvitationImport::NotKept, holds)
}

fn all_said(notes: &[Message]) -> Vec<String> {
    notes.iter().map(|note| say("de", note)).collect()
}

fn chosen(event: ImportedEvent, into: ImportedAs, held: Held) -> FromFile {
    FromFile { event, into, held }
}

fn new(event: ImportedEvent) -> FromFile {
    chosen(event, ImportedAs::New, Held::No)
}

#[test]
fn a_calendar_is_asked_for_the_time_of_the_whole_file() {
    let later = json!({"start": "2026-12-01T08:00:00Z", "end": "2026-12-01T09:00:00Z"});
    let events = [event("B", later), event("A", json!({}))];
    let (start, end) = time_of(&events).unwrap();
    assert_eq!(start.to_rfc3339(), "2026-11-18T12:59:00+00:00");
    assert_eq!(end.to_rfc3339(), "2026-12-01T09:01:00+00:00");
    assert_eq!(time_of(&[]), None);
}

#[test]
fn what_is_there_is_found_by_its_uid() {
    let events = [
        event("A", json!({})),
        event("B", json!({})),
        event("C", json!({"uid": null})),
    ];
    let rows = [there("A"), there("C")];
    let look = plain(&events, &arbeit(), Holds::These(&rows));
    let held: Vec<_> = look.rows.iter().map(|row| row.held).collect();
    assert_eq!(held, [Held::Yes, Held::No, Held::No]);
    assert_eq!(all_said(&look.rows[0].notes), ["steht schon in „Arbeit“"]);
    assert_eq!(
        all_said(&look.rows[0].notes_chosen),
        ["steht schon in „Arbeit“, wird als Kopie importiert"]
    );
    let there = "Schon in „Arbeit“: „A“. Abgewählt; wer einen anwählt, importiert ihn als Kopie.";
    assert_eq!(all_said(&look.notes), [there]);
    assert_eq!(say("de", &look.said), there);
}

#[test]
fn nothing_there_is_no_news() {
    let events = [event("A", json!({}))];
    let look = plain(&events, &arbeit(), Holds::These(&[]));
    assert_eq!(
        all_said(&look.notes),
        ["Nichts davon steht schon in „Arbeit“."]
    );
    assert_eq!(look.said, Message::default());
    // Nobody could find it by anything.
    let without = [event("A", json!({"uid": " "}))];
    for holds in [Holds::These(&[]), Holds::Unknowable, Holds::AtLeast(&[])] {
        let look = plain(&without, &arbeit(), holds);
        assert!(look.notes.is_empty());
        assert_eq!(look.rows[0].held, Held::No);
    }
}

#[test]
fn where_nobody_knows_what_is_there_it_is_said() {
    let events = [event("A", json!({}))];
    for (holds, held, words) in [
        (Holds::Unknowable, Held::Unknowable, "nicht erkennen"),
        (Holds::AtLeast(&[]), Held::Failed, "nicht prüfen"),
    ] {
        let look = plain(&events, &arbeit(), holds);
        assert_eq!(look.rows[0].held, held);
        let said = say("de", &look.said);
        assert!(said.contains(words), "{said}");
        assert_eq!(all_said(&look.notes), [said]);
        say("en", &look.said);
    }
}

#[test]
fn what_is_known_to_be_there_is_named_where_the_rest_is_not_known() {
    let events = [event("A", json!({})), event("B", json!({}))];
    let rows = [there("A")];
    let look = plain(&events, &arbeit(), Holds::AtLeast(&rows));
    let held: Vec<_> = look.rows.iter().map(|row| row.held).collect();
    assert_eq!(held, [Held::Yes, Held::Failed]);
    assert_eq!(
        say("de", &look.said),
        "Schon in „Arbeit“: „A“. Abgewählt; wer einen anwählt, importiert ihn als Kopie. \
         Ob noch mehr davon dort steht, konnte Aperio nicht prüfen."
    );
    assert_eq!(all_said(&look.notes), [say("de", &look.said)]);
}

#[test]
fn the_meeting_of_somebody_else_goes_in_as_the_calendar_takes_it() {
    let own = event("Meins", json!({"organizer": "ICH@example.org"}));
    let events = [event("Allein", json!({})), own, invitation()];
    let look = |keeps| looked(&events, &arbeit(), keeps, Holds::These(&[]));
    let into = |look: &FileIntoCalendar| look.rows.iter().map(|row| row.into).collect::<Vec<_>>();

    let set_aside = look(InvitationImport::NotKept);
    assert_eq!(
        into(&set_aside),
        [ImportedAs::New, ImportedAs::New, ImportedAs::SetAside]
    );
    // Asked before it is written.
    assert_eq!(set_aside.said, Message::default());
    assert_eq!(set_aside.rows[2].kept, None);

    let kept = look(InvitationImport::Kept);
    assert_eq!(into(&kept)[2], ImportedAs::Invitation);
    assert_eq!(
        say("de", &kept.said),
        "Einladungen von anderen behalten in „Arbeit“ Organisator und Teilnehmer, und niemand \
         wird benachrichtigt."
    );
    let alone = say("de", kept.rows[2].kept.as_ref().unwrap());
    assert!(
        alone.starts_with("Eine Einladung von Erika@example.org:"),
        "{alone}"
    );
    assert_eq!(kept.rows[1].kept, None);

    let tentative = look(InvitationImport::KeptTentative);
    for said in [&tentative.said, tentative.rows[2].kept.as_ref().unwrap()] {
        let said = say("de", said);
        assert!(said.contains("„Mit Vorbehalt“"), "{said}");
    }
}

#[test]
fn whoever_has_no_address_organizes_nothing_that_names_somebody() {
    let into = IntoWhich {
        target: &arbeit(),
        invitations: InvitationImport::Kept,
        own: None,
    };
    let look = look_into(&[invitation()], &into, Holds::These(&[]));
    assert_eq!(look.rows[0].into, ImportedAs::Invitation);
}

#[test]
fn a_zone_the_calendar_cannot_store_keeps_an_event_out() {
    let events = [
        on("Berlin", BERLIN, BERLIN),
        on("New York", NEW_YORK, NEW_YORK),
        on("Flug", BERLIN, NEW_YORK),
        event(
            "Messe",
            json!({"tzid": NEW_YORK, "end_tzid": NEW_YORK, "all_day": true}),
        ),
        event("Ohne Zone", json!({})),
    ];
    let refused = |target: &Target| {
        let rows = plain(&events, target, Holds::These(&[])).rows;
        let refused = rows.iter().map(|row| row.refused.is_some());
        refused.collect::<Vec<_>>()
    };
    assert_eq!(refused(&only_berlin()), [false, true, true, false, false]);
    let one_clock = storing(CalendarZones::Every, false);
    assert_eq!(refused(&one_clock), [false, false, true, false, false]);
    assert_eq!(refused(&arbeit()), [false; 5]);
    // It keeps none, so they go in without one (K7).
    assert_eq!(refused(&storing(CalendarZones::NoZone, true)), [false; 5]);

    let look = plain(&events, &only_berlin(), Holds::These(&[there("New York")]));
    assert_eq!(
        all_said(&look.rows[1].notes_chosen),
        [
            "steht schon in „Arbeit“",
            "Zeitzone New York kann dieser Kalender nicht speichern"
        ]
    );
    let way_out = "wähle einen anderen Kalender, oder öffne ihn im Editor und ändere dort die \
                   Zeitzone.";
    let zones = format!(
        "„Arbeit“ kann das nicht speichern: „New York“ (Zeitzone New York) und „Flug“ (Zeitzone \
         New York). Abgewählt; um einen davon zu importieren, {way_out}"
    );
    // No copy is offered of one it cannot take.
    let there = "Schon in „Arbeit“: „New York“. Abgewählt.";
    assert_eq!(all_said(&look.notes), [there, &zones]);
    assert_eq!(say("de", &look.said), format!("{zones} {there}"));
    assert_eq!(
        say("de", look.rows[2].refused.as_ref().unwrap()),
        format!(
            "„Arbeit“ kann das nicht speichern: „Flug“ (Zeitzone New York). Abgewählt; um ihn zu \
             importieren, {way_out}"
        )
    );
    say("en", &look.said);
}

#[test]
fn a_copy_is_offered_only_of_what_the_calendar_takes() {
    let events = [on("Berlin", BERLIN, BERLIN), on("Flug", NEW_YORK, BERLIN)];
    let rows = [there("Berlin"), there("Flug")];
    let look = plain(&events, &only_berlin(), Holds::These(&rows));
    assert_eq!(
        say("de", &look.notes[0]),
        "Schon in „Arbeit“: „Berlin“. Abgewählt; wer einen anwählt, importiert ihn als Kopie. \
         Auch schon dort und abgewählt: „Flug“."
    );
}

#[test]
fn an_event_takes_from_the_file_what_the_calendar_keeps() {
    let theirs = chosen(invitation(), ImportedAs::Invitation, Held::No);
    let made = theirs.as_new(&arbeit()).unwrap();
    assert_eq!(made.attendees.len(), 2);
    assert_eq!(made.organizer.as_deref(), Some("Erika@example.org"));
    assert!(made.organized_elsewhere && made.keeps_invitation);
    assert!(!made.send_invitations);
    assert_eq!(made.uid_to_keep.as_deref(), Some("Besprechung"));

    let mine = chosen(invitation(), ImportedAs::SetAside, Held::Yes);
    let made = mine.as_new(&arbeit()).unwrap();
    assert!(made.attendees.is_empty() && made.organizer.is_none());
    assert!(!made.organized_elsewhere && !made.keeps_invitation);
    // A copy has a UID of its own.
    assert_eq!(made.uid_to_keep, None);

    let own = new(invitation()).as_new(&arbeit()).unwrap();
    assert_eq!(own.attendees.len(), 2);
    assert_eq!(own.organizer.as_deref(), Some("Erika@example.org"));
    assert!(!own.organized_elsewhere);
}

#[test]
fn an_event_is_written_on_the_zones_it_has_there() {
    let zones = |event: &FromFile, target: &Target| {
        let made = event.as_new(target).unwrap();
        (made.tzid, made.end_tzid)
    };
    let flight = new(on("Flug", BERLIN, NEW_YORK));
    let both = (Some(BERLIN.to_owned()), Some(NEW_YORK.to_owned()));
    assert_eq!(zones(&flight, &arbeit()), both);
    let without = storing(CalendarZones::NoZone, true);
    assert_eq!(zones(&flight, &without), (None, None));
    assert!(flight.as_new(&only_berlin()).is_err());
}

#[test]
fn one_question_has_every_reason() {
    let ask = |events: &[FromFile], target: &Target| {
        let events: Vec<_> = events.iter().collect();
        ask_import(&events, target, Ahead::default())
    };
    let nothing = new(event("A", json!({})));
    assert_eq!(ask(&[nothing], &arbeit()), None);

    let events = [
        chosen(invitation(), ImportedAs::SetAside, Held::No),
        chosen(event("B", json!({})), ImportedAs::New, Held::Yes),
        chosen(event("C", json!({})), ImportedAs::New, Held::Yes),
    ];
    let question = ask(&events, &arbeit()).unwrap();
    assert_eq!(say("de", &question.title), "Termine importieren?");
    assert_eq!(
        say("de", &question.text),
        "„Arbeit“ kann Organisator und Teilnehmer einer Einladung nicht übernehmen, ohne dass \
         jemand benachrichtigt wird: „Besprechung“ wird dein eigener Termin, ohne Teilnehmer. \
         „B“ und „C“ stehen schon in „Arbeit“ und werden als Kopien importiert. Trotzdem \
         importieren?"
    );
    say("en", &question.text);
}

#[test]
fn one_known_to_be_there_is_no_question_where_the_rest_is() {
    let events = [
        chosen(event("A", json!({})), ImportedAs::New, Held::Yes),
        chosen(event("B", json!({})), ImportedAs::New, Held::Failed),
    ];
    let events: Vec<_> = events.iter().collect();
    let question = ask_import(&events, &arbeit(), Ahead::default()).unwrap();
    assert_eq!(
        say("de", &question.text),
        "„A“ steht schon in „Arbeit“ und wird als Kopie importiert. Ob noch mehr davon dort \
         steht, konnte Aperio nicht prüfen. Was schon dort steht, käme womöglich doppelt. \
         Trotzdem importieren?"
    );
}

#[test]
fn one_without_a_title_is_named_by_its_time() {
    let look = plain(
        &[event(" ", json!({"uid": "x"}))],
        &arbeit(),
        Holds::These(&[there("x")]),
    );
    let said = say("de", &look.said);
    assert!(said.starts_with("Schon in „Arbeit“: „"), "{said}");
    assert!(!said.contains("„ “") && said.contains(':'), "{said}");
}

#[test]
fn a_kept_invitation_comes_nowhere_twice() {
    let ask = |into, held| {
        let event = chosen(invitation(), into, held);
        ask_import(&[&event], &arbeit(), Ahead::default())
    };
    assert_eq!(ask(ImportedAs::Invitation, Held::Unknowable), None);
    assert_eq!(ask(ImportedAs::Invitation, Held::Failed), None);
    let text = |held| say("de", &ask(ImportedAs::New, held).unwrap().text);
    assert!(text(Held::Unknowable).contains("käme doppelt"));
    assert!(text(Held::Failed).contains("käme womöglich doppelt"));
}

#[test]
fn reminders_that_would_not_arrive_are_asked_about_too() {
    let after = json!({"kind": {"type": "relative", "minutes_before": -5}});
    let event = new(event("A", json!({"reminders": [after]})));
    let question = ask_import(&[&event], &arbeit(), Ahead::default()).unwrap();
    let text = say("de", &question.text);
    assert!(
        text.starts_with("Eine Erinnerung nach Beginn käme in „Arbeit“ nicht an"),
        "{text}"
    );
    assert_eq!(say("de", &question.title), "Termin importieren?");
}

fn failure(err: Error) -> Failure {
    Failure::from(&err)
}

#[test]
fn what_arrived_is_counted_and_what_did_not_is_named() {
    let said = |came: &[(&str, Arrived)]| {
        let came: Vec<_> = came
            .iter()
            .map(|(title, it)| (Slot::from(*title), it.clone()))
            .collect();
        say("en", &arrived_words("Arbeit", &came));
        say("de", &arrived_words("Arbeit", &came))
    };
    let whole = || Arrived::Whole;
    assert_eq!(
        said(&[("A", whole()), ("B", whole())]),
        "2 Termine in „Arbeit“ importiert."
    );
    let lost = || failure(Error::unreached("no route"));
    assert_eq!(
        said(&[("A", whole()), ("B", Arrived::Not(lost()))]),
        "1 von 2 Terminen in „Arbeit“ importiert. Nicht importiert: „B“ – Aperio hat den \
         Anbieter nicht erreicht (no route)."
    );
    let half = failure(Error::Network("reset".into()));
    let text = said(&[("A", whole()), ("B", Arrived::InPart(half))]);
    assert!(
        text.starts_with(
            "1 von 2 Terminen ganz in „Arbeit“ importiert. Vielleicht nicht ganz angekommen, \
             prüfe ihn im Kalender: „B“ – "
        ),
        "{text}"
    );
}

#[test]
fn a_busy_provider_is_to_be_tried_again_later() {
    let busy = Error::provider_busy(
        crate::BusyDetail::TooManyRequests,
        crate::BusyReach::Account,
    );
    let first = failure(Error::Forbidden("no".into()));
    let came = [
        ("A".into(), Arrived::Not(first)),
        ("B".into(), Arrived::Not(failure(busy))),
    ];
    let text = say("de", &arrived_words("Arbeit", &came));
    assert!(text.ends_with("Versuche es später noch einmal."), "{text}");
}

#[test]
fn one_left_out_for_its_zone_is_named_after_the_rest() {
    let refusal = new(on("Flug", NEW_YORK, NEW_YORK))
        .as_new(&only_berlin())
        .unwrap_err();
    let came = [
        ("A".into(), Arrived::Whole),
        ("Flug".into(), Arrived::Refused(refusal)),
    ];
    assert_eq!(
        say("de", &arrived_words("Arbeit", &came)),
        "1 Termin in „Arbeit“ importiert. Nicht importiert, weil „Arbeit“ das nicht speichern \
         kann: „Flug“ (Zeitzone New York). Um ihn zu importieren, wähle einen anderen Kalender, \
         oder öffne ihn im Editor und ändere dort die Zeitzone."
    );
}

#[test]
fn nothing_chosen_says_why_where_there_is_a_reason() {
    assert_eq!(
        say("de", &none_chosen_words([], &arbeit())),
        "Kein Termin ausgewählt."
    );
    let flight = on("Flug", NEW_YORK, NEW_YORK);
    let said = say("de", &none_chosen_words([&flight], &only_berlin()));
    assert!(
        said.starts_with("Kein Termin ausgewählt. „Arbeit“ kann das nicht speichern: „Flug“"),
        "{said}"
    );
}
