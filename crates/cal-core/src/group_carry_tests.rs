use chrono::Duration;
use serde_json::{json, Value};

use super::*;
use crate::operation::PendingMark;
use crate::series_fixture::{at, text, texts};
use crate::{override_id, Zone};

const BERLIN: &str = "Europe/Berlin";
const NEW_YORK: &str = "America/New_York";
const WEEKLY: &str = "FREQ=WEEKLY;COUNT=10";

/// Half an hour from 3 August 2026, a Monday, 10:00 in Berlin.
fn single(fields: Value) -> Event {
    let start = at("2026-08-03 08:00");
    let mut event = json!({
        "id": "e1", "calendar_id": "c1", "title": "Standup", "etag": "1",
        "start": start, "end": start + Duration::minutes(30), "all_day": false,
        "tzid": BERLIN, "end_tzid": BERLIN, "reminders": [], "attendees": [],
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z",
    });
    let all = event.as_object_mut().unwrap();
    all.extend(fields.as_object().unwrap().clone());
    serde_json::from_value(event).unwrap()
}

/// The same on ten Mondays.
fn mondays(fields: Value) -> Event {
    Event {
        recurrence: Some(EventRecurrence::new(WEEKLY.into(), Vec::new())),
        ..single(fields)
    }
}

/// Another copy of `event`, with an id of its own.
fn copy(event: Event) -> Event {
    Event {
        id: "copy".into(),
        calendar_id: "c2".into(),
        ..event
    }
}

fn starts(event: Event, start: &str, minutes: i64) -> Event {
    let start = at(start);
    Event {
        start,
        end: start + Duration::minutes(minutes),
        ..event
    }
}

fn titled(event: Event) -> Event {
    Event {
        title: "Runde".into(),
        ..event
    }
}

/// 3 August as a whole day.
fn whole_day(event: Event) -> Event {
    Event {
        all_day: true,
        tzid: None,
        end_tzid: None,
        ..starts(event, "2026-08-02 22:00", 24 * 60)
    }
}

/// The row its provider keeps for the occurrence at `slot`, with a title of its own.
fn changed(slot: &str) -> Event {
    Event {
        id: override_id("copy", at(slot)),
        title: "Nur heute".into(),
        ..copy(starts(single(json!({})), slot, 30))
    }
}

/// What a copy meets in its calendar.
#[derive(Clone, Default)]
struct Calendar {
    target: Target,
    keeps_changed: bool,
}

impl Calendar {
    fn keeps_changed() -> Self {
        Self {
            keeps_changed: true,
            ..Self::default()
        }
    }

    fn with_zones(zones: EventZoneCalendar) -> Self {
        Self {
            target: Target {
                zones,
                ..Target::default()
            },
            ..Self::default()
        }
    }

    fn gets(&self, change: &CopyChange, event: &Event, rows: &[Event]) -> CopyGets {
        let every = EventZoneCalendar::default();
        let device = device();
        let carrying = Carrying::new(change, (&every, &every), &device, here());
        carrying.onto(&OtherCopy {
            event,
            rows,
            target: &self.target,
            ends_by_date: false,
            keeps_changed: self.keeps_changed,
            leaves: false,
        })
    }
}

fn device() -> EventZoneDevice {
    EventZoneDevice {
        zone: Some(BERLIN.into()),
    }
}

fn here() -> Here {
    Here {
        zone: Zone::named(BERLIN).unwrap(),
        now: at("2026-07-01 12:00"),
    }
}

fn change(reach: Reach, before: &Event, after: Event) -> CopyChange {
    CopyChange {
        reach,
        before: before.clone(),
        after,
        clock: None,
    }
}

fn gets(change: &CopyChange, event: &Event, rows: &[Event]) -> CopyGets {
    Calendar::default().gets(change, event, rows)
}

/// What stands instead of the copy, or of its occurrence.
fn over(gets: CopyGets) -> Event {
    match gets.write {
        Write::Over { event, .. } => *event,
        other => panic!("{other:?}"),
    }
}

fn rest(gets: CopyGets) -> (String, String, Event, Vec<Event>, u32) {
    match gets.write {
        Write::Rest {
            cut,
            head_rule,
            event,
            changed,
            lost,
        } => (text(cut), head_rule, *event, changed, lost),
        other => panic!("{other:?}"),
    }
}

fn takes_place(event: &Event) -> [String; 2] {
    [text(event.start), text(event.end)]
}

