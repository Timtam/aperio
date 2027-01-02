use serde_json::{json, Value};

use super::*;
use crate::message::spoken::say;
use crate::series_fixture::at;
use crate::CalendarZones;

/// Mondays at 09:00 UTC from 1 June 2026, ten of them, without the 15th.
fn series(fields: Value) -> Event {
    let mut event = json!({
        "id": "e1",
        "calendar_id": "c1",
        "title": "Teamrunde",
        "start": "2026-06-01T09:00:00Z",
        "end": "2026-06-01T10:00:00Z",
        "all_day": false,
        "recurrence": {
            "rrule": "FREQ=WEEKLY;COUNT=10",
            "exceptions": ["2026-06-08T09:00:00Z", "2026-06-15T09:00:00Z"],
        },
        "tzid": "Europe/Berlin",
        "end_tzid": "Europe/Berlin",
        "reminders": [],
        "attendees": [],
        "created_at": "2026-01-01T00:00:00Z",
        "updated_at": "2026-01-01T00:00:00Z",
    });
    let all = event.as_object_mut().unwrap();
    all.extend(fields.as_object().unwrap().clone());
    serde_json::from_value(event).unwrap()
}

fn single(fields: Value) -> Event {
    Event {
        recurrence: None,
        ..series(fields)
    }
}

/// The occurrence of the day `slot`, changed to `from` on that day or another.
fn changed(slot: &str, from: &str) -> Event {
    let start = at(from);
    Event {
        id: format!("e1::rid::{slot}T09:00:00Z"),
        start,
        end: start + Duration::hours(1),
        ..single(json!({}))
    }
}

fn eighth() -> Event {
    changed("2026-06-08", "2026-06-08 10:00")
}

fn behind() -> Event {
    changed("2026-08-31", "2026-08-31 10:00")
}

/// An account that tells the guests whatever is asked.
fn icloud() -> NoticeCalendar {
    NoticeCalendar {
        supports_scheduling: true,
        always_notifies_attendees: true,
        notifier_name: Some("iCloud".into()),
        ..NoticeCalendar::default()
    }
}

fn arbeit() -> Target {
    Target {
        name: "Arbeit".into(),
        ..Target::default()
    }
}

fn takes() -> Target {
    Target {
        takes_changed: true,
        ..arbeit()
    }
}

fn in_steps() -> Target {
    Target {
        in_steps: true,
        ..takes()
    }
}

const SPRING: &str = "2026-05-01 12:00";

fn written_at(now: &str, way: Way, whole: (&Event, &[Event]), target: &Target) -> Anew {
    let (series, rows) = whole;
    let whole = Series {
        series,
        rows,
        ends_by_date: false,
    };
    let here = Here {
        zone: Zone::UTC,
        now: at(now),
    };
    Anew::series(whole, way, Some(&icloud()), target, here).unwrap()
}

fn written(way: Way, whole: (&Event, &[Event]), target: &Target) -> Anew {
    written_at(SPRING, way, whole, target)
}

fn slots(anew: &Anew) -> Vec<&str> {
    let slot = |row: &'_ Event| row.id.len() - "2026-06-08T09:00:00Z".len();
    let rows = anew.changed.iter();
    rows.map(|row| &row.id[slot(row)..][..10]).collect()
}

fn lost(changed: u32, outside: u32) -> Loss {
    Loss {
        changed,
        outside,
        ..Loss::default()
    }
}

#[test]
fn an_account_moves_a_meeting_itself_whose_guests_have_its_file() {
    let by_file = single(json!({ "invites_by_file": true }));
    assert!(moves_itself(Way::Move, &by_file, true, true));
    assert!(!moves_itself(Way::Copy, &by_file, true, true));
    assert!(!moves_itself(Way::Move, &single(json!({})), true, true));
    assert!(!moves_itself(Way::Move, &by_file, false, true));
    assert!(!moves_itself(Way::Move, &by_file, true, false), "Google");
}

