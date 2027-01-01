//! What this device held when it took in a dataset, row by row (DESIGN.md §19.11).
//!
//! A dataset is taken in with the snapshot's rows over this device's, and the log holds
//! nothing of what the device told another dataset, or never told anybody. So the rows are
//! kept beside, each with the time of its last change, and weighed afterwards: what changed
//! here later stands again, and that and what the dataset does not know goes to the other
//! devices.

use std::collections::{HashMap, HashSet};

use cal_core::DayLog;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sync_core::{
    AccountPayload, EventPayload, RowKey, SettingsPayload, Snapshot, SyncEvent, SyncResult,
};

use crate::snapshot::{read_body, AperioSnapshotBody, SnapshotRowClock};
use crate::whitelist::is_synced_key;

/// A row, as the change that writes or deletes it whole. `at` is when it changed last, where
/// that is known.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct HeldRow {
    pub change: SyncEvent,
    pub at: Option<DateTime<Utc>>,
}

/// The rows of a device, each before what is in it or names it, and what it deleted last.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Held(pub(crate) Vec<HeldRow>);

impl Held {
    pub(crate) fn of(body: &AperioSnapshotBody) -> SyncResult<Self> {
        let clocks: HashMap<RowKey, _> = clocks_of(body).collect();
        let mut rows = rows_of(body)?;
        let mut there = HashSet::new();
        for row in &mut rows {
            if let Some(key) = row.change.row_key() {
                row.at = row.at.max(clocks.get(&key).map(|clock| clock.changed));
                there.insert(key);
            }
        }
        // A snapshot may have brought a deleted one back.
        let gone = clocks.iter().filter(|(key, _)| !there.contains(key));
        rows.extend(gone.filter_map(|(key, clock)| {
            let (change, at) = match clock.deleted {
                true => (key.deletion()?, clock.written.unwrap_or(clock.changed)),
                false => (emptied(key, clock.changed)?, clock.changed),
            };
            let at = Some(at);
            Some(HeldRow { change, at })
        }));
        in_order(&mut rows);
        Ok(Self(rows))
    }

    /// These rows and those of `earlier`; of a row in both the one that changed later.
    pub fn with(self, earlier: Held) -> Held {
        let Held(mut rows) = self;
        let keys = rows.iter().enumerate();
        let keys = keys.filter_map(|(at, row)| Some((row.change.row_key()?, at)));
        let keys: HashMap<RowKey, usize> = keys.collect();
        for row in earlier.0 {
            // One without a key is only ever added to, so it is there.
            let Some(key) = row.change.row_key() else {
                continue;
            };
            match keys.get(&key) {
                Some(&stands) if row.at > rows[stands].at => rows[stands] = row,
                Some(_) => {}
                None => rows.push(row),
            }
        }
        in_order(&mut rows);
        Held(rows)
    }

    /// The rows something is held of, those deleted among them.
    pub fn named(&self) -> HashSet<RowKey> {
        let rows = self.0.iter();
        rows.filter_map(|row| row.change.row_key()).collect()
    }
}

