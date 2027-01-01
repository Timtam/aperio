use serde_json::{json, Value};

use super::*;
use crate::message::spoken::say;

const BERLIN: Option<&str> = Some("Europe/Berlin");

fn of(value: Value) -> RemindersOf {
    serde_json::from_value(value).unwrap()
}

/// In a calendar of an account that keeps nothing more than it has to.
fn event(all_day: bool) -> RemindersOf {
    let calendar = json!({ "account_id": "acc-g", "read_only": false });
    of(json!({ "of": "event", "all_day": all_day, "calendar": calendar, "is_to_read": false }))
}

fn local_event(all_day: bool) -> RemindersOf {
    let keeps = json!({
        "after_start": true, "before_end": true, "fixed_time": true, "app_start": true,
    });
    let calendar = json!({
        "account_id": "local", "read_only": false, "reminder_capabilities": keeps,
    });
    of(json!({ "of": "event", "all_day": all_day, "calendar": calendar, "is_to_read": false }))
}

fn defaults(calendar: Value) -> RemindersOf {
    of(json!({ "of": "calendar", "calendar": calendar }))
}

fn row(kind: ReminderKind, attach: bool) -> PlacedReminder {
    PlacedReminder {
        reminder: Reminder { kind, sound: None },
        attach,
    }
}

fn before(minutes_before: i64) -> PlacedReminder {
    row(ReminderKind::Relative { minutes_before }, true)
}

fn from_end(minutes_before: i64) -> PlacedReminder {
    row(ReminderKind::RelativeToEnd { minutes_before }, true)
}

fn shown(reminder: &PlacedReminder, of: &RemindersOf) -> ReminderRow {
    let reminders = std::slice::from_ref(reminder);
    let mut shown = reminders_shown(reminders, of, BERLIN);
    assert_eq!(shown.rows.len(), 1);
    shown.rows.remove(0)
}

fn kinds(reminder: &PlacedReminder, of: &RemindersOf) -> Vec<String> {
    let kinds = shown(reminder, of).kinds.into_iter();
    kinds.map(|offered| say("de", &offered.label)).collect()
}

fn at() -> ReminderNow {
    ReminderNow {
        now: "2026-11-09T13:37:12Z".parse().unwrap(),
        device: BERLIN.map(str::to_owned),
    }
}

/// `reminder` after each of `changes`.
fn after(reminder: &PlacedReminder, of: &RemindersOf, changes: &[Value]) -> PlacedReminder {
    let mut reminders = vec![reminder.clone()];
    for change in changes {
        let change = json!({ "do": "set", "at": 0, "change": change });
        let change = serde_json::from_value(change).unwrap();
        reminders = reminders_with(reminders, of, change, &at());
    }
    reminders.remove(0)
}

fn minutes(reminder: &PlacedReminder) -> i64 {
    match reminder.reminder.kind {
        ReminderKind::Relative { minutes_before }
        | ReminderKind::RelativeToEnd { minutes_before } => minutes_before,
        _ => panic!("{reminder:?}"),
    }
}

#[test]
fn a_kind_is_offered_only_where_it_arrives() {
    let plain = [
        "Vor Beginn",
        "Zu Beginn",
        "Nach Beginn",
        "Vor dem Ende",
        "Zum Ende",
        "Zu festem Zeitpunkt",
        "Beim nächsten App-Start nach Fälligkeit",
    ];
    assert_eq!(kinds(&before(15), &local_event(false)), plain);
    // Google counts from the start alone, and only what is stored here rings at app start.
    let google = ["Vor Beginn", "Zu Beginn"];
    assert_eq!(kinds(&before(15), &event(false)), google);
    // One that stays in Aperio rings whatever the calendar keeps.
    let here = row(ReminderKind::Relative { minutes_before: 15 }, false);
    assert_eq!(kinds(&here, &event(false)), plain[..6]);
}

#[test]
fn a_row_keeps_the_kind_it_has() {
    let google = event(false);
    for (reminder, label) in [
        (before(-5), "Nach Beginn"),
        (from_end(5), "Vor dem Ende"),
        (from_end(0), "Zum Ende"),
        (from_end(-5), "Nach dem Ende"),
        (
            row(ReminderKind::AppStart, true),
            "Beim nächsten App-Start nach Fälligkeit",
        ),
    ] {
        let kinds = kinds(&reminder, &google);
        assert_eq!(kinds.len(), 3, "{kinds:?}");
        assert!(kinds.iter().any(|kind| kind == label), "{kinds:?}");
    }
}