#[test]
fn guests_are_told_where_their_meeting_moves_away() {
    let guests = json!({ "attendees": ["ana@example.org"] });
    let told = |way, event: Event| Anew::single(event, way, Some(&icloud())).loss.guests;
    assert!(told(Way::Move, single(guests.clone())));
    assert!(!told(Way::Copy, single(guests.clone())));
    assert!(!told(Way::Duplicate, single(guests.clone())));
    assert!(!told(Way::Move, single(json!({}))), "nobody to tell");
    let off = Event {
        cancelled: true,
        ..single(guests.clone())
    };
    let off = Anew::single(off, Way::Move, Some(&icloud())).loss;
    assert_eq!((off.cancelled, off.guests), (true, false), "they know");
    let offers = NoticeCalendar {
        always_notifies_attendees: false,
        ..icloud()
    };
    let offered = Anew::single(single(guests), Way::Move, Some(&offers));
    assert!(!offered.loss.guests);

    // Invited to one changed occurrence alone.
    let mut row = eighth();
    row.attendees = vec!["ana@example.org".into()];
    let series = series(json!({}));
    let of = |way, row: &Event| {
        let rows = std::slice::from_ref(row);
        written(way, (&series, rows), &takes()).loss.guests
    };
    assert!(of(Way::Move, &row));
    assert!(!of(Way::Copy, &row));
    row.cancelled = true;
    assert!(!of(Way::Move, &row), "deleted, and told so then");
}

#[test]
fn a_series_goes_with_its_deletions_and_what_was_changed_on_its_own() {
    let deleted = Event {
        cancelled: true,
        ..changed("2026-06-29", "2026-06-29 09:00")
    };
    let series = series(json!({}));
    let rows = [eighth(), behind(), deleted];
    for way in [Way::Move, Way::Copy, Way::Duplicate] {
        let anew = written(way, (&series, &rows), &takes());
        assert_eq!(slots(&anew), ["2026-06-08", "2026-08-31"]);
        assert_eq!(anew.loss, Loss::default());
        let deletions = &anew.event.recurrence.as_ref().unwrap().exceptions;
        assert_eq!(
            *deletions,
            [at("2026-06-15 09:00"), at("2026-06-29 09:00")],
            "the changed one is none"
        );
        assert!(!anew.in_steps);
    }
    // A calendar that takes none has them at their usual time.
    let anew = written(Way::Copy, (&series, &rows), &arbeit());
    assert!(anew.changed.is_empty());
    assert_eq!(anew.loss, lost(1, 1));
}

#[test]
fn written_one_by_one_those_that_are_over_or_have_no_place_stay_behind() {
    let series = series(json!({}));
    let rows = [
        eighth(),
        // Moved from the past to a day to come, and the other way round.
        changed("2026-06-15", "2026-07-01 10:00"),
        changed("2026-07-06", "2026-06-17 10:00"),
        // Today, though its hour has passed.
        changed("2026-06-22", "2026-06-22 10:00"),
    ];
    let anew = written_at("2026-06-22 15:00", Way::Copy, (&series, &rows), &in_steps());
    assert_eq!(slots(&anew), ["2026-06-15", "2026-07-06", "2026-06-22"]);
    assert_eq!(anew.loss, lost(1, 0));
    assert!(anew.in_steps);

    let anew = written(Way::Copy, (&series, &[eighth(), behind()]), &in_steps());
    assert_eq!(slots(&anew), ["2026-06-08"]);
    assert_eq!(anew.loss, lost(0, 1));

    let whole = Event {
        recurrence: Some(crate::EventRecurrence::new(
            "FREQ=WEEKLY".into(),
            Vec::new(),
        )),
        ..series
    };
    assert!(!written(Way::Copy, (&whole, &[]), &in_steps()).in_steps);
}

#[test]
fn a_changed_occurrence_stands_on_its_own_zones_or_on_those_of_its_series() {
    let series = series(json!({}));
    let mut abroad = eighth();
    abroad.tzid = Some("Asia/Tokyo".into());
    abroad.end_tzid = Some("Asia/Seoul".into());
    let into = |zones: EventZoneCalendar| {
        let target = Target { zones, ..takes() };
        let anew = written(Way::Copy, (&series, std::slice::from_ref(&abroad)), &target);
        let zones = anew.changed.first().map(|row| {
            let zone = |zone: &Option<String>| zone.clone().unwrap_or_default();
            [zone(&row.tzid), zone(&row.end_tzid)]
        });
        (zones, anew.loss.changed)
    };
    let every = into(EventZoneCalendar::default());
    assert_eq!(
        every,
        (Some(["Asia/Tokyo", "Asia/Seoul"].map(Into::into)), 0)
    );
    let berlin = |occurrence_zone| EventZoneCalendar {
        time_zones: CalendarZones::Only(vec!["Europe/Berlin".into()]),
        occurrence_zone,
        ..EventZoneCalendar::default()
    };
    assert_eq!(into(berlin(true)), (None, 1), "it cannot store this one");
    let berlins = ["Europe/Berlin"; 2].map(Into::into);
    assert_eq!(into(berlin(false)), (Some(berlins), 0), "Exchange");
}

