//! What you set, as one record: how the stored texts read, what a change makes of them, and
//! what is stored then.
//!
//! Every setting here is the same on all your devices, so each reads what another one wrote,
//! an older or a newer Aperio among them. A text nobody can read is the default. One device
//! writes only what you changed: the later write wins, and a default that goes out would win
//! over what another device has.
//!
//! # Read as JavaScript read it
//!
//! Numbers go through `parseInt` (leading JavaScript whitespace, a sign, then ASCII digits,
//! so `12abc` is 12) and snap with `Math.round`, which rounds a half towards positive
//! infinity. The lists' own settings keep the key order a JavaScript object gives them:
//! array-index keys first in ascending order, then the rest as written, a repeated key
//! keeping its first place and its last value. Pinned by `tests/fixtures/settings.json`,
//! measured on both surfaces before the core read them.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::{Deserializer, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use crate::day_start::CarryOverDefault;
use crate::message::{key, Message};
use crate::signatures::is_js_whitespace;
use crate::task_priority::PriorityScale;

/// The countdown window when none is stored, and its bounds.
const DEFAULT_COUNTDOWN_DAYS: u32 = 3;
const MIN_COUNTDOWN_DAYS: f64 = 1.0;
const MAX_COUNTDOWN_DAYS: f64 = 30.0;
/// The visible day window's end when none is stored: the whole day.
const MINUTES_PER_DAY: u32 = 24 * 60;
/// When the day can start, as it is offered.
const DAY_START_TRIGGERS: [&str; 5] = ["00:00", "06:00", "08:00", "12:00", "app-start"];
/// By how many minutes a time field can move, as it is offered.
const TIME_STEPS: [u32; 5] = [1, 5, 10, 15, 30];
const DEFAULT_TIME_STEP: u32 = 15;
/// Every how many minutes external data is fetched and devices are synced: at least a
/// minute, at most a day.
const DEFAULT_REFRESH_MINUTES: u32 = 5;
const MAX_REFRESH_MINUTES: u32 = 24 * 60;

/// Under which key [`Settings::refresh_minutes`] is stored.
pub const REFRESH_MINUTES: &str = "sync.intervalMinutes";
const DAY_START_MIN: &str = "calendar.dayStartMin";
const DAY_END_MIN: &str = "calendar.dayEndMin";
const LIST_OVERRIDES: &str = "tasks.listOverrides";
const FINISHED_IN_CALENDAR: &str = "tasks.showCompletedInCalendar";

/// How the check-off gesture advances a task's status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum CheckoffMode {
    /// Open and completed, back and forth.
    #[default]
    Toggle,
    /// Open, in progress, completed.
    Cycle,
}

/// How the calendar's day and week views lay out events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum DayViewMode {
    #[default]
    Grid,
    List,
}

/// The language Aperio speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum LanguageChoice {
    /// The one of the device.
    #[default]
    System,
    De,
    En,
}

/// The stored texts by their keys. A key that is not in it is not stored.
pub type Stored = BTreeMap<String, String>;

/// What one list has of its own; what is absent is as for every list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct TaskListOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub cascade: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub auto_date: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts-export", ts(optional))]
    pub carry_over_default: Option<CarryOverDefault>,
}

impl TaskListOverride {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A list's own settings, with the list they belong to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TaskListOverrideEntry {
    list_id: String,
    settings: TaskListOverride,
}

