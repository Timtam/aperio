use std::sync::Mutex;

use chrono::TimeZone;
use serde_json::{json, Value};

use super::*;

const BERLIN: &str = "Europe/Berlin";

/// A phone that answers as it is told to and keeps what it was asked.
struct Phone {
    /// What it holds of the one series there is.
    whole: Mutex<Value>,
    /// What it holds after the first write, where that is not just what was written.
    later: Mutex<Option<Value>>,
    answer: Mutex<Value>,
    listed: Value,
    written: Mutex<Vec<Value>>,
    deleted: Mutex<Vec<Value>>,
    /// The slot it deletes nothing at.
    stuck: Option<&'static str>,
    zone: &'static str,
}

impl Phone {
    fn holding(whole: Value) -> Self {
        Self {
            answer: Mutex::new(whole["series"].clone()),
            whole: Mutex::new(whole),
            later: Mutex::default(),
            listed: json!([]),
            written: Mutex::default(),
            deleted: Mutex::default(),
            stuck: None,
            zone: BERLIN,
        }
    }

    fn write(&self, json: &str) -> Result<String> {
        let written: Value = parse(json)?;
        let mut whole = self.whole.lock().unwrap();
        for key in ["start", "end", "all_day"] {
            if let Some(value) = written.get(key).filter(|it| !it.is_null()) {
                whole["series"][key] = value.clone();
            }
        }
        if let Some(rrule) = written["repeat"].get("rrule") {
            whole["series"]["repeats"]["rrule"] = rrule.clone();
        }
        self.written.lock().unwrap().push(written);
        if let Some(later) = self.later.lock().unwrap().take() {
            *whole = later;
        }
        Ok(self.answer.lock().unwrap().to_string())
    }

    fn last_written(&self) -> Value {
        self.written
            .lock()
            .unwrap()
            .last()
            .expect("a write")
            .clone()
    }

    fn deletions(&self) -> Vec<Value> {
        self.deleted.lock().unwrap().clone()
    }
}

impl DeviceCalendarProvider for Phone {
    fn request_access(&self, _: bool, _: bool) -> Result<bool> {
        unreachable!()
    }
    fn supports_reminders(&self) -> bool {
        false
    }
    fn access_status(&self) -> String {
        r#"{"events":"granted","reminders":null}"#.into()
    }
    fn zone(&self) -> String {
        self.zone.into()
    }
    fn list_calendars(&self) -> Result<String> {
        Ok("[]".into())
    }
    fn get_events(&self, _: &str, _: &str, _: &str) -> Result<String> {
        Ok(self.listed.to_string())
    }
    fn get_series(&self, _: &str, _: &str) -> Result<String> {
        Ok(self.whole.lock().unwrap().to_string())
    }
    fn create_event(&self, _: &str, json: &str) -> Result<String> {
        self.write(json)
    }
    fn update_event(&self, json: &str) -> Result<String> {
        self.write(json)
    }
    fn delete_event(&self, reference: &str) -> Result<()> {
        let reference: Value = parse(reference)?;
        if self.stuck.is_some_and(|slot| reference["slot"] == slot) {
            return Err(Error::internal("stuck"));
        }
        self.deleted.lock().unwrap().push(reference);
        Ok(())
    }
    fn list_reminder_lists(&self) -> Result<String> {
        unreachable!()
    }
    fn get_reminders(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn create_reminder(&self, _: &str, _: &str) -> Result<String> {
        unreachable!()
    }
    fn update_reminder(&self, _: &str) -> Result<String> {
        unreachable!()
    }
    fn delete_reminder(&self, _: &str) -> Result<()> {
        unreachable!()
    }
}

fn day(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2027, 1, day, 8, 0, 0).unwrap()
}

fn event_at(id: &str, start: DateTime<Utc>) -> Value {
    json!({
        "id": id,
        "calendar_id": "3",
        "title": "Standup",
        "start": instant(start),
        "end": instant(start + chrono::Duration::minutes(30)),
        "all_day": false,
        "tzid": BERLIN,
    })
}

fn with(mut event: Value, more: Value) -> Value {
    for (key, value) in more.as_object().unwrap() {
        event[key] = value.clone();
    }
    event
}

/// The Mondays of January at nine: the 4th, 11th, 18th and 25th.
fn mondays() -> Value {
    with(
        event_at("12", day(4)),
        json!({"repeats": {"rrule": "FREQ=WEEKLY;BYDAY=MO;COUNT=4"}}),
    )
}

fn date(slot: DateTime<Utc>, start: DateTime<Utc>, detached: bool) -> Value {
    with(
        event_at("x#1", start),
        json!({"series": "12", "slot": instant(slot), "detached": detached}),
    )
}

/// The Mondays, with the 11th an hour later and the 18th deleted.
fn changed_mondays() -> Value {
    json!({
        "series": mondays(),
        "dates": [date(day(11), day(11) + chrono::Duration::hours(1), true)],
        "deleted": [instant(day(18))],
    })
}

fn series_of(whole: &Value) -> Event {
    map_series(parse(&whole["series"].to_string()).unwrap(), BERLIN)
        .unwrap()
        .expect("a series")
}

fn with_rule(event: Event, rrule: &str) -> Event {
    Event {
        recurrence: Some(EventRecurrence::new(rrule.into(), Vec::new())),
        ..event
    }
}

fn update(phone: &Arc<Phone>, event: &Event) -> Result<Event> {
    DeviceAdapter::new(phone.clone()).update(event)
}

