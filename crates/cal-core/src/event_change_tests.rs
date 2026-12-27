use chrono::{DateTime, Duration, TimeZone, Utc};

use super::*;
use crate::change::{own_name, unique_part, Found, Next, Remaining};
use crate::series_cut::LastSlot;
use crate::{AttendeeResponse, AttendeeStatus, EventRecurrence, NewEvent, Reminder, ReminderKind};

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
    for part in EventPart::ALL.into_iter().chain([EventPart::Answer]) {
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
    let once = with(|event| event.accepts_exception_loss = true);
    assert!(!waits(&event, Some(&once), false));
}

/// The series `row` cut before its third week.
fn cut(row: &Event) -> Event {
    let mut cut = row.clone();
    cut.truncate_tail_overrides = true;
    cut.recurrence.as_mut().unwrap().rrule = "FREQ=WEEKLY;UNTIL=20270111T085959Z".into();
    cut
}

/// A cut waits whatever became of single occurrences: it moves none of them.
#[test]
fn a_cut_waits_with_changed_occurrences() {
    let row = weekly(event(), vec![at(28, 9) + Duration::weeks(1)]);
    assert!(waits(&row, Some(&cut(&row)), false));
    assert!(waits(&row, Some(&cut(&row)), true));
    let mut ends = cut(&row);
    ends.truncate_tail_overrides = false;
    assert!(!waits(&row, Some(&ends), true));
    let moved = Event {
        start: at(28, 11),
        end: at(28, 12),
        ..cut(&row)
    };
    assert!(!waits(&row, Some(&moved), true));
    assert!(!waits(&row, Some(&moved), false), "it does two things");
}

/// Which occurrences a cut deletes is said by when the series takes place: neither waits
/// behind the other. Everything else goes along with both.
#[test]
fn a_cut_and_another_time_do_not_wait_together() {
    let row = weekly(event(), Vec::new());
    let cutting = edit(&row, |event| *event = cut(event));
    let moving = edit(&row, |event| {
        (event.start, event.end) = (at(28, 7), at(28, 8));
    });
    let ending = edit(&row, |event| *event = ended(event, 1, false));
    let renaming = edit(&row, |event| event.title = "Kieferorthopäde".into());
    let goes_along = |waiting: &EventChange, next: &EventChange| {
        waits_with(waiting, (next.target.as_ref().unwrap(), &next.fields))
    };
    for other in [&moving, &ending] {
        assert!(!goes_along(&cutting, other));
        assert!(!goes_along(other, &cutting));
        assert!(goes_along(other, &moving));
    }
    for change in [&cutting, &moving, &ending, &renaming] {
        assert!(goes_along(change, &renaming));
        assert!(goes_along(&renaming, change));
    }
    assert!(goes_along(&cutting, &cutting));
    assert!(goes_along(&EventChange::deletion(row), &cutting));
}

/// What was deleted of the series while its cut waited stays deleted, and the cut goes
/// all the same.
#[test]
fn a_cut_leaves_the_occurrences_before_it() {
    let row = weekly(event(), Vec::new());
    let change = edit(&row, |event| *event = cut(event));
    let skipped = weekly(event(), vec![at(28, 9) + Duration::weeks(1)]);
    let Remaining::Send(sent) = change.remaining(Some(&skipped)) else {
        panic!("nobody else said anything of its end");
    };
    assert!(sent.truncate_tail_overrides);
    let [was, is] = [&skipped, &*sent].map(|event| event.recurrence.as_ref().unwrap());
    assert_eq!(was.exceptions, is.exceptions);
    assert_eq!(is.rrule, "FREQ=WEEKLY;UNTIL=20270111T085959Z");
}

/// One whose answer was lost, or that somebody else made as well, has arrived.
#[test]
fn a_cut_that_stands_has_nothing_left() {
    let row = weekly(event(), Vec::new());
    let change = edit(&row, |event| *event = cut(event));
    let until = |until: &str| {
        let mut row = weekly(event(), vec![at(28, 9)]);
        row.recurrence.as_mut().unwrap().rrule = format!("FREQ=WEEKLY;UNTIL={until}");
        row
    };
    let left = |until_: &str| change.remaining(Some(&until(until_)));
    assert!(matches!(left("20270111T085959Z"), Remaining::Nothing));
    assert!(matches!(left("20270104T085959Z"), Remaining::Nothing));
    assert!(matches!(left("20270201T085959Z"), Remaining::Ask(_)));
}

