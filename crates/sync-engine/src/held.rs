//! What this device held when it took in a dataset, row by row (DESIGN.md §19.11).
//!
//! A dataset is taken in with the snapshot's rows over this device's, and the log holds
//! nothing of what the device told another dataset, or never told anybody. So the rows are
//! kept beside, each with the time of its last change, and weighed afterwards: what changed
//! here later stands again, and that and what the dataset does not know goes to the other
//! devices.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use serde_json::Value;
use sync_core::{
    AccountPayload, EventEnvelope, EventPayload, RowKey, SettingsPayload, Snapshot, SyncEvent,
    SyncResult,
};

use crate::snapshot::{read_body, AperioSnapshotBody};

/// A row, as the change that writes or deletes it whole. `at` is when it changed last, where
/// that is known.
#[derive(Debug, Clone)]
pub(crate) struct HeldRow {
    pub change: SyncEvent,
    pub at: Option<DateTime<Utc>>,
}

/// The rows of a device, each before what is in it or names it.
#[derive(Debug, Clone, Default)]
pub struct Held(pub(crate) Vec<HeldRow>);

impl Held {
    pub(crate) fn of(body: &AperioSnapshotBody) -> SyncResult<Self> {
        let clocks = body.row_clocks.iter().filter_map(|clock| {
            let key = RowKey::named(&clock.kind, clock.id.clone())?;
            Some((key, clock))
        });
        let clocks: HashMap<RowKey, _> = clocks.collect();
        let mut rows = rows_of(body)?;
        let mut there = HashSet::new();
        for row in &mut rows {
            if let Some(key) = row.change.row_key() {
                row.at = row.at.max(clocks.get(&key).map(|clock| clock.changed));
                there.insert(key);
            }
        }
        let gone = clocks.into_iter().filter(|(key, clock)| {
            // A snapshot may have brought it back.
            clock.deleted && !there.contains(key)
        });
        rows.extend(gone.filter_map(|(key, clock)| {
            Some(HeldRow {
                change: key.deletion()?,
                at: Some(clock.written.unwrap_or(clock.changed)),
            })
        }));
        Ok(Self(rows))
    }
}

/// The rows `snapshot` says something of, those deleted among them.
pub fn rows_named(snapshot: &Snapshot) -> SyncResult<HashSet<RowKey>> {
    let body = read_body(&snapshot.body)?;
    let clocks = body.row_clocks.iter();
    let clocks = clocks.filter_map(|clock| RowKey::named(&clock.kind, clock.id.clone()));
    let rows = rows_of(&body)?;
    let rows = rows.iter().filter_map(|row| row.change.row_key());
    Ok(rows.chain(clocks).collect())
}