/// What you set. The names are the ones the frontends' TypeScript has always used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct Settings {
    /// Whether a task and its subtasks follow each other's status.
    pub cascade_enabled: bool,
    /// Whether a task without a day gets today when you start it.
    pub auto_date: bool,
    /// Whether you are assigned a shared task whose status you change.
    pub auto_self_assign: bool,
    /// Whether tasks are drawn as large as their effort.
    pub visual_effort_sizing: bool,
    pub priority_scale: PriorityScale,
    /// Whether the day start names today's tasks without a time.
    pub remind_untimed_today: bool,
    pub remind_deadline_arrived: bool,
    pub remind_deadline_countdown: bool,
    /// 1..=30.
    pub deadline_countdown_days: u32,
    pub checkoff_mode: CheckoffMode,
    pub carry_over_default: CarryOverDefault,
    /// When the day starts: `app-start` or a time of day, one of those offered.
    pub day_start_trigger: String,
    /// What single lists have of their own, by the list.
    pub list_overrides: BTreeMap<String, TaskListOverride>,
    /// The lists whose finished tasks stay in the calendar.
    pub finished_in_calendar: BTreeSet<String>,
    pub day_view_mode: DayViewMode,
    /// The hours the calendar shows: minutes from midnight, on the half hour.
    pub day_start_min: u32,
    /// After the start.
    pub day_end_min: u32,
    /// The first day of the week, 0 for Sunday to 6.
    pub week_starts_on: u32,
    /// Whether calendar weeks are shown and said.
    pub week_numbers: bool,
    /// Whether the app opens on today and not on the day it was left on.
    pub start_on_today: bool,
    pub show_cancelled_events: bool,
    /// Whether a hidden calendar can be chosen for an appointment.
    pub show_hidden_calendar_targets: bool,
    /// Whether a hidden list can be chosen for a task.
    pub show_hidden_task_list_targets: bool,
    /// By how many minutes a time field moves.
    pub time_step_minutes: u32,
    /// Every how many minutes external data is fetched and devices are synced.
    pub refresh_minutes: u32,
    pub language: LanguageChoice,
}

/// One setting set anew. A number a field holds crosses as it is; one that is not finite
/// crosses as `null`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "set", content = "to", rename_all = "camelCase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub enum SettingChange {
    CascadeEnabled(bool),
    AutoDate(bool),
    AutoSelfAssign(bool),
    VisualEffortSizing(bool),
    PriorityScale(PriorityScale),
    RemindUntimedToday(bool),
    RemindDeadlineArrived(bool),
    RemindDeadlineCountdown(bool),
    DeadlineCountdownDays(Option<f64>),
    CheckoffMode(CheckoffMode),
    CarryOverDefault(CarryOverDefault),
    DayStartTrigger(String),
    /// What one list has of its own; nothing in it, and the list has nothing.
    #[serde(rename_all = "camelCase")]
    ListOverride {
        list_id: String,
        own: TaskListOverride,
    },
    /// Whether the finished tasks of one list stay in the calendar.
    #[serde(rename_all = "camelCase")]
    FinishedInCalendar {
        list_id: String,
        shown: bool,
    },
    DayViewMode(DayViewMode),
    /// One end of the hours shown. It stays where it is set, and takes the other one along
    /// where it reaches it.
    DayStartMin(Option<f64>),
    DayEndMin(Option<f64>),
    WeekStartsOn(u32),
    WeekNumbers(bool),
    StartOnToday(bool),
    ShowCancelledEvents(bool),
    ShowHiddenCalendarTargets(bool),
    ShowHiddenTaskListTargets(bool),
    TimeStepMinutes(u32),
    RefreshMinutes(u32),
    Language(LanguageChoice),
}

/// What the settings offer where they offer a choice. What is set now is among it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]
pub struct SettingChoices {
    pub day_start_triggers: Vec<String>,
    pub time_steps: Vec<u32>,
    /// How many days before a deadline you are reminded.
    pub countdown_days: Vec<u32>,
    pub refresh_minutes: Vec<u32>,
}

/// A list's settings in effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskListEffective {
    pub cascade: bool,
    pub auto_date: bool,
    pub carry_over_default: CarryOverDefault,
}

/// The hours shown, as they are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DayWindowMinutes {
    start_min: u32,
    end_min: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DayWindowEdge {
    Start,
    End,
}

/// The hours shown after one end was set, see [`day_window_edit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DayWindowEdited {
    start_min: u32,
    end_min: u32,
    /// The other end, where it moved to keep the window.
    moved: Option<DayWindowEdge>,
}

// ─────────────────────────────── The keys ───────────────────────────────────

/// A setting's text, as it is stored.
type Spelled = fn(&Settings) -> String;