fn new_event(rrule: &str, exceptions: Vec<DateTime<Utc>>) -> NewEvent {
    serde_json::from_value(json!({
        "title": "Standup",
        "description": null,
        "location": null,
        "start": day(4),
        "end": day(4) + chrono::Duration::minutes(30),
        "all_day": false,
        "tzid": BERLIN,
        "recurrence": EventRecurrence::new(rrule.into(), exceptions),
        "color_label": null,
        "reminders": [],
        "attendees": [],
    }))
    .expect("a new event")
}

#[test]
fn the_bridges_and_the_adapter_mean_the_same() {
    let contract: Value = serde_json::from_str(include_str!(
        "../../../shared/contracts/deviceEventSeries.json"
    ))
    .unwrap();
    for sample in contract["samples"].as_array().unwrap() {
        let name = sample["name"].as_str().unwrap();
        let listed = parse(&sample["listed"].to_string()).unwrap();
        let events = read(listed, sample["zone"].as_str().unwrap()).unwrap();
        let ids: Vec<_> = events.iter().map(|it| it.id.as_str()).collect();
        assert_eq!(json!(ids), sample["ids"], "{name}");
        let series = events.iter().find(|it| it.recurrence.is_some());
        let rule = series.and_then(|it| it.recurrence.as_ref());
        assert_eq!(json!(rule.map(|it| &it.rrule)), sample["rule"], "{name}");
        assert!(rule.is_none_or(|it| it.dates_are_rows), "{name}");
        if let Some(tzid) = sample["tzid"].as_str() {
            assert_eq!(series.unwrap().tzid.as_deref(), Some(tzid), "{name}");
        }
    }

    let named = |group: &str| -> HashSet<String> {
        let group = contract["keys"][group].as_object().unwrap();
        let lists = ["both", "android", "ios"]
            .iter()
            .filter_map(|it| group.get(*it));
        let keys = lists.flat_map(|it| it.as_array().unwrap().clone());
        keys.map(|it| it.as_str().unwrap().to_owned()).collect()
    };
    let of_an_event = [
        "calendar_id",
        "title",
        "description",
        "location",
        "start",
        "end",
        "all_day",
        "tzid",
        "end_tzid",
    ];
    let phone = Arc::new(Phone::holding(changed_mondays()));
    let series = series_of(&changed_mondays());
    let weekly = with_rule(
        series,
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=TU;UNTIL=20270301T080000Z",
    );
    let agreed = Event {
        accepts_exception_loss: true,
        ..weekly
    };
    update(&phone, &agreed).unwrap();
    let written = phone.last_written();
    let keys = |it: &Value| {
        it.as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<HashSet<_>>()
    };
    let known: HashSet<_> = named("write").union(&named("reference")).cloned().collect();
    for key in keys(&written) {
        let is_known = known.contains(&key) || of_an_event.contains(&key.as_str());
        assert!(is_known, "{key} is in no contract");
    }
    for key in keys(&written["repeat"]) {
        assert!(known.contains(&key), "{key} of a repeat is in no contract");
    }
    for key in keys(&written["repeat"]["fields"]) {
        assert!(
            named("rule").contains(&key),
            "{key} of a rule is in no contract"
        );
    }
}

#[test]
fn a_repeat_that_is_not_one_rule_is_none() {
    let none = |repeats: Value| {
        let series = with(mondays(), json!({ "repeats": repeats }));
        let found = map_series(parse(&series.to_string()).unwrap(), BERLIN).unwrap();
        assert!(found.is_none(), "{repeats}");
    };
    none(json!({}));
    none(json!({"rrule": "  "}));
    none(json!({"rrule": "FREQ=NEVER"}));
    none(json!({"rrule": "FREQ=DAILY\nFREQ=WEEKLY"}));
    none(json!({"rrule": "FREQ=DAILY", "exrule": "FREQ=WEEKLY"}));
    none(json!({"rules": [{"frequency": "daily"}, {"frequency": "weekly"}]}));
    none(json!({"rules": [{"frequency": "weekly", "weekdays": ["XX"]}]}));
}

#[test]
fn a_date_is_named_by_its_series_and_its_slot() {
    let phone = Arc::new(Phone::holding(changed_mondays()));
    *phone.answer.lock().unwrap() = date(day(11), day(12), false);
    let adapter = DeviceAdapter::new(phone.clone());
    let changed = map_date(
        parse(&date(day(11), day(11), false).to_string()).unwrap(),
        BERLIN,
        |_| true,
    );
    let changed = Event {
        start: day(12),
        ..changed.unwrap()
    };
    let saved = adapter.update(&changed).unwrap();
    assert_eq!(saved.id, "series:12::rid::2027-01-11T08:00:00Z");
    assert_eq!(saved.start, day(12));
    let written = phone.last_written();
    assert_eq!(written["series"], "12");
    assert_eq!(written["slot"], "2027-01-11T08:00:00Z");
    assert_eq!(written.get("id"), None);
    assert_eq!(written.get("repeat"), None);

    let refused = adapter
        .update(&with_rule(changed, "FREQ=DAILY"))
        .unwrap_err();
    assert_eq!(refused.refusal(), Some(WriteRefusal::OccurrenceNotWritable));
    assert_eq!(phone.written.lock().unwrap().len(), 1);

    let of = |id: &str| serde_json::to_value(Reference::of(id).unwrap()).unwrap();
    assert_eq!(of("7#123"), json!({"id": "7#123"}));
    assert_eq!(of("series:12"), json!({"series": "12"}));
    assert!(Reference::of("12::rid::2027-01-11T08:00:00Z").is_err());
}