#[test]
fn a_calendar_says_which_zones_it_cannot_store() {
    let only = EventZoneCalendar {
        time_zones: CalendarZones::Only(vec!["Europe/Paris".into()]),
        ..EventZoneCalendar::default()
    };
    let refused = on_its_zones(series(json!({})), &only).unwrap_err();
    let said = |way| say("de", &zones_refused(&refused, way).into());
    let cannot = "Dieser Kalender kann die Zeitzone Berlin nicht speichern.";
    let or_there = " Wähle einen anderen Kalender oder ändere die Zeitzone im Termin.";
    assert_eq!(said(Way::Move), format!("{cannot}{or_there}"));
    let here = " Ändere die Zeitzone im Termin.";
    assert_eq!(said(Way::Duplicate), format!("{cannot}{here}"));
    // An all-day event stands on none.
    let days = json!({ "all_day": true, "end": "2026-06-02T00:00:00Z" });
    assert!(on_its_zones(on_its_own(&series(days)), &only).is_ok());
}

#[test]
fn an_occurrence_of_days_is_named_by_its_day() {
    let days = series(json!({
        "all_day": true,
        "start": "2026-06-01T00:00:00Z",
        "end": "2026-06-02T00:00:00Z",
        "recurrence": { "rrule": "FREQ=WEEKLY;COUNT=10", "exceptions": [] },
        "tzid": null,
        "end_tzid": null,
    }));
    // As Exchange may keep it: half a day off the midnight here.
    let named = |slot: &str| Event {
        id: format!("e1::rid::{slot}"),
        recurrence: None,
        ..days.clone()
    };
    let rows = [named("2026-06-08T11:00:00Z"), named("2026-06-14T13:00:00Z")];
    let anew = written(Way::Move, (&days, &rows), &takes());
    let ids: Vec<_> = anew.changed.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "e1::rid::2026-06-08T00:00:00Z",
            "e1::rid::2026-06-15T00:00:00Z"
        ]
    );
}

#[test]
fn reminders_a_calendar_does_not_keep_are_counted_for_each_event() {
    let of = |minutes: &[i64]| {
        let kinds = minutes.iter().map(|minutes| {
            json!({ "id": "r", "kind": { "type": "relative", "minutes_before": minutes } })
        });
        kinds.collect::<Vec<_>>()
    };
    let read =
        |all: Vec<Value>| -> Vec<Reminder> { serde_json::from_value(Value::Array(all)).unwrap() };
    let mut first = of(&[0, 15, -5]);
    first.push(json!({ "id": "r", "kind": { "type": "relative_to_end", "minutes_before": 5 } }));
    let (first, second) = (read(first), read(of(&[10])));
    let events = || [first.as_slice(), second.as_slice()];
    let lost = |after_start, from_end, beyond_first| RemindersLost {
        after_start,
        from_end,
        beyond_first,
        ..RemindersLost::default()
    };
    let keeps = |after_start, before_end, only_one| ReminderCapabilities {
        after_start,
        before_end,
        only_one,
        ..ReminderCapabilities::default()
    };
    assert_eq!(
        reminders_lost(events(), keeps(true, true, false)),
        lost(0, 0, 0)
    );
    assert_eq!(
        reminders_lost(events(), keeps(false, false, false)),
        lost(1, 1, 0)
    );
    assert_eq!(
        reminders_lost(events(), keeps(true, true, true)),
        lost(0, 0, 3),
        "one for each event"
    );
    let all = reminders_lost(events(), ReminderCapabilities::none());
    assert_eq!((all.all, all.count()), (5, 5));
}