/// Every setting: its key, and the text of what it is.
const SPELLED: [(&str, Spelled); 26] = [
    ("tasks.cascadeStatusCoupling", |s| {
        s.cascade_enabled.to_string()
    }),
    ("tasks.autoDateOnStart", |s| s.auto_date.to_string()),
    ("tasks.autoSelfAssign", |s| s.auto_self_assign.to_string()),
    ("tasks.visualEffortSizing", |s| {
        s.visual_effort_sizing.to_string()
    }),
    ("tasks.twoLevelPriority", |s| {
        (s.priority_scale == PriorityScale::Two).to_string()
    }),
    ("tasks.remindUntimedToday", |s| {
        s.remind_untimed_today.to_string()
    }),
    ("tasks.remindDeadlineArrived", |s| {
        s.remind_deadline_arrived.to_string()
    }),
    ("tasks.remindDeadlineCountdown", |s| {
        s.remind_deadline_countdown.to_string()
    }),
    ("tasks.deadlineCountdownDays", |s| {
        s.deadline_countdown_days.to_string()
    }),
    ("tasks.checkoffMode", |s| word(&s.checkoff_mode)),
    ("tasks.carryOverDefault", |s| word(&s.carry_over_default)),
    ("tasks.dayStartTrigger", |s| s.day_start_trigger.clone()),
    (LIST_OVERRIDES, |s| {
        serde_json::to_string(&s.list_overrides).unwrap_or_default()
    }),
    (FINISHED_IN_CALENDAR, |s| {
        let shown = s.finished_in_calendar.iter().map(|list| (list, true));
        serde_json::to_string(&shown.collect::<BTreeMap<_, _>>()).unwrap_or_default()
    }),
    ("calendar.dayViewMode", |s| word(&s.day_view_mode)),
    (DAY_START_MIN, |s| s.day_start_min.to_string()),
    (DAY_END_MIN, |s| s.day_end_min.to_string()),
    ("view.weekStart", |s| s.week_starts_on.to_string()),
    ("view.weekNumbers", |s| s.week_numbers.to_string()),
    ("view.startOnToday", |s| s.start_on_today.to_string()),
    ("view.showCancelledEvents", |s| {
        s.show_cancelled_events.to_string()
    }),
    ("pickers.showHiddenCalendarTargets", |s| {
        s.show_hidden_calendar_targets.to_string()
    }),
    ("pickers.showHiddenTaskListTargets", |s| {
        s.show_hidden_task_list_targets.to_string()
    }),
    ("editor.timeStepMinutes", |s| {
        s.time_step_minutes.to_string()
    }),
    (REFRESH_MINUTES, |s| s.refresh_minutes.to_string()),
    ("locale", |s| word(&s.language)),
];

/// The key of every setting.
#[cfg(any(test, feature = "test-support"))]
pub fn setting_keys() -> impl Iterator<Item = &'static str> {
    SPELLED.iter().map(|(key, _)| *key)
}

/// The one word an enumeration's value is on the wire.
fn word(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(word)) => word,
        _ => String::new(),
    }
}

// ─────────────────────────────── Reading ────────────────────────────────────

/// `parseInt(text, 10)`: leading JavaScript whitespace, an optional sign, then
/// ASCII digits; `None` where JavaScript answers `NaN`.
fn js_parse_int(text: &str) -> Option<f64> {
    let text = text.trim_start_matches(is_js_whitespace);
    let (sign, rest) = match text.as_bytes().first() {
        Some(b'-') => ("-", &text[1..]),
        Some(b'+') => ("", &text[1..]),
        _ => ("", text),
    };
    let digits = &rest[..rest.bytes().take_while(u8::is_ascii_digit).count()];
    if digits.is_empty() {
        return None;
    }
    format!("{sign}{digits}").parse().ok()
}

/// `Math.round`: the nearest integer, a half towards positive infinity.
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

fn clamp_countdown(days: f64) -> u32 {
    days.clamp(MIN_COUNTDOWN_DAYS, MAX_COUNTDOWN_DAYS) as u32
}