/// What nobody touched is not written: a rule may say more than Aperio reads, and times
/// written again may cost the dates that were changed.
#[test]
fn a_new_title_of_a_series_is_all_that_is_written() {
    let phone = Arc::new(Phone::holding(changed_mondays()));
    let series = with_rule(
        series_of(&changed_mondays()),
        "FREQ=WEEKLY;COUNT=4;BYDAY=mo",
    );
    let renamed = Event {
        title: "Daily".into(),
        ..series
    };
    let saved = update(&phone, &renamed).unwrap();
    assert_eq!(saved.id, "series:12");
    assert!(saved.recurrence.unwrap().dates_are_rows);
    let written = phone.last_written();
    assert_eq!(written["title"], "Daily");
    assert_eq!(written["series"], "12");
    for key in ["start", "end", "all_day", "repeat", "dropped", "slot"] {
        assert_eq!(written.get(key), None, "{key}");
    }
    assert!(written["tzid"].is_null());
    assert!(phone.deletions().is_empty());
}

/// The 11th was moved on its own, and an hour later the series has no place for it.
#[test]
fn a_series_that_moves_asks_before_it_loses_a_changed_date() {
    let phone = Arc::new(Phone::holding(changed_mondays()));
    let hour = chrono::Duration::hours(1);
    let series = with_rule(
        series_of(&changed_mondays()),
        "FREQ=WEEKLY;BYDAY=MO;COUNT=4",
    );
    let later = Event {
        start: series.start + hour,
        end: series.end + hour,
        ..series
    };
    let err = update(&phone, &later).unwrap_err();
    assert_eq!(err.refusal(), Some(WriteRefusal::ExceptionsWouldBeLost));
    assert!(err.to_string().contains("slot:1:0"), "{err}");
    assert!(phone.written.lock().unwrap().is_empty());

    // The phone keeps the deletion at the old time, where it deletes nothing now.
    let agreed = Event {
        accepts_exception_loss: true,
        ..later
    };
    let saved = update(&phone, &agreed).unwrap();
    let written = phone.last_written();
    let gone = json!(["2027-01-11T08:00:00Z", "2027-01-18T08:00:00Z"]);
    assert_eq!(written["dropped"], gone);
    assert_eq!(written["start"], "2027-01-04T09:00:00+00:00");
    assert_eq!(written.get("repeat"), None);
    let again = json!({"series": "12", "slot": "2027-01-18T09:00:00Z"});
    assert_eq!(phone.deletions(), [again]);
    assert!(saved.deletions_not_restored.is_empty());

    // One that moved it along is asked nothing more.
    let mut along = Phone::holding(changed_mondays());
    let mut whole = changed_mondays();
    whole["series"]["start"] = json!("2027-01-04T09:00:00Z");
    whole["deleted"] = json!(["2027-01-18T09:00:00Z"]);
    along.later = Mutex::new(Some(whole));
    let along = Arc::new(along);
    update(&along, &agreed).unwrap();
    assert!(along.deletions().is_empty());

    let mut stuck = Phone::holding(changed_mondays());
    stuck.stuck = Some("2027-01-18T09:00:00Z");
    let saved = update(&Arc::new(stuck), &agreed).unwrap();
    assert_eq!(saved.deletions_not_restored, [day(18) + hour]);
}

/// A series that is moved by a day takes its deletions with it.
#[test]
fn a_deletion_moves_as_many_days_as_its_series() {
    let phone = Arc::new(Phone::holding(json!({
        "series": mondays(), "dates": [], "exdate": "20270118T080000Z",
    })));
    let series = with_rule(
        series_of(&changed_mondays()),
        "FREQ=WEEKLY;BYDAY=TU;COUNT=4",
    );
    let moved = Event {
        start: day(5),
        end: day(5) + chrono::Duration::minutes(30),
        ..series
    };
    update(&phone, &moved).unwrap();
    let again = json!({"series": "12", "slot": "2027-01-19T08:00:00Z"});
    assert_eq!(phone.deletions(), [again]);
}

/// "This and all following" ends the old series a second before the date it is cut at.
#[test]
fn a_series_that_ends_earlier_drops_what_comes_after() {
    let whole = json!({
        "series": mondays(),
        "dates": [date(day(11), day(11), true), date(day(25), day(26), true)],
        "deleted": [],
    });
    let phone = Arc::new(Phone::holding(whole.clone()));
    let cut = with_rule(
        series_of(&whole),
        "FREQ=WEEKLY;BYDAY=MO;UNTIL=20270118T075959Z",
    );
    let err = update(&phone, &cut).unwrap_err();
    assert!(err.to_string().contains("pattern:1:0"), "{err}");

    let cut = Event {
        truncate_tail_overrides: true,
        ..cut
    };
    update(&phone, &cut).unwrap();
    let written = phone.last_written();
    assert_eq!(written["dropped"], json!(["2027-01-25T08:00:00Z"]));
    assert_eq!(written.get("start"), None);
    let repeat = &written["repeat"];
    assert_eq!(repeat["change"], "set");
    assert_eq!(repeat["rrule"], "FREQ=WEEKLY;BYDAY=MO");
    // The last moment of the Sunday before, where the series takes place.
    assert_eq!(repeat["until"], "2027-01-17T22:59:59Z");
    assert_eq!(
        repeat["fields"],
        json!({"frequency": "weekly", "interval": 1, "weekdays": ["MO"]})
    );
}