/// Each kind a calendar leaves out is one of its own in the question.
#[test]
fn every_kind_of_reminder_is_lost_by_its_name() {
    let others: Vec<Reminder> = serde_json::from_value(json!([
        { "kind": { "type": "relative", "minutes_before": 0 } },
        { "kind": { "type": "absolute", "at": "2026-08-10T08:00:00Z" } },
        { "kind": { "type": "app_start" } },
        { "kind": { "type": "email", "minutes_before": 10 } },
    ]))
    .unwrap();
    let only_late = ReminderCapabilities {
        after_start: true,
        ..ReminderCapabilities::none()
    };
    let lost = reminders_lost([others.as_slice()], only_late);
    let each = |is_lost: bool| {
        let names = lost.each().into_iter();
        let names = names.filter(|(_, count)| (*count > 0) == is_lost);
        names.map(|(name, _)| name).collect::<Vec<_>>()
    };
    assert_eq!(
        each(true),
        ["beforeStart", "fixedTime", "appStart", "email"]
    );
    let said = reminder_reasons(lost, "Arbeit");
    let text = say("de", &Message(said));
    assert!(
        text.contains("Zeitpunkt") && text.contains("E-Mail"),
        "{text}"
    );
    assert!(!lost.can_stay_here(), "Aperio sends no mail");
}

/// The question in words, with its button and whether that takes something away.
fn asked(anew: &Anew, way: Way, target: &Target) -> Option<(String, String, bool)> {
    let question = ask_anew(anew, way, Some(&icloud()), target)?;
    let choice = &question.choices[0];
    let text = say("de", &question.text);
    Some((text, say("de", &choice.label), choice.destructive))
}

#[test]
fn everything_that_is_lost_is_asked_in_one_question() {
    let whole = series(json!({ "cancelled": true }));
    let rows = [eighth(), behind()];
    let moved = written(Way::Move, (&whole, &rows), &arbeit());
    let (text, yes, takes_away) = asked(&moved, Way::Move, &arbeit()).unwrap();
    assert_eq!(
        text,
        "Diese Serie ist abgesagt. In „Arbeit“ steht sie als normale Serie, als fände sie \
         statt. Ein einzeln geänderter Termin steht in „Arbeit“ wieder zu seiner üblichen \
         Zeit, mit den Angaben der Serie. Ein einzeln geänderter Termin liegt außerhalb der \
         Serie und kommt nicht mit nach „Arbeit“. Trotzdem so verschieben?"
    );
    assert_eq!((yes.as_str(), takes_away), ("Trotzdem verschieben", true));

    let copied = written(Way::Copy, (&whole, &rows), &arbeit());
    let (text, yes, takes_away) = asked(&copied, Way::Copy, &arbeit()).unwrap();
    assert!(
        text.contains("fehlt in der Kopie. Trotzdem so kopieren?"),
        "{text}"
    );
    assert_eq!((yes.as_str(), takes_away), ("Trotzdem kopieren", false));
}

#[test]
fn nothing_is_asked_where_nothing_is_lost() {
    let anew = Anew::single(single(json!({})), Way::Move, Some(&icloud()));
    assert_eq!(asked(&anew, Way::Move, &arbeit()), None);
}

#[test]
fn who_tells_the_guests_is_named_where_the_adapter_knows() {
    let guests = single(json!({ "attendees": ["ana@example.org"] }));
    let anew = Anew::single(guests, Way::Move, Some(&icloud()));
    let (text, _, takes_away) = asked(&anew, Way::Move, &arbeit()).unwrap();
    assert!(text.starts_with("iCloud sagt den Teilnehmern ab"), "{text}");
    assert!(takes_away);
    let nameless = NoticeCalendar {
        notifier_name: Some(" ".into()),
        ..icloud()
    };
    let question = ask_anew(&anew, Way::Move, Some(&nameless), &arbeit()).unwrap();
    assert!(say("de", &question.text).starts_with("Der Kalenderserver sagt"));
}