/// A minute snapped to the half hour and clamped to the day; `fallback` for a
/// value that is not a finite number.
fn snap_minute(value: Option<f64>, fallback: u32) -> u32 {
    match value.filter(|v| v.is_finite()) {
        Some(v) => (js_round(v / 30.0) * 30.0).clamp(0.0, f64::from(MINUTES_PER_DAY)) as u32,
        None => fallback,
    }
}

/// The member a stored carry-over spells, if it spells one.
fn carry_over_member(raw: &str) -> Option<CarryOverDefault> {
    match raw {
        "ask" => Some(CarryOverDefault::Ask),
        "today" => Some(CarryOverDefault::Today),
        "backlog" => Some(CarryOverDefault::Backlog),
        _ => None,
    }
}

/// Every how many minutes, from the stored text.
pub fn refresh_minutes(raw: Option<&str>) -> u32 {
    let minutes = raw.and_then(|raw| raw.trim().parse::<u32>().ok());
    minutes.map_or(DEFAULT_REFRESH_MINUTES, |minutes| {
        minutes.clamp(1, MAX_REFRESH_MINUTES)
    })
}

/// The stored day-start trigger as the surfaces read it: one of the offered
/// values, anything else `00:00`.
fn day_start_trigger(raw: Option<&str>) -> &'static str {
    DAY_START_TRIGGERS
        .iter()
        .copied()
        .find(|offered| Some(*offered) == raw)
        .unwrap_or("00:00")
}

/// A JSON document's top level: an object's entries in document order, a
/// repeated key keeping its first place and its last value, or anything else.
enum TopLevel {
    Object(Vec<(String, Value)>),
    Other,
}

impl<'de> Deserialize<'de> for TopLevel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(TopLevelVisitor)
    }
}

struct TopLevelVisitor;

impl<'de> Visitor<'de> for TopLevelVisitor {
    type Value = TopLevel;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any JSON value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<TopLevel, A::Error> {
        let mut entries: Vec<(String, Value)> = Vec::new();
        while let Some((key, value)) = map.next_entry::<String, Value>()? {
            match entries.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = value,
                None => entries.push((key, value)),
            }
        }
        Ok(TopLevel::Object(entries))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<TopLevel, A::Error> {
        while seq.next_element::<Value>()?.is_some() {}
        Ok(TopLevel::Other)
    }

    fn visit_bool<E>(self, _: bool) -> Result<TopLevel, E> {
        Ok(TopLevel::Other)
    }

    fn visit_i64<E>(self, _: i64) -> Result<TopLevel, E> {
        Ok(TopLevel::Other)
    }

    fn visit_u64<E>(self, _: u64) -> Result<TopLevel, E> {
        Ok(TopLevel::Other)
    }

    fn visit_f64<E>(self, _: f64) -> Result<TopLevel, E> {
        Ok(TopLevel::Other)
    }

    fn visit_str<E>(self, _: &str) -> Result<TopLevel, E> {
        Ok(TopLevel::Other)
    }

    fn visit_unit<E>(self) -> Result<TopLevel, E> {
        Ok(TopLevel::Other)
    }
}

/// A JavaScript array index: `0`, or a canonical decimal below 2³² − 1.
fn array_index(key: &str) -> Option<u32> {
    if key == "0" {
        return Some(0);
    }
    let bytes = key.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 10
        || bytes[0] == b'0'
        || !bytes.iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    key.parse::<u64>()
        .ok()
        .filter(|&n| n < 4_294_967_295)
        .and_then(|n| u32::try_from(n).ok())
}

/// The key order of a JavaScript object: array indices ascending, then the
/// rest in insertion order.
fn js_key_order(mut entries: Vec<TaskListOverrideEntry>) -> Vec<TaskListOverrideEntry> {
    entries.sort_by_key(|e| array_index(&e.list_id).map_or((1, 0), |n| (0, n)));
    entries
}