#[test]
fn a_series_that_repeats_no_longer_is_an_event() {
    let plain = json!({"series": mondays(), "dates": [], "deleted": []});
    let phone = Arc::new(Phone::holding(plain.clone()));
    *phone.answer.lock().unwrap() = event_at("12#1799049600", day(4));
    let once = Event {
        recurrence: None,
        ..series_of(&plain)
    };
    let saved = update(&phone, &once).unwrap();
    assert_eq!(phone.last_written()["repeat"], json!({"change": "clear"}));
    assert_eq!(
        (saved.id.as_str(), saved.recurrence),
        ("12#1799049600", None)
    );
}

#[test]
fn an_event_can_be_made_to_repeat() {
    let phone = Arc::new(Phone::holding(changed_mondays()));
    let event = map_date(
        parse(&event_at("12#1799049600", day(4)).to_string()).unwrap(),
        BERLIN,
        |_| true,
    );
    let weekly = with_rule(event.unwrap(), "FREQ=WEEKLY;BYDAY=MO;COUNT=4");
    let saved = update(&phone, &weekly).unwrap();
    let written = phone.last_written();
    assert_eq!(written["id"], "12#1799049600");
    assert_eq!(written["repeat"]["rrule"], "FREQ=WEEKLY;BYDAY=MO;COUNT=4");
    assert_eq!(written["repeat"]["fields"]["count"], 4);
    assert_eq!(saved.id, "series:12");
}

#[test]
fn a_new_series_is_deleted_what_it_is_not_to_have() {
    let phone = Arc::new(Phone::holding(json!({"series": mondays(), "dates": []})));
    let adapter = DeviceAdapter::new(phone.clone());
    // The 12th is no Monday: there is nothing to delete.
    let new = new_event("FREQ=WEEKLY;BYDAY=MO;COUNT=4", vec![day(12), day(18)]);
    let made = adapter.create("3", new.clone()).unwrap();
    assert_eq!(made.id, "series:12");
    assert_eq!(phone.last_written()["repeat"]["change"], "set");
    let gone = json!({"series": "12", "slot": "2027-01-18T08:00:00Z"});
    assert_eq!(phone.deletions(), [gone]);

    // One that keeps it all the same is taken back.
    let mut stuck = Phone::holding(json!({"series": mondays(), "dates": []}));
    stuck.stuck = Some("2027-01-18T08:00:00Z");
    let stuck = Arc::new(stuck);
    let err = DeviceAdapter::new(stuck.clone())
        .create("3", new)
        .unwrap_err();
    assert_eq!(err.refusal(), Some(WriteRefusal::DeletionsNotKept));
    assert_eq!(stuck.deletions(), [json!({"series": "12"})]);

    let single = new_event("  ", Vec::new());
    *phone.answer.lock().unwrap() = event_at("13#1799049600", day(4));
    adapter.create("3", single).unwrap();
    assert_eq!(phone.last_written().get("repeat"), None);
}

/// Decision 138: a series never becomes something else in silence.
#[test]
fn a_rule_the_phone_cannot_hold_is_not_written() {
    let phone = Arc::new(Phone::holding(changed_mondays()));
    let adapter = DeviceAdapter::new(phone.clone());
    let err = adapter
        .create("3", new_event("FREQ=DAILY;BYHOUR=9,17", Vec::new()))
        .unwrap_err();
    assert_eq!(err.refusal(), Some(WriteRefusal::RuleNotStorable));
    assert_eq!(err.landed(), cal_core::Landed::Never);
    assert!(phone.written.lock().unwrap().is_empty());
}

#[test]
fn event_kit_gets_the_rules_it_can_hold() {
    let first = NaiveDate::from_ymd_opt(2027, 3, 8).unwrap();
    let kept = |rule: &str| {
        let fields = RuleFields::read(rule).expect(rule);
        for_event_kit(fields, first).map(|it| it.rrule())
    };
    for rule in [
        "FREQ=DAILY;INTERVAL=3",
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE",
        "FREQ=MONTHLY;BYMONTHDAY=-1",
        "FREQ=MONTHLY;BYDAY=2MO",
        "FREQ=MONTHLY;BYDAY=MO,TU;BYSETPOS=-1",
        "FREQ=YEARLY;BYMONTH=3;BYDAY=2MO",
        "FREQ=YEARLY",
    ] {
        assert_eq!(kept(rule).as_deref(), Some(rule));
    }
    let held = |rule: &str, as_rule: &str| assert_eq!(kept(rule).as_deref(), Some(as_rule));
    held(
        "FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=8",
        "FREQ=YEARLY;BYMONTH=3",
    );
    // Where the week begins says nothing here.
    held("FREQ=WEEKLY;BYDAY=MO,SU;WKST=SU", "FREQ=WEEKLY;BYDAY=MO,SU");
    held(
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,SU;WKST=MO",
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,SU",
    );
    for rule in [
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,SU;WKST=SU",
        "FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=-1",
        // The 8th of every month.
        "FREQ=YEARLY;BYMONTHDAY=8",
        "FREQ=DAILY;BYDAY=MO",
        "FREQ=WEEKLY;BYMONTH=3",
        "FREQ=WEEKLY;BYDAY=2MO",
        "FREQ=MONTHLY;BYMONTH=3",
    ] {
        assert_eq!(kept(rule), None, "{rule}");
    }
}

