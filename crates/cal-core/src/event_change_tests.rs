use chrono::{DateTime, Duration, TimeZone, Utc};

use super::*;
use crate::change::Remaining;
use crate::{AttendeeResponse, AttendeeStatus, EventRecurrence, Reminder, ReminderKind};

fn at(day: u32, hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).unwrap()
}

fn event() -> Event {
    serde_json::from_value(serde_json::json!({
        "id": "e1",
        "calendar_id": "work",
        "title": "Zahnarzt",
        "description": null,
        "location": null,
        "start": at(28, 9),
        "end": at(28, 10),
        "all_day": false,
        "recurrence": null,
        "color_label": null,
        "reminders": [],
        "sound": null,
        "attendees": [],
        "created_at": at(1, 0),
        "updated_at": at(1, 0),
        "etag": "v1",
    }))
    .unwrap()
}

fn weekly(event: Event, exceptions: Vec<DateTime<Utc>>) -> Event {
    Event {
        recurrence: Some(EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions,
        }),
        ..event
    }
}

fn edit(base: &Event, change: impl FnOnce(&mut Event)) -> EventChange {
    let mut target = base.clone();
    change(&mut target);
    Change::edit(base.clone(), target).expect("it changes something")
}

/// Every part is told by its word again, and by one of its own.
#[test]
fn a_stored_part_is_read_again() {
    for part in EventPart::ALL {
        assert_eq!(Event::field_of(part.token()), Some(part));
    }
}

/// Another zone of the same instant is a change of when it takes place, and a sound
/// only this device plays is none.
#[test]
fn a_change_names_the_parts_you_touched() {
    let event = event();
    let moved = edit(&event, |event| event.tzid = Some("Europe/Berlin".into()));
    assert_eq!(moved.fields, [EventPart::Time]);
    let renamed = edit(&event, |event| {
        event.title = "Zahnärztin".into();
        event.location = Some("Hof".into());
    });
    assert_eq!(renamed.fields, [EventPart::Title, EventPart::Location]);
    let louder = Event {
        color_label: None,
        send_invitations: true,
        ..event.clone()
    };
    assert_eq!(Change::edit(event, louder), None);
}

/// What somebody else changed meanwhile stays, and both changes of the same thing are
/// a question.
#[test]
fn a_change_goes_over_what_stands_there_now() {
    let event = event();
    let change = edit(&event, |event| event.title = "Zahnärztin".into());
    let theirs = Event {
        location: Some("Hof".into()),
        etag: Some("v2".into()),
        ..event.clone()
    };
    let Remaining::Send(sent) = change.remaining(Some(&theirs)) else {
        panic!("it goes over theirs");
    };
    assert_eq!(sent.title, "Zahnärztin");
    assert_eq!(sent.location.as_deref(), Some("Hof"));
    assert_eq!(sent.etag.as_deref(), Some("v2"));
    let renamed = Event {
        title: "Kieferorthopädin".into(),
        ..theirs
    };
    let asked = change.remaining(Some(&renamed));
    assert_eq!(asked, Remaining::Ask(vec![EventPart::Title]));
}

/// A day somebody else chose does not fit the repeat you chose.
#[test]
fn when_it_takes_place_and_how_it_repeats_is_one_thing() {
    let event = event();
    let repeats = edit(&event, |event| *event = weekly(event.clone(), Vec::new()));
    let moved = Event {
        start: at(29, 9),
        end: at(29, 10),
        ..event.clone()
    };
    let asked = repeats.remaining(Some(&moved));
    assert_eq!(asked, Remaining::Ask(vec![EventPart::Repeat]));
    // Taking yours takes both.
    let yours = repeats.insisted(Some(moved)).unwrap();
    assert_eq!(yours.fields, [EventPart::Time, EventPart::Repeat]);
    assert_eq!(yours.over(&yours.base).start, at(28, 9));
}