fn rule(event: &Event) -> &str {
    &event.recurrence.as_ref().unwrap().rrule
}

fn fields(change: &CopyChange) -> Vec<CarryField> {
    let every = EventZoneCalendar::default();
    let device = device();
    Carrying::new(change, (&every, &every), &device, here()).fields
}

const NOTHING: CopyGets = CopyGets {
    write: Write::Nothing,
    zones: ZonesTaken::AsItIs,
};

// ── What travels ────────────────────────────────────────────────────────────────────────

/// An empty text is none, one zone may have two names, and a day has no zone.
#[test]
fn only_what_you_changed_travels() {
    use CarryField::{AllDay, End, EndZone, Location, Start, StartZone, Title};
    let was = single(json!({ "description": "" }));
    let to = |after: Event| fields(&change(Reach::Whole, &was, after));
    let none = single(json!({ "description": null, "etag": "2", "color_label": "red" }));
    assert_eq!(to(none), []);
    let kyiv = json!({ "tzid": "Europe/Kiev", "end_tzid": "Europe/Kiev" });
    let same = change(
        Reach::Whole,
        &single(json!({ "tzid": "Europe/Kyiv", "end_tzid": "Europe/Kyiv" })),
        single(kyiv),
    );
    assert_eq!(fields(&same), []);
    assert_eq!(
        to(titled(single(json!({ "location": "Raum 2" })))),
        [Title, Location]
    );
    let later = starts(single(json!({})), "2026-08-03 09:00", 30);
    assert_eq!(to(later), [Start, End]);
    let ends_there = json!({ "end_tzid": NEW_YORK });
    assert_eq!(to(single(ends_there)), [EndZone]);
    let there = json!({ "tzid": NEW_YORK, "end_tzid": NEW_YORK });
    assert_eq!(to(single(there)), [StartZone, EndZone]);
    assert_eq!(to(whole_day(single(json!({})))), [Start, End, AllDay]);
}

/// Its colour, reminders and place are its own; one that has the change already is left.
#[test]
fn a_copy_keeps_what_you_did_not_change() {
    let was = single(json!({}));
    let titled_now = change(Reach::Whole, &was, titled(was.clone()));
    let own = copy(single(
        json!({ "location": "Zuhause", "color_label": "red" }),
    ));
    let expected = titled(own.clone());
    assert_eq!(over(gets(&titled_now, &own, &[])), expected);
    assert_eq!(gets(&titled_now, &expected, &[]), NOTHING);
}

// ── The whole copy ──────────────────────────────────────────────────────────────────────

/// Copies of an appointment take place at one time.
#[test]
fn a_moved_event_takes_its_copies_to_its_time() {
    let was = single(json!({}));
    let later = change(
        Reach::Whole,
        &was,
        starts(was.clone(), "2026-08-04 09:00", 30),
    );
    let own = copy(starts(was.clone(), "2026-08-03 07:45", 45));
    let now = over(gets(&later, &own, &[]));
    assert_eq!(takes_place(&now), ["2026-08-04 09:00", "2026-08-04 09:30"]);
    // Only its end was moved: the way there stays before it.
    let longer = change(
        Reach::Whole,
        &was,
        starts(was.clone(), "2026-08-03 08:00", 60),
    );
    let now = over(gets(&longer, &own, &[]));
    assert_eq!(takes_place(&now), ["2026-08-03 07:45", "2026-08-03 09:00"]);
}

/// One that begins after the new end takes both.
#[test]
fn no_copy_ends_before_it_begins() {
    let was = starts(single(json!({})), "2026-08-03 08:00", 120);
    let shorter = change(
        Reach::Whole,
        &was,
        starts(was.clone(), "2026-08-03 08:00", 30),
    );
    let own = copy(starts(was.clone(), "2026-08-03 09:00", 60));
    let now = over(gets(&shorter, &own, &[]));
    assert_eq!(takes_place(&now), ["2026-08-03 08:00", "2026-08-03 08:30"]);
}