#[test]
fn android_names_the_dates_that_were_deleted() {
    let rows = |whole: Value| Stood::read(&whole.to_string(), BERLIN).unwrap().rows();
    let mut whole = changed_mondays();
    whole["exdate"] = json!("20270104T080000Z\nEurope/Berlin;20270125T090000");
    let rows = rows(whole);
    let series = rows[0].recurrence.as_ref().unwrap();
    assert!(
        !series.dates_are_rows,
        "whoever copies it lays it out by its rule"
    );
    assert_eq!(series.exceptions, [day(4), day(25), day(18)]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].id, "series:12::rid::2027-01-11T08:00:00Z");
    assert_eq!(rows[1].start, day(11) + chrono::Duration::hours(1));

    let midnight = Utc.with_ymd_and_hms(2027, 1, 18, 23, 0, 0).unwrap();
    let zone = device_zone(Some(BERLIN));
    for text in ["20270119T000000Z", "20270119"] {
        assert_eq!(deleted_dates(text, true, zone), [midnight], "{text}");
    }
}

#[test]
fn what_the_iphone_does_not_list_was_deleted() {
    let whole = |until: &str, dates: Vec<Value>| {
        let whole = json!({"series": mondays(), "dates": dates, "listed_until": until});
        Stood::read(&whole.to_string(), BERLIN)
    };
    let listed = || vec![date(day(4), day(4), false), date(day(18), day(20), true)];
    let stood = whole("2027-02-28T00:00:00Z", listed()).unwrap();
    assert_eq!(stood.deleted(false), [day(11), day(25)]);
    assert_eq!(stood.changed.len(), 1);
    // Nobody looked further than that.
    let near = whole("2027-01-20T00:00:00Z", listed()).unwrap();
    assert_eq!(near.deleted(false), [day(11)]);
}

/// The rule is not what the phone goes by. Nothing is guessed from it, and its dates can be
/// changed all the same.
#[test]
fn dates_off_the_rule_are_told_as_they_are_listed() {
    let whole = json!({
        "series": mondays(),
        "dates": [date(day(6), day(6), false), date(day(11), day(12), true)],
        "listed_until": "2027-02-28T00:00:00Z",
    });
    let rows = Stood::read(&whole.to_string(), BERLIN).unwrap().rows();
    assert!(rows[0].dates_are_rows());
    let slots: Vec<_> = rows[1..].iter().filter_map(slot_of).collect();
    assert_eq!(slots, [day(11), day(6)]);

    let phone = Arc::new(Phone::holding(whole.clone()));
    let series = with_rule(series_of(&whole), "FREQ=WEEKLY;BYDAY=MO;COUNT=4");
    let renamed = Event {
        title: "Daily".into(),
        ..series.clone()
    };
    update(&phone, &renamed).unwrap();
    let moved = Event {
        start: day(5),
        end: day(5) + chrono::Duration::minutes(30),
        ..series
    };
    let err = update(&phone, &moved).unwrap_err();
    assert_eq!(err.refusal(), Some(WriteRefusal::CopyUnreadable));
}

/// Both platforms show the day a series starts on, whether its rule makes it or not.
#[test]
fn a_start_off_the_rule_is_a_date_like_the_others() {
    let start = with(
        event_at("12", day(6)),
        json!({"repeats": mondays()["repeats"]}),
    );
    let rows = |more: Value| {
        let whole = with(json!({"series": start}), more);
        let rows = Stood::read(&whole.to_string(), BERLIN).unwrap().rows();
        let deleted = rows[0].recurrence.clone().unwrap().exceptions;
        let slots: Vec<_> = rows[1..].iter().filter_map(slot_of).collect();
        (deleted, slots)
    };
    let slot = instant(day(6));
    assert_eq!(rows(json!({"dates": []})), (vec![], vec![day(6)]));
    let deleted = json!({"dates": [], "deleted": [slot]});
    assert_eq!(rows(deleted), (vec![day(6)], vec![]));
    let listed = |days: &[u32]| {
        let days = days.iter().map(|it| date(day(*it), day(*it), false));
        let days: Vec<_> = days.collect();
        json!({"dates": days, "listed_until": "2027-01-20T00:00:00Z"})
    };
    assert_eq!(rows(listed(&[6, 11])), (vec![day(18)], vec![day(6)]));
    assert_eq!(rows(listed(&[11, 18])), (vec![], vec![]));
}

/// The iPhone starts a series with the first date that follows its rule.
#[test]
fn a_changed_date_before_the_first_stays() {
    let whole = json!({
        "series": with(event_at("12", day(11)), json!({"repeats": mondays()["repeats"]})),
        "dates": [
            date(day(4), day(5), true),
            date(day(11), day(11), false),
            date(day(18), day(18), false),
        ],
        "listed_until": "2027-01-20T00:00:00Z",
    });
    let rows = Stood::read(&whole.to_string(), BERLIN).unwrap().rows();
    assert_eq!(rows[1].id, "series:12::rid::2027-01-04T08:00:00Z");
    assert!(rows[0].recurrence.as_ref().unwrap().exceptions.is_empty());

    let phone = Arc::new(Phone::holding(whole.clone()));
    let series = with_rule(series_of(&whole), "FREQ=WEEKLY;BYDAY=MO;COUNT=4");
    let renamed = Event {
        title: "Daily".into(),
        ..series
    };
    update(&phone, &renamed).unwrap();
    assert_eq!(phone.last_written().get("dropped"), None);
}