/// The occurrences a cut deletes are those of the series you saw.
#[test]
fn a_cut_of_a_series_somebody_changed_is_a_question() {
    let row = weekly(event(), Vec::new());
    let change = edit(&row, |event| *event = cut(event));
    let renamed = Event {
        title: "Kieferorthopäde".into(),
        ..row.clone()
    };
    let reminded = Event {
        color_hex: Some("#ff0000".into()),
        ..row.clone()
    };
    let left = |row: &Event| change.remaining(Some(row));
    assert!(matches!(left(&renamed), Remaining::Ask(_)));
    assert!(matches!(left(&reminded), Remaining::Send(_)));
}

/// A later edit of the series goes along with its cut.
#[test]
fn an_edit_behind_a_cut_keeps_it() {
    let row = weekly(event(), Vec::new());
    let change = edit(&row, |event| *event = cut(event));
    let shown = change.over(&row);
    let renamed = Event {
        title: "Kieferorthopäde".into(),
        ..shown.clone()
    };
    let both = change.joined(&row, Next::Edit(Box::new(renamed)));
    let target = both.unwrap().target.unwrap();
    assert!(target.truncate_tail_overrides);
    assert_eq!(target.recurrence, shown.recurrence);
}

/// `row` with the end of its series before the week `week`, as a cut or as a plain edit.
fn ended(row: &Event, week: i64, is_cut: bool) -> Event {
    let end = at(28, 9) + Duration::weeks(week) - Duration::seconds(1);
    let mut ended = row.clone();
    ended.truncate_tail_overrides = is_cut;
    let repeat = ended.recurrence.as_mut().unwrap();
    repeat.rrule = format!("FREQ=WEEKLY;UNTIL={}", end.format("%Y%m%dT%H%M%SZ"));
    ended
}

/// The series laid over a cut that waits is cut once more only where it ends earlier then.
#[test]
fn a_second_cut_counts_where_it_ends_earlier() {
    let row = weekly(event(), Vec::new());
    let first = edit(&row, |event| *event = cut(event));
    let shown = first.over(&row);
    assert!(shown.truncate_tail_overrides);
    let earlier = ended(&shown, 1, true);
    let second = edit(&shown, |event| *event = earlier.clone());
    assert_eq!(second.fields, [EventPart::Repeat]);
    let both = first.joined(&row, Next::Edit(Box::new(earlier.clone())));
    assert_eq!(both.unwrap().target.unwrap(), earlier);
    assert!(Change::edit(shown.clone(), ended(&shown, 4, true)).is_none());
}

/// Another edit of the series does not say that its cut is meant for what somebody else made
/// of it.
#[test]
fn an_edit_behind_a_cut_answers_nothing() {
    let row = weekly(event(), Vec::new());
    let cutting = edit(&row, |event| *event = cut(event));
    let moved = Event {
        start: at(28, 7),
        end: at(28, 8),
        location: Some("Turin".into()),
        ..row.clone()
    };
    assert!(matches!(cutting.remaining(Some(&moved)), Remaining::Ask(_)));
    let renamed = Event {
        title: "Kieferorthopäde".into(),
        ..cutting.over(&moved)
    };
    let both = cutting.joined(&moved, Next::Edit(Box::new(renamed)));
    let both = both.unwrap();
    assert_eq!(both.fields, [EventPart::Title, EventPart::Repeat]);
    assert!(matches!(both.remaining(Some(&moved)), Remaining::Ask(_)));
    let shown = both.over(&moved);
    assert_eq!(shown.title, "Kieferorthopäde");
    assert_eq!(
        (shown.start, &shown.location),
        (moved.start, &moved.location)
    );
    // Answered it is what the cut alone would have been, and the new title.
    let yours = both.insisted(Some(moved.clone())).unwrap();
    let cut_alone = cutting.insisted(Some(moved.clone())).unwrap();
    let [yours, cut_alone] = [&yours, &cut_alone].map(|change| change.over(&moved));
    assert_eq!(yours.recurrence, cut_alone.recurrence);
    assert_eq!(yours.start, moved.start);
    // A cut you make of the moved series is meant for that one.
    let again = ended(&cutting.over(&moved), 1, true);
    let again = cutting.joined(&moved, Next::Edit(Box::new(again))).unwrap();
    assert!(matches!(again.remaining(Some(&moved)), Remaining::Send(_)));
}