/// Its days follow its start, and its deleted ones too (198).
#[test]
fn a_moved_series_takes_the_rule_of_its_copy_along() {
    let was = mondays(json!({}));
    let tuesdays = change(
        Reach::Whole,
        &was,
        starts(was.clone(), "2026-08-04 09:00", 30),
    );
    let own = Event {
        recurrence: Some(EventRecurrence::new(
            "FREQ=WEEKLY;BYDAY=MO;COUNT=10".into(),
            vec![at("2026-08-10 08:00")],
        )),
        ..copy(was.clone())
    };
    let now = over(gets(&tuesdays, &own, &[]));
    assert_eq!(takes_place(&now), ["2026-08-04 09:00", "2026-08-04 09:30"]);
    assert_eq!(rule(&now), "FREQ=WEEKLY;BYDAY=TU;COUNT=10");
    let deleted = &now.recurrence.unwrap().exceptions;
    assert_eq!(texts(deleted), ["2026-08-11 09:00"]);
}

/// Also where the copy begins beside its own rule, on a Monday that is deleted.
#[test]
fn a_deleted_start_of_a_copy_beside_its_rule_stays_deleted() {
    let was = mondays(json!({}));
    let a_day_later = change(
        Reach::Whole,
        &was,
        starts(was.clone(), "2026-08-04 08:00", 30),
    );
    let own = Event {
        recurrence: Some(EventRecurrence::new(
            "FREQ=WEEKLY;BYDAY=WE;COUNT=10".into(),
            vec![at("2026-08-03 08:00")],
        )),
        ..copy(was.clone())
    };
    let now = over(gets(&a_day_later, &own, &[]));
    assert_eq!(rule(&now), "FREQ=WEEKLY;BYDAY=TH;COUNT=10");
    let deleted = &now.recurrence.unwrap().exceptions;
    assert_eq!(texts(deleted), ["2026-08-04 08:00"]);
}

/// A copy that began a week later is moved as far, not to the start of the other.
#[test]
fn a_series_that_began_on_another_day_moves_by_the_same_distance() {
    let was = mondays(json!({}));
    let later = change(
        Reach::Whole,
        &was,
        starts(was.clone(), "2026-08-03 09:00", 30),
    );
    let own = copy(starts(was.clone(), "2026-08-10 08:00", 30));
    let now = over(gets(&later, &own, &[]));
    assert_eq!(takes_place(&now), ["2026-08-10 09:00", "2026-08-10 09:30"]);
}

/// 10:00 stays 10:00 where only one of them moves past the clock change on 29 March.
#[test]
fn a_time_of_day_stays_one_across_a_clock_change() {
    let (january, moved_january) = (
        ["2026-01-09 09:00", "2026-01-09 09:30"],
        ["2026-01-12 09:00", "2026-01-12 09:30"],
    );
    let (march, moved_march) = (
        ["2026-03-27 09:00", "2026-03-27 09:30"],
        ["2026-03-30 08:00", "2026-03-30 08:30"],
    );
    for (was, now, own, expected) in [
        (march, moved_march, january, moved_january),
        (january, moved_january, march, moved_march),
    ] {
        let was = starts(mondays(json!({})), was[0], 30);
        let later = change(Reach::Whole, &was, starts(was.clone(), now[0], 30));
        let own = copy(starts(was.clone(), own[0], 30));
        assert_eq!(takes_place(&over(gets(&later, &own, &[]))), expected);
    }
    // From one whole day to the two on which the clock changes.
    let day = whole_day(mondays(json!({})));
    let was = starts(day.clone(), "2026-03-26 23:00", 24 * 60);
    let longer = starts(day.clone(), "2026-03-27 23:00", 47 * 60);
    let longer = change(Reach::Whole, &was, longer);
    let own = copy(starts(day, "2026-01-08 23:00", 24 * 60));
    let now = over(gets(&longer, &own, &[]));
    assert_eq!(takes_place(&now), ["2026-01-09 23:00", "2026-01-11 23:00"]);
}

/// Somebody moved it by hand already: it is one appointment with the changed one again.
#[test]
fn a_copy_that_went_ahead_moves_no_further() {
    let was = mondays(json!({}));
    let tuesdays = starts(was.clone(), "2026-08-04 08:00", 30);
    let later = change(Reach::Whole, &was, tuesdays.clone());
    let ahead = copy(tuesdays.clone());
    assert_eq!(gets(&later, &ahead, &[]).write, Write::Nothing);
    let day = copy(starts(whole_day(tuesdays), "2026-08-03 22:00", 24 * 60));
    assert_eq!(gets(&later, &day, &[]).write, Write::Nothing);
    // Its day alone was moved.
    let earlier = copy(starts(was.clone(), "2026-08-04 05:00", 30));
    let now = over(gets(&later, &earlier, &[]));
    assert_eq!(takes_place(&now), ["2026-08-04 08:00", "2026-08-04 08:30"]);

    let there = starts(seventeenth(), "2026-08-18 08:00", 30);
    let later = change(from("2026-08-17 08:00"), &seventeenth(), there);
    let (cut, _, event, ..) = rest(gets(&later, &ahead, &[]));
    assert_eq!(cut, "2026-08-18 08:00");
    assert_eq!(
        takes_place(&event),
        ["2026-08-18 08:00", "2026-08-18 08:30"]
    );
}