#[test]
fn a_date_without_a_zone_is_on_the_clock_of_its_series() {
    let floating = |event: Value| with(event, json!({"tzid": null}));
    let moved = date(day(11), day(12), true);
    let listed = json!([
        floating(mondays()),
        floating(moved),
        floating(event_at("7", day(4)))
    ]);
    let events = read(parse(&listed.to_string()).unwrap(), BERLIN).unwrap();
    let zones: Vec<_> = events.iter().map(|it| it.tzid.as_deref()).collect();
    assert_eq!(zones, [Some(BERLIN), Some(BERLIN), None]);
    assert_eq!(events[1].end_tzid.as_deref(), Some(BERLIN));
}

/// The platform keeps the end as an instant, and the last date would stand behind it.
#[test]
fn the_end_goes_along_with_the_times() {
    let weekly = "FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=MO,WE;UNTIL=20270201T080000Z";
    let whole = json!({
        "series": with(event_at("12", day(4)), json!({"repeats": {"rrule": weekly}})),
        "dates": [],
    });
    let written = |event: Event| {
        let phone = Arc::new(Phone::holding(whole.clone()));
        update(&phone, &event).unwrap();
        phone.last_written()
    };
    let series = with_rule(series_of(&whole), weekly);
    let hour = chrono::Duration::hours(1);
    let later = Event {
        start: series.start + hour,
        end: series.end + hour,
        ..with_rule(series.clone(), &weekly.replace("T08", "T09"))
    };
    let rule = "FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=MO,WE";
    let repeat = written(later)["repeat"].clone();
    assert_eq!(repeat["change"], "end");
    assert_eq!(repeat["until"], "2027-02-01T22:59:59Z");
    let fields = RuleFields::read(repeat["rrule"].as_str().unwrap());
    assert_eq!(fields, RuleFields::read(rule));

    let days = Event {
        start: day(3) + chrono::Duration::hours(15),
        end: day(4) + chrono::Duration::hours(15),
        all_day: true,
        tzid: None,
        end_tzid: None,
        ..with_rule(series.clone(), &weekly.replace("T080000Z", ""))
    };
    assert_eq!(written(days)["repeat"]["until"], "2027-02-01");

    let renamed = Event {
        title: "Daily".into(),
        ..series
    };
    assert_eq!(written(renamed).get("repeat"), None);
}

/// Android finds the date a changed one stands for by its very instant.
#[test]
fn a_changed_date_of_a_series_of_days_was_none_of_hours() {
    let phone = Arc::new(Phone::holding(changed_mondays()));
    let series = with_rule(
        series_of(&changed_mondays()),
        "FREQ=WEEKLY;BYDAY=MO;COUNT=4",
    );
    let days = Event {
        start: day(3) + chrono::Duration::hours(15),
        end: day(4) + chrono::Duration::hours(15),
        all_day: true,
        tzid: None,
        end_tzid: None,
        ..series
    };
    let err = update(&phone, &days).unwrap_err();
    assert!(err.to_string().contains("slot:1:0"), "{err}");
}

/// A deletion Android keeps a row of hides its date for as long as that stands there.
#[test]
fn a_longer_series_keeps_the_rows_of_its_deletions() {
    let phone = Arc::new(Phone::holding(changed_mondays()));
    let series = with_rule(
        series_of(&changed_mondays()),
        "FREQ=WEEKLY;BYDAY=MO;COUNT=4",
    );
    let longer = Event {
        end: series.end + chrono::Duration::hours(1),
        ..series
    };
    update(&phone, &longer).unwrap();
    assert_eq!(phone.last_written().get("dropped"), None);
    assert!(phone.deletions().is_empty());
}

/// A day is the device's, and so is the last one.
#[test]
fn a_series_of_days_ends_on_a_day() {
    let start = Utc.with_ymd_and_hms(2027, 1, 3, 23, 0, 0).unwrap();
    let until = |rrule: &str| {
        let series = Series {
            start,
            rrule,
            exceptions: &[],
            all_day: true,
            tzid: None,
        };
        match RepeatChange::to(&series, BERLIN).unwrap() {
            RepeatChange::Set { until, .. } => until,
            other => unreachable!("{other:?}"),
        }
    };
    assert_eq!(
        until("FREQ=DAILY;UNTIL=20270110").as_deref(),
        Some("2027-01-10")
    );
    assert_eq!(
        until("FREQ=DAILY;UNTIL=20270110T235959Z").as_deref(),
        Some("2027-01-10")
    );
    assert_eq!(
        until("FREQ=DAILY;UNTIL=20270110T225959Z").as_deref(),
        Some("2027-01-10")
    );
    assert_eq!(until("FREQ=DAILY;COUNT=3"), None);
}

/// What is written of `whole` once it is saved as `event`, and the dates deleted after that.
fn saved(whole: &Value, event: &Event) -> Result<(Value, Vec<Value>)> {
    let phone = Arc::new(Phone::holding(whole.clone()));
    update(&phone, event)?;
    Ok((phone.last_written(), phone.deletions()))
}

fn later(series: &Event, by: chrono::Duration) -> Event {
    Event {
        start: series.start + by,
        end: series.end + by,
        ..series.clone()
    }
}