#[test]
fn a_task_counts_from_when_it_is_due() {
    let task = of(json!({ "of": "task" }));
    let labels = [
        "Vor Fälligkeit",
        "Bei Fälligkeit",
        "Nach Fälligkeit",
        "Zu festem Zeitpunkt",
        "Beim nächsten App-Start nach Fälligkeit",
    ];
    let reminder = row(ReminderKind::Relative { minutes_before: 15 }, false);
    assert_eq!(kinds(&reminder, &task), labels);
    assert_eq!(shown(&reminder, &task).place, None);
}

/// Every kind is offered in every list, as Aperio keeps what the list does not. It says so
/// where it does.
#[test]
fn a_task_keeps_every_reminder_in_any_list() {
    let exchange = json!({ "before_start": false, "fixed_time": true, "only_one": true });
    let of_list = |keeps: Value| of(json!({ "of": "task", "keeps": keeps }));
    let here = |kind| row(kind, false);
    let due = here(ReminderKind::Relative { minutes_before: 0 });
    let early = here(ReminderKind::Relative { minutes_before: 5 });
    assert_eq!(kinds(&due, &of_list(exchange.clone())).len(), 5);
    let said = |of: &RemindersOf, rows: &[PlacedReminder]| {
        let shown = reminders_shown(rows, of, BERLIN);
        shown.hint.map(|hint| say("de", &hint))
    };
    let exchange = of_list(exchange);
    assert_eq!(said(&exchange, std::slice::from_ref(&due)), None);
    for rows in [vec![early.clone()], vec![due.clone(), due.clone()]] {
        let said = said(&exchange, &rows).unwrap();
        assert!(said.contains("behält Aperio selbst"), "{said}");
    }
    let unknown = of(json!({ "of": "task" }));
    assert_eq!(said(&unknown, &[early]), None);
}

/// The first one the list keeps goes there, and what it would lose stays with Aperio.
#[test]
fn what_a_list_does_not_keep_is_set_apart() {
    let relative = |minutes_before| Reminder {
        kind: ReminderKind::Relative { minutes_before },
        sound: None,
    };
    let silent = Reminder {
        sound: Some(SoundConfig {
            source: crate::SoundSource::Silent,
            volume: 0,
        }),
        ..relative(0)
    };
    let all = [relative(10), silent.clone(), relative(0), relative(0)];
    let exchange = ReminderCapabilities {
        before_start: false,
        only_one: true,
        ..ReminderCapabilities::default()
    };
    let here = vec![relative(10), silent, relative(0)];
    assert_eq!(apart(&all, &[], exchange), (vec![relative(0)], here));
    assert_eq!(apart(&all, &[], ReminderCapabilities::none()).1, all);
    let own = ReminderCapabilities {
        sounds: true,
        ..ReminderCapabilities::default()
    };
    assert_eq!(apart(&all, &[], own).0, all);
    // What the list has already stays there, also as the one it takes.
    let held = &all[1..2];
    assert_eq!(apart(&all, held, ReminderCapabilities::none()).0, held);
    assert_eq!(apart(&all, held, exchange).0, held);
}

#[test]
fn an_appointment_without_a_time_is_reminded_of_by_days() {
    let days = ["Am Tag selbst", "Tage vorher", "Tage danach"];
    assert_eq!(kinds(&before(0), &local_event(true))[..3], days);
    let google = ["Am Tag selbst", "Tage vorher"];
    assert_eq!(kinds(&before(0), &event(true)), google);

    let read = |minutes_before, of: &RemindersOf| {
        let row = shown(&before(minutes_before), of);
        assert_eq!(row.distance, None);
        let time = row.time.map(|time| time.own.map(|own| own.to_string()));
        (row.days, time)
    };
    let own = |time: &str| Some(Some(time.to_owned()));
    assert_eq!(read(1440, &event(true)), (Some(1), Some(None)));
    // As the iPhone and Google set it: from the midnight of its day.
    assert_eq!(read(420, &event(true)), (Some(1), own("17:00:00")));
    assert_eq!(read(-540, &event(true)), (None, own("09:00:00")));
    assert_eq!(read(-1980, &event(true)), (Some(1), own("09:00:00")));
    // A time on the day itself is after its midnight: only where that arrives.
    assert_eq!(read(0, &event(true)), (None, None));
    assert_eq!(read(0, &local_event(true)), (None, Some(None)));
}