/// The first occurrence of one on the last days of a month has no other day to go to.
#[test]
fn a_copy_whose_rule_cannot_move_stays() {
    let was = mondays(json!({}));
    let later = change(
        Reach::Whole,
        &was,
        starts(was.clone(), "2026-08-04 08:00", 30),
    );
    let own = Event {
        recurrence: Some(EventRecurrence::new(
            "FREQ=MONTHLY;BYDAY=1MO".into(),
            Vec::new(),
        )),
        ..copy(was.clone())
    };
    let stays = Write::Stays(Stays::RuleCannotMove(ShiftRefusal::OrdinalWeekday));
    assert_eq!(gets(&later, &own, &[]).write, stays);
}

#[test]
fn a_zone_goes_to_a_copy_whose_calendar_can_store_it() {
    let was = single(json!({}));
    let there = json!({ "tzid": NEW_YORK, "end_tzid": NEW_YORK });
    let away = change(Reach::Whole, &was, single(there));
    let own = copy(was.clone());
    let now = over(gets(&away, &own, &[]));
    assert_eq!(now.tzid.as_deref(), Some(NEW_YORK));

    let berlin_only = Calendar::with_zones(EventZoneCalendar {
        time_zones: CalendarZones::Only(vec![BERLIN.into()]),
        ..EventZoneCalendar::default()
    });
    let refused = berlin_only.gets(&away, &own, &[]);
    let why = ZoneRefused {
        reason: ZoneCarryRefusal::ZoneNotStorable,
        rule: None,
    };
    let times_stay = false;
    assert_eq!(refused.zones, ZonesTaken::Refused { why, times_stay });
    assert_eq!(refused.write, Write::Nothing);
    // The texts go all the same.
    let away = change(Reach::Whole, &was, titled(away.after));
    let now = over(berlin_only.gets(&away, &own, &[]));
    assert_eq!(
        (now.title.as_str(), now.tzid.as_deref()),
        ("Runde", Some(BERLIN))
    );
}

/// A single event that repeats now, in the zone its calendar gave it: nobody chose one, so
/// none travels. One somebody chose goes to no copy that is a series already.
#[test]
fn only_a_zone_you_chose_goes_with_a_new_series() {
    let was = single(json!({ "tzid": null, "end_tzid": null, "zones_read_only": true }));
    let repeats = |tzid: Option<&str>| {
        let zones = json!({ "tzid": tzid, "end_tzid": tzid, "zones_read_only": true });
        change(Reach::Whole, &was, mondays(zones))
    };
    assert_eq!(fields(&repeats(None)), []);

    let away = repeats(Some(NEW_YORK));
    assert_eq!(fields(&away), [CarryField::StartZone, CarryField::EndZone]);
    let refused = gets(&away, &copy(mondays(json!({}))), &[]);
    let why = ZoneRefused {
        reason: ZoneCarryRefusal::ASeries,
        rule: None,
    };
    let times_stay = false;
    assert_eq!(refused.zones, ZonesTaken::Refused { why, times_stay });
    assert_eq!(refused.write, Write::Nothing);
}

/// Ten Mondays at 10:00 in New York from now on, as the answer says.
fn onto_new_york(reach: Reach, stood: &Event) -> CopyChange {
    onto_new_york_from("2026-08-03 14:00", reach, stood)
}

fn onto_new_york_from(start: &str, reach: Reach, stood: &Event) -> CopyChange {
    let after = Event {
        tzid: Some(NEW_YORK.into()),
        end_tzid: Some(NEW_YORK.into()),
        ..starts(stood.clone(), start, 30)
    };
    let answer = TailZoneAnswer {
        start: at(start),
        rrule: WEEKLY.into(),
        moved_minutes: 0,
    };
    let around = (stood.clone(), after);
    CopyChange::new(reach, around, stood, Some(&answer), true).unwrap()
}

