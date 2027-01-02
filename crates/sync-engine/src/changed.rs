//! Which fields an edit of a row changed (DESIGN.md §19.3). Only those count as changed on the
//! other devices: the rest of the row may be older here than there.

use serde::Serialize;
use serde_json::{Map, Value};
use sync_core::EventPayload;

use crate::applier::{METADATA_FIELDS, MOVED_FROM};
use crate::ConflictKind;

/// What says when an event is. A new start with the end of before is no time.
const WHEN: &[&str] = &["start", "end", "all_day", "tzid", "end_tzid", "recurrence"];
const GUESTS: &[&str] = &["attendees", "organizer", "attendee_responses"];

/// Where a task stands.
const PLACE: &[&str] = &["list_id", "section_id", "parent_id"];
const STATUS: &[&str] = &["status", "completed_at"];
const PLANNED: &[&str] = &["scheduled_date", "scheduled_time", "scheduled_end_time"];
const DUE: &[&str] = &["deadline_date", "deadline_time"];
/// The days of a task that repeats go by its rule.
const TURN: &[&str] = &[
    "scheduled_date",
    "scheduled_time",
    "scheduled_end_time",
    "deadline_date",
    "deadline_time",
    "recurrence",
    "unread_repeat",
    "series_id",
    "resurface_date",
];

/// The change of the row `id` from `before` to `after`: the row whole, and which of its fields
/// changed, each with those it says something only together with. Where nobody knows what it was
/// `before`, all of them did.
pub fn change_of<R: Serialize>(
    kind: ConflictKind,
    id: &str,
    before: Option<&R>,
    after: &R,
) -> cal_core::Result<EventPayload> {
    let before = before.map(|row| told(id, row)).transpose()?;
    let fields = told(id, after)?;
    let changed = match (&before, &fields) {
        (Some(Value::Object(before)), Value::Object(after)) => Some(changed(kind, before, after)),
        _ => None,
    };
    Ok(EventPayload {
        changed,
        ..EventPayload::new(id.to_owned(), fields)
    })
}

/// The row `id` once more, for a `field` of it that stays though another device changed it, with
/// those that say something only together with it.
pub fn stays_of<R: Serialize>(
    kind: ConflictKind,
    id: &str,
    field: &str,
    row: &R,
) -> cal_core::Result<EventPayload> {
    let fields = told(id, row)?;
    let repeats = fields.get("recurrence").is_some_and(|it| !it.is_null());
    let mut groups = groups(kind, repeats).iter();
    let group = groups.find(|group| group.contains(&field));
    let names = group.map_or_else(|| vec![field], |group| group.to_vec());
    Ok(EventPayload {
        changed: Some(names.into_iter().map(str::to_owned).collect()),
        ..EventPayload::new(id.to_owned(), fields)
    })
}

fn told<R: Serialize>(id: &str, row: &R) -> cal_core::Result<Value> {
    serde_json::to_value(row).map_err(|err| cal_core::Error::internal(format!("{id}: {err}")))
}