#[test]
fn how_far_it_is_reads_in_the_largest_whole_unit() {
    let read = |reminder: &PlacedReminder| shown(reminder, &event(false)).distance.unwrap();
    for (minutes, count, unit) in [
        (2880, 2, ReminderUnit::Days),
        (120, 2, ReminderUnit::Hours),
        (90, 90, ReminderUnit::Minutes),
        (-90, 90, ReminderUnit::Minutes),
    ] {
        let distance = ReminderDistance { count, unit };
        assert_eq!(read(&before(minutes)), distance);
        assert_eq!(read(&from_end(minutes)), distance);
    }
    assert_eq!(shown(&before(0), &event(false)).distance, None);
}

#[test]
fn a_chosen_kind_starts_anew_and_the_one_it_has_stays() {
    let of = local_event(false);
    let made = |kind: &str| after(&before(30), &of, &[json!({ "set": "kind", "to": kind })]);
    assert_eq!(made("before_start"), before(30));
    assert_eq!(made("at_start"), before(0));
    assert_eq!(made("after_start"), before(-15));
    assert_eq!(made("before_end"), from_end(15));
    assert_eq!(made("at_end"), from_end(0));
    assert_eq!(made("app_start"), row(ReminderKind::AppStart, true));
    // Tomorrow at this hour, on the hour, as the clock stands here.
    let tomorrow = "2026-11-10T13:00:00Z".parse().unwrap();
    let moment = row(ReminderKind::Absolute { at: tomorrow }, true);
    assert_eq!(made("moment"), moment);
    let back = json!({ "set": "kind", "to": "before_start" });
    assert_eq!(after(&moment, &of, &[back]), before(15));

    let of = local_event(true);
    let made = |kind: &str| after(&before(0), &of, &[json!({ "set": "kind", "to": kind })]);
    assert_eq!(made("days_before"), before(1440));
    assert_eq!(made("days_after"), before(-1440));
    assert_eq!(
        after(
            &before(2880),
            &of,
            &[json!({ "set": "kind", "to": "on_the_day" })]
        ),
        before(0)
    );
}

#[test]
fn a_distance_stays_on_its_side() {
    let of = local_event(false);
    let to = |count: u32, unit: &str| json!({ "set": "distance", "to": { "count": count, "unit": unit } });
    let far = |reminder: PlacedReminder, change: Value| minutes(&after(&reminder, &of, &[change]));
    assert_eq!(far(before(15), to(20, "minutes")), 20);
    assert_eq!(far(before(-15), to(20, "hours")), -1200);
    assert_eq!(far(from_end(-120), to(3, "days")), -4320);
    // None is another kind, which nobody chose.
    assert_eq!(far(before(15), to(0, "minutes")), 1);
    assert_eq!(far(before(0), to(5, "days")), 0);
}

#[test]
fn days_and_a_time_of_day_are_set_apart() {
    let of = local_event(true);
    let days = |to: u32| json!({ "set": "days", "to": to });
    let has_time = |to: bool| json!({ "set": "has_time", "to": to });
    let time = |to: &str| json!({ "set": "time", "to": to });
    let far = |start: i64, changes: &[Value]| minutes(&after(&before(start), &of, changes));
    assert_eq!(far(1440, &[days(3)]), 3 * 1440);
    assert_eq!(far(-1440, &[days(3)]), -3 * 1440);
    assert_eq!(far(1440, &[days(0)]), 1440);
    // The day itself is no number of days.
    assert_eq!(far(0, &[days(3)]), 0);
    assert_eq!(far(0, &[has_time(true)]), -540);
    assert_eq!(far(1440, &[has_time(true)]), 900);
    assert_eq!(far(1440, &[time("18:30"), days(2)]), 2 * 1440 - 1110);
    assert_eq!(far(900, &[has_time(true)]), 900);
    assert_eq!(far(900, &[has_time(false)]), 1440);
    // Midnight is the whole day; emptied, the time stays.
    assert_eq!(far(900, &[time("00:00")]), 1440);
    assert_eq!(far(900, &[time("")]), 900);
    // Minutes are not asked for here.
    let minutes = json!({ "count": 5, "unit": "minutes" });
    assert_eq!(
        far(900, &[json!({ "set": "distance", "to": minutes })]),
        900
    );
}