#[test]
fn a_series_takes_its_copies_onto_its_new_clock() {
    let was = mondays(json!({}));
    let away = onto_new_york(Reach::Whole, &was);
    let named = fields(&away);
    assert_eq!(named, [CarryField::StartZone, CarryField::EndZone]);
    let own = copy(was.clone());
    let CopyGets { write, zones } = gets(&away, &own, &[]);
    assert_eq!(zones, ZonesTaken::Taken { days: 0 });
    let Write::Over { event, .. } = write else {
        panic!("{write:?}")
    };
    assert_eq!(event.tzid.as_deref(), Some(NEW_YORK));
    assert_eq!(takes_place(&event), takes_place(&away.after));

    // One that is no series has no clock to change (K4).
    let own = copy(single(json!({})));
    let CopyGets { write, zones } = gets(&away, &own, &[]);
    assert_eq!(write, Write::Nothing);
    let why = ZoneRefused {
        reason: ZoneCarryRefusal::NotASeries,
        rule: None,
    };
    let times_stay = true;
    assert_eq!(zones, ZonesTaken::Refused { why, times_stay });
}

/// Those of `event` that were changed on their own, and where they go.
fn along(event: &Event) -> Vec<String> {
    let moved = event.moved_occurrences.iter();
    let moved = moved.map(|it| format!("{} -> {}", text(it.from), text(it.to)));
    moved.collect()
}

#[test]
fn what_was_changed_of_a_copy_goes_with_it() {
    let was = mondays(json!({}));
    let own = copy(was.clone());
    let rows = [changed("2026-08-24 08:00")];
    let later = starts(was.clone(), "2026-08-04 09:00", 30);
    let event = over(gets(&change(Reach::Whole, &was, later), &own, &rows));
    assert_eq!(along(&event), ["2026-08-24 08:00 -> 2026-08-25 09:00"]);

    let away = onto_new_york(Reach::Whole, &was);
    let event = over(gets(&away, &own, &rows));
    assert_eq!(along(&event), ["2026-08-24 08:00 -> 2026-08-24 14:00"]);

    // At eight in the evening there too, which is another day here.
    let evening = starts(was.clone(), "2026-08-03 20:00", 30);
    let away = onto_new_york_from("2026-08-04 02:00", Reach::Whole, &evening);
    let rows = [changed("2026-08-24 20:00")];
    let event = over(gets(&away, &copy(evening), &rows));
    assert_eq!(along(&event), ["2026-08-24 20:00 -> 2026-08-25 02:00"]);

    let rows = [changed("2026-08-24 08:00")];
    let event = over(gets(
        &change(Reach::Whole, &was, titled(was.clone())),
        &own,
        &rows,
    ));
    assert!(along(&event).is_empty());
}

/// Nobody asked how its copies take that zone, and they would get the times of another (137a).
#[test]
fn a_series_on_another_clock_without_an_answer_is_not_offered() {
    let was = mondays(json!({}));
    let after = mondays(json!({ "tzid": NEW_YORK, "end_tzid": NEW_YORK }));
    let made = |needs_one| {
        let around = (was.clone(), after.clone());
        CopyChange::new(Reach::Whole, around, &was, None, needs_one)
    };
    assert_eq!(made(true), None);
    assert!(made(false).is_some());
}

// ── One occurrence ──────────────────────────────────────────────────────────────────────

fn on(slot: &str) -> Reach {
    Reach::Occurrence {
        slot: at(slot),
        by_day: false,
    }
}

fn tenth() -> Event {
    Event {
        recurrence: None,
        ..starts(single(json!({})), "2026-08-10 08:00", 30)
    }
}

/// In the series where its calendar keeps it there, else as an event of its own.
#[test]
fn an_occurrence_goes_to_that_of_the_copy() {
    let titled_now = change(on("2026-08-10 08:00"), &tenth(), titled(tenth()));
    let own = copy(starts(mondays(json!({})), "2026-08-03 07:45", 30));
    let slot = at("2026-08-10 07:45");
    let there = Calendar::keeps_changed().gets(&titled_now, &own, &[]);
    let now = over(there);
    assert_eq!(now.id, override_id("copy", slot));
    assert_eq!((now.title.as_str(), now.start), ("Runde", slot));

    let gets = gets(&titled_now, &own, &[]);
    let Write::OfItsOwn {
        slot: left, event, ..
    } = gets.write
    else {
        panic!("{:?}", gets.write)
    };
    assert_eq!(left, slot);
    assert_eq!(event.title, "Runde");
    assert_eq!(event.recurrence, None);
}

