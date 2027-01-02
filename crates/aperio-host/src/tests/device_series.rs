//! A series in a calendar of the device, from the list to what the device is told to write.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use adapter_device_calendar::DeviceCalendarProvider;
use cal_core::{device_zone, occurrences_between, rule_until_text, Series};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use host_core::overrides::OverridesRepo;

use super::event_editor::{of, open, save};
use super::events::{in_june, label};
use super::*;

const CALENDAR: &str = "device-cal";
const BERLIN: &str = "Europe/Berlin";

/// What the phone has of one event.
#[derive(Clone)]
struct Held {
    event: Value,
    rule: Option<String>,
    changed: BTreeMap<String, Value>,
    deleted: BTreeSet<String>,
}

fn instant(value: &Value) -> DateTime<Utc> {
    value.as_str().unwrap().parse().unwrap()
}

fn spelled(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

impl Held {
    /// The times its rule makes up to `to`, of which none is deleted.
    fn slots(&self, to: DateTime<Utc>) -> Vec<DateTime<Utc>> {
        let start = instant(&self.event["start"]);
        let series = Series {
            start,
            rrule: self.rule.as_deref().unwrap(),
            exceptions: &[],
            all_day: false,
            tzid: Some(BERLIN),
        };
        let zone = device_zone(Some(BERLIN));
        let mut slots = occurrences_between(&series, zone, start, to).unwrap();
        slots.retain(|slot| !self.deleted.contains(&spelled(*slot)));
        slots
    }

    fn series(&self) -> Value {
        let mut series = self.event.clone();
        series["repeats"] = json!({ "rrule": self.rule });
        series
    }

    fn date(&self, slot: DateTime<Utc>) -> Value {
        let name = spelled(slot);
        let length = instant(&self.event["end"]) - instant(&self.event["start"]);
        let mut date = self.changed.get(&name).cloned().unwrap_or_else(|| {
            let mut date = self.event.clone();
            date["start"] = json!(name);
            date["end"] = json!(spelled(slot + length));
            date
        });
        date["detached"] = json!(self.changed.contains_key(&name));
        date["series"] = self.event["id"].clone();
        date["slot"] = json!(name);
        date["id"] = json!(format!("{}#{name}", self.event["id"]));
        date
    }
}

/// A phone with calendars, which lays its series out as the real ones do.
#[derive(Default)]
struct Phone(Mutex<Vec<Held>>);

fn text(json: &str) -> Value {
    serde_json::from_str(json).unwrap()
}

/// What a write says of `event`.
fn written_over(event: &mut Value, write: &Value) {
    let keys = [
        "title",
        "description",
        "location",
        "start",
        "end",
        "all_day",
    ];
    for key in keys {
        if let Some(value) = write.get(key) {
            event[key] = value.clone();
        }
    }
    event["calendar_id"] = json!(CALENDAR);
    event["tzid"] = json!(BERLIN);
}

impl Phone {
    fn rules(&self) -> Vec<Option<String>> {
        let held = self.0.lock().unwrap();
        held.iter().map(|it| it.rule.clone()).collect()
    }

    fn only<T>(&self, of: impl FnOnce(&Held) -> T) -> T {
        let held = self.0.lock().unwrap();
        assert_eq!(held.len(), 1);
        of(&held[0])
    }

    fn give(held: &mut Held, write: &Value) {
        written_over(&mut held.event, write);
        for slot in write["dropped"].as_array().into_iter().flatten() {
            held.changed.remove(slot.as_str().unwrap());
        }
        let repeat = &write["repeat"];
        if repeat["change"] == "clear" {
            held.rule = None;
        }
        if let Some(rule) = repeat["rrule"].as_str() {
            let until = repeat["until"].as_str().map(|it| it.parse().unwrap());
            let until = until.map(|until| format!(";UNTIL={}", rule_until_text(until)));
            held.rule = Some(format!("{rule}{}", until.unwrap_or_default()));
        }
    }
}

impl DeviceCalendarProvider for Phone {
    fn request_access(&self, _: bool, _: bool) -> cal_core::Result<bool> {
        unreachable!("nobody asks")
    }
    fn supports_reminders(&self) -> bool {
        false
    }
    fn access_status(&self) -> String {
        r#"{"events":"granted","reminders":null}"#.into()
    }
    fn zone(&self) -> String {
        BERLIN.into()
    }
    fn list_calendars(&self) -> cal_core::Result<String> {
        let calendar = json!({
            "id": CALENDAR, "name": "Privat", "read_only": false, "end_zone": true,
            "zone_names": [BERLIN, "UTC"],
        });
        Ok(json!([calendar]).to_string())
    }
    fn get_events(&self, _: &str, from: &str, to: &str) -> cal_core::Result<String> {
        let (from, to) = (instant(&json!(from)), instant(&json!(to)));
        let mut rows = Vec::new();
        for held in self.0.lock().unwrap().iter() {
            if held.rule.is_none() {
                rows.push(held.event.clone());
                continue;
            }
            let dates = held.slots(to).into_iter().map(|slot| held.date(slot));
            let dates: Vec<_> = dates.filter(|it| instant(&it["end"]) > from).collect();
            if !dates.is_empty() {
                rows.push(held.series());
                rows.extend(dates);
            }
        }
        Ok(json!(rows).to_string())
    }
    fn get_series(&self, _: &str, series: &str) -> cal_core::Result<String> {
        let held = self.0.lock().unwrap();
        let held = held.iter().find(|it| it.event["id"] == series);
        let held = held.ok_or_else(|| cal_core::Error::NotFound(series.into()))?;
        let dates = held
            .changed
            .keys()
            .map(|slot| held.date(instant(&json!(slot))));
        let dates: Vec<_> = dates.collect();
        let whole = json!({ "series": held.series(), "dates": dates, "deleted": held.deleted });
        Ok(whole.to_string())
    }
    fn create_event(&self, _: &str, write: &str) -> cal_core::Result<String> {
        let mut all = self.0.lock().unwrap();
        let mut held = Held {
            event: json!({ "id": format!("{}", all.len() + 1) }),
            rule: None,
            changed: BTreeMap::new(),
            deleted: BTreeSet::new(),
        };
        Self::give(&mut held, &text(write));
        all.push(held.clone());
        Ok(match held.rule {
            Some(_) => held.series().to_string(),
            None => held.event.to_string(),
        })
    }
    fn update_event(&self, write: &str) -> cal_core::Result<String> {
        let write = text(write);
        let mut all = self.0.lock().unwrap();
        let id = write.get("series").unwrap_or(&write["id"]);
        let held = all.iter_mut().find(|it| it.event["id"] == *id);
        let held = held.ok_or_else(|| cal_core::Error::NotFound(id.to_string()))?;
        if let Some(slot) = write["slot"].as_str() {
            let mut date = held.date(instant(&write["slot"]));
            written_over(&mut date, &write);
            held.changed.insert(slot.to_owned(), date);
            return Ok(held.date(instant(&write["slot"])).to_string());
        }
        Self::give(held, &write);
        Ok(match held.rule {
            Some(_) => held.series().to_string(),
            None => held.event.to_string(),
        })
    }
    fn delete_event(&self, reference: &str) -> cal_core::Result<()> {
        let reference = text(reference);
        let id = reference.get("series").unwrap_or(&reference["id"]).clone();
        let mut all = self.0.lock().unwrap();
        match reference["slot"].as_str() {
            Some(slot) => {
                let held = all.iter_mut().find(|it| it.event["id"] == id).unwrap();
                held.changed.remove(slot);
                held.deleted.insert(slot.to_owned());
            }
            None => all.retain(|it| it.event["id"] != id),
        }
        Ok(())
    }
    fn list_reminder_lists(&self) -> cal_core::Result<String> {
        unreachable!()
    }
    fn get_reminders(&self, _: &str) -> cal_core::Result<String> {
        unreachable!()
    }
    fn create_reminder(&self, _: &str, _: &str) -> cal_core::Result<String> {
        unreachable!()
    }
    fn update_reminder(&self, _: &str) -> cal_core::Result<String> {
        unreachable!()
    }
    fn delete_reminder(&self, _: &str) -> cal_core::Result<()> {
        unreachable!()
    }
}

/// The Mondays of June 2026 at nine: the 1st, 8th, 15th, 22nd and 29th.
fn with_mondays() -> (tempfile::TempDir, Opened, Arc<Phone>) {
    let (dir, host) = open_host();
    let phone = Arc::new(Phone::default());
    phone.0.lock().unwrap().push(Held {
        event: json!({
            "id": "1", "calendar_id": CALENDAR, "title": "Standup", "all_day": false,
            "start": "2026-06-01T07:00:00Z", "end": "2026-06-01T07:30:00Z", "tzid": BERLIN,
        }),
        rule: Some("FREQ=WEEKLY;BYDAY=MO;COUNT=5".into()),
        changed: BTreeMap::new(),
        deleted: BTreeSet::new(),
    });
    device::with_device_account(&host);
    host.set_device_provider(phone.clone());
    // Read beside itself as well: a form that opens before has no calendar yet.
    assert!(in_time(|| {
        let listed = host.ask("list_calendars", json!({})).unwrap();
        listed.to_string().contains(CALENDAR)
    }));
    (dir, host, phone)
}

/// The dates of June as a view has them. It reads the phone beside itself.
fn dates(host: &Opened) -> Vec<Value> {
    let rows = in_june(host, CALENDAR);
    let rows = rows.as_array().unwrap().iter();
    let mut dates: Vec<_> = rows
        .filter(|row| row["recurrence"].is_null())
        .cloned()
        .collect();
    dates.sort_by_key(|row| row["start"].to_string());
    dates
}

fn in_time(met: impl FnMut() -> bool) -> bool {
    within(std::time::Duration::from_secs(20), met)
}

/// The dates of June once they are on `days`.
fn shown_on(host: &Opened, days: &[&str]) -> Vec<Value> {
    let mut there = Vec::new();
    let is_so = in_time(|| {
        there = dates(host);
        let on = there
            .iter()
            .map(|row| &row["start"].as_str().unwrap()[8..10]);
        on.eq(days.iter().copied())
    });
    assert!(is_so, "{there:?}");
    there
}

const MONDAYS: [&str; 5] = ["01", "08", "15", "22", "29"];

/// The date of `day` as a view names it.
fn on(host: &Opened, day: &str) -> Value {
    let day = format!("2026-06-{day}");
    let is_it = |row: &Value| row["start"].as_str().unwrap().starts_with(&day);
    let mut found = None;
    assert!(in_time(|| {
        found = dates(host).into_iter().find(is_it);
        found.is_some()
    }));
    found.unwrap()
}

fn titles(dates: &[Value]) -> Vec<&str> {
    let titles = dates.iter().map(|row| row["title"].as_str().unwrap());
    titles.collect()
}

/// Removes the date `event`, or more of its series, as a view asks for it.
fn remove(host: &Opened, event: &Value, reach: &str) -> Value {
    let (series, slot) = event["id"].as_str().unwrap().split_once("::rid::").unwrap();
    let removal = json!({
        "event_id": series, "calendar_id": CALENDAR, "title": "", "language": "de",
        "occurrence": slot, "answers": { "sure": "yes", "reach": reach }, "go": true,
    });
    host.ask("remove_event", json!({ "removal": removal }))
        .unwrap()
}

#[test]
fn a_series_of_the_phone_is_shown_by_its_dates() {
    let (_dir, host, _phone) = with_mondays();
    shown_on(&host, &MONDAYS);
    let second = on(&host, "08");
    assert_eq!(second["id"], "series:1::rid::2026-06-08T07:00:00Z");
    let asked = open(&host, of(&second), &[]);
    assert_eq!(
        (&asked["step"], &asked["id"]),
        (&json!("ask"), &json!("scope"))
    );
}

#[test]
fn one_date_is_changed_and_deleted_by_itself() {
    let (_dir, host, phone) = with_mondays();
    let mut opened = open(&host, of(&on(&host, "08")), &[("scope", "occurrence")]);
    opened["form"]["title"] = json!("Standup, kurz");
    let saved = save(&host, &opened, &[]);
    assert_eq!(saved["stands"], "whole", "{saved}");
    let slots: Vec<_> = phone.only(|held| held.changed.keys().cloned().collect());
    assert_eq!(slots, ["2026-06-08T07:00:00Z"]);

    let removed = remove(&host, &on(&host, "15"), "occurrence");
    assert_eq!(removed["step"], "done", "{removed}");
    let there = shown_on(&host, &["01", "08", "22", "29"]);
    let others = ["Standup", "Standup, kurz", "Standup", "Standup"];
    assert_eq!(titles(&there), others);
    assert_eq!(phone.only(|held| held.event["title"].clone()), "Standup");
}

#[test]
fn a_whole_series_is_changed_at_once() {
    let (_dir, host, phone) = with_mondays();
    let mut opened = open(&host, of(&on(&host, "08")), &[("scope", "series")]);
    assert_eq!(opened["form"]["repeat"]["frequency"], "weekly", "{opened}");
    opened["form"]["title"] = json!("Runde");
    let saved = save(&host, &opened, &[]);
    assert_eq!(saved["stands"], "whole", "{saved}");
    assert!(in_time(|| titles(&dates(&host)) == ["Runde"; 5]));
    assert_eq!(phone.rules(), [Some("FREQ=WEEKLY;BYDAY=MO;COUNT=5".into())]);
}

/// The phone keeps the last day as an instant, and the 29th would stand behind it an hour later.
#[test]
fn a_series_that_moves_keeps_its_last_date() {
    let (_dir, host, phone) = with_mondays();
    let until = "FREQ=WEEKLY;BYDAY=MO;UNTIL=20260629T070000Z";
    phone.0.lock().unwrap()[0].rule = Some(until.into());
    let mut opened = open(&host, of(&on(&host, "08")), &[("scope", "series")]);
    for (edge, time) in [("start", "10:00"), ("end", "10:30")] {
        let edge = &mut opened["form"]["times"][edge];
        (edge["time"], edge["at"]) = (json!(time), json!(null));
    }
    let saved = save(&host, &opened, &[]);
    assert_eq!(saved["stands"], "whole", "{saved}");
    let starts = || -> Vec<String> {
        let all = dates(&host).into_iter();
        all.map(|it| it["start"].as_str().unwrap()[8..16].to_owned())
            .collect()
    };
    let all = ["01T08:00", "08T08:00", "15T08:00", "22T08:00", "29T08:00"];
    assert!(in_time(|| starts() == all), "{:?}", starts());
}

#[test]
fn from_one_date_on_it_is_a_series_of_its_own() {
    let (_dir, host, phone) = with_mondays();
    let third = on(&host, "15");
    let mut opened = open(&host, of(&third), &[("scope", "this_and_future")]);
    opened["form"]["title"] = json!("Runde");
    let saved = save(&host, &opened, &[]);
    assert_eq!(saved["stands"], "whole", "{saved}");
    let apart = ["Standup", "Standup", "Runde", "Runde", "Runde"];
    assert!(in_time(|| titles(&dates(&host)) == apart));
    assert_eq!(phone.rules().len(), 2);

    let removed = remove(&host, &on(&host, "22"), "this_and_future");
    assert_eq!(removed["step"], "done", "{removed}");
    shown_on(&host, &["01", "08", "15"]);
    let ends = phone.rules().pop().unwrap().unwrap();
    assert!(ends.ends_with(";UNTIL=20260621T215959Z"), "{ends}");
}

#[test]
fn a_whole_series_is_deleted() {
    let (_dir, host, phone) = with_mondays();
    let removed = remove(&host, &on(&host, "22"), "series");
    assert_eq!(removed["step"], "done", "{removed}");
    assert!(in_time(|| phone.rules().is_empty()));
    shown_on(&host, &[]);
}

#[test]
fn a_new_event_of_the_phone_can_repeat() {
    let (_dir, host, phone) = with_mondays();
    phone.0.lock().unwrap().clear();
    let new = json!({
        "opens": "new", "calendar_id": CALENDAR, "day": "2026-06-03", "time": "10:00",
        "title": "Yoga",
    });
    let mut opened = open(&host, new, &[]);
    opened["form"]["repeat"]["frequency"] = json!("weekly");
    opened["form"]["repeat"]["rrule"] = json!("FREQ=WEEKLY;BYDAY=WE");
    let saved = save(&host, &opened, &[]);
    assert_eq!(saved["stands"], "whole", "{saved}");
    shown_on(&host, &["03", "10", "17", "24"]);
}

/// The phone has no colour of an event. Aperio keeps it, and each date has that of the series
/// until it gets its own.
#[test]
fn a_series_wears_its_colour_on_every_date() {
    let (_dir, host, _phone) = with_mondays();
    let labels = [("Red", "#ff0000"), ("Blue", "#0000ff")];
    let labels = labels.map(|(name, hex)| label(&host, name, hex));
    let label = |n: usize| json!(labels[n]);
    let colour = |event: &Value, label: Value| {
        let colouring = json!({ "event": event, "label": label });
        host.ask("colour_event", json!({ "colouring": colouring }))
            .unwrap()
    };
    let worn = || {
        let dates = shown_on(&host, &MONDAYS).into_iter();
        let labels = dates.map(|row| row["color_label"].clone());
        labels.collect::<Vec<_>>()
    };
    colour(&on(&host, "08"), label(0));
    assert_eq!(worn(), vec![label(0); 5]);
    colour(&on(&host, "22"), label(1));
    assert_eq!(worn(), vec![label(1); 5]);

    let third = on(&host, "15");
    let shared = host.db.shared();
    let third = third["id"].as_str().unwrap();
    let blue = label(0);
    OverridesRepo::new(&shared)
        .set_event_color_label(third, blue.as_str().unwrap())
        .unwrap();
    let worn = worn();
    assert_eq!((&worn[1], &worn[2]), (&label(1), &label(0)));
}

/// The dates the phone lists are all rows of its series, and not every one was changed.
#[test]
fn a_date_as_its_series_has_it_is_no_changed_one() {
    let (_dir, host, _phone) = with_mondays();
    let mut opened = open(&host, of(&on(&host, "08")), &[("scope", "occurrence")]);
    let start = instant(&on(&host, "08")["start"]) + Duration::hours(1);
    for (edge, time) in [("start", "10:00"), ("end", "10:30")] {
        let edge = &mut opened["form"]["times"][edge];
        (edge["time"], edge["at"]) = (json!(time), json!(null));
    }
    let saved = save(&host, &opened, &[]);
    assert_eq!(saved["stands"], "whole", "{saved}");
    let mut stands = start;
    let is_moved = in_time(|| {
        stands = instant(&on(&host, "08")["start"]);
        stands == start
    });
    assert!(is_moved, "{stands}, {}", opened["form"]["times"]);
    let rows = host_core::cache::series_rows(&host.registry, &host.cache, CALENDAR, "series:1");
    let rows = rows.unwrap().rows;
    let changed: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(changed, ["series:1::rid::2026-06-08T07:00:00Z"]);
}