/// It starts on a Wednesday and repeats on Mondays. The Wednesday was changed on its own.
#[test]
fn a_changed_start_off_the_rule_goes_with_nothing() {
    let start = with(
        event_at("12", day(6)),
        json!({"repeats": {"rrule": "FREQ=WEEKLY;BYDAY=MO"}}),
    );
    let whole = json!({"series": start, "dates": [date(day(6), day(7), true)], "deleted": []});
    let series = with_rule(series_of(&whole), "FREQ=WEEKLY;BYDAY=MO");
    let renamed = Event {
        title: "Daily".into(),
        ..series.clone()
    };
    let cut = with_rule(
        series.clone(),
        "FREQ=WEEKLY;BYDAY=MO;UNTIL=20270117T225959Z",
    );
    for event in [renamed, cut] {
        let (written, _) = saved(&whole, &event).unwrap();
        assert_eq!(written.get("dropped"), None);
    }

    // It was deleted instead, and stays that at another time.
    let gone = json!({"series": start, "dates": [], "deleted": [instant(day(6))]});
    let hour = chrono::Duration::hours(1);
    let (written, deletions) = saved(&gone, &later(&series, hour)).unwrap();
    assert_eq!(written["dropped"], json!([instant(day(6))]));
    assert_eq!(
        deletions,
        [json!({"series": "12", "slot": instant(day(6) + hour)})]
    );

    let phone = Arc::new(Phone::holding(gone));
    let copy = NewEvent {
        start: series.start,
        end: series.end,
        ..new_event("FREQ=WEEKLY;BYDAY=MO", vec![day(6)])
    };
    DeviceAdapter::new(phone.clone()).create("3", copy).unwrap();
    assert_eq!(
        phone.deletions(),
        [json!({"series": "12", "slot": instant(day(6))})]
    );
}

/// The 11th was deleted and the 18th changed. A week on, the one would stand where the other is.
#[test]
fn a_deletion_takes_no_changed_date_away() {
    let whole = json!({
        "series": mondays(),
        "dates": [date(day(18), day(19), true)],
        "deleted": [instant(day(11))],
    });
    let series = with_rule(series_of(&whole), "FREQ=WEEKLY;BYDAY=MO;COUNT=4");
    let (written, deletions) = saved(&whole, &later(&series, chrono::Duration::weeks(1))).unwrap();
    assert_eq!(written["dropped"], json!([instant(day(11))]));
    assert_eq!(deletions, Vec::<Value>::new());
}

/// The iPhone counts four dates and does not say that the first of them, the 4th, is gone: four
/// from the 11th on would be one more than there are.
#[test]
fn a_date_that_never_was_is_not_deleted_of_a_longer_series() {
    let first = with(
        event_at("12", day(11)),
        json!({"repeats": mondays()["repeats"]}),
    );
    let listed = [11, 18, 25].map(|it| date(day(it), day(it), false));
    let whole = json!({
        "series": first.clone(), "dates": listed.clone(), "listed_until": "2027-02-28T00:00:00Z",
    });
    let february = day(25) + chrono::Duration::weeks(1);
    let rows = Stood::read(&whole.to_string(), BERLIN).unwrap().rows();
    // Whoever lays it out by its rule leaves that one out.
    assert_eq!(rows[0].recurrence.as_ref().unwrap().exceptions, [february]);

    // Once it goes on without an end, the phone lists the February too, and all before it.
    let longer = with_rule(series_of(&whole), "FREQ=WEEKLY;BYDAY=MO");
    let endless = with(first, json!({"repeats": {"rrule": "FREQ=WEEKLY;BYDAY=MO"}}));
    let all = [&listed[..], &[date(february, february, false)]].concat();
    let later = json!({
        "series": endless, "dates": all, "listed_until": "2027-02-02T00:00:00Z",
    });
    let deleted_of = |whole: &Value| {
        let phone = Arc::new(Phone::holding(whole.clone()));
        *phone.later.lock().unwrap() = Some(later.clone());
        update(&phone, &longer).unwrap();
        phone.deletions()
    };
    assert_eq!(deleted_of(&whole), Vec::<Value>::new());
    // One in the middle was deleted for certain.
    let whole = with(whole, json!({"dates": [listed[0], listed[2]]}));
    let again = json!({"series": "12", "slot": instant(day(18))});
    assert_eq!(deleted_of(&whole), [again]);
}

/// Written anew, the iPhone counts the three that are left. The fourth, in February, was taken
/// for deleted, and is no date that stands again (measured with iOS 27.3).
#[test]
fn a_date_that_never_was_does_not_stand_again() {
    let hour = chrono::Duration::hours(1);
    let held = |count: u32, later: chrono::Duration| {
        let rrule = format!("FREQ=WEEKLY;BYDAY=MO;COUNT={count}");
        let first = event_at("12", day(11) + later);
        let dates = [11, 18, 25].map(|it| date(day(it) + later, day(it) + later, false));
        json!({
            "series": with(first, json!({"repeats": {"rrule": rrule}})),
            "dates": dates,
            "listed_until": "2027-02-28T00:00:00Z",
        })
    };
    let whole = held(4, chrono::Duration::zero());
    let series = with_rule(series_of(&whole), "FREQ=WEEKLY;BYDAY=MO;COUNT=4");
    let mut phone = Phone::holding(whole);
    phone.later = Mutex::new(Some(held(3, hour)));
    phone.stuck = Some("2027-02-01T09:00:00Z");
    let phone = Arc::new(phone);
    let saved = update(&phone, &later(&series, hour)).unwrap();
    assert!(saved.deletions_not_restored.is_empty());
}