/// The stored override map, checked per list and per field: an entry that is
/// not an object, or keeps no valid field, is dropped.
fn read_list_overrides(raw: Option<&str>) -> Vec<TaskListOverrideEntry> {
    let Some(raw) = raw.filter(|r| !r.is_empty()) else {
        return Vec::new();
    };
    let Ok(TopLevel::Object(entries)) = serde_json::from_str::<TopLevel>(raw) else {
        return Vec::new();
    };
    let read: Vec<TaskListOverrideEntry> = entries
        .into_iter()
        .filter_map(|(list_id, value)| {
            let Value::Object(fields) = value else {
                return None;
            };
            let settings = TaskListOverride {
                cascade: fields.get("cascade").and_then(Value::as_bool),
                auto_date: fields.get("autoDate").and_then(Value::as_bool),
                carry_over_default: fields
                    .get("carryOverDefault")
                    .and_then(Value::as_str)
                    .and_then(carry_over_member),
            };
            (!settings.is_empty()).then_some(TaskListOverrideEntry { list_id, settings })
        })
        .collect();
    js_key_order(read)
}

/// The lists that are `true` in the stored map.
fn read_finished_in_calendar(raw: Option<&str>) -> BTreeSet<String> {
    let map = raw.and_then(|raw| serde_json::from_str::<BTreeMap<String, Value>>(raw).ok());
    let shown = map
        .into_iter()
        .flatten()
        .filter(|(_, shown)| *shown == true);
    shown.map(|(list, _)| list).collect()
}

// ─────────────────────────────── The rules ──────────────────────────────────

impl Default for Settings {
    fn default() -> Self {
        Self::read(&Stored::new())
    }
}

impl Settings {
    /// The settings from their stored texts.
    pub fn read(stored: &Stored) -> Self {
        let text = |key: &str| stored.get(key).map(String::as_str);
        let is = |key: &str, word: &str| text(key) == Some(word);
        // On, unless somebody switched it off; and the other way round.
        let on = |key: &str| !is(key, "false");
        let opted_in = |key: &str| is(key, "true");
        let number = |key: &str| text(key)?.trim().parse::<u32>().ok();
        // parseInt gives Infinity past f64's range; that is the default, not a clamped 30.
        let days = text("tasks.deadlineCountdownDays").and_then(js_parse_int);
        let hours = stored_day_window(text(DAY_START_MIN), text(DAY_END_MIN));
        let own = read_list_overrides(text(LIST_OVERRIDES)).into_iter();
        Self {
            cascade_enabled: on("tasks.cascadeStatusCoupling"),
            auto_date: on("tasks.autoDateOnStart"),
            auto_self_assign: on("tasks.autoSelfAssign"),
            visual_effort_sizing: on("tasks.visualEffortSizing"),
            priority_scale: match opted_in("tasks.twoLevelPriority") {
                true => PriorityScale::Two,
                false => PriorityScale::Three,
            },
            remind_untimed_today: on("tasks.remindUntimedToday"),
            remind_deadline_arrived: on("tasks.remindDeadlineArrived"),
            remind_deadline_countdown: on("tasks.remindDeadlineCountdown"),
            deadline_countdown_days: days
                .filter(|days| days.is_finite())
                .map_or(DEFAULT_COUNTDOWN_DAYS, clamp_countdown),
            checkoff_mode: match is("tasks.checkoffMode", "cycle") {
                true => CheckoffMode::Cycle,
                false => CheckoffMode::Toggle,
            },
            carry_over_default: text("tasks.carryOverDefault")
                .and_then(carry_over_member)
                .unwrap_or_default(),
            day_start_trigger: day_start_trigger(text("tasks.dayStartTrigger")).to_string(),
            list_overrides: own.map(|entry| (entry.list_id, entry.settings)).collect(),
            finished_in_calendar: read_finished_in_calendar(text(FINISHED_IN_CALENDAR)),
            day_view_mode: match is("calendar.dayViewMode", "list") {
                true => DayViewMode::List,
                false => DayViewMode::Grid,
            },
            day_start_min: hours.start_min,
            day_end_min: hours.end_min,
            week_starts_on: number("view.weekStart")
                .filter(|day| *day <= 6)
                .unwrap_or(1),
            week_numbers: on("view.weekNumbers"),
            start_on_today: opted_in("view.startOnToday"),
            show_cancelled_events: on("view.showCancelledEvents"),
            show_hidden_calendar_targets: on("pickers.showHiddenCalendarTargets"),
            show_hidden_task_list_targets: on("pickers.showHiddenTaskListTargets"),
            time_step_minutes: number("editor.timeStepMinutes")
                .filter(|step| TIME_STEPS.contains(step))
                .unwrap_or(DEFAULT_TIME_STEP),
            refresh_minutes: refresh_minutes(text(REFRESH_MINUTES)),
            language: match text("locale") {
                Some("de") => LanguageChoice::De,
                Some("en") => LanguageChoice::En,
                _ => LanguageChoice::System,
            },
        }
    }

