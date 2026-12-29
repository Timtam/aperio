//! What two devices changed at once ([`crate::conflicts`]), as a frontend shows it: a card
//! for each item, and on it what either device has for every field that differs.

use adapter_local::LocalAdapter;
use cal_core::event_change::EventPart;
use cal_core::event_days::EventDays;
use cal_core::message::{key, words, Message, Slot};
use cal_core::series_clock::named_clock;
use cal_core::task_diff::TaskField;
use cal_core::zone_list::zone_city;
use cal_core::{Event, Task};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use super::parts::{clock, day_or_none, none, quoted, Told};
use super::{said, PendingWords};
use crate::conflicts::{patched, ConflictKind, ConflictRecord};

/// An item two devices changed at once.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ConflictCard {
    /// Tells the cards apart.
    pub key: String,
    /// What it is: an appointment, a task, a list …
    pub kind: Message,
    pub name: Message,
    /// Which one the other version is: when it was written, and on which device.
    pub source: Message,
    pub fields: Vec<ConflictField>,
}

/// A field the two have differently.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct ConflictField {
    pub id: i64,
    pub name: Message,
    /// What this device has.
    pub here: Message,
    /// What the other one has.
    pub there: Message,
}

/// The fields with a name of their own here. The others are called as the pending changes
/// call them.
const NAMED: &[&str] = &[
    "all_day",
    "calendar_id",
    "color",
    "completed_at",
    "deadline_date",
    "deadline_time",
    "end",
    "end_tzid",
    "list_id",
    "name",
    "parent_list",
    "scheduled_date",
    "scheduled_end_time",
    "scheduled_time",
    "start",
    "tzid",
];

/// The row a conflict is about, as far as its values need it.
enum Item {
    Task(Box<Task>),
    Event(Box<Event>),
    /// A calendar, a list or a label, by its name.
    Named(String),
}

impl Item {
    fn read(store: &LocalAdapter, kind: ConflictKind, id: &str) -> cal_core::Result<Option<Self>> {
        Ok(match kind {
            ConflictKind::Task => store.get_task_by_id(id)?.map(|it| Self::Task(it.into())),
            ConflictKind::Event => store.get_event_by_id(id)?.map(|it| Self::Event(it.into())),
            ConflictKind::TaskList => name_of(store, "list_id", id)?.map(Self::Named),
            ConflictKind::Calendar => name_of(store, "calendar_id", id)?.map(Self::Named),
            ConflictKind::ColorLabel => name_of(store, "color_label", id)?.map(Self::Named),
        })
    }

    fn name(&self) -> &str {
        match self {
            Self::Task(task) => &task.title,
            Self::Event(event) => &event.title,
            Self::Named(name) => name,
        }
        .trim()
    }
}

/// What the row is called that `field` names by its id.
fn name_of(store: &LocalAdapter, field: &str, id: &str) -> cal_core::Result<Option<String>> {
    Ok(match field {
        "list_id" | "parent_list" => store.get_task_list_by_id(id)?.map(|list| list.name),
        "calendar_id" => store.get_calendar_by_id(id)?.map(|calendar| calendar.name),
        "color_label" => store.get_color_label_by_id(id)?.map(|label| label.name),
        "section_id" => store.get_section_by_id(id)?.map(|section| section.name),
        "parent_id" => store.get_task_by_id(id)?.map(|task| task.title),
        _ => None,
    })
}

fn task_field(field: &str) -> Option<TaskField> {
    Some(match field {
        "title" => TaskField::Title,
        "description" => TaskField::Description,
        "status" => TaskField::Status,
        "priority" => TaskField::Priority,
        "effort" => TaskField::Effort,
        "deadline_reminder_days" => TaskField::DeadlineReminder,
        "recurrence" => TaskField::Recurrence,
        "resurface_date" => TaskField::Resurface,
        "parent_id" => TaskField::Parent,
        "section_id" => TaskField::Section,
        "color_label" => TaskField::Color,
        "reminders" => TaskField::Reminders,
        "sound" => TaskField::Sound,
        "assignees" => TaskField::Assignees,
        _ => return None,
    })
}

fn event_part(field: &str) -> Option<EventPart> {
    Some(match field {
        "title" => EventPart::Title,
        "location" => EventPart::Location,
        "description" => EventPart::Description,
        "recurrence" => EventPart::Repeat,
        "reminders" => EventPart::Reminders,
        "attendees" => EventPart::Attendees,
        "color_label" => EventPart::Color,
        _ => return None,
    })
}

fn read<T: DeserializeOwned>(value: &Value) -> Option<T> {
    serde_json::from_value(value.clone()).ok()
}

/// A value as the conflict keeps it: JSON, or a text an old build wrote without.
fn stored(value: Option<&str>) -> Value {
    let Some(text) = value else {
        return Value::Null;
    };
    serde_json::from_str(text).unwrap_or_else(|_| text.into())
}

/// Whether two values read the same: a moment is shown to the minute.
fn reads_alike(one: &Slot, other: &Slot) -> bool {
    match (one, other) {
        (Slot::Moment { moment: one }, Slot::Moment { moment: other }) => {
            one.timestamp().div_euclid(60) == other.timestamp().div_euclid(60)
        }
        _ => one == other,
    }
}

/// `value` as it is, where there are no words for it.
fn as_it_is(value: &Value) -> Slot {
    match value {
        Value::Null => none(),
        Value::String(text) => text.as_str().into(),
        other => other.to_string().into(),
    }
}