/// Nor does it where an occurrence was deleted meanwhile, or where it is the very thing
/// somebody else changed: each is asked about once, and answered once.
#[test]
fn an_edit_behind_a_cut_answers_nothing_whatever_it_touches() {
    let row = weekly(event(), Vec::new());
    let cutting = edit(&row, |event| *event = cut(event));
    let moved = Event {
        start: at(28, 7),
        end: at(28, 8),
        ..weekly(event(), vec![at(28, 7) + Duration::days(7)])
    };
    let retitled = Event {
        title: "Zahnarzt, neu".into(),
        ..row.clone()
    };
    for theirs in [moved, retitled] {
        assert!(matches!(
            cutting.remaining(Some(&theirs)),
            Remaining::Ask(_)
        ));
        let renamed = Event {
            title: "Kieferorthopäde".into(),
            ..cutting.over(&theirs)
        };
        let both = cutting.joined(&theirs, Next::Edit(Box::new(renamed)));
        let both = both.unwrap();
        assert_eq!(both.fields, [EventPart::Title, EventPart::Repeat]);
        assert!(matches!(both.remaining(Some(&theirs)), Remaining::Ask(_)));
        let yours = both.insisted(Some(theirs.clone())).unwrap();
        assert!(matches!(yours.remaining(Some(&theirs)), Remaining::Send(_)));
        let sent = yours.over(&theirs);
        assert_eq!(
            (sent.title.as_str(), sent.start),
            ("Kieferorthopäde", theirs.start)
        );
        let skipped = |event: &Event| event.recurrence.clone().unwrap().exceptions;
        assert_eq!(skipped(&sent), skipped(&theirs));
        assert!(cut_of(&yours).is_some());
    }
}

/// `change` with what `edit` makes of the series as it is shown over `row`.
fn then(change: &EventChange, row: &Event, edit: impl FnOnce(&mut Event)) -> EventChange {
    let mut target = Event {
        truncate_tail_overrides: false,
        ..change.over(row)
    };
    edit(&mut target);
    // As it is laid over what is shown: a cut keeps its word where its end is untouched.
    let shown = change.over(row);
    let edit = Change::edit(Event::as_read(&shown), target).expect("something is changed");
    let next = Next::Edit(Box::new(edit.over(&shown)));
    change.joined(row, next).expect("something is left")
}

/// What you set back to what it was before somebody else changed it stays yours, whatever
/// you save after that.
#[test]
fn what_you_set_back_behind_a_cut_stays() {
    let row = weekly(event(), Vec::new());
    let cutting = edit(&row, |event| *event = cut(event));
    let theirs = Event {
        title: "Team".into(),
        location: Some("Turin".into()),
        ..row.clone()
    };
    let back = then(&cutting, &theirs, |event| {
        event.title.clone_from(&row.title);
        event.location.clone_from(&row.location);
    });
    let again = then(&back, &theirs, |event| {
        event.description = Some("Akte".into())
    });
    for change in [&back, &again] {
        assert!(matches!(change.remaining(Some(&theirs)), Remaining::Ask(_)));
        let yours = change.insisted(Some(theirs.clone())).unwrap();
        let sent = yours.over(&theirs);
        assert_eq!((&sent.title, &sent.location), (&row.title, &row.location));
        assert!(cut_of(&yours).is_some());
    }
    // Your own title taken back leaves theirs.
    let retitled = then(&cutting, &row, |event| {
        event.title = "Kieferorthopäde".into()
    });
    let taken_back = then(&retitled, &theirs, |event| {
        event.title.clone_from(&row.title)
    });
    assert!(!taken_back.fields.contains(&EventPart::Title));
}

/// Reminders and a colour somebody else set say nothing against the cut, though you set
/// others now.
#[test]
fn other_reminders_behind_a_cut_ask_nothing() {
    let row = weekly(event(), Vec::new());
    let cutting = edit(&row, |event| *event = cut(event));
    let theirs = Event {
        color_hex: Some("#112233".into()),
        ..row.clone()
    };
    let both = then(&cutting, &theirs, |event| {
        event.color_hex = Some("#445566".into());
    });
    let Remaining::Send(sent) = both.remaining(Some(&theirs)) else {
        panic!("a colour makes no other series");
    };
    assert_eq!(sent.color_hex.as_deref(), Some("#445566"));
    assert!(sent.truncate_tail_overrides);
}