/// A calendar whose server invites at once takes none of the guests: that is said before,
/// of a copy as of a move.
#[test]
fn guests_who_would_be_invited_at_once_stay_behind() {
    let target = |notice| Target { notice, ..arbeit() };
    let ask = |event: &Event, way, notice: NoticeCalendar| {
        let anew = Anew::single(event.clone(), way, None);
        let question = ask_anew(&anew, way, None, &target(notice))?;
        let choice = &question.choices[0];
        Some((say("de", &question.text), choice.destructive))
    };
    let meeting = single(json!({ "attendees": ["ana@example.org"] }));
    let copy = "Die Kopie hat keine Teilnehmer: iCloud würde sie sonst gleich einladen. Trotzdem \
                so kopieren?";
    assert_eq!(
        ask(&meeting, Way::Copy, icloud()),
        Some((copy.into(), false))
    );
    let (text, _) = ask(&meeting, Way::Duplicate, icloud()).unwrap();
    assert!(text.ends_with("Trotzdem so duplizieren?"), "{text}");
    let (text, takes_away) = ask(&meeting, Way::Move, icloud()).unwrap();
    assert!(
        text.starts_with("In „Arbeit“ hat der Termin keine Teilnehmer: iCloud würde"),
        "{text}"
    );
    assert!(takes_away, "the original goes");
    let nameless = NoticeCalendar {
        notifier_name: None,
        ..icloud()
    };
    let (text, _) = ask(&meeting, Way::Copy, nameless).unwrap();
    assert!(text.contains(": Der Kalenderserver würde"), "{text}");

    // Where you are asked whether they hear of it, they go along.
    let offers = NoticeCalendar {
        always_notifies_attendees: false,
        ..icloud()
    };
    assert_eq!(ask(&meeting, Way::Copy, offers), None);
    assert_eq!(ask(&single(json!({})), Way::Copy, icloud()), None);
    // Whoever organizes it is no guest.
    let alone = json!({ "attendees": ["ana@example.org"], "organizer": "ana@example.org" });
    assert_eq!(ask(&single(alone), Way::Copy, icloud()), None);
    // What its own server is kept out of, or somebody else organizes, has none there either.
    for state in ["scheduling_silenced", "organized_elsewhere"] {
        let event = single(json!({ "attendees": ["ana@example.org"], state: true }));
        assert!(ask(&event, Way::Copy, icloud()).is_some(), "{state}");
    }
    // By a file you invite them yourself, where the calendar takes that.
    let by_file = single(json!({ "attendees": ["ana@example.org"], "invites_by_file": true }));
    let takes_it = NoticeCalendar {
        invites_by_file: true,
        ..icloud()
    };
    assert_eq!(ask(&by_file, Way::Copy, takes_it), None);
    assert!(ask(&by_file, Way::Copy, icloud()).is_some());

    // Somebody may be invited to a changed occurrence alone.
    let whole = series(json!({}));
    let invited = Event {
        attendees: vec!["ana@example.org".into()],
        ..eighth()
    };
    let into = Target {
        notice: icloud(),
        ..takes()
    };
    let copied = written(Way::Copy, (&whole, &[invited]), &into);
    assert!(ask_anew(&copied, Way::Copy, None, &into).is_some());
    // Moved out of such a calendar they hear that it is off: that says it all.
    let anew = Anew::single(meeting, Way::Move, Some(&icloud()));
    let question = ask_anew(&anew, Way::Move, Some(&icloud()), &target(icloud())).unwrap();
    let text = say("de", &question.text);
    assert_eq!(text.matches("iCloud").count(), 1, "{text}");
}

#[test]
fn the_move_of_an_invitation_asks_what_it_does_to_it() {
    let invited = single(json!({
        "organized_elsewhere": true,
        "attendees": ["ich@example.org"],
        "reminders": [{ "id": "r", "kind": { "type": "relative", "minutes_before": -5 } }],
    }));
    let calendar = NoticeCalendar {
        invitations_reply_only: true,
        ..icloud()
    };
    let anew = Anew::single(invited, Way::Move, Some(&calendar));
    let question = ask_anew(&anew, Way::Move, Some(&calendar), &arbeit()).unwrap();
    assert_eq!(say("de", &question.title), "Einladung verschieben?");
    let text = say("de", &question.text);
    assert!(text.starts_with("Eine Erinnerung nach Beginn"), "{text}");
    assert!(text.ends_with("Trotzdem verschieben?"), "{text}");
    let choice = &question.choices[0];
    assert_eq!(say("de", &choice.label), "Verschieben");
    assert!(choice.destructive);
}

#[test]
fn a_duplicate_keeps_the_reminders_its_calendar_keeps() {
    let late = single(json!({
        "reminders": [{ "id": "r", "kind": { "type": "relative", "minutes_before": -5 } }],
    }));
    let of = |way| asked(&Anew::single(late.clone(), way, None), way, &arbeit());
    assert!(of(Way::Copy).is_some());
    assert_eq!(of(Way::Duplicate), None);
}