/// An occurrence deleted at the provider meanwhile was somebody's change; one it reads
/// from a row of its own was not.
#[test]
fn an_exception_read_elsewhere_is_no_change() {
    let series = weekly(event(), vec![at(28, 9) + Duration::weeks(1)]);
    let ended = edit(&series, |event| {
        event.recurrence.as_mut().unwrap().rrule = "FREQ=DAILY".into();
    });
    let without = weekly(series.clone(), Vec::new());
    assert!(matches!(
        ended.remaining(Some(&without)),
        Remaining::Send(_)
    ));
    let one_more = weekly(
        series.clone(),
        vec![
            at(28, 9) + Duration::weeks(1),
            at(28, 9) + Duration::weeks(2),
        ],
    );
    assert!(matches!(
        ended.remaining(Some(&one_more)),
        Remaining::Ask(_)
    ));
}

/// A new reminder makes no other event of it. Another day does, and so does one that
/// was called off when you deleted it and takes place after all.
#[test]
fn a_deletion_asks_where_it_became_another_event() {
    let event = event();
    let deletion = Change::deletion(event.clone());
    let reminded = Event {
        reminders: vec![Reminder {
            kind: ReminderKind::Relative { minutes_before: 10 },
            sound: None,
        }],
        ..event.clone()
    };
    assert!(matches!(
        deletion.remaining(Some(&reminded)),
        Remaining::Send(_)
    ));
    let moved = Event {
        start: at(29, 9),
        end: at(29, 10),
        ..event.clone()
    };
    let asked = deletion.remaining(Some(&moved));
    assert_eq!(asked, Remaining::Ask(vec![EventPart::Time]));
    let called_off = Event {
        cancelled: true,
        ..event.clone()
    };
    let deletion = Change::deletion(called_off);
    let asked = deletion.remaining(Some(&event));
    assert_eq!(asked, Remaining::Ask(vec![EventPart::Time]));
    assert_eq!(deletion.remaining(None), Remaining::Nothing);
}

/// Whether `edit` of an event that stands as `row` says can wait, made from there.
fn waits(row: &Event, edit: Option<&Event>, apart: bool) -> bool {
    let parts = edit.map(|edit| changed(edit, row)).unwrap_or_default();
    can_wait(row, edit.map(|edit| (edit, &parts[..])), apart)
}

/// Nothing that counts for one write is sent a second time. What somebody else is in
/// waits too: you are asked before they are mailed.
#[test]
fn what_counts_for_one_write_does_not_wait() {
    let event = event();
    let renamed = Event {
        title: "Zahnärztin".into(),
        ..event.clone()
    };
    assert!(waits(&event, Some(&renamed), false));
    assert!(waits(&event, None, false));
    let with = |change: fn(&mut Event)| {
        let mut event = event.clone();
        change(&mut event);
        event
    };
    let meetings = [
        (
            with(|event| event.attendees = vec!["eva@example.org".into()]),
            true,
        ),
        (with(|event| event.organized_elsewhere = true), true),
        (with(|event| event.invites_by_file = true), false),
        (
            with(|event| event.attendee_responses = vec![no_answer_yet()]),
            true,
        ),
    ];
    for (meeting, can) in &meetings {
        assert_eq!(waits(meeting, None, false), *can);
        assert_eq!(waits(meeting, Some(&renamed), false), *can);
        assert_eq!(waits(&event, Some(meeting), false), *can);
    }
    let once = [
        with(|event| event.truncate_tail_overrides = true),
        with(|event| event.accepts_exception_loss = true),
    ];
    for edit in &once {
        assert!(!waits(&event, Some(edit), false));
    }
}

/// One occurrence waits as its series does, and cannot repeat by itself.
#[test]
fn an_occurrence_waits_by_itself() {
    let named = |id: &str| Event {
        id: id.into(),
        ..event()
    };
    let occurrence = named("e1::rid::2026-12-28T09:00:00Z");
    let moved = Event {
        start: at(29, 9),
        end: at(29, 10),
        ..occurrence.clone()
    };
    assert!(waits(&occurrence, None, false));
    assert!(waits(&occurrence, Some(&moved), false));
    let repeats = Event {
        recurrence: Some(EventRecurrence {
            rrule: "FREQ=WEEKLY".into(),
            exceptions: Vec::new(),
        }),
        ..moved
    };
    assert!(!waits(&occurrence, Some(&repeats), false));
    assert!(!waits(&named("e1::rid::no slot"), None, false));
}