/// What you change of a series while its cut waits cuts nothing itself.
#[test]
fn an_edit_over_a_cut_is_no_cut() {
    let row = weekly(event(), Vec::new());
    let cutting = edit(&row, |event| *event = cut(event));
    assert!(cut_of(&cutting).is_some());
    let renamed = edit(&cutting.over(&row), |event| {
        event.title = "Kieferorthopäde".into()
    });
    assert_eq!(renamed.fields, [EventPart::Title]);
    assert!(cut_of(&renamed).is_none());
    let elsewhere = Event {
        location: Some("Turin".into()),
        ..row
    };
    let Remaining::Send(sent) = renamed.remaining(Some(&elsewhere)) else {
        panic!("nobody else renamed it");
    };
    assert_eq!(sent.recurrence, elsewhere.recurrence);
    assert!(!sent.truncate_tail_overrides);
}

/// Where it ends earlier by now anyway, the cut has nothing left to delete: what else you
/// changed goes out unasked, and the series is not made longer.
#[test]
fn a_cut_somebody_else_made_asks_nothing() {
    let row = weekly(event(), Vec::new());
    let change = edit(&row, |event| {
        *event = cut(event);
        event.title = "Kieferorthopäde".into();
    });
    let elsewhere = Event {
        location: Some("Turin".into()),
        ..ended(&row, 1, false)
    };
    let Remaining::Send(sent) = change.remaining(Some(&elsewhere)) else {
        panic!("the series ends before your cut already");
    };
    assert_eq!(sent.title, "Kieferorthopäde");
    assert_eq!(sent.recurrence, elsewhere.recurrence);
    assert!(!sent.truncate_tail_overrides, "that end is not yours");
}

/// A cut you insist on leaves the series at the time somebody else moved it to. What takes
/// place there from the day on that you chose goes, at whatever hour.
#[test]
fn a_cut_you_insist_on_keeps_the_new_time() {
    let row = weekly(event(), Vec::new());
    let change = edit(&row, |event| *event = cut(event));
    let moved = [7, 15].map(|hour| Event {
        start: at(28, hour),
        end: at(28, hour + 1),
        ..row.clone()
    });
    for moved in &moved {
        assert!(matches!(change.remaining(Some(moved)), Remaining::Ask(_)));
        let yours = change.insisted(Some(moved.clone())).unwrap();
        assert_eq!(yours.fields, [EventPart::Repeat]);
        let target = yours.target.as_ref().unwrap();
        assert_eq!((target.start, target.end), (moved.start, moved.end));
        let last = LastSlot::of(target).unwrap();
        assert!(!last.is_before(moved.start + Duration::weeks(1)));
        assert!(last.is_before(moved.start + Duration::weeks(2)));
        let Remaining::Send(sent) = yours.remaining(Some(moved)) else {
            panic!("you were asked");
        };
        assert!(sent.truncate_tail_overrides);
        assert_eq!(sent.start, moved.start);
        assert_eq!(yours.insisted(Some(moved.clone())).as_ref(), Some(&yours));
    }
    // Moved again before it went out.
    let [early, late] = &moved;
    let twice = change.insisted(Some(early.clone())).unwrap();
    let twice = twice.insisted(Some(late.clone())).unwrap();
    assert_eq!(Some(twice), change.insisted(Some(late.clone())));
}

/// Moved to another weekday, the time somebody gave it does not fit the repeat you cut:
/// insisting, you keep the time you saw as well.
#[test]
fn a_cut_you_insist_on_takes_another_weekday_back() {
    let repeats = |mut event: Event, rrule: &str| {
        event.recurrence.as_mut().unwrap().rrule = rrule.into();
        event
    };
    let row = repeats(weekly(event(), Vec::new()), "FREQ=WEEKLY;BYDAY=MO");
    let ends = "FREQ=WEEKLY;BYDAY=MO;UNTIL=20270110T085959Z";
    let change = edit(&row, |event| {
        *event = repeats(event.clone(), ends);
        event.truncate_tail_overrides = true;
    });
    let tuesday = Event {
        start: at(29, 14),
        end: at(29, 15),
        ..repeats(row.clone(), "FREQ=WEEKLY;BYDAY=TU")
    };
    assert!(matches!(
        change.remaining(Some(&tuesday)),
        Remaining::Ask(_)
    ));
    let yours = change.insisted(Some(tuesday.clone())).unwrap();
    let Remaining::Send(sent) = yours.remaining(Some(&tuesday)) else {
        panic!("you were asked");
    };
    assert_eq!((sent.start, sent.end), (row.start, row.end));
    assert_eq!(sent.recurrence.unwrap().rrule, ends);
    assert!(sent.truncate_tail_overrides);
}