fn here() -> Here {
    Here {
        zone: Zone::named("Europe/Berlin").unwrap(),
        now: at(SPRING),
    }
}

fn saved_elsewhere(rows: &[Event], rule: Option<&str>, stays: bool, into: &Target) -> Brought {
    let source = icloud();
    let series = series(json!({}));
    Brought::elsewhere((&series, rows), rule, stays, Some(&source), into, here())
}

/// How many go along, stand at their usual time again, and have no place any more.
fn told(brought: &Brought) -> (usize, u32, u32) {
    let Loss {
        changed, outside, ..
    } = brought.loss;
    (brought.changed.len(), changed, outside)
}

#[test]
fn a_save_into_another_calendar_brings_what_kept_its_place() {
    let own = "FREQ=WEEKLY;COUNT=10";
    let rows = [eighth(), behind()];
    assert_eq!(
        told(&saved_elsewhere(&rows, Some(own), true, &takes())),
        (2, 0, 0)
    );
    assert_eq!(
        told(&saved_elsewhere(&rows, Some(own), true, &arbeit())),
        (0, 1, 1)
    );
    // Where all of them move, a changed one stands in for an occurrence at its old place.
    assert_eq!(
        told(&saved_elsewhere(&rows, Some(own), false, &takes())),
        (0, 1, 1)
    );
    // Behind an end that was set it is cut off, as in its own calendar.
    let ended = "FREQ=WEEKLY;COUNT=11";
    assert_eq!(
        told(&saved_elsewhere(&rows, Some(ended), true, &takes())),
        (1, 0, 1)
    );
    // Without a repeat no series misses one.
    assert_eq!(
        told(&saved_elsewhere(&rows, None, true, &takes())),
        (0, 0, 0)
    );
}

#[test]
fn a_save_into_another_calendar_tells_the_guests() {
    let source = icloud();
    let meeting = series(json!({ "attendees": ["ada@example.org"] }));
    let own = Some("FREQ=WEEKLY;COUNT=10");
    let saved = |meeting: &Event| {
        let into = takes();
        Brought::elsewhere((meeting, &[]), own, true, Some(&source), &into, here()).loss
    };
    assert!(saved(&meeting).guests);
    let cancelled = Event {
        cancelled: true,
        ..meeting
    };
    let loss = saved(&cancelled);
    assert!(loss.cancelled && !loss.guests);
}

#[test]
fn the_rest_of_a_cut_series_brings_what_comes_after_the_cut() {
    let series = series(json!({}));
    let at_cut = changed("2026-06-22", "2026-06-22 11:00");
    let after = changed("2026-06-29", "2026-06-29 11:00");
    let rows = [eighth(), at_cut, after, behind()];
    let facts: Vec<_> = rows.iter().map(Row::from).collect();
    let cut = at("2026-06-22 09:00");
    let plan = crate::series_split::plan_series_split(&(&series).into(), cut, &facts, here().zone);
    let plan = plan.unwrap();
    let cut = Cut {
        series: &series,
        rows: &rows,
        at: cut,
        plan: &plan,
    };
    let rest = |rule, stays, into: &Target| told(&Brought::rest(&cut, rule, stays, into, here()));
    // The rest begins with what the save makes of the series, not with the changed one. The
    // one behind its end would stand beside it.
    assert_eq!(rest(None, true, &takes()), (1, 1, 1));
    assert_eq!(rest(None, true, &arbeit()), (0, 2, 1));
    assert_eq!(rest(None, false, &takes()), (0, 2, 1));
    // One that ends before the changed one does.
    assert_eq!(
        rest(Some(Some("FREQ=WEEKLY;COUNT=1")), true, &takes()),
        (0, 1, 2)
    );
    // It repeats no more: only that at the cut is another one.
    assert_eq!(rest(Some(None), true, &takes()), (0, 1, 0));
}

#[test]
fn the_rest_of_a_series_is_spoken_of_as_that() {
    let loss = Loss {
        changed: 1,
        outside: 2,
        ..Loss::default()
    };
    let said: Vec<_> = reasons(&loss, true, Part::Rest, None)
        .into_iter()
        .map(|why| say("de", &why.into()))
        .collect();
    assert!(said[0].starts_with("Ein einzeln geänderter Termin steht im neuen Teil"));
    assert!(said[1].starts_with("2 einzeln geänderte Termine passen nicht zum neuen Teil"));
}