#[test]
fn a_moment_is_on_the_clock_of_the_device() {
    let moment = row(
        ReminderKind::Absolute {
            at: "2026-07-01T07:00:00Z".parse().unwrap(),
        },
        true,
    );
    let of = event(false);
    let shown = shown(&moment, &of).moment.unwrap();
    assert_eq!(json!(shown), json!("2026-07-01T09:00:00"));
    // As a field for a day and a time has it.
    let to = json!({ "set": "moment", "to": "2026-12-24T18:30:00" });
    let ReminderKind::Absolute { at } = after(&moment, &of, &[to]).reminder.kind else {
        panic!()
    };
    assert_eq!(at.to_rfc3339(), "2026-12-24T17:30:00+00:00");
}

#[test]
fn one_sent_by_mail_says_so_and_stays_until_it_is_made_another() {
    let mail = row(ReminderKind::Email { minutes_before: 30 }, true);
    let of = event(false);
    let shown = shown(&mail, &of);
    assert_eq!(shown.kind, ReminderRowKind::Email);
    assert_eq!((shown.distance, shown.has_sound), (None, false));
    assert_eq!(shown.place, None, "Aperio cannot send it");
    let kinds = kinds(&mail, &of);
    assert_eq!(kinds.last().unwrap(), "Per E-Mail: 30 Minuten vor Beginn");
    let to = |kind: &str| after(&mail, &of, &[json!({ "set": "kind", "to": kind })]);
    assert_eq!(to("email"), mail);
    assert_eq!(to("before_start"), before(15));
    // Nobody makes one.
    let made = after(&before(5), &of, &[json!({ "set": "kind", "to": "email" })]);
    assert_eq!(made, before(5));
}

#[test]
fn where_it_is_kept_is_asked_where_others_read_the_calendar() {
    let place = |of: &RemindersOf| {
        let place = shown(&before(15), of).place?;
        Some((place.is_attached, say("de", &place.attached)))
    };
    assert_eq!(
        place(&event(false)),
        Some((true, "An diesem Termin".into()))
    );
    let google = json!({ "account_id": "acc-g", "read_only": false });
    let own = json!({ "account_id": "local", "read_only": false });
    for calendar in [google, own] {
        let of = defaults(calendar);
        let attached = "Neuen Terminen angehängt".to_owned();
        assert_eq!(place(&of), Some((true, attached)));
        let hint = reminders_shown(&[], &of, BERLIN).hint.unwrap();
        assert!(say("de", &hint).starts_with("„Gilt“ wählt"));
    }
    // Its events are Aperio's own anyway.
    assert_eq!(place(&local_event(false)), None);
    let ics = defaults(json!({ "account_id": "acc-i", "read_only": true }));
    assert_eq!(place(&ics), None);
    for of in [ics, event(false)] {
        assert_eq!(reminders_shown(&[], &of, BERLIN).hint, None);
    }

    let to = json!({ "set": "attached", "to": false });
    let here = after(&before(-15), &event(false), &[to]);
    assert_eq!((here.attach, minutes(&here)), (false, -15));
}

#[test]
fn a_new_one_goes_with_an_event_and_stays_here_for_a_calendar() {
    let add = |of: &RemindersOf| {
        let add = serde_json::from_value(json!({ "do": "add" })).unwrap();
        reminders_with(vec![before(5)], of, add, &at()).remove(1)
    };
    assert_eq!(add(&event(false)), before(15));
    assert_eq!(add(&event(true)), before(0));
    let google = defaults(json!({ "account_id": "acc-g", "read_only": false }));
    let here = |minutes_before| row(ReminderKind::Relative { minutes_before }, false);
    assert_eq!(add(&google), here(15));
    let birthdays = json!({ "account_id": "acc-g", "read_only": true, "birthdays": {} });
    assert_eq!(add(&defaults(birthdays)), here(0));
    assert_eq!(add(&of(json!({ "of": "task" }))), here(15));
}

#[test]
fn what_a_calendar_brought_that_can_only_be_read_is_read() {
    let calendar = json!({ "account_id": "acc-i", "read_only": true });
    let of = of(json!({
        "of": "event", "all_day": false, "calendar": calendar, "is_to_read": true,
    }));
    let own = row(ReminderKind::Relative { minutes_before: -5 }, false);
    let reminders = [before(15), own.clone(), before(0)];
    let shown = reminders_shown(&reminders, &of, BERLIN);
    let brought: Vec<_> = shown.brought.iter().map(|it| say("de", it)).collect();
    assert_eq!(brought, ["15 Minuten vor Beginn", "Zu Beginn"]);
    // Yours is still named by where it is among all of them.
    assert_eq!(shown.rows.len(), 1);
    assert_eq!((shown.rows[0].at, &shown.rows[0].place), (1, &None));
    // It rings here, whatever the calendar keeps.
    let kinds = kinds(&own, &of);
    assert!(kinds.contains(&"Vor dem Ende".to_owned()), "{kinds:?}");

    let remove = |at: usize| serde_json::from_value(json!({ "do": "remove", "at": at })).unwrap();
    let left = reminders_with(reminders.to_vec(), &of, remove(1), &at());
    assert_eq!(left, [before(15), before(0)]);
    assert_eq!(reminders_with(left.clone(), &of, remove(2), &at()), left);
    let add = serde_json::from_value(json!({ "do": "add" })).unwrap();
    assert!(!reminders_with(left, &of, add, &at())[2].attach);
}