    /// The settings after `change`. One that cannot be set so stays as it is.
    pub fn with(mut self, change: &SettingChange) -> Self {
        use SettingChange as C;
        match change {
            C::CascadeEnabled(on) => self.cascade_enabled = *on,
            C::AutoDate(on) => self.auto_date = *on,
            C::AutoSelfAssign(on) => self.auto_self_assign = *on,
            C::VisualEffortSizing(on) => self.visual_effort_sizing = *on,
            C::PriorityScale(scale) => self.priority_scale = *scale,
            C::RemindUntimedToday(on) => self.remind_untimed_today = *on,
            C::RemindDeadlineArrived(on) => self.remind_deadline_arrived = *on,
            C::RemindDeadlineCountdown(on) => self.remind_deadline_countdown = *on,
            C::DeadlineCountdownDays(days) => {
                self.deadline_countdown_days = countdown_days_to_store(*days);
            }
            C::CheckoffMode(mode) => self.checkoff_mode = *mode,
            C::CarryOverDefault(what) => self.carry_over_default = *what,
            C::DayStartTrigger(when) => {
                self.day_start_trigger = day_start_trigger(Some(when)).to_string();
            }
            C::ListOverride { list_id, own } => {
                match own.is_empty() {
                    true => self.list_overrides.remove(list_id),
                    false => self.list_overrides.insert(list_id.clone(), *own),
                };
            }
            C::FinishedInCalendar { list_id, shown } => {
                match shown {
                    true => self.finished_in_calendar.insert(list_id.clone()),
                    false => self.finished_in_calendar.remove(list_id),
                };
            }
            C::DayViewMode(mode) => self.day_view_mode = *mode,
            C::DayStartMin(_) | C::DayEndMin(_) => {
                let hours = self.hours_after(change);
                self.day_start_min = hours.start_min;
                self.day_end_min = hours.end_min;
            }
            C::WeekStartsOn(day) if *day <= 6 => self.week_starts_on = *day,
            C::WeekNumbers(on) => self.week_numbers = *on,
            C::StartOnToday(on) => self.start_on_today = *on,
            C::ShowCancelledEvents(on) => self.show_cancelled_events = *on,
            C::ShowHiddenCalendarTargets(on) => self.show_hidden_calendar_targets = *on,
            C::ShowHiddenTaskListTargets(on) => self.show_hidden_task_list_targets = *on,
            C::TimeStepMinutes(step) if TIME_STEPS.contains(step) => self.time_step_minutes = *step,
            C::RefreshMinutes(minutes) => {
                self.refresh_minutes = (*minutes).clamp(1, MAX_REFRESH_MINUTES);
            }
            C::Language(language) => self.language = *language,
            C::WeekStartsOn(_) | C::TimeStepMinutes(_) => {}
        }
        self
    }

    /// The hours shown after `change`, which sets one end of them.
    fn hours_after(&self, change: &SettingChange) -> DayWindowEdited {
        let (edge, value) = match change {
            SettingChange::DayStartMin(value) => (DayWindowEdge::Start, *value),
            SettingChange::DayEndMin(value) => (DayWindowEdge::End, *value),
            _ => (DayWindowEdge::Start, None),
        };
        let now = |minute: u32| Some(f64::from(minute));
        day_window_edit(now(self.day_start_min), now(self.day_end_min), edge, value)
    }