/// Every row of `body`, with its own time where it has one.
fn rows_of(body: &AperioSnapshotBody) -> SyncResult<Vec<HeldRow>> {
    fn row(
        rows: &mut Vec<HeldRow>,
        change: fn(EventPayload) -> SyncEvent,
        id: impl Into<String>,
        row: &impl Serialize,
        at: Option<DateTime<Utc>>,
    ) -> SyncResult<()> {
        let fields = serde_json::to_value(row)?;
        let id = id.into();
        rows.push(HeldRow {
            change: change(EventPayload { id, fields }),
            at,
        });
        Ok(())
    }
    let written = |at: &str| {
        let at = DateTime::parse_from_rfc3339(at).ok()?;
        Some(at.with_timezone(&Utc))
    };
    let all = &mut Vec::new();
    let dump = &body.dump;
    for it in &dump.color_labels {
        row(all, SyncEvent::ColorLabelCreated, it.id.as_str(), it, None)?;
    }
    for it in &dump.calendars {
        row(all, SyncEvent::CalendarCreated, &it.id, it, None)?;
    }
    for it in &dump.task_lists {
        row(all, SyncEvent::TaskListCreated, &it.id, it, None)?;
    }
    for it in &dump.sections {
        row(all, SyncEvent::SectionCreated, &it.id, it, None)?;
    }
    // A task before those below it.
    let parents = dump.tasks.iter();
    let parents = parents.filter_map(|it| Some((it.id.as_str(), it.parent_id.as_deref()?)));
    let parents: HashMap<&str, &str> = parents.collect();
    let mut tasks: Vec<_> = dump.tasks.iter().collect();
    tasks.sort_by_key(|it| depth(&it.id, &parents));
    for it in tasks {
        let at = Some(it.updated_at);
        row(all, SyncEvent::TaskCreated, &it.id, it, at)?;
    }
    for it in &dump.events {
        let at = Some(it.updated_at);
        row(all, SyncEvent::EventCreated, &it.id, it, at)?;
    }
    for it in &dump.day_markers {
        row(all, SyncEvent::DayMarkerWritten, &it.id, it, None)?;
    }
    for it in &dump.day_logs {
        let (day, at) = (it.day.to_string(), Some(it.updated_at));
        row(all, SyncEvent::DayLogSet, day, it, at)?;
    }
    for it in &dump.event_groups {
        let at = written(&it.updated_at);
        row(all, SyncEvent::EventGroupUpdated, &it.id, it, at)?;
    }
    for it in &dump.suggestion_declines {
        let change = SyncEvent::EventGroupSuggestionDeclined;
        row(all, change, it.sync_id(), it, None)?;
    }
    for it in &dump.event_local_reminders {
        let at = written(&it.updated_at);
        row(all, SyncEvent::EventLocalRemindersSet, it.sync_id(), it, at)?;
    }
    all.extend(body.settings.iter().map(|(key, value)| HeldRow {
        change: SyncEvent::SettingsUpdated(SettingsPayload::stored(key, value)),
        at: None,
    }));
    all.extend(body.accounts.iter().map(|it| HeldRow {
        change: SyncEvent::AccountCreated(AccountPayload {
            id: it.id.clone(),
            adapter_kind: it.adapter_kind.clone(),
            display_name: it.display_name.clone(),
            config_json: it.config_json.clone(),
            created_at: it.created_at.clone(),
            updated_at: it.updated_at.clone(),
        }),
        at: None,
    }));
    Ok(std::mem::take(all))
}

/// A row another one names in one of its fields.
pub(crate) struct Link {
    pub field: &'static str,
    pub row: RowKey,
    /// Whether the other goes along where this one is deleted; else it only names nothing then.
    pub goes_along: bool,
}