#[test]
fn aperio_never_reminds_of_what_the_device_keeps() {
    let device = json!({ "account_id": "acc-d", "read_only": false, "is_on_device": true });
    let event = json!({
        "of": "event", "all_day": false, "calendar": device.clone(), "is_to_read": false,
    });
    for of in [of(event), defaults(device)] {
        let shown = reminders_shown(&[before(15)], &of, BERLIN);
        assert!(shown.rows.is_empty() && shown.hint.is_none());
        let never = say("de", &shown.never.unwrap());
        assert!(never.starts_with("Aperio erinnert nicht"), "{never}");
    }
}

#[test]
fn a_calendar_never_reminds_you_as_aperio_starts() {
    let google = defaults(json!({ "account_id": "acc-g", "read_only": false }));
    let local = defaults(json!({ "account_id": "local", "read_only": false }));
    for of in [google, local] {
        let start = "Beim nächsten App-Start nach Fälligkeit".to_owned();
        assert!(!kinds(&before(15), &of).contains(&start));
        // One set before is still there to be changed, and says that it is silent.
        let row = shown(&row(ReminderKind::AppStart, false), &of);
        let hint = say("de", &row.hint.unwrap());
        assert!(hint.contains("nicht als Kalender-Standard"), "{hint}");
    }
}

#[test]
fn an_event_without_a_time_takes_a_default_on_whole_days() {
    let start = |minutes| nearest_day(minutes) * DAY;
    for (minutes, whole) in [
        (15, 0),
        (719, 0),
        (720, 1440),
        (1440, 1440),
        (2200, 2880),
        (-15, 0),
        (-720, -1440),
        (0, 0),
    ] {
        assert_eq!(start(minutes), whole, "{minutes}");
    }
    for (minutes, days) in [(0, 1), (15, 1), (1440, 1), (1441, 2), (-15, 0), (-720, -1)] {
        assert_eq!(days_before_end(minutes), days, "{minutes}");
    }
    let here = row(ReminderKind::Relative { minutes_before: 5 }, false);
    let list = [
        before(15),
        here,
        from_end(15),
        row(ReminderKind::AppStart, true),
    ];
    let start = row(ReminderKind::AppStart, true);
    let timed = defaults_attached(&list, false);
    assert_eq!(timed, [before(15), from_end(15), start.clone()]);
    let all_day = defaults_attached(&list, true);
    assert_eq!(all_day, [before(0), from_end(1440), start]);
}

#[test]
fn a_calendar_is_asked_about_once_for_what_it_does_not_keep() {
    let one = ReminderCapabilities {
        only_one: true,
        ..ReminderCapabilities::default()
    };
    let asked = |keeps, now: &[PlacedReminder], to: &[PlacedReminder]| {
        let question = ask_defaults("Arbeit", keeps, now, to)?;
        assert_eq!(say("de", &question.title), "Erinnerung so anhängen?");
        say("en", &question.text);
        Some(say("de", &question.text))
    };
    let none = ReminderCapabilities::default();
    let here = row(ReminderKind::Relative { minutes_before: -5 }, false);
    assert_eq!(asked(none, &[], &[before(15), before(30), here]), None);
    let late = asked(none, &[], &[before(-5)]).unwrap();
    assert!(
        late.starts_with("Eine angehängte Erinnerung nach Beginn"),
        "{late}"
    );
    assert!(late.ends_with("Trotzdem so einstellen?"), "{late}");
    let both = asked(one, &[], &[from_end(5), before(5), before(10)]).unwrap();
    assert!(
        both.contains("ab dem Ende") && both.contains("nur die erste"),
        "{both}"
    );
    // That one was asked about when it was made.
    assert_eq!(asked(none, &[before(-5)], &[before(-10), before(15)]), None);
    assert!(asked(none, &[before(-5)], &[before(-5), before(-9)]).is_some());
}