/// Sorts `rows` as [`Held`] has them.
fn in_order(rows: &mut [HeldRow]) {
    let names = rows.iter().filter_map(|row| {
        let links = links_of(&row.change).into_iter().map(|link| link.row);
        Some((row.change.row_key()?, links.collect()))
    });
    let names: Vec<(RowKey, Vec<RowKey>)> = names.collect();
    let mut depths: HashMap<&RowKey, usize> = HashMap::new();
    for _ in 0..DEEPEST {
        let mut moved = false;
        for (key, above) in &names {
            let above = above
                .iter()
                .map(|row| depths.get(row).map_or(1, |at| at + 1));
            let depth = above.max().unwrap_or(0);
            if depths.get(key).copied().unwrap_or(0) < depth {
                depths.insert(key, depth);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    rows.sort_by_cached_key(|row| {
        let depth = row.change.row_key().and_then(|key| depths.get(&key));
        (row.change.is_delete(), depth.copied().unwrap_or(0))
    });
}

/// How deep lists and tasks can stand in each other. A ring of them ends here too.
const DEEPEST: usize = 64;

/// The change that leaves nothing of a row no device deletes for the others. `None` for the
/// others.
fn emptied(key: &RowKey, at: DateTime<Utc>) -> Option<SyncEvent> {
    match key.kind {
        "day_log" => {
            let id = key.id.clone();
            let fields = serde_json::to_value(DayLog::empty(id.parse().ok()?, at)).ok()?;
            Some(SyncEvent::DayLogSet(EventPayload { id, fields }))
        }
        "setting" if is_synced_key(&key.id) => Some(SyncEvent::SettingsUpdated(SettingsPayload {
            key: key.id.clone(),
            value: Value::Null,
        })),
        _ => None,
    }
}

/// The changes that leave nothing of what `snapshot` says is empty, or deleted though this
/// device `held` it. An account stays: what belongs to it here would not come back with it.
pub(crate) fn gone_in(snapshot: &Snapshot, held: &Held) -> SyncResult<Vec<SyncEvent>> {
    let body = read_body(&snapshot.body)?;
    let rows = rows_of(&body)?;
    let there = rows.iter().filter_map(|row| row.change.row_key());
    let there: HashSet<RowKey> = there.collect();
    let held = held.0.iter().filter(|row| !row.change.is_delete());
    let held: HashSet<RowKey> = held.filter_map(|row| row.change.row_key()).collect();
    let gone = clocks_of(&body).filter(|(key, _)| !there.contains(key));
    Ok(gone
        .filter_map(|(key, clock)| match clock.deleted {
            true if key.kind == "account" || !held.contains(&key) => None,
            true => key.deletion(),
            false => emptied(&key, clock.changed),
        })
        .collect())
}

fn clocks_of(body: &AperioSnapshotBody) -> impl Iterator<Item = (RowKey, &SnapshotRowClock)> {
    let clocks = body.row_clocks.iter();
    clocks.filter_map(|clock| Some((RowKey::named(&clock.kind, clock.id.clone())?, clock)))
}

/// The rows `snapshot` says something of, those deleted among them.
pub fn rows_named(snapshot: &Snapshot) -> SyncResult<HashSet<RowKey>> {
    let body = read_body(&snapshot.body)?;
    let clocks = clocks_of(&body).map(|(key, _)| key);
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
    for it in &dump.tasks {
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

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use sync_core::IdPayload;

    fn row(minutes: i64, change: SyncEvent) -> HeldRow {
        let at = Some(DateTime::UNIX_EPOCH + Duration::minutes(minutes));
        HeldRow { change, at }
    }

    fn fields(id: &str, fields: Value) -> EventPayload {
        let id = id.into();
        EventPayload { id, fields }
    }

    fn ids(held: &Held) -> Vec<(String, i64)> {
        let rows = held.0.iter().map(|row| {
            let minutes = (row.at.unwrap() - DateTime::UNIX_EPOCH).num_minutes();
            (row.change.row_key().unwrap().id, minutes)
        });
        rows.collect()
    }

    /// Whatever the order they come in: what a row is in stands before it, and what was deleted
    /// last. Of two times the later one counts.
    #[test]
    fn rows_stand_after_what_they_are_in() {
        let list = |id: &str, parent: Option<&str>| {
            let parent = serde_json::json!({ "parent_id": parent });
            SyncEvent::TaskListCreated(fields(id, parent))
        };
        let task = |id: &str, parent: Option<&str>| {
            let task = serde_json::json!({ "list_id": "list", "parent_id": parent });
            SyncEvent::TaskCreated(fields(id, task))
        };
        let gone = |id: &str| SyncEvent::TaskDeleted(IdPayload { id: id.into() });
        let now = Held(vec![
            row(4, gone("gone")),
            row(1, task("below", Some("above"))),
            row(1, task("same", None)),
        ]);
        let earlier = Held(vec![
            row(3, task("gone", None)),
            row(3, task("below", Some("above"))),
            row(0, gone("same")),
            row(2, task("above", None)),
            row(2, list("list", Some("over"))),
            row(2, list("over", None)),
        ]);
        let held = ids(&now.with(earlier));
        let order = ["over", "list", "same", "above", "below", "gone"];
        let times = [2, 2, 1, 2, 3, 4];
        let expected: Vec<_> = order.map(String::from).into_iter().zip(times).collect();
        assert_eq!(held, expected);

        // Rows that stand in each other come to an end.
        let ring = [list("a", Some("b")), list("b", Some("a"))];
        let mut ring = ring.map(|change| row(1, change));
        in_order(&mut ring);
    }
}