/// A row its provider has is written over also where its calendar would keep no other.
#[test]
fn an_occurrence_that_stands_apart_already_is_written_over() {
    let change = change(
        on("2026-08-10 08:00"),
        &tenth(),
        Event {
            location: Some("Raum 2".into()),
            ..tenth()
        },
    );
    let own = copy(mondays(json!({})));
    let apart = changed("2026-08-10 08:00");
    let now = over(gets(&change, &own, std::slice::from_ref(&apart)));
    assert_eq!((now.id, now.title), (apart.id.clone(), apart.title.clone()));
    assert_eq!(now.location.as_deref(), Some("Raum 2"));
    // One that was never sent is not there.
    let only_here = Event {
        etag: None,
        pending: Some(PendingMark::NotSent),
        ..apart
    };
    let write = gets(&change, &own, &[only_here]).write;
    assert!(matches!(write, Write::OfItsOwn { .. }), "{write:?}");
}

/// The place of an occurrence in a series of days is a day, also where that one has a time.
#[test]
fn a_date_of_a_series_of_days_is_found_by_its_day() {
    let on = |by_day| Reach::Occurrence {
        slot: at("2026-08-09 22:00"),
        by_day,
    };
    let own = copy(starts(mondays(json!({})), "2026-08-03 13:00", 30));
    let gets = |reach| {
        let titled_now = change(reach, &tenth(), titled(tenth()));
        Calendar::keeps_changed().gets(&titled_now, &own, &[])
    };
    let there = override_id("copy", at("2026-08-10 13:00"));
    assert_eq!(over(gets(on(true))).id, there);
    assert_eq!(gets(on(false)).write, Write::Stays(Stays::NoOccurrence));
}

#[test]
fn a_copy_without_that_occurrence_stays() {
    let titled_now = change(on("2026-08-10 08:00"), &tenth(), titled(tenth()));
    let none = Write::Stays(Stays::NoOccurrence);
    let own = copy(mondays(json!({})));
    let deleted = Event {
        recurrence: Some(EventRecurrence::new(
            WEEKLY.into(),
            vec![at("2026-08-10 08:00")],
        )),
        ..own.clone()
    };
    assert_eq!(gets(&titled_now, &deleted, &[]).write, none);
    // A single one is its own only occurrence (K10).
    assert_eq!(gets(&titled_now, &copy(single(json!({}))), &[]).write, none);
    let there = copy(tenth());
    assert_eq!(over(gets(&titled_now, &there, &[])).title, "Runde");
}

/// Where a time of day goes to a whole day, only the day counts.
#[test]
fn an_all_day_copy_goes_to_the_day() {
    let later = change(
        on("2026-08-10 08:00"),
        &tenth(),
        starts(tenth(), "2026-08-12 13:00", 30),
    );
    let own = copy(whole_day(mondays(json!({}))));
    let now = over(Calendar::keeps_changed().gets(&later, &own, &[]));
    assert!(now.all_day);
    assert_eq!(takes_place(&now), ["2026-08-11 22:00", "2026-08-12 22:00"]);
}

// ── An occurrence and all that follow ───────────────────────────────────────────────────

fn from(slot: &str) -> Reach {
    Reach::From { slot: at(slot) }
}

fn seventeenth() -> Event {
    starts(mondays(json!({})), "2026-08-17 08:00", 30)
}

/// Each copy is cut where it has that occurrence.
#[test]
fn the_rest_of_a_copy_goes_on_from_its_own_occurrence() {
    let was = seventeenth();
    let later = change(
        from("2026-08-17 08:00"),
        &was,
        starts(titled(was.clone()), "2026-08-18 09:00", 30),
    );
    let own = copy(starts(mondays(json!({})), "2026-08-03 08:15", 30));
    let (cut, head, tail, changed, lost) = rest(gets(&later, &own, &[]));
    assert_eq!(cut, "2026-08-17 08:15");
    assert_eq!(head, "FREQ=WEEKLY;UNTIL=20260817T081459Z");
    assert_eq!(takes_place(&tail), ["2026-08-18 09:15", "2026-08-18 09:45"]);
    assert_eq!(
        (tail.title.as_str(), rule(&tail)),
        ("Runde", "FREQ=WEEKLY;COUNT=8")
    );
    assert_eq!((changed, lost), (vec![], 0));
}