/// The fields of a row that say something only together with `field`, itself among them.
pub(crate) fn together(kind: ConflictKind, field: &'static str) -> Vec<&'static str> {
    let groups = groups(kind, false).iter();
    let group = groups.copied().find(|group| group.contains(&field));
    group.map_or_else(|| vec![field], <[_]>::to_vec)
}

fn groups(kind: ConflictKind, repeats: bool) -> &'static [&'static [&'static str]] {
    match kind {
        ConflictKind::Event => &[WHEN, GUESTS],
        ConflictKind::Task if repeats => &[PLACE, STATUS, TURN],
        ConflictKind::Task => &[PLACE, STATUS, PLANNED, DUE],
        ConflictKind::TaskList | ConflictKind::Calendar | ConflictKind::ColorLabel => &[],
    }
}

/// The names of the fields that differ between `before` and `after`, with those that go along.
pub(crate) fn changed(
    kind: ConflictKind,
    before: &Map<String, Value>,
    after: &Map<String, Value>,
) -> Vec<String> {
    fn is(row: &Map<String, Value>, field: &str) -> bool {
        row.get(field).is_some_and(|value| !value.is_null())
    }
    let repeats = [before, after].iter().any(|row| is(row, "recurrence"));
    let groups = groups(kind, repeats);
    let differs = |field: &str| {
        let value = |row: &Map<String, Value>| row.get(field).cloned().unwrap_or_default();
        value(before) != value(after)
    };
    let mut changed: Vec<&str> = Vec::new();
    let mut touch = |field| match groups.iter().find(|group| group.contains(&field)) {
        Some(group) => changed.extend(*group),
        None => changed.push(field),
    };
    for field in before.keys().chain(after.keys()).map(String::as_str) {
        if field == "id" || METADATA_FIELDS.contains(&field) || !differs(field) {
            continue;
        }
        if kind == ConflictKind::Task && field == MOVED_FROM {
            // It is no field of its own: it goes with the day that was moved.
            for (part, day) in [
                ("scheduled", "scheduled_date"),
                ("deadline", "deadline_date"),
            ] {
                let of =
                    |row: &Map<String, Value>| row.get(field).and_then(|it| it.get(part)).cloned();
                if of(before).unwrap_or_default() != of(after).unwrap_or_default() {
                    touch(day);
                }
            }
            continue;
        }
        touch(field);
    }
    changed.sort_unstable();
    changed.dedup();
    changed.into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn names(kind: ConflictKind, before: Value, after: Value) -> Vec<String> {
        let change = change_of(kind, "row", Some(&before), &after).unwrap();
        assert_eq!(change.fields, after);
        change.changed.unwrap()
    }

    /// What says something only together goes together, and the stamps of a row are no change.
    #[test]
    fn a_change_names_what_goes_with_it() {
        let event = json!({
            "id": "row", "title": "Lunch", "start": "9", "end": "10", "all_day": false,
            "tzid": null, "end_tzid": null, "recurrence": null, "updated_at": "1", "etag": null,
        });
        let with = |field: &str, value: Value| {
            let mut row = event.clone();
            row[field] = value;
            row["updated_at"] = json!("2");
            row
        };
        let of = |after| names(ConflictKind::Event, event.clone(), after);
        assert_eq!(of(with("title", json!("Dinner"))), ["title"]);
        assert_eq!(of(with("updated_at", json!("3"))), [""; 0]);
        let mut when = WHEN.to_vec();
        when.sort_unstable();
        assert_eq!(of(with("end", json!("11"))), when);
        // A field that is left out where it holds nothing.
        let guests = ["attendee_responses", "attendees", "organizer"];
        assert_eq!(of(with("attendees", json!(["ada@example.com"]))), guests);

        // Where nobody knows what the row was, every field is one.
        let change = change_of(ConflictKind::Event, "row", None, &event).unwrap();
        assert_eq!(change.changed, None);
    }

    /// The days of a task are each for themselves, until it repeats.
    #[test]
    fn the_days_of_a_repeating_task_go_with_its_rule() {
        let task = |due: &str, rule: Value, moved: Value| {
            json!({
                "id": "row", "title": "Water", "scheduled_date": "2027-01-02",
                "deadline_date": due, "recurrence": rule, "moved_from": moved,
            })
        };
        let still = json!({ "scheduled": null, "deadline": null });
        let of = |before, after| names(ConflictKind::Task, before, after);
        let once = task("2027-01-03", Value::Null, still.clone());
        let later = task("2027-01-04", Value::Null, still.clone());
        assert_eq!(of(once.clone(), later), ["deadline_date", "deadline_time"]);
        let moved = json!({ "scheduled": { "from": "2027-01-01" }, "deadline": null });
        let moved = task("2027-01-03", Value::Null, moved);
        let mut planned = PLANNED.to_vec();
        planned.sort_unstable();
        assert_eq!(of(once, moved), planned);

        let weekly = json!({ "frequency": "weekly" });
        let mut turn = TURN.to_vec();
        turn.sort_unstable();
        let before = task("2027-01-03", weekly.clone(), still.clone());
        assert_eq!(
            of(before.clone(), task("2027-01-04", weekly, still.clone())),
            turn
        );
        assert_eq!(of(before, task("2027-01-03", Value::Null, still)), turn);
    }
}