/// Somebody was invited while your change waited: they may be mailed, so it is yours to
/// decide.
#[test]
fn a_change_of_what_became_a_meeting_is_a_question() {
    let event = event();
    let meeting = Event {
        attendees: vec!["eva@example.org".into()],
        ..event.clone()
    };
    let invited = Event {
        organized_elsewhere: true,
        ..event.clone()
    };
    let renamed = edit(&event, |event| event.title = "Zahnärztin".into());
    let asked = renamed.remaining(Some(&meeting));
    assert_eq!(asked, Remaining::Ask(vec![EventPart::Title]));
    let deletion = Change::deletion(event);
    // A reminder is none of what you are asked about.
    let reminded = Event {
        reminders: vec![Reminder {
            kind: ReminderKind::Relative { minutes_before: 10 },
            sound: None,
        }],
        ..meeting.clone()
    };
    for now in [&meeting, &invited, &reminded] {
        let asked = deletion.remaining(Some(now));
        assert_eq!(asked, Remaining::Ask(vec![EventPart::Attendees]));
    }
    // Yours after all: you know of them now.
    let yours = renamed.insisted(Some(meeting.clone())).unwrap();
    assert!(matches!(
        yours.remaining(Some(&meeting)),
        Remaining::Send(_)
    ));
}

/// A save made over a change that did not arrive after all goes out without it.
#[test]
fn a_save_takes_only_what_it_changes_itself_past_the_others() {
    let row = Event {
        etag: Some("v2".into()),
        ..event()
    };
    let shown = Event {
        title: "Zahnärztin".into(),
        ..event()
    };
    let invites = Event {
        attendees: vec!["eva@example.org".into()],
        send_invitations: true,
        ..shown.clone()
    };
    let sent = past_the_others(invites.clone(), &shown, &row).unwrap();
    assert_eq!(sent.title, "Zahnarzt");
    assert_eq!(sent.attendees, ["eva@example.org"]);
    assert!(
        sent.send_invitations,
        "what counts for this write only stays"
    );
    assert_eq!(sent.etag.as_deref(), Some("v2"));
    let taken = Event {
        attendees: vec!["ole@example.org".into()],
        ..row.clone()
    };
    assert_eq!(past_the_others(invites, &shown, &taken), None);
    // What you change to is there already.
    let same = Event {
        etag: row.etag.clone(),
        ..shown.clone()
    };
    assert_eq!(past_the_others(shown.clone(), &event(), &same), Some(same));
    // With its guests goes whose meeting it is.
    let theirs = Event {
        organizer: Some("ole@example.org".into()),
        organized_elsewhere: true,
        ..row
    };
    let sent = past_the_others(shown.clone(), &event(), &theirs).unwrap();
    assert_eq!(
        sent,
        Event {
            title: shown.title,
            ..theirs
        }
    );
}

/// What a save leaves alone it sends as you saw it where that says when the event
/// takes place: its guests may be told. A start somebody else moved does not go with a
/// repeat you chose.
#[test]
fn a_save_past_the_others_takes_place_when_you_saw_it() {
    let row = weekly(event(), Vec::new());
    let moved = |row: &Event| Event {
        start: at(29, 9),
        end: at(29, 10),
        ..row.clone()
    };
    let invites = |shown: &Event| Event {
        attendees: vec!["eva@example.org".into()],
        ..shown.clone()
    };
    // Your new time waited, and did not arrive.
    let shown = moved(&row);
    assert_eq!(past_the_others(invites(&shown), &shown, &row), None);
    // Somebody else moved it, and you chose another repeat.
    let mut repeats = row.clone();
    repeats.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;BYDAY=MO,WE".into();
    assert_eq!(past_the_others(repeats, &row, &moved(&row)), None);
    // An occurrence somebody else deleted moves no other.
    let skipped = weekly(event(), vec![at(28, 9) + Duration::weeks(1)]);
    let sent = past_the_others(invites(&row), &row, &skipped).unwrap();
    assert_eq!(sent.recurrence, skipped.recurrence);
}