/// Midnight in Berlin is the same instant for a day and for an hour. Android stores the day as
/// midnight in UTC, and a row of the one hides nothing of the other.
#[test]
fn a_series_at_midnight_made_one_of_days_keeps_no_row() {
    let midnight = |it| day(it) - chrono::Duration::hours(9);
    let whole = json!({
        "series": with(event_at("12", midnight(5)), json!({"repeats": {"rrule": "FREQ=DAILY"}})),
        "dates": [],
        "deleted": [instant(midnight(7))],
    });
    let whole_days = Event {
        end: midnight(6),
        all_day: true,
        tzid: None,
        end_tzid: None,
        ..with_rule(series_of(&whole), "FREQ=DAILY")
    };
    let (written, deletions) = saved(&whole, &whole_days).unwrap();
    let slot = instant(midnight(7));
    assert_eq!(written["dropped"], json!([slot]));
    assert_eq!(
        deletions,
        Vec::<Value>::new(),
        "the phone still says it is deleted"
    );

    let changed = with(whole, json!({"dates": [date(midnight(6), day(6), true)]}));
    let err = saved(&changed, &whole_days).unwrap_err();
    assert!(err.to_string().contains("slot:1:0"), "{err}");
}

/// An hourly one has several dates a day, and each deletion stays with its own.
#[test]
fn a_deletion_keeps_its_time_of_the_day() {
    let hour = chrono::Duration::hours(1);
    let whole = json!({
        "series": with(event_at("12", day(4)), json!({"repeats": {"rrule": "FREQ=HOURLY"}})),
        "dates": [],
        "deleted": [instant(day(4) + hour * 3)],
    });
    let series = with_rule(series_of(&whole), "FREQ=HOURLY");
    let quarter = chrono::Duration::minutes(15);
    let (_, deletions) = saved(&whole, &later(&series, quarter)).unwrap();
    let there = instant(day(4) + hour * 3 + quarter);
    assert_eq!(deletions, [json!({"series": "12", "slot": there})]);
}

/// Android reads an end without a zone as one in that of the start.
#[test]
fn both_zones_go_where_one_is_new() {
    let whole = json!({"series": mondays(), "dates": []});
    let moved = Event {
        tzid: Some("Europe/London".into()),
        ..with_rule(series_of(&whole), "FREQ=WEEKLY;BYDAY=MO;COUNT=4")
    };
    let (written, _) = saved(&whole, &moved).unwrap();
    assert_eq!(
        (&written["tzid"], &written["end_tzid"]),
        (&json!("Europe/London"), &json!(BERLIN))
    );
}

/// The Sundays at half past two. That of the 28th of March has no such time: the clock goes on
/// from two to three.
#[test]
fn a_deletion_in_the_hour_the_clock_skips_moves_along() {
    let (first, skipped) = (
        Utc.with_ymd_and_hms(2027, 3, 14, 1, 30, 0).unwrap(),
        Utc.with_ymd_and_hms(2027, 3, 28, 1, 30, 0).unwrap(),
    );
    let weekly = json!({"repeats": {"rrule": "FREQ=WEEKLY;BYDAY=SU"}});
    let whole = json!({
        "series": with(event_at("12", first), weekly),
        "dates": [],
        "deleted": [instant(skipped)],
    });
    let series = with_rule(series_of(&whole), "FREQ=WEEKLY;BYDAY=SU");
    // At half past three, which is where it stood: what hides it there stays.
    let (written, _) = saved(&whole, &later(&series, chrono::Duration::hours(1))).unwrap();
    assert_eq!(written.get("dropped"), None);
    let (written, _) = saved(&whole, &later(&series, chrono::Duration::hours(2))).unwrap();
    assert_eq!(written["dropped"], json!([instant(skipped)]));
}

/// The iPhone names the 18th as the first date, as the ones before it were changed. Without it
/// and what follows no date of its rule is left, and what was changed before stays.
#[test]
fn a_series_cut_at_the_first_date_it_is_told_by_keeps_those_before() {
    let whole = json!({
        "series": with(event_at("12", day(18)), json!({"repeats": mondays()["repeats"]})),
        "dates": [
            date(day(4), day(5), true),
            date(day(11), day(12), true),
            date(day(18), day(18), false),
            date(day(25), day(26), true),
        ],
        "listed_until": "2027-01-30T00:00:00Z",
    });
    let cut = |until: &str| {
        let rule = format!("FREQ=WEEKLY;BYDAY=MO;UNTIL={until}");
        with_rule(series_of(&whole), &rule)
    };
    let phone = Arc::new(Phone::holding(whole.clone()));
    let err = update(&phone, &cut("20270118T075959Z")).unwrap_err();
    assert!(err.to_string().contains("pattern:1:0"), "{err}");
    for (until, from) in [("20270118T075959Z", 18), ("20270111T075959Z", 11)] {
        let phone = Arc::new(Phone::holding(whole.clone()));
        let cut = Event {
            truncate_tail_overrides: true,
            ..cut(until)
        };
        let left = update(&phone, &cut).unwrap().recurrence.unwrap();
        assert_eq!(left.rrule, cut.recurrence.clone().unwrap().rrule);
        assert!(left.dates_are_rows);
        assert!(phone.written.lock().unwrap().is_empty());
        let rest = json!({"series": "12", "slot": instant(day(from)), "following": true});
        assert_eq!(phone.deletions(), [rest]);
    }

    // Moved to where the end is still ahead, it is written as any other.
    let moved = Event {
        accepts_exception_loss: true,
        ..later(&cut("20270104T225959Z"), -chrono::Duration::weeks(4))
    };
    let (written, deletions) = saved(&whole, &moved).unwrap();
    assert_eq!(written["start"], json!(moved.start.to_rfc3339()));
    assert_eq!(deletions, Vec::<Value>::new());
}