/// The rows `change` names: what it is in, and what it is marked with.
pub(crate) fn links_of(change: &SyncEvent) -> Vec<Link> {
    const LABEL: (&str, &str, bool) = ("color_label", "color_label", false);
    let (row, links): (_, &[(&'static str, &str, bool)]) = match change {
        SyncEvent::EventCreated(row) => (row, &[("calendar_id", "calendar", true), LABEL]),
        SyncEvent::TaskCreated(row) => {
            let links = &[
                ("list_id", "task_list", true),
                ("parent_id", "task", true),
                ("section_id", "section", false),
                LABEL,
            ];
            (row, links)
        }
        SyncEvent::TaskListCreated(row) => {
            let links = &[
                ("embedded_in_calendar", "calendar", true),
                ("parent_id", "task_list", false),
                LABEL,
            ];
            (row, links)
        }
        SyncEvent::SectionCreated(row) => (row, &[("list_id", "task_list", true), LABEL]),
        SyncEvent::CalendarCreated(row) | SyncEvent::DayMarkerWritten(row) => (row, &[LABEL]),
        SyncEvent::EventLocalRemindersSet(row) => {
            let links = &[
                ("calendar_id", "calendar", true),
                ("event_id", "event", true),
            ];
            (row, links)
        }
        _ => return Vec::new(),
    };
    let named = links.iter().filter_map(|&(field, kind, goes_along)| {
        let id = row.fields.get(field)?.as_str()?;
        let row = RowKey::named(kind, id.to_owned())?;
        Some(Link {
            field,
            row,
            goes_along,
        })
    });
    named.collect()
}

/// Has `change` name nothing in `field`.
pub(crate) fn unlink(change: &mut SyncEvent, field: &str) {
    if let SyncEvent::EventCreated(row)
    | SyncEvent::TaskCreated(row)
    | SyncEvent::TaskListCreated(row)
    | SyncEvent::SectionCreated(row)
    | SyncEvent::CalendarCreated(row)
    | SyncEvent::DayMarkerWritten(row) = change
    {
        if let Some(fields) = row.fields.as_object_mut() {
            fields.insert(field.to_owned(), Value::Null);
        }
    }
}

/// How many rows stand above `id`, as far as they can.
fn depth(id: &str, parents: &HashMap<&str, &str>) -> usize {
    let above = std::iter::successors(parents.get(id), |above| parents.get(**above));
    above.take(DEEPEST).count()
}

/// As deep as lists and tasks can stand in each other. A ring of them ends here too.
const DEEPEST: usize = 64;

/// Dates each of `told` after what it needs: the other devices take the changes in the order of
/// their times, and a list renamed yesterday is not there yet when its task of last week comes.
pub(crate) fn date_after_needs(told: &mut [EventEnvelope]) {
    let keys = told.iter().enumerate();
    let keys = keys.filter_map(|(at, envelope)| Some((envelope.event.row_key()?, at)));
    let keys: HashMap<RowKey, usize> = keys.collect();
    let needs = told.iter().enumerate().flat_map(|(at, envelope)| {
        let needed = links_of(&envelope.event).into_iter();
        let needed = needed.filter_map(|link| keys.get(&link.row).copied());
        needed.map(move |needed| (at, needed))
    });
    let needs: Vec<(usize, usize)> = needs.collect();
    for _ in 0..DEEPEST {
        let mut moved = false;
        for &(at, needed) in &needs {
            let after = told[needed].timestamp + Duration::microseconds(1);
            if told[at].timestamp < after {
                told[at].timestamp = after;
                moved = true;
            }
        }
        if !moved {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sync_core::DeviceId;

    fn envelope(minutes: i64, change: SyncEvent) -> EventEnvelope {
        let mut envelope = EventEnvelope::new(DeviceId::from_string("here".into()), change);
        envelope.timestamp = DateTime::UNIX_EPOCH + Duration::minutes(minutes);
        envelope
    }

    /// A list that was renamed later than its task changed is told first all the same, and so
    /// is the task above, whatever the order here.
    #[test]
    fn a_row_is_dated_after_what_it_needs() {
        let row = |id: &str, fields: Value| EventPayload {
            id: id.into(),
            fields,
        };
        let (list, above) = (serde_json::json!({}), serde_json::json!({ "list_id": "l" }));
        let below = serde_json::json!({ "list_id": "l", "parent_id": "above" });
        let mut told = [
            envelope(1, SyncEvent::TaskCreated(row("below", below))),
            envelope(2, SyncEvent::TaskCreated(row("above", above))),
            envelope(9, SyncEvent::TaskListCreated(row("l", list))),
            envelope(
                3,
                SyncEvent::TaskDeleted(sync_core::IdPayload { id: "x".into() }),
            ),
        ];
        date_after_needs(&mut told);
        let at = told.each_ref().map(|it| it.timestamp);
        assert!(at[2] < at[1] && at[1] < at[0], "{at:?}");
        assert_eq!(at[2], DateTime::UNIX_EPOCH + Duration::minutes(9));
        assert_eq!(at[3], DateTime::UNIX_EPOCH + Duration::minutes(3));
    }

    /// Rows that stand in each other come to an end.
    #[test]
    fn a_ring_of_lists_is_dated() {
        let list = |id: &str, parent: &str| {
            let fields = serde_json::json!({ "parent_id": parent });
            envelope(
                1,
                SyncEvent::TaskListCreated(EventPayload {
                    id: id.into(),
                    fields,
                }),
            )
        };
        date_after_needs(&mut [list("a", "b"), list("b", "a")]);
    }
}