/// A cut and another time or repeat, each made over the series as it was: once one of them
/// arrived you are asked about the other, whichever came first. The time or repeat you insist
/// on is the whole of it, so that the series ends as it did before.
#[test]
fn a_cut_and_another_time_ask_after_each_other() {
    let repeats = |mut event: Event, rrule: &str| {
        event.recurrence.as_mut().unwrap().rrule = rrule.into();
        event
    };
    let row = repeats(weekly(event(), Vec::new()), "FREQ=WEEKLY;BYDAY=MO");
    let change = edit(&row, |event| {
        *event = repeats(event.clone(), "FREQ=WEEKLY;BYDAY=MO;UNTIL=20270111T085959Z");
        event.truncate_tail_overrides = true;
    });
    let cut = change.target.clone().unwrap();
    for (day, hour, rrule) in [
        (28, 7, "FREQ=WEEKLY;BYDAY=MO"),
        (29, 9, "FREQ=WEEKLY;BYDAY=TU"),
        (28, 9, "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO"),
    ] {
        let moved = edit(&row, |event| {
            *event = repeats(event.clone(), rrule);
            event.start = at(day, hour);
            event.end = at(day, hour + 1);
        });
        let there = moved.target.clone().unwrap();
        for (left, row) in [(&change, &there), (&moved, &cut)] {
            assert!(matches!(left.remaining(Some(row)), Remaining::Ask(_)));
        }
        let yours = moved.insisted(Some(cut.clone())).unwrap();
        let Remaining::Send(sent) = yours.remaining(Some(&cut)) else {
            panic!("you were asked again: {rrule}");
        };
        assert_eq!((sent.start, sent.end), (there.start, there.end));
        assert_eq!(sent.recurrence.unwrap().rrule, rrule);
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
    // Its provider names only who answers.
    let answered = Event {
        attendee_responses: vec![no_answer_yet()],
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
    for now in [&meeting, &invited, &answered, &reminded] {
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

/// An invitation to Eva and Bob, who have not answered.
fn invitation() -> Event {
    let bob = AttendeeResponse {
        email: "bob@example.org".into(),
        ..no_answer_yet()
    };
    Event {
        attendees: vec!["eva@example.org".into(), "bob@example.org".into()],
        attendee_responses: vec![no_answer_yet(), bob],
        ..event()
    }
}

/// Eva's answer `status` to `shown`.
fn eva(shown: &Event, status: AttendeeStatus) -> EventChange {
    answer(shown, "mailto:Eva@Example.org", status).unwrap()
}

/// Your answer is a change of its own kind that holds yours alone. It changes nothing
/// else, and nothing of what the others answered.
#[test]
fn an_answer_is_yours_alone() {
    let shown = invitation();
    assert_eq!(
        answer(&shown, "nobody@example.org", AttendeeStatus::Accepted),
        None
    );
    let yes = eva(&shown, AttendeeStatus::Accepted);
    assert_eq!(yes.kind(), OperationKind::AnswerEvent);
    assert!(yes.kind().stands_alone());
    assert_eq!(yes.base.attendee_responses, [no_answer_yet()]);
    assert_eq!(given_answer(&yes), Some(AttendeeStatus::Accepted));

    let mut row = Event {
        title: "Zahnärztin".into(),
        ..shown.clone()
    };
    row.attendee_responses[1].status = AttendeeStatus::Declined;
    let Remaining::Send(sent) = yes.remaining(Some(&row)) else {
        panic!("it is sent")
    };
    assert_eq!(sent.title, "Zahnärztin");
    let status = |row: &Event, at: usize| row.attendee_responses[at].status;
    assert_eq!(status(&sent, 0), AttendeeStatus::Accepted);
    assert_eq!(status(&sent, 1), AttendeeStatus::Declined);
    assert_eq!(answer_between(&row, &sent), Some(AttendeeStatus::Accepted));
    assert_eq!(Event::changed_since(&yes, &row), [EventPart::Title]);
    assert_eq!(yes.remaining(Some(&sent)), Remaining::Nothing);

    // You answered on another device: that is a question.
    row.attendee_responses[0].status = AttendeeStatus::Tentative;
    let asks = Remaining::Ask(vec![EventPart::Answer]);
    assert_eq!(yes.remaining(Some(&row)), asks);
    let since = [EventPart::Title, EventPart::Answer];
    assert_eq!(Event::changed_since(&yes, &row), since);

    // Nobody asks you any more.
    assert!(!answers_nothing(&yes, &row));
    row.attendee_responses.remove(0);
    assert!(answers_nothing(&yes, &row));

    // An edit is none, and does not hear of the answers.
    let renamed = edit(&shown, |event| event.title = "Hof".into());
    assert!(!answers_nothing(&renamed, &row));
    assert_eq!(given_answer(&renamed), None);
    assert_eq!(Event::changed_since(&renamed, &sent), [EventPart::Title]);
}

/// What you answered for takes place at another time, or not at all.
#[test]
fn an_answer_is_a_question_once_the_event_is_another() {
    let yes = eva(&invitation(), AttendeeStatus::Accepted);
    let moved = Event {
        start: at(28, 11),
        end: at(28, 12),
        ..invitation()
    };
    let called_off = Event {
        cancelled: true,
        ..invitation()
    };
    let elsewhere = Event {
        location: Some("Hof".into()),
        ..invitation()
    };
    for (row, asks) in [(&moved, true), (&called_off, true), (&elsewhere, false)] {
        let remaining = yes.remaining(Some(row));
        assert_eq!(
            matches!(remaining, Remaining::Ask(_)),
            asks,
            "{remaining:?}"
        );
        assert!(yes.insisted(Some(row.clone())).is_some());
    }
    // It was called off when you answered.
    let known = eva(&called_off, AttendeeStatus::Declined);
    assert!(matches!(
        known.remaining(Some(&called_off)),
        Remaining::Send(_)
    ));
}

/// Two answers are one, the last. An answer and an edit are never one, and a deletion
/// takes either along.
#[test]
fn an_occurrence_is_another_only_at_another_time() {
    let now = Event {
        id: crate::override_id("ev", at(10, 9)),
        ..event()
    };
    // As a surface has it: with what its series says beside.
    let seen = Event {
        tzid: Some("Europe/Berlin".into()),
        ..weekly(now.clone(), Vec::new())
    };
    assert!(!is_another_to_answer(&now, &seen));
    let hour = Duration::hours(1);
    for (start, end) in [
        (hour, hour),
        (hour, Duration::zero()),
        (Duration::zero(), hour),
    ] {
        let moved = Event {
            start: now.start + start,
            end: now.end + end,
            ..now.clone()
        };
        assert!(is_another_to_answer(&moved, &seen));
    }
    let days = |from: DateTime<Utc>| Event {
        all_day: true,
        start: from,
        end: from + Duration::days(1),
        ..seen.clone()
    };
    assert!(is_another_to_answer(&now, &days(now.start)));
    // The same day, as somebody else spells it, and the next one.
    assert!(!is_another_to_answer(&days(at(10, 2)), &days(at(10, 0))));
    assert!(is_another_to_answer(&days(at(11, 0)), &days(at(10, 0))));
    // A series is another with another rule.
    let series = weekly(event(), Vec::new());
    assert!(is_another_to_answer(&event(), &series));
}

#[test]
fn an_answer_joins_only_answers() {
    let shown = invitation();
    let yes = eva(&shown, AttendeeStatus::Accepted);
    let renamed = edit(&shown, |event| event.title = "Hof".into());
    let own = |change: &EventChange| Next::Own(Box::new(change.clone()));
    let save = || Next::Edit(Box::new(shown.clone()));
    assert!(yes.takes_in(&own(&yes)) && !yes.takes_in(&save()) && yes.takes_in(&Next::Delete));
    assert!(renamed.takes_in(&save()) && !renamed.takes_in(&own(&yes)));

    let no = eva(&yes.over(&shown), AttendeeStatus::Declined);
    let joined = yes.joined(&shown, own(&no)).unwrap();
    assert_eq!(given_answer(&joined), Some(AttendeeStatus::Declined));
    assert_eq!(joined.base.attendee_responses, [no_answer_yet()]);
    let back = eva(&yes.over(&shown), AttendeeStatus::NeedsAction);
    assert_eq!(yes.joined(&shown, own(&back)), None);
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

/// A new weekly event Aperio named itself, as it waits to be created.
fn new_event() -> EventChange {
    let new: NewEvent = serde_json::from_value(serde_json::json!({
        "title": "Zahnarzt",
        "location": "Praxis",
        "start": at(28, 9),
        "end": at(28, 10),
        "all_day": false,
        "recurrence": { "rrule": "FREQ=WEEKLY", "exceptions": [] },
        "tzid": "Europe/Berlin",
        "reminders": [],
        "attendees": [],
    }))
    .unwrap();
    assert!(new.can_wait_to_be_made());
    Change::new_item(Event {
        id: own_name("1"),
        ..new.not_yet_created("work", at(1, 0))
    })
}

/// `new` as its provider has it.
fn created(new: &EventChange, change: impl FnOnce(&mut Event)) -> Event {
    let mut row = Event {
        id: "e1".into(),
        etag: Some("v1".into()),
        ..new.base.clone()
    };
    change(&mut row);
    row
}

/// What you change of a new event before it goes out is part of it, its time as well;
/// deleted, it is over. An occurrence of it is none of it.
#[test]
fn a_new_event_takes_in_what_you_change() {
    let new = new_event();
    assert_eq!(new.kind(), OperationKind::CreateEvent);
    assert_eq!(unique_part(&new.base.id), Some("1"));
    assert_eq!(unique_part("e1"), None);
    let later = Event {
        title: "Zahnärztin".into(),
        start: at(29, 9),
        end: at(29, 10),
        ..new.base.clone()
    };
    let next = Next::Edit(Box::new(later.clone()));
    let joined = new.joined(&new.base, next).unwrap();
    assert_eq!(joined, Change::new_item(later));
    assert_eq!(joined.kind(), OperationKind::CreateEvent);
    assert_eq!(new.joined(&new.base, Next::Delete), None);
}

/// One of the same title at another time, or that repeats otherwise, is another event:
/// a dentist's appointment is often called what the last one was.
#[test]
fn a_new_event_is_known_by_its_time_as_well() {
    let new = new_event();
    let exact = created(&new, |_| {});
    // A calendar has its own reminders for one that comes with none.
    let reminded = created(&new, |event| {
        event.reminders = vec![Reminder {
            kind: ReminderKind::Relative { minutes_before: 10 },
            sound: None,
        }];
    });
    let less = created(&new, |event| event.location = None);
    for row in [&exact, &reminded, &less] {
        assert_eq!(new.found([row]), Found::Is(row));
    }
    let moved = created(&new, |event| {
        event.start = at(29, 9);
        event.end = at(29, 10);
    });
    let single = created(&new, |event| event.recurrence = None);
    let elsewhere = created(&new, |event| event.location = Some("Klinik".into()));
    for other in [&moved, &single, &elsewhere] {
        assert_eq!(new.found([other]), Found::Maybe);
        assert_eq!(new.found([other, &exact]), Found::Is(&exact));
    }
    assert_eq!(new.found([]), Found::No);
}

/// What its provider writes in requests of their own, or is known by a name it has to
/// keep, does not stand whole once it is created.
#[test]
fn what_nothing_can_finish_does_not_wait_to_be_made() {
    let whole = || {
        let base = event();
        let new = serde_json::json!({
            "title": base.title, "start": base.start, "end": base.end, "all_day": false,
            "recurrence": { "rrule": "FREQ=WEEKLY", "exceptions": [] },
            "reminders": [], "attendees": [],
        });
        serde_json::from_value::<NewEvent>(new).unwrap()
    };
    let mut with_a_gap = whole();
    with_a_gap.recurrence.as_mut().unwrap().exceptions = vec![at(28, 9)];
    assert!(whole().can_wait_to_be_made());
    assert!(with_a_gap.can_wait_to_be_made(), "its provider goes on");
    let mut with_a_change = with_a_gap.clone();
    with_a_change.changed_occurrences = vec![event()];
    assert!(with_a_change.can_wait_to_be_made());
    let more: [fn(&mut NewEvent); 3] = [
        |new| new.uid_to_keep = Some("uid".into()),
        |new| new.keeps_invitation = true,
        |new| new.invites_by_file = true,
    ];
    for add in more {
        let mut new = whole();
        add(&mut new);
        assert!(!new.can_wait_to_be_made());
    }
}