    /// What is to be said about `change` beside itself: where the other end of the hours
    /// shown went, when the one set took it along.
    pub fn besides(&self, change: &SettingChange) -> Message {
        let hours = self.hours_after(change);
        let (what, minute) = match hours.moved {
            None => return Message::default(),
            Some(DayWindowEdge::Start) => ("startAdjusted", hours.start_min),
            Some(DayWindowEdge::End) => ("endAdjusted", hours.end_min),
        };
        // The end of a day is 24:00, which is no time of the clock.
        let time = format!("{:02}:{:02}", minute / 60, minute % 60);
        key(format!("dialogs.settings.calendars.dayWindow.{what}"))
            .with("time", time)
            .into()
    }

    /// What is in effect for the tasks of `list_id`.
    pub fn of_list(&self, list_id: &str) -> TaskListEffective {
        let own = self.list_overrides.get(list_id);
        let own = own.copied().unwrap_or_default();
        TaskListEffective {
            cascade: own.cascade.unwrap_or(self.cascade_enabled),
            auto_date: own.auto_date.unwrap_or(self.auto_date),
            carry_over_default: own.carry_over_default.unwrap_or(self.carry_over_default),
        }
    }
}

/// What to store for `change`, each text with its key, in the order to write them; nothing
/// for a setting that is so already.
pub fn writes(stored: &Stored, change: &SettingChange) -> Vec<(&'static str, String)> {
    let text = |key: &str| stored.get(key).map(String::as_str);
    let now = Settings::read(stored);
    let then = now.clone().with(change);
    match change {
        SettingChange::DayStartMin(_) | SettingChange::DayEndMin(_) => day_window_writes(
            text(DAY_START_MIN),
            text(DAY_END_MIN),
            Some(f64::from(then.day_start_min)),
            Some(f64::from(then.day_end_min)),
        ),
        _ if now == then => Vec::new(),
        SettingChange::ListOverride { list_id, own } => {
            let entries = read_list_overrides(text(LIST_OVERRIDES));
            let entries = with_list_override(entries, list_id, *own);
            vec![(LIST_OVERRIDES, stored_overrides(&entries))]
        }
        _ => {
            let texts = SPELLED
                .iter()
                .map(|(key, text)| (*key, text(&now), text(&then)));
            texts
                .filter(|(_, was, is)| was != is)
                .map(|(key, _, is)| (key, is))
                .collect()
        }
    }
}

pub fn setting_choices(now: &Settings) -> SettingChoices {
    let with = |offered: &[u32], now: u32| {
        let mut choices = offered.to_vec();
        if !choices.contains(&now) {
            choices.push(now);
            choices.sort_unstable();
        }
        choices
    };
    SettingChoices {
        day_start_triggers: DAY_START_TRIGGERS.map(str::to_string).to_vec(),
        time_steps: TIME_STEPS.to_vec(),
        countdown_days: with(&[1, 2, 3, 5, 7, 14], now.deadline_countdown_days),
        refresh_minutes: with(&[1, 5, 15, 30, 60, 240], now.refresh_minutes),
    }
}

/// The lists' own settings as their JSON, in the order of `entries`.
fn stored_overrides(entries: &[TaskListOverrideEntry]) -> String {
    struct InOrder<'a>(&'a [TaskListOverrideEntry]);
    impl Serialize for InOrder<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.collect_map(self.0.iter().map(|entry| (&entry.list_id, &entry.settings)))
        }
    }
    serde_json::to_string(&InOrder(entries)).unwrap_or_default()
}

/// The countdown window as it is stored: rounded, clamped to 1..=30, and the
/// default for a number that is not finite.
fn countdown_days_to_store(value: Option<f64>) -> u32 {
    value
        .filter(|v| v.is_finite())
        .map_or(DEFAULT_COUNTDOWN_DAYS, |v| clamp_countdown(js_round(v)))
}

/// The visible day window as it is stored: each edge snapped to the half hour
/// and clamped to the day, and the whole day when the start is not before the
/// end.
fn day_window_to_store(start_min: Option<f64>, end_min: Option<f64>) -> DayWindowMinutes {
    let start = snap_minute(start_min, 0);
    let end = snap_minute(end_min, MINUTES_PER_DAY);
    if start >= end {
        DayWindowMinutes {
            start_min: 0,
            end_min: MINUTES_PER_DAY,
        }
    } else {
        DayWindowMinutes {
            start_min: start,
            end_min: end,
        }
    }
}