impl PendingWords {
    /// The conflicts, a card for each item, both in the order the first of them has in
    /// `records`. `store` holds the items and what they name.
    pub fn conflicts(
        &self,
        records: &[ConflictRecord],
        store: &LocalAdapter,
    ) -> cal_core::Result<Vec<ConflictCard>> {
        let mut cards: Vec<(ConflictCard, Option<Item>)> = Vec::new();
        for record in records {
            let key = format!("{}:{}", record.row_kind.as_str(), record.row_id);
            let at = cards.iter().position(|(card, _)| card.key == key);
            let (card, item) = match at {
                Some(at) => &mut cards[at],
                None => {
                    let item = Item::read(store, record.row_kind, &record.row_id)?;
                    cards.push((card_of(key, record, item.as_ref()), item));
                    cards.last_mut().expect("one was just added")
                }
            };
            card.fields
                .push(self.conflict_field(record, item.as_ref(), store)?);
        }
        Ok(cards.into_iter().map(|(card, _)| card).collect())
    }

    fn conflict_field(
        &self,
        record: &ConflictRecord,
        item: Option<&Item>,
        store: &LocalAdapter,
    ) -> cal_core::Result<ConflictField> {
        let field = match (record.row_kind, record.field.as_str()) {
            (ConflictKind::TaskList, "parent_id") => "parent_list",
            (_, field) => field,
        };
        let [here, there] =
            [&record.local_value, &record.remote_value].map(|value| stored(value.as_deref()));
        let in_words = |value| self.conflict_value(field, item, value, store);
        // Two that read the same would leave nothing to choose by.
        let (here, there) = match (in_words(&here)?, in_words(&there)?) {
            (Some(a), Some(b)) if !reads_alike(&a, &b) => (a, b),
            _ => (as_it_is(&here), as_it_is(&there)),
        };
        let side = |word: &str, value| {
            key(format!("dialogs.syncConflicts.{word}"))
                .with("value", value)
                .into()
        };
        Ok(ConflictField {
            id: record.id,
            name: self.conflict_field_name(record.row_kind, field),
            here: side("here", here),
            there: side("there", there),
        })
    }

    fn conflict_field_name(&self, kind: ConflictKind, field: &str) -> Message {
        if NAMED.contains(&field) {
            return key(format!("dialogs.syncConflicts.fieldName.{field}")).into();
        }
        let called = match kind {
            ConflictKind::Event => event_part(field).map(|part| Event::label(part, self, false)),
            ConflictKind::Task => task_field(field).map(|part| Task::label(part, self, false)),
            _ if field == "color_label" => Some(Task::label(TaskField::Color, self, false)),
            _ => None,
        };
        called.unwrap_or_else(|| words(field)).into()
    }

    /// `value` of `field` in words, or `None` where there are none for it.
    fn conflict_value(
        &self,
        field: &str,
        item: Option<&Item>,
        value: &Value,
        store: &LocalAdapter,
    ) -> cal_core::Result<Option<Slot>> {
        Ok(match field {
            "scheduled_date" | "deadline_date" => read(value).map(day_or_none),
            "scheduled_time" | "scheduled_end_time" | "deadline_time" => {
                read::<Option<_>>(value).map(|time| time.map_or_else(none, clock))
            }
            "completed_at" => read::<Option<chrono::DateTime<chrono::Utc>>>(value)
                .map(|at| at.map_or_else(none, Slot::from)),
            "all_day" => value.as_bool().map(|yes| match yes {
                true => said("value.yes").into(),
                false => said("value.no").into(),
            }),
            "name" => value.as_str().map(|name| quoted(Some(name))),
            // An edge without a zone, or with one nobody knows, is read as UTC.
            "tzid" | "end_tzid" if value.is_null() || value.is_string() => {
                let city = named_clock(value.as_str()).map_or_else(|| "UTC".into(), zone_city);
                Some(city.into())
            }
            "list_id" | "calendar_id" | "color_label" | "section_id" | "parent_id"
            | "parent_list" => match value.as_str() {
                Some(id) => name_of(store, field, id)?.map(|name| quoted(Some(&name))),
                None => value.is_null().then(none),
            },
            _ => match item {
                Some(Item::Task(task)) => task_field(field).and_then(|part| {
                    let there = patched::<Task>(task, field, value.clone()).ok()?;
                    there.text(part, self)
                }),
                Some(Item::Event(event)) => {
                    let there = patched::<Event>(event, field, value.clone()).ok();
                    there.and_then(|event| match field {
                        "start" | "end" => Some(self.edge(&event, field == "end")),
                        field => event.text(event_part(field)?, self),
                    })
                }
                _ => None,
            },
        })
    }

    /// When an event begins, or ends: a day where it lasts whole days.
    fn edge(&self, event: &Event, is_end: bool) -> Slot {
        if event.all_day {
            let days = EventDays::of(event.start, event.end, true, self.device);
            let date = if is_end { days.last } else { days.first };
            return Slot::Date { date };
        }
        let moment = if is_end { event.end } else { event.start };
        Slot::Moment { moment }
    }
}

fn card_of(key_of_it: String, record: &ConflictRecord, item: Option<&Item>) -> ConflictCard {
    let word = |word: &str| key(format!("dialogs.syncConflicts.{word}"));
    let kind = word(&format!("rowKind.{}", record.row_kind.as_str()));
    let name = match item.map(Item::name).filter(|name| !name.is_empty()) {
        Some(name) => words(name),
        // Enough of its id to tell it from another without a name.
        None => word("unnamedRow")
            .with("kind", kind.clone())
            .with("shortId", record.row_id.chars().take(8).collect::<String>()),
    };
    ConflictCard {
        key: key_of_it,
        kind: kind.into(),
        name: name.into(),
        source: word("remoteSourceLabel")
            .with("time", record.remote_timestamp)
            .with("device", record.remote_device_id.as_str())
            .into(),
        fields: Vec::new(),
    }
}

#[cfg(test)]
#[path = "conflicts_tests.rs"]
mod tests;