/// The new part of a series was made from what you saw, so its cut goes over nothing
/// else.
#[test]
fn a_cut_goes_only_over_what_you_saw() {
    let row = weekly(event(), Vec::new());
    let mut cut = row.clone();
    cut.truncate_tail_overrides = true;
    cut.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;COUNT=2".into();
    let elsewhere = Event {
        location: Some("Turin".into()),
        ..row.clone()
    };
    let painted = Event {
        color_hex: Some("#ff0000".into()),
        ..row.clone()
    };
    assert_eq!(past_the_others(cut.clone(), &row, &elsewhere), None);
    assert!(past_the_others(cut, &row, &painted).is_some());
}

/// Whether its guests get the invitation as a file is yours to say, and else as it
/// stands there.
#[test]
fn a_save_past_the_others_keeps_how_it_invites() {
    let row = event();
    let by_file = |event: &Event, by_file: bool| Event {
        invites_by_file: by_file,
        ..event.clone()
    };
    let renamed = Event {
        title: "Zahnärztin".into(),
        ..row.clone()
    };
    for yours in [false, true] {
        let sent = past_the_others(by_file(&renamed, yours), &row, &by_file(&row, true));
        assert!(sent.unwrap().invites_by_file, "{yours}");
        let sent = past_the_others(by_file(&renamed, yours), &row, &row);
        assert_eq!(sent.unwrap().invites_by_file, yours);
    }
}

fn no_answer_yet() -> AttendeeResponse {
    AttendeeResponse {
        email: "eva@example.org".into(),
        name: None,
        status: AttendeeStatus::NeedsAction,
    }
}

/// Somebody was invited while two changes of yours waited. The first one arrived, and
/// the second one is still compared with an event that had nobody else in it.
#[test]
fn a_guest_met_by_an_earlier_change_is_a_question_for_the_next() {
    let renamed = edit(&event(), |event| event.title = "Zahnärztin".into());
    let moved = edit(&renamed.over(&event()), |event| {
        event.location = Some("Hof".into());
    });
    let row = Event {
        attendees: vec!["eva@example.org".into()],
        attendee_responses: vec![no_answer_yet()],
        ..renamed.over(&event())
    };
    let next = moved.once_landed(&renamed, &row);
    assert_eq!(
        next.remaining(Some(&row)),
        Remaining::Ask(vec![EventPart::Location])
    );
}

/// A series can be moved while it waits only where nothing hangs on its old slots.
#[test]
fn a_series_with_changed_occurrences_is_not_moved_later() {
    let series = weekly(event(), Vec::new());
    let moved = |series: &Event| Event {
        start: at(28, 11),
        end: at(28, 12),
        ..series.clone()
    };
    let renamed = Event {
        title: "Zahnärztin".into(),
        ..series.clone()
    };
    assert!(waits(&series, Some(&moved(&series)), false));
    assert!(!waits(&series, Some(&moved(&series)), true));
    assert!(waits(&series, Some(&renamed), true));
    assert!(waits(&series, None, true));
    let skipped = weekly(event(), vec![at(28, 9) + Duration::weeks(1)]);
    assert!(!waits(&skipped, Some(&moved(&skipped)), false));
    // Another zone says how far they go along, where there are any.
    let shifted = Event {
        occurrence_shift_minutes: Some(60),
        ..moved(&series)
    };
    assert!(waits(&series, Some(&shifted), false));
    let stays = Event {
        occurrence_shift_minutes: Some(60),
        ..renamed
    };
    assert!(!waits(&series, Some(&stays), true));
}