/// The visible day window two stored texts read as (`None`: not stored).
fn stored_day_window(start: Option<&str>, end: Option<&str>) -> DayWindowMinutes {
    day_window_to_store(
        start.map_or(Some(0.0), js_parse_int),
        end.map_or(Some(f64::from(MINUTES_PER_DAY)), js_parse_int),
    )
}

/// What to store when the hours shown become `start_min`..`end_min`, against the texts their
/// two keys hold, in the order to write them.
///
/// A key is written when its value moves, or when its stored text spells something else than
/// its value: a pair merged key by key from two devices' edits, out of order, reads as the
/// whole day and would go on doing so. The end that widens the window goes first, so while
/// the other one is not yet written the pair still reads as a window; a host stops at a
/// write that fails.
fn day_window_writes(
    stored_start: Option<&str>,
    stored_end: Option<&str>,
    start_min: Option<f64>,
    end_min: Option<f64>,
) -> Vec<(&'static str, String)> {
    let read = stored_day_window(stored_start, stored_end);
    let window = day_window_to_store(start_min, end_min);
    let write = |key, stored: Option<&str>, read: u32, value: u32| {
        let text = value.to_string();
        let due = stored.map_or(value != read, |stored| stored != text);
        due.then_some((key, text))
    };
    let start = write(
        DAY_START_MIN,
        stored_start,
        read.start_min,
        window.start_min,
    );
    let end = write(DAY_END_MIN, stored_end, read.end_min, window.end_min);
    let (first, second) = if window.start_min < read.end_min {
        (start, end)
    } else {
        (end, start)
    };
    first.into_iter().chain(second).collect()
}

/// The visible day window after `edge` was set to `value`, from the window
/// `start_min`..`end_min` (read as `day_window_to_store` stores it).
///
/// The value just chosen stays. A start set onto or past the end moves the end
/// half an hour after it (at most to 24:00), and an end set onto or before the
/// start moves the start half an hour before it (at least to 00:00), so the
/// window never falls back to the whole day under the user's hands. The start
/// stops at 23:30 and the end at 00:30, the last values a window can have. A
/// value that is not a number leaves the window as it was.
fn day_window_edit(
    start_min: Option<f64>,
    end_min: Option<f64>,
    edge: DayWindowEdge,
    value: Option<f64>,
) -> DayWindowEdited {
    const HALF_HOUR: u32 = 30;
    let window = day_window_to_store(start_min, end_min);
    let (start, end, moved) = match edge {
        DayWindowEdge::Start => {
            let start = snap_minute(value, window.start_min).min(MINUTES_PER_DAY - HALF_HOUR);
            if start >= window.end_min {
                let end = (start + HALF_HOUR).min(MINUTES_PER_DAY);
                (start, end, Some(DayWindowEdge::End))
            } else {
                (start, window.end_min, None)
            }
        }
        DayWindowEdge::End => {
            let end = snap_minute(value, window.end_min).max(HALF_HOUR);
            if end <= window.start_min {
                let start = end.saturating_sub(HALF_HOUR);
                (start, end, Some(DayWindowEdge::Start))
            } else {
                (window.start_min, end, None)
            }
        }
    };
    DayWindowEdited {
        start_min: start,
        end_min: end,
        moved,
    }
}

/// The override map with `list_id` set to `settings`: an existing list keeps
/// its place, a new one joins in JavaScript key order, and an empty override
/// clears the list.
fn with_list_override(
    mut entries: Vec<TaskListOverrideEntry>,
    list_id: &str,
    settings: TaskListOverride,
) -> Vec<TaskListOverrideEntry> {
    let at = entries.iter().position(|e| e.list_id == list_id);
    match (settings.is_empty(), at) {
        (true, Some(i)) => {
            entries.remove(i);
        }
        (true, None) => {}
        (false, Some(i)) => entries[i].settings = settings,
        (false, None) => entries.push(TaskListOverrideEntry {
            list_id: list_id.to_string(),
            settings,
        }),
    }
    js_key_order(entries)
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