/// Those changed on their own go along where its calendar takes them, else they are named.
#[test]
fn changed_occurrences_go_with_the_rest_or_are_counted() {
    let was = seventeenth();
    let titled_now = change(from("2026-08-17 08:00"), &was, titled(was.clone()));
    let own = copy(mondays(json!({})));
    let rows = [changed("2026-08-10 08:00"), changed("2026-08-24 08:00")];
    let (.., changed, lost) = rest(gets(&titled_now, &own, &rows));
    assert_eq!((changed, lost), (vec![], 1));
    let takes = Calendar {
        target: Target {
            takes_changed: true,
            ..Target::default()
        },
        ..Calendar::default()
    };
    let (.., changed, lost) = rest(takes.gets(&titled_now, &own, &rows));
    assert_eq!((changed.len(), lost), (1, 0));
}

/// Where nothing of it comes before, it is written where it stands (118).
#[test]
fn a_copy_that_begins_there_is_not_cut() {
    let was = seventeenth();
    let titled_now = change(from("2026-08-17 08:00"), &was, titled(was.clone()));
    let own = copy(starts(mondays(json!({})), "2026-08-17 08:00", 30));
    let now = over(gets(&titled_now, &own, &[]));
    assert_eq!((now.id.as_str(), now.title.as_str()), ("copy", "Runde"));
    assert_eq!(rule(&now), WEEKLY);
    // Nor is a single one, which is its own rest.
    let own = copy(starts(single(json!({})), "2026-08-17 08:00", 30));
    assert_eq!(over(gets(&titled_now, &own, &[])).title, "Runde");
    let over_by_then = copy(single(json!({})));
    let none = Write::Stays(Stays::NoOccurrence);
    assert_eq!(gets(&titled_now, &over_by_then, &[]).write, none);
}

/// The rest of the copy counts from its own cut on, on the new clock.
#[test]
fn the_rest_of_a_copy_goes_onto_the_new_clock() {
    let stood = Event {
        recurrence: Some(EventRecurrence::new(
            "FREQ=WEEKLY;COUNT=8".into(),
            Vec::new(),
        )),
        ..seventeenth()
    };
    let start = "2026-08-17 14:00";
    let after = Event {
        tzid: Some(NEW_YORK.into()),
        end_tzid: Some(NEW_YORK.into()),
        ..starts(stood.clone(), start, 30)
    };
    let answer = TailZoneAnswer {
        start: at(start),
        rrule: "FREQ=WEEKLY;COUNT=8".into(),
        moved_minutes: 0,
    };
    let around = (seventeenth(), after);
    let reach = from("2026-08-17 08:00");
    let away = CopyChange::new(reach, around, &stood, Some(&answer), true).unwrap();
    let own = copy(mondays(json!({})));
    let gets = gets(&away, &own, &[]);
    assert_eq!(gets.zones, ZonesTaken::Taken { days: 0 });
    let (cut, _, tail, ..) = rest(gets);
    assert_eq!(cut, "2026-08-17 08:00");
    assert_eq!(takes_place(&tail), [start, "2026-08-17 14:30"]);
    assert_eq!(tail.tzid.as_deref(), Some(NEW_YORK));
    assert_eq!(rule(&tail), "FREQ=WEEKLY;COUNT=8");
}

/// Without a zone it would take, its occurrences moved: it stays all-day and gets the texts
/// (K12).
#[test]
fn an_all_day_copy_stays_so_where_it_cannot_take_the_zone_of_the_time() {
    let was = whole_day(mondays(json!({})));
    let there = json!({ "tzid": NEW_YORK, "end_tzid": NEW_YORK });
    let timed = change(Reach::Whole, &was, titled(mondays(there)));
    let berlin_only = Calendar::with_zones(EventZoneCalendar {
        time_zones: CalendarZones::Only(vec![BERLIN.into()]),
        ..EventZoneCalendar::default()
    });
    let own = copy(was.clone());
    let CopyGets { write, zones } = berlin_only.gets(&timed, &own, &[]);
    let Write::Over { event, .. } = write else {
        panic!("{write:?}")
    };
    assert_eq!((event.all_day, event.title.as_str()), (true, "Runde"));
    assert_eq!(takes_place(&event), takes_place(&own));
    assert!(matches!(
        zones,
        ZonesTaken::Refused {
            times_stay: true,
            ..
        }
    ));
}
