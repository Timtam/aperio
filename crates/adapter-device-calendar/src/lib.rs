//! Device-local calendar + reminders adapter.
//!
//! Unlike the network adapters, this one owns no protocol code: it reads and
//! writes the **device's own** calendar and reminder stores — iOS EventKit
//! (`EKEvent` / `EKReminder`) and Android `CalendarProvider`. Because
//! those native APIs are only reachable from Swift/Kotlin, the adapter holds a
//! [`DeviceCalendarProvider`] — a small, synchronous, JSON-in/JSON-out seam the
//! mobile layer (`cal-ffi`) backs with a UniFFI foreign trait whose Swift/Kotlin
//! implementations call the OS. The adapter itself is platform-agnostic Rust: it
//! maps the `cal_core` trait surface onto the provider and hands the parsed
//! domain objects back to the host.
//!
//! It is therefore **mobile-only** by construction — there is no desktop EventKit
//! — and is wired up in `aperio-host` over the provider the phone hands in,
//! never loaded through the plugin manager. Its account is **device-local**: the
//! host never writes its `account.*` rows to the sync log, so it stays on the one
//! device that created it.
//!
//! See `DESIGN.md` §6 ("Lokale Kalender") and the mobile device-calendar plan.

/// This adapter's manifest, embedded from the crate's own directory.
///
/// The adapter is linked in rather than loaded (see
/// `host_core::builtin_adapters`), but it is DESCRIBED like every other
/// adapter, and the host reads that description through this const rather than
/// reaching into this crate's directory. Bytes, not a parsed `PluginManifest`
/// (DESIGN.md section 20).
pub const MANIFEST: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/plugin.json"));

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use cal_core::os_access::{settled_by_grant, OsAccess};
use cal_core::task_diff::{same_but_for_the_end, same_rule};
use cal_core::{
    recurrence_needs_extras, rrule_to_task_recurrence, Calendar, CalendarFeature, CalendarZones,
    ContainerColor, DateRange, Error, ErrorClass, Event, EventRecurrence, FreeBusy, ItemRef,
    NewEvent, NewTask, RecurrenceEnd, RecurrenceFrequency, Result, Task, TaskList, TaskPriority,
    TaskRecurrence, TaskStatus, TasksFeature, WriteRefusal,
};
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Serialize};

/// Synchronous bridge to the native device calendar/reminder store.
///
/// One method per operation the adapter needs. Containers and items cross the
/// boundary as JSON strings in the `cal_core` wire shape (the cal-ffi idiom):
/// the native side maps `EKEvent`/`EKReminder` → `Event`/`Task` JSON, and this
/// adapter only parses. Errors surface as [`cal_core::Error`] so the host treats
/// a device failure exactly like any other adapter's.
///
/// The boundary is **synchronous** on purpose: it mirrors `cal-ffi`'s
/// `KeychainBridge`, and the native side handles any internal async (EventKit
/// completion handlers) before returning. The host already runs the async
/// adapter methods on a worker via `block_on`, and device reads ride the SWR
/// cache rather than the render path, so a blocking native call is fine.
pub trait DeviceCalendarProvider: Send + Sync {
    /// Request OS permission for the selected entity types. Returns `true` iff
    /// access was granted. Drives the add-account "grant access" step.
    fn request_access(&self, events: bool, reminders: bool) -> Result<bool>;
    /// Whether this platform exposes a reminders/tasks store (iOS yes, Android
    /// no). The host offers the account's task surface only when it is.
    fn supports_reminders(&self) -> bool;
    /// The OS's access state right now, without asking anyone: JSON
    /// `{"events": token, "reminders": token | null}` in the platform's own
    /// words, and on iOS `"granted_this_run": {"events": bool, "reminders":
    /// bool}`, the entities a request answered "granted" in this run.
    /// [`device_access`] reads it; the rule about what to do with it is
    /// `cal_core::os_access`, not the platform's.
    fn access_status(&self) -> String;

    /// JSON `Vec<Calendar>`.
    fn list_calendars(&self) -> Result<String>;
    /// JSON `Vec<Event>` for `calendar_id` within `[start, end]` (RFC 3339).
    fn get_events(&self, calendar_id: &str, start: &str, end: &str) -> Result<String>;
    /// `event_json` is a `NewEvent`; returns the created `Event` as JSON.
    fn create_event(&self, calendar_id: &str, event_json: &str) -> Result<String>;
    /// `event_json` is an `Event`; returns the updated `Event` as JSON.
    fn update_event(&self, event_json: &str) -> Result<String>;
    fn delete_event(&self, event_id: &str) -> Result<()>;

    /// JSON `Vec<TaskList>` (the device's reminder lists).
    fn list_reminder_lists(&self) -> Result<String>;
    /// JSON `Vec<Task>` for one reminder list.
    fn get_reminders(&self, list_id: &str) -> Result<String>;
    /// `task_json` is a `NewTask`; returns the created `Task` as JSON.
    fn create_reminder(&self, list_id: &str, task_json: &str) -> Result<String>;
    /// `task_json` is a `Task`; returns the updated `Task` as JSON.
    fn update_reminder(&self, task_json: &str) -> Result<String>;
    fn delete_reminder(&self, task_id: &str) -> Result<()>;
}

/// The device-local calendar + reminders adapter.
pub struct DeviceAdapter {
    provider: Arc<dyn DeviceCalendarProvider>,
    /// The zone names the platform listed last (P2), for the spelling a create
    /// sends ([`PlatformZones::spelling`]). Read from every calendar listing;
    /// a create before the first one in this run asks the bridge for a listing.
    zones: Mutex<Option<Arc<PlatformZones>>>,
}

impl DeviceAdapter {
    /// Build an adapter over a native provider.
    pub fn new(provider: Arc<dyn DeviceCalendarProvider>) -> Self {
        Self {
            provider,
            zones: Mutex::new(None),
        }
    }

    /// Run the native permission prompt for the selected entity types.
    pub fn request_access(&self, events: bool, reminders: bool) -> Result<bool> {
        self.provider.request_access(events, reminders)
    }

    /// Keeps the zone names of the first row in a listing that names them,
    /// for the creates that follow (P2), and returns them. A listing without
    /// them leaves what was kept: an older bridge says nothing new.
    fn remember_zones(&self, devices: &[DeviceCalendar]) -> Option<Arc<PlatformZones>> {
        let names = devices.iter().find_map(|d| d.zone_names.clone())?;
        let zones = Arc::new(PlatformZones::new(names));
        *self.zones.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&zones));
        Some(zones)
    }

    /// The zone names the platform lists, for the spelling of a create and of
    /// a zone an update names anew (P2, 2f): those the last listing named,
    /// or, before any listing in this run, those of a listing asked for now.
    /// `None` where the bridge names none or the listing fails; the write
    /// then spells as tzdata does ([`sent_name`]).
    fn platform_zones(&self) -> Option<Arc<PlatformZones>> {
        if let Some(zones) = self.zones.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return Some(zones);
        }
        let json = self.provider.list_calendars().ok()?;
        let devices: Vec<DeviceCalendar> = parse(&json).ok()?;
        self.remember_zones(&devices)
    }

    /// Refuse unless the OS grants full access to `store` right now.
    ///
    /// Asked before every call, because without it the native store does not
    /// fail, it shows nothing: an empty catalog that read as "still loading",
    /// a delete of an event it cannot see that reported success, and under
    /// "add events only" one virtual calendar that would have replaced the
    /// real ones in the cache. Only full access passes (decision 171); every
    /// other state is the same refusal, naming the store and the state.
    fn require(&self, store: Store) -> Result<()> {
        let (calendar, tasks) = device_access(self.provider.as_ref());
        let (state, name) = match store {
            Store::Calendars => (calendar, "calendars"),
            Store::Reminders => (tasks.unwrap_or(OsAccess::Undetermined), "reminders"),
        };
        if state == OsAccess::Full {
            Ok(())
        } else {
            Err(Error::access_not_granted(format!("{name}: {state:?}")))
        }
    }
}

/// Which of the device's stores a call reads or writes.
#[derive(Clone, Copy)]
enum Store {
    Calendars,
    Reminders,
}

/// The platform's own words for an access state, in the core's.
///
/// iOS: EventKit's `EKAuthorizationStatus` (`full_access` also stands for the
/// pre-17 `authorized`). Android: the runtime permission plus Aperio's own
/// record of having asked on the device (decision 172) — `not_determined`
/// without the record is [`OsAccess::NotAsked`], `not_granted` after asking
/// is [`OsAccess::Undetermined`] (a refusal, or a dialog Android will not
/// show again). Anything else, a state a newer OS invents, is undetermined
/// too: never a reason to ask.
pub fn map_access_token(token: &str) -> OsAccess {
    match token {
        "full_access" | "granted" => OsAccess::Full,
        "write_only" => OsAccess::WriteOnly,
        "not_determined" => OsAccess::NotAsked,
        "denied" => OsAccess::Denied,
        "restricted" => OsAccess::Restricted,
        _ => OsAccess::Undetermined,
    }
}

#[derive(Deserialize)]
struct AccessStatusWire {
    events: String,
    #[serde(default)]
    reminders: Option<String>,
    /// iOS only: Android's status is read fresh from the permission itself
    /// and has no stale state to settle.
    #[serde(default)]
    granted_this_run: GrantedThisRun,
}

#[derive(Deserialize, Default)]
struct GrantedThisRun {
    #[serde(default)]
    events: bool,
    #[serde(default)]
    reminders: bool,
}

/// The device's access as the core goes by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceAccess {
    pub calendar: OsAccess,
    /// `None` where the platform has no reminders store.
    pub tasks: Option<OsAccess>,
    /// The OS stated "never asked" for the calendars although it granted them
    /// in this run, and the grant settled it (`os_access::settled_by_grant`).
    pub calendar_by_grant: bool,
    /// The same for the reminders.
    pub tasks_by_grant: bool,
}

impl DeviceAccess {
    /// The entities a grant settled, in the words a log line uses.
    pub fn settled_by_grant(&self) -> Vec<&'static str> {
        [
            (self.calendar_by_grant, "calendars"),
            (self.tasks_by_grant, "reminders"),
        ]
        .into_iter()
        .filter_map(|(settled, name)| settled.then_some(name))
        .collect()
    }
}

/// The calendars' and the reminders' access, as the core reads it. Reminders
/// are `None` where the platform has no store for them; a status the native
/// side could not put into words reads as undetermined.
pub fn device_access(provider: &dyn DeviceCalendarProvider) -> (OsAccess, Option<OsAccess>) {
    let DeviceAccess {
        calendar, tasks, ..
    } = read_device_access(provider);
    (calendar, tasks)
}

/// [`device_access`], with what a grant in this run settled.
///
/// One read of the native status for everything: two reads could straddle a
/// change and disagree.
pub fn read_device_access(provider: &dyn DeviceCalendarProvider) -> DeviceAccess {
    let raw = provider.access_status();
    let Ok(wire) = serde_json::from_str::<AccessStatusWire>(&raw) else {
        return DeviceAccess {
            calendar: OsAccess::Undetermined,
            tasks: provider
                .supports_reminders()
                .then_some(OsAccess::Undetermined),
            calendar_by_grant: false,
            tasks_by_grant: false,
        };
    };
    let stated_calendar = map_access_token(&wire.events);
    let calendar = settled_by_grant(stated_calendar, wire.granted_this_run.events);
    let stated_tasks = provider.supports_reminders().then(|| {
        wire.reminders
            .as_deref()
            .map_or(OsAccess::Undetermined, map_access_token)
    });
    let tasks =
        stated_tasks.map(|stated| settled_by_grant(stated, wire.granted_this_run.reminders));
    DeviceAccess {
        calendar,
        tasks,
        calendar_by_grant: calendar != stated_calendar,
        tasks_by_grant: tasks != stated_tasks,
    }
}

fn parse<T: serde::de::DeserializeOwned>(json: &str) -> Result<T> {
    serde_json::from_str(json).map_err(|e| Error::internal(format!("device adapter json: {e}")))
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| Error::internal(format!("device adapter json: {e}")))
}

// ── Native intermediate shapes ──────────────────────────────────────────────
//
// The native side (Swift EventKit / Kotlin CalendarProvider) emits these
// SMALL, EventKit-shaped objects rather than the full `cal_core` `Calendar` /
// `Event` (16+ fields, nested colour/recurrence/reminder types, RFC-3339
// instants). The shape-correctness then lives in this (unit-tested) Rust
// mapping, not the un-typed native bridge — only the handful of fields EventKit
// natively provides cross the boundary; the adapter fills the rest with the
// "local-/read-only-source" defaults. An event's zones cross as the platform
// names them, raw; the rule that reads them (`cal_core::read_edge_zones`) runs
// here, never in Swift or Kotlin (DESIGN-event-time-zone.md, 3e).

/// One device calendar as the native side reports it.
#[derive(Debug, Clone, Deserialize)]
struct DeviceCalendar {
    id: String,
    name: String,
    #[serde(default)]
    read_only: bool,
    /// `#RRGGBB`, when the platform exposes a per-calendar colour.
    #[serde(default)]
    color_hex: Option<String>,
    /// Whether the platform keeps a zone of its own at an event's end
    /// (DESIGN-event-time-zone.md, T8): Android's `EVENT_END_TIMEZONE` yes,
    /// EventKit, which keeps one zone per event, no. Each bridge says it for
    /// itself, as iPhone and Android share one manifest. Absent reads as no,
    /// the direction that refuses rather than drops.
    #[serde(default)]
    end_zone: bool,
    /// The zone names the platform can keep an event in, exactly as it spells
    /// them (DESIGN-event-time-zone.md, P2): Foundation's
    /// `TimeZone.knownTimeZoneIdentifiers` on the iPhone, Java's
    /// `TimeZone.getAvailableIDs()` on Android. The same list on every row.
    /// Absent, the calendar reads as keeping every zone, as before the bridges
    /// said it.
    #[serde(default)]
    zone_names: Option<Vec<String>>,
}

/// The zone names a phone's platform can keep an event in, as its bridge
/// lists them on a calendar row (P2). The platform's own tzdata can be older
/// or newer than Aperio's, and its spelling of a zone another (`Europe/Kiev`
/// for `Europe/Kyiv`), so a zone counts as kept where the platform lists any
/// name for it, and a create sends that name, as does an update for a zone
/// it names anew (2f).
#[derive(Debug, Clone, PartialEq, Eq)]
struct PlatformZones {
    /// Each name as the platform spells it, sorted, once.
    names: Vec<String>,
}

impl PlatformZones {
    fn new(mut names: Vec<String>) -> Self {
        names.sort();
        names.dedup();
        Self { names }
    }

    fn listed(&self, name: &str) -> Option<&str> {
        self.names
            .binary_search_by(|listed| listed.as_str().cmp(name))
            .ok()
            .map(|at| self.names[at].as_str())
    }

    /// The zones an event here can keep ([`Calendar::time_zones`]): every
    /// listed name that names a zone, canonical and sorted. The UTC names and
    /// the names tzdata does not know name none ([`cal_core::series_clock_zone`],
    /// T2), which [`CalendarZones::stores`] is never asked about. A zone the
    /// platform knows only under another name counts, as a create sends that
    /// name ([`Self::spelling`]); an update sends a zone it names anew that
    /// way (2f), and a read zone as read (3a).
    fn kept(&self) -> CalendarZones {
        let mut zones: Vec<String> = self
            .names
            .iter()
            .filter_map(|name| cal_core::series_clock_zone(Some(name.as_str())))
            .filter_map(cal_core::canonical_zone)
            .map(str::to_string)
            .collect();
        zones.sort();
        zones.dedup();
        CalendarZones::Only(zones)
    }

    /// The name a write hands the platform for the zone `name` names: `name`
    /// itself where the platform lists it; otherwise a listed name for the
    /// same zone, the canonical name first, then tzdata's spelling of `name`,
    /// then the first in sorted order (`Europe/Kiev` for `Europe/Kyiv` on a
    /// platform with older tzdata). `None` where the platform lists no name
    /// for the zone.
    fn spelling<'a>(&'a self, name: &str) -> Option<&'a str> {
        if let Some(listed) = self.listed(name) {
            return Some(listed);
        }
        let zone = cal_core::canonical_zone(name)?;
        self.listed(zone)
            .or_else(|| cal_core::tzdata_spelling(name).and_then(|spelled| self.listed(spelled)))
            .or_else(|| {
                self.names
                    .iter()
                    .find(|listed| cal_core::canonical_zone(listed) == Some(zone))
                    .map(String::as_str)
            })
    }
}

/// The name a create, or an update for a zone it names anew, sends for `name`
/// (a zone [`zone_to_write`] gave): the platform's spelling where its list is
/// known and names the zone ([`PlatformZones::spelling`]), else tzdata's
/// spelling where tzdata knows the name (a link stays a link), else the name
/// as it is, and the platform decides (F3).
fn sent_name(zones: Option<&PlatformZones>, name: &str) -> String {
    zones
        .and_then(|zones| zones.spelling(name))
        .or_else(|| cal_core::tzdata_spelling(name))
        .unwrap_or(name)
        .to_string()
}

/// One device event (an already-expanded occurrence within the queried window —
/// EventKit's predicate fetch returns concrete occurrences, so the adapter
/// treats each as standalone, `recurrence: None`). Each occurrence therefore
/// reads its zones as a single does (decision F1 names this exception). The id
/// names the occurrence, and a write reaches that one alone.
#[derive(Debug, Clone, Deserialize)]
struct DeviceEvent {
    id: String,
    calendar_id: String,
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    location: Option<String>,
    /// RFC-3339 instants; of an all-day event, midnights of this device.
    start: String,
    end: String,
    #[serde(default)]
    all_day: bool,
    /// EventKit `creationDate` / `lastModifiedDate` (RFC-3339), when present —
    /// otherwise the adapter falls back to `start`.
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
    /// The zone the platform stores the event in, as it names it: EventKit's
    /// `timeZone.identifier` (absent for a floating event), Android's
    /// `EVENT_TIMEZONE`. Absent, null and blank are no zone.
    #[serde(default)]
    tzid: Option<String>,
    /// Android's `EVENT_END_TIMEZONE`; EventKit keeps one zone per event and
    /// never sends it. Absent, null or blank, the end has the start's zone.
    #[serde(default)]
    end_tzid: Option<String>,
}

fn parse_instant(s: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|e| Error::internal(format!("device adapter: bad instant {s:?}: {e}")))
}

fn map_calendar(d: DeviceCalendar) -> Calendar {
    let time_zones = d
        .zone_names
        .map(|names| PlatformZones::new(names).kept())
        .unwrap_or_default();
    Calendar {
        id: d.id,
        name: d.name,
        // The colour rides the row natively (the device store owns it); it never
        // round-trips to a remote, so no host-local override is needed.
        color: d.color_hex.map(ContainerColor::native),
        color_label: None,
        read_only: d.read_only,
        default_sound: None,
        supports_scheduling: false,
        supports_event_color: false,
        always_notifies_attendees: false,
        invitations_reply_only: false,
        stores_occurrence_exceptions: false,
        notifier_name: None,
        invites_by_file: false,
        invitation_import: Default::default(),
        // The device calendar reads no UID at all: nothing could be found by it.
        keeps_uid: false,
        // A zone per event on both platforms (3e), from the zones the platform
        // lists (P2), so that the editors refuse one it does not know (E4)
        // instead of the platform dropping it (F3). A bridge that lists none
        // keeps every zone, as before.
        time_zones,
        end_zone: d.end_zone,
        // Every device occurrence reads as a standalone single (F1, 3e) and
        // nothing here repeats (P1), so no zone of a changed occurrence is
        // declared.
        occurrence_zone: false,
        // Nothing proves a device row's zone removed (A1, H3): an update that
        // sends none leaves the platform's.
        clears_zone: false,
        organized_by_account: false,
    }
}

fn map_event(d: DeviceEvent) -> Result<Event> {
    let start = parse_instant(&d.start)?;
    let end = parse_instant(&d.end)?;
    let created_at = match &d.created_at {
        Some(s) => parse_instant(s)?,
        None => start,
    };
    let updated_at = match &d.updated_at {
        Some(s) => parse_instant(s)?,
        None => created_at,
    };
    // The core's one rule for plain names (T3): blank and the UTC names are
    // none, every other name stays as the platform wrote it, a missing end has
    // the start's zone, and an all-day event has none (Android stores `UTC`
    // there). No version tag crosses the bridge (`etag: None` below), so the
    // host never proves a field kept or a zone removed (106, D1): a write
    // sends every field, and a zone it does not know is left alone (3e, A1).
    let (tzid, end_tzid) =
        cal_core::read_edge_zones(d.tzid.as_deref(), d.end_tzid.as_deref(), d.all_day);
    let (tzid, end_tzid) = (tzid.map(str::to_string), end_tzid.map(str::to_string));
    Ok(Event {
        original_left_in: None,
        keep_attendees: false,
        keep_fields: Vec::new(),
        clear_attendees: false,
        clear_recurrence: false,
        clear_zone: false,
        clear_end_zone: false,
        zone_changed: false,
        end_zone_changed: false,
        pending: None,
        was: None,
        zones_read_only: false,
        organized_elsewhere: false,
        id: d.id,
        calendar_id: d.calendar_id,
        title: d.title,
        description: d.description,
        location: d.location,
        start,
        end,
        all_day: d.all_day,
        recurrence: None,
        tzid,
        end_tzid,
        color_label: None,
        color_hex: None,
        reminders: Vec::new(),
        sound: None,
        attendees: Vec::new(),
        send_invitations: false,
        truncate_tail_overrides: false,
        accepts_exception_loss: false,
        occurrence_shift_minutes: None,
        deletions_not_restored: Vec::new(),
        deletions_left: Vec::new(),
        last_look_error: None,
        created_at,
        updated_at,
        etag: None,
        organizer: None,
        attendee_responses: Vec::new(),
        // The native bridge doesn't surface EKEventStatus/Android STATUS yet,
        // and device-calendar events are OS-notified (Aperio never schedules
        // their reminders), so cancellation is moot here for now.
        cancelled: false,
        scheduling_silenced: false,
        invites_by_file: false,
        ical_uid: None,
    })
}

/// One device reminder list (iOS Reminders list = `EKCalendar` of reminder
/// type) as the native side reports it.
#[derive(Debug, Clone, Deserialize)]
struct DeviceReminderList {
    id: String,
    name: String,
    #[serde(default)]
    read_only: bool,
    #[serde(default)]
    color_hex: Option<String>,
}

/// One device reminder (`EKReminder`). Its due date maps to Aperio's
/// `scheduled_date` (iOS reminders are scheduled tasks, not deadlines).
#[derive(Debug, Clone, Deserialize)]
struct DeviceReminder {
    id: String,
    list_id: String,
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    completed: bool,
    /// EventKit `EKReminder.priority`: 0 = unset, 1-4 high, 5 medium, 6-9 low
    /// (RFC 5545).
    #[serde(default)]
    priority: u8,
    /// Due date `YYYY-MM-DD` (+ optional `HH:MM:SS` when the reminder has a time).
    #[serde(default)]
    due_date: Option<String>,
    #[serde(default)]
    due_time: Option<String>,
    /// RFC-3339 instants.
    #[serde(default)]
    completed_at: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
    /// Another one after every change, where the platform says so.
    #[serde(default)]
    version: Option<String>,
    /// The reminder's RFC-5545 RRULE body (no `RRULE:` prefix), when EventKit
    /// reports a recurrence rule. Parsed to a structured `TaskRecurrence` so
    /// Aperio can offer a scoped delete; `None` for a one-off reminder.
    #[serde(default)]
    recurrence: Option<String>,
}

fn parse_date(s: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|e| Error::internal(format!("device adapter: bad date {s:?}: {e}")))
}

fn parse_time(s: &str) -> Result<NaiveTime> {
    NaiveTime::parse_from_str(s, "%H:%M:%S")
        .map_err(|e| Error::internal(format!("device adapter: bad time {s:?}: {e}")))
}

/// The deterministic last-resort timestamp when the native side reports none —
/// the Unix epoch. In practice the bridge always sends `created_at`
/// (`creationDate ?? Date()`), so this is purely defensive.
fn epoch() -> DateTime<Utc> {
    DateTime::from_timestamp(0, 0).expect("unix epoch is valid")
}

fn map_priority(raw: u8) -> TaskPriority {
    match raw {
        1..=4 => TaskPriority::High,
        6..=9 => TaskPriority::Low,
        // 5 = medium; 0 = unset, treated as the neutral medium.
        _ => TaskPriority::Medium,
    }
}

fn map_reminder_list(d: DeviceReminderList) -> TaskList {
    TaskList {
        id: d.id,
        name: d.name,
        color: d.color_hex.map(ContainerColor::native),
        color_label: None,
        default_sound: None,
        embedded_in_calendar: None,
        parent_id: None,
        read_only: d.read_only,
    }
}

fn map_reminder(d: DeviceReminder) -> Result<Task> {
    let status = if d.completed {
        TaskStatus::Completed
    } else {
        TaskStatus::Open
    };
    let scheduled_date = d.due_date.as_deref().map(parse_date).transpose()?;
    // A time without a date is meaningless (and the DB CHECK forbids it) — drop it.
    let scheduled_time = match scheduled_date {
        Some(_) => d.due_time.as_deref().map(parse_time).transpose()?,
        None => None,
    };
    let completed_at = d.completed_at.as_deref().map(parse_instant).transpose()?;
    let created_at = match &d.created_at {
        Some(s) => parse_instant(s)?,
        None => completed_at.unwrap_or_else(epoch),
    };
    let updated_at = match &d.updated_at {
        Some(s) => parse_instant(s)?,
        None => created_at,
    };
    Ok(Task {
        left_out: Vec::new(),
        pending: None,
        was: None,
        original_left_in: None,
        id: d.id,
        list_id: d.list_id,
        title: d.title,
        description: d.description,
        status,
        priority: map_priority(d.priority),
        // Device calendars (EventKit / CalendarProvider) have no effort concept.
        effort: Default::default(),
        scheduled_date,
        scheduled_time,
        // EKReminder has a start and a due, and nothing that gives either a
        // length.
        scheduled_end_time: None,
        deadline_date: None,
        deadline_time: None,
        // Device calendars have no per-task deadline-countdown override.
        deadline_reminder_days: None,
        // EventKit's recurrence rule, mapped to the structured (lossy) model.
        // Lets Aperio recognise a repeating reminder and offer a scoped delete;
        // the OS still owns the recurrence lifecycle (see the device-account skip
        // in host_core::task_write / the reminder enumerator).
        recurrence: d.recurrence.as_deref().and_then(rrule_to_task_recurrence),
        resurface_date: None,
        moved_from: Default::default(),
        series_id: None,
        parent_id: None,
        section_id: None,
        color_label: None,
        reminders: Vec::new(),
        sound: None,
        assignees: Vec::new(),
        created_at,
        updated_at,
        completed_at,
        etag: d.version,
    })
}

// ── Write intermediate shapes (cal_core → native) ───────────────────────────
//
// The reverse of the read mapping: the adapter sends the native side only the
// EventKit-settable fields, the native side applies them and returns the
// resulting `DeviceEvent` / `DeviceReminder` (which maps back through the tested
// read path). The repeat of a reminder is written ([`RuleChange`]), an event's is
// refused ([`refuse_a_rule`]). Colour, attendees, reminders and sections are not
// written (consistent with the reads dropping them).
//
// Both zones are written (DESIGN-event-time-zone.md, 3e). A null zone is one
// Aperio does not know, and the platform leaves the zone it stores alone: the
// iPhone keeps EventKit's (F6), Android its `EVENT_TIMEZONE` and
// `EVENT_END_TIMEZONE` (A1; a new Android event without a zone is stored in
// `UTC`, which the provider asks for). A zone the platform cannot store is not
// stored (F3): the iPhone keeps one zone per event, the start's, and neither
// platform stores a name it does not know. [`unkept_zones`] logs each.

#[derive(Debug, Clone, Serialize)]
struct DeviceEventWrite {
    /// Present on update (the event id to modify, possibly the occurrence-suffixed
    /// read id — the native side resolves it); absent on create.
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    calendar_id: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    location: Option<String>,
    /// RFC-3339 instants.
    start: String,
    end: String,
    all_day: bool,
    /// The start's zone, always serialised: `null` leaves the platform's zone
    /// alone. Never one of the UTC names, never for an all-day event.
    tzid: Option<String>,
    /// The end's zone, always serialised, `null` as for the start; except that
    /// a create sends `UTC` for an end without a zone beside a start with one
    /// ([`zones_to_create`]). EventKit does not store it (F3).
    end_tzid: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct DeviceReminderWrite {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    list_id: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    completed: bool,
    /// EventKit priority (0 unset / 1 high / 5 medium / 9 low).
    priority: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    due_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    due_time: Option<String>,
    /// Absent where the repeat stays as the platform holds it.
    #[serde(skip_serializing_if = "Option::is_none")]
    repeat: Option<RuleChange>,
}

/// What becomes of a reminder's repeat. A rule Apple's app made may say more than
/// Aperio reads ("the second Monday"), so only what changed is sent.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "change", rename_all = "snake_case")]
enum RuleChange {
    /// The reminder repeats no longer.
    Clear,
    /// The rule ends otherwise; what else it says stays.
    End(RuleEnd),
    Set {
        frequency: RecurrenceFrequency,
        interval: u32,
        /// Two letters each, as in an RRULE; a weekly rule alone has them.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        weekdays: Vec<&'static str>,
        /// A monthly rule alone has it.
        #[serde(skip_serializing_if = "Option::is_none")]
        day_of_month: Option<u8>,
        #[serde(flatten)]
        end: RuleEnd,
    },
}

/// Neither: the rule has no end.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
struct RuleEnd {
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<u32>,
    /// The last day, `YYYY-MM-DD`.
    #[serde(skip_serializing_if = "Option::is_none")]
    until: Option<String>,
}

impl RuleEnd {
    fn of(rule: &TaskRecurrence) -> Self {
        match rule.end {
            Some(RecurrenceEnd::After { occurrences }) => Self {
                // EventKit ends the app over a nought.
                count: Some(occurrences.max(1)),
                until: None,
            },
            Some(RecurrenceEnd::OnDate { date }) => Self {
                count: None,
                until: Some(date.format("%Y-%m-%d").to_string()),
            },
            Some(RecurrenceEnd::Never) | None => Self::default(),
        }
    }
}

/// What a save has to say about the repeat of a reminder: `stood` is the rule the
/// platform holds, `rule` the one asked for. One the platform cannot hold is refused,
/// and so is a repeat without a `day`.
fn rule_change(
    stood: Option<&TaskRecurrence>,
    rule: Option<&TaskRecurrence>,
    day: Option<NaiveDate>,
) -> Result<Option<RuleChange>> {
    let Some(rule) = rule else {
        return Ok(stood.map(|_| RuleChange::Clear));
    };
    let refused = |refusal, why: &str| Err(Error::refused(ErrorClass::Unsupported, refusal, why));
    if day.is_none() {
        return refused(WriteRefusal::RepeatNeedsDay, "device-reminder");
    }
    if stood.is_some_and(|stood| same_rule(stood, rule)) {
        return Ok(None);
    }
    if recurrence_needs_extras(rule) {
        return refused(WriteRefusal::RuleNotStorable, "device-reminder");
    }
    let end = RuleEnd::of(rule);
    if stood.is_some_and(|stood| same_but_for_the_end(stood, rule)) {
        return Ok(Some(RuleChange::End(end)));
    }
    let weekly = rule.frequency == RecurrenceFrequency::Weekly;
    let monthly = rule.frequency == RecurrenceFrequency::Monthly;
    let weekdays = rule.day_of_week.iter().flatten().filter(|_| weekly);
    Ok(Some(RuleChange::Set {
        frequency: rule.frequency,
        interval: rule.interval.max(1),
        weekdays: weekdays.map(|day| day.token()).collect(),
        day_of_month: rule.day_of_month.filter(|_| monthly),
        end,
    }))
}

fn priority_to_ek(priority: TaskPriority) -> u8 {
    match priority {
        TaskPriority::High => 1,
        TaskPriority::Medium => 5,
        TaskPriority::Low => 9,
    }
}

/// The zone an edge hands the platform: [`cal_core::written_zone`] (none for an
/// all-day event), and none for a name the core reads as no zone (blank, the
/// UTC names), so a null always means "no zone Aperio knows".
fn zone_to_write(tzid: Option<&str>, all_day: bool) -> Option<&str> {
    cal_core::written_zone(tzid, all_day).and_then(|name| cal_core::read_zone(Some(name)))
}

/// A new event's zones: each name as the platform spells it where its list is
/// known (P2, [`PlatformZones::spelling`]); otherwise in tzdata's spelling
/// where tzdata knows it (a link stays a link), as Google and Microsoft 365
/// get them, and a name tzdata does not know goes as it is, and the platform
/// decides (F3). An end without a zone beside a start with one has none, which
/// the platform is told as `UTC` (as Exchange is, 3d): left null, Android
/// would read it back as the start's.
fn zones_to_create(
    event: &NewEvent,
    zones: Option<&PlatformZones>,
) -> (Option<String>, Option<String>) {
    let spelled = |name: &str| sent_name(zones, name);
    let start = zone_to_write(event.tzid.as_deref(), event.all_day).map(spelled);
    let end = match zone_to_write(event.end_tzid.as_deref(), event.all_day) {
        Some(name) => Some(spelled(name)),
        None if start.is_some() => Some("UTC".to_string()),
        None => None,
    };
    (start, end)
}

fn event_write_create(
    calendar_id: &str,
    event: &NewEvent,
    zones: Option<&PlatformZones>,
) -> DeviceEventWrite {
    let (tzid, end_tzid) = zones_to_create(event, zones);
    DeviceEventWrite {
        id: None,
        calendar_id: calendar_id.to_string(),
        title: event.title.clone(),
        description: event.description.clone(),
        location: event.location.clone(),
        start: event.start.to_rfc3339(),
        end: event.end.to_rfc3339(),
        all_day: event.all_day,
        tzid,
        end_tzid,
    }
}

/// An update sends a zone the edit names anew as the platform spells it
/// ([`sent_name`], as a create does), where the host marked that edge
/// ([`Event::zone_changed`], [`Event::end_zone_changed`]; 2f), and every other
/// zone exactly as it was read (3a): a read name the platform lists under
/// another (`Asia/Calcutta` where it lists `Asia/Kolkata`) would otherwise
/// come back renamed, a change nobody made (DESIGN-event-time-zone.md, 2b).
/// Null where Aperio knows none, which leaves the platform's alone (A1): with
/// no version tag, nothing proves a zone removed (`keep_fields`, `clear_zone`
/// and `clear_end_zone` are never set for a device row, and its calendar says
/// [`Calendar::clears_zone`] no).
fn event_write_update(event: &Event, zones: Option<&PlatformZones>) -> DeviceEventWrite {
    let zone = |tzid: Option<&str>, changed: bool| {
        zone_to_write(tzid, event.all_day).map(|name| {
            if changed {
                sent_name(zones, name)
            } else {
                name.to_string()
            }
        })
    };
    DeviceEventWrite {
        id: Some(event.id.clone()),
        calendar_id: event.calendar_id.clone(),
        title: event.title.clone(),
        description: event.description.clone(),
        location: event.location.clone(),
        start: event.start.to_rfc3339(),
        end: event.end.to_rfc3339(),
        all_day: event.all_day,
        tzid: zone(event.tzid.as_deref(), event.zone_changed),
        end_tzid: zone(event.end_tzid.as_deref(), event.end_zone_changed),
    }
}

/// The edges whose zone the platform did not store as sent, read from its
/// answer (F3): `(edge, sent, stored)`. A zone counts as stored under the same
/// name or another name for the same zone (`Asia/Calcutta` is
/// `Asia/Kolkata`); an edge sent without a zone, or as `UTC`, never counts.
fn unkept_zones(
    sent: &DeviceEventWrite,
    stored: &Event,
) -> Vec<(&'static str, String, Option<String>)> {
    let edges = [
        ("start", sent.tzid.as_deref(), stored.tzid.as_deref()),
        ("end", sent.end_tzid.as_deref(), stored.end_tzid.as_deref()),
    ];
    edges
        .into_iter()
        .filter_map(|(edge, sent, stored)| {
            let sent = cal_core::read_zone(sent)?;
            let same_zone = |stored: &str| {
                cal_core::canonical_zone(stored)
                    .is_some_and(|zone| cal_core::canonical_zone(sent) == Some(zone))
            };
            let kept = stored.is_some_and(|stored| stored == sent || same_zone(stored));
            (!kept).then(|| (edge, sent.to_string(), stored.map(str::to_string)))
        })
        .collect()
}

/// Logs what a create or an update asked for and the platform's answer did
/// not keep: a zone (F3), or a timed event's instant, to the second (an aid
/// for the live round, F7). The answer itself is what the caller keeps.
fn report_unkept(
    sent: &DeviceEventWrite,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    stored: &Event,
) {
    for (edge, sent, stored) in unkept_zones(sent, stored) {
        tracing::warn!(
            edge,
            sent = %sent,
            stored = ?stored,
            "the device calendar did not store this zone",
        );
    }
    if sent.all_day || stored.all_day {
        return;
    }
    for (edge, sent, stored) in [("start", start, stored.start), ("end", end, stored.end)] {
        if sent.timestamp() != stored.timestamp() {
            tracing::warn!(
                edge,
                sent = %sent.to_rfc3339(),
                stored = %stored.to_rfc3339(),
                "the device calendar stored this edge at another instant",
            );
        }
    }
}

fn reminder_write_create(list_id: &str, task: &NewTask) -> Result<DeviceReminderWrite> {
    let repeat = rule_change(None, task.recurrence.as_ref(), task.scheduled_date)?;
    Ok(DeviceReminderWrite {
        id: None,
        list_id: list_id.to_string(),
        title: task.title.clone(),
        description: task.description.clone(),
        completed: task.status == TaskStatus::Completed,
        priority: priority_to_ek(task.priority),
        due_date: task
            .scheduled_date
            .map(|d| d.format("%Y-%m-%d").to_string()),
        due_time: task
            .scheduled_date
            .and(task.scheduled_time)
            .map(|t| t.format("%H:%M:%S").to_string()),
        repeat,
    })
}

/// `stood`: the rule the platform holds.
fn reminder_write_update(
    task: &Task,
    stood: Option<&TaskRecurrence>,
) -> Result<DeviceReminderWrite> {
    let repeat = rule_change(stood, task.recurrence.as_ref(), task.scheduled_date)?;
    Ok(DeviceReminderWrite {
        id: Some(task.id.clone()),
        list_id: task.list_id.clone(),
        title: task.title.clone(),
        description: task.description.clone(),
        completed: task.status == TaskStatus::Completed,
        priority: priority_to_ek(task.priority),
        due_date: task
            .scheduled_date
            .map(|d| d.format("%Y-%m-%d").to_string()),
        due_time: task
            .scheduled_date
            .and(task.scheduled_time)
            .map(|t| t.format("%H:%M:%S").to_string()),
        repeat,
    })
}

/// Refuses a write that carries a repeat rule (decision 138). The bridge has
/// no field for one, so the write would leave one appointment where a series
/// was meant, and report it as saved; the roads that move a series here
/// delete the series at its source next. Every road ends in a write here, so
/// this one stop covers them. A row read from the device names no rule, so an
/// edit of one goes through.
fn refuse_a_rule(recurrence: Option<&EventRecurrence>) -> Result<()> {
    match recurrence {
        Some(rule) if !rule.rrule.trim().is_empty() => Err(Error::refused(
            ErrorClass::Unsupported,
            WriteRefusal::SeriesNotStorable,
            "device-calendar-no-rule",
        )),
        _ => Ok(()),
    }
}

#[async_trait]
impl CalendarFeature for DeviceAdapter {
    async fn list_calendars(&self) -> Result<Vec<Calendar>> {
        self.require(Store::Calendars)?;
        let devices: Vec<DeviceCalendar> = parse(&self.provider.list_calendars()?)?;
        self.remember_zones(&devices);
        Ok(devices.into_iter().map(map_calendar).collect())
    }

    async fn get_events(&self, calendar_id: &str, range: DateRange) -> Result<Vec<Event>> {
        self.require(Store::Calendars)?;
        let json = self.provider.get_events(
            calendar_id,
            &range.start.to_rfc3339(),
            &range.end.to_rfc3339(),
        )?;
        let devices: Vec<DeviceEvent> = parse(&json)?;
        devices.into_iter().map(map_event).collect()
    }

    async fn create_event(&self, calendar_id: &str, event: NewEvent) -> Result<Event> {
        self.require(Store::Calendars)?;
        refuse_a_rule(event.recurrence.as_ref())?;
        let zones = self.platform_zones();
        let write = event_write_create(calendar_id, &event, zones.as_deref());
        let json = self.provider.create_event(calendar_id, &to_json(&write)?)?;
        let created = map_event(parse(&json)?)?;
        report_unkept(&write, event.start, event.end, &created);
        Ok(created)
    }

    async fn update_event(&self, event: Event) -> Result<Event> {
        self.require(Store::Calendars)?;
        refuse_a_rule(event.recurrence.as_ref())?;
        // Asked only where an edge is respelled: an update that sends its
        // zones as read needs no listing (3a).
        let zones = if event.zone_changed || event.end_zone_changed {
            self.platform_zones()
        } else {
            None
        };
        let write = event_write_update(&event, zones.as_deref());
        let json = self.provider.update_event(&to_json(&write)?)?;
        let updated = map_event(parse(&json)?)?;
        report_unkept(&write, event.start, event.end, &updated);
        Ok(updated)
    }

    async fn delete_event(&self, event: &ItemRef, _send_cancellations: bool) -> Result<()> {
        self.require(Store::Calendars)?;
        // No server-side scheduling on a device calendar — the flag is ignored.
        self.provider.delete_event(&event.id)
    }

    async fn get_free_busy(&self, _emails: &[&str], _range: DateRange) -> Result<Vec<FreeBusy>> {
        // The device store has no free/busy lookup; an empty result reads as
        // "no information", which is the correct degradation.
        Ok(vec![])
    }
}

#[async_trait]
impl TasksFeature for DeviceAdapter {
    async fn list_task_lists(&self) -> Result<Vec<TaskList>> {
        self.require(Store::Reminders)?;
        let devices: Vec<DeviceReminderList> = parse(&self.provider.list_reminder_lists()?)?;
        Ok(devices.into_iter().map(map_reminder_list).collect())
    }

    async fn get_tasks(&self, list_id: &str) -> Result<Vec<Task>> {
        self.require(Store::Reminders)?;
        let devices: Vec<DeviceReminder> = parse(&self.provider.get_reminders(list_id)?)?;
        devices.into_iter().map(map_reminder).collect()
    }

    async fn create_task(&self, list_id: &str, task: NewTask) -> Result<Task> {
        self.require(Store::Reminders)?;
        let write = reminder_write_create(list_id, &task)?;
        let json = self.provider.create_reminder(list_id, &to_json(&write)?)?;
        map_reminder(parse(&json)?)
    }

    async fn update_task(&self, task: Task) -> Result<Task> {
        self.require(Store::Reminders)?;
        let stands = self.get_tasks(&task.list_id).await?;
        let Some(stands) = stands.into_iter().find(|stored| stored.id == task.id) else {
            return Err(Error::NotFound("the reminder is not in its list".into()));
        };
        // Taken for a change of the user's, an older row would take back what was done since, a
        // repeat for one. The host reads the list again then, and lays the change over it.
        if task.etag.is_some() && task.etag != stands.etag {
            return Err(Error::Conflict("the reminder was changed since".into()));
        }
        let write = reminder_write_update(&task, stands.recurrence.as_ref())?;
        let json = self.provider.update_reminder(&to_json(&write)?)?;
        map_reminder(parse(&json)?)
    }

    async fn delete_task(&self, task: &ItemRef) -> Result<()> {
        self.require(Store::Reminders)?;
        self.provider.delete_reminder(&task.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provider that only answers the access question.
    struct AccessOnly {
        status: &'static str,
        reminders: bool,
    }

    impl DeviceCalendarProvider for AccessOnly {
        fn request_access(&self, _: bool, _: bool) -> Result<bool> {
            unreachable!()
        }
        fn supports_reminders(&self) -> bool {
            self.reminders
        }
        fn access_status(&self) -> String {
            self.status.to_string()
        }
        fn list_calendars(&self) -> Result<String> {
            unreachable!()
        }
        fn get_events(&self, _: &str, _: &str, _: &str) -> Result<String> {
            unreachable!()
        }
        fn create_event(&self, _: &str, _: &str) -> Result<String> {
            unreachable!()
        }
        fn update_event(&self, _: &str) -> Result<String> {
            unreachable!()
        }
        fn delete_event(&self, _: &str) -> Result<()> {
            unreachable!()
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

    /// The device adapter's futures never wait: the provider is synchronous.
    fn ready<T>(future: impl std::future::Future<Output = T>) -> T {
        let mut future = std::pin::pin!(future);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match future.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("the device adapter never waits"),
        }
    }

    fn refused<T: std::fmt::Debug>(result: Result<T>, what: &str) {
        match result {
            Err(Error::AccessNotGranted(_)) => {}
            other => panic!("{what}: expected AccessNotGranted, got {other:?}"),
        }
    }

    #[test]
    fn refuses_every_call_without_full_access() {
        // AccessOnly's data methods are unreachable: a call that got past the
        // gate would panic, so a refusal here is also "the store was never
        // touched" — no catalog read as empty, no delete reported as done.
        let range = DateRange::new(epoch(), epoch());
        for state in [
            "not_determined",
            "denied",
            "restricted",
            "write_only",
            "unknown_9",
        ] {
            let status: &'static str = Box::leak(
                format!(r#"{{"events":"{state}","reminders":"{state}"}}"#).into_boxed_str(),
            );
            let adapter = DeviceAdapter::new(Arc::new(AccessOnly {
                status,
                reminders: true,
            }));
            refused(ready(adapter.list_calendars()), state);
            refused(ready(adapter.get_events("cal", range)), state);
            refused(
                ready(adapter.create_event("cal", serde_json::from_str(NEW_EVENT).unwrap())),
                state,
            );
            refused(
                ready(adapter.update_event(serde_json::from_str(EVENT).unwrap())),
                state,
            );
            refused(
                ready(adapter.delete_event(&ItemRef::new("cal", "ev"), false)),
                state,
            );
            refused(ready(adapter.list_task_lists()), state);
            refused(ready(adapter.get_tasks("list")), state);
            refused(
                ready(adapter.create_task("list", serde_json::from_str(NEW_TASK).unwrap())),
                state,
            );
            refused(
                ready(adapter.update_task(serde_json::from_str(TASK).unwrap())),
                state,
            );
            refused(
                ready(adapter.delete_task(&ItemRef::new("list", "task"))),
                state,
            );
        }
    }

    #[test]
    fn each_store_is_judged_on_its_own() {
        // Calendars granted, reminders not: the calendars pass the gate (and
        // reach the store, which here panics on purpose), the reminders do not.
        let adapter = DeviceAdapter::new(Arc::new(AccessOnly {
            status: r#"{"events":"full_access","reminders":"denied"}"#,
            reminders: true,
        }));
        refused(ready(adapter.list_task_lists()), "reminders denied");
        let reached = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = ready(adapter.list_calendars());
        }));
        assert!(reached.is_err(), "full access lets the calendars through");
    }

    #[test]
    fn a_grant_this_run_lets_a_store_stated_as_never_asked_through() {
        // The field case (decision 187): iOS answered "granted" and then
        // stated "never asked" for the reminders. The call reaches the store,
        // which here panics on purpose.
        let adapter = DeviceAdapter::new(Arc::new(AccessOnly {
            status: r#"{"events":"full_access","reminders":"not_determined","granted_this_run":{"events":true,"reminders":true}}"#,
            reminders: true,
        }));
        let reached = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = ready(adapter.list_task_lists());
        }));
        assert!(reached.is_err(), "the grant settles never asked");
        // Without the grant the same status is refused.
        let adapter = DeviceAdapter::new(Arc::new(AccessOnly {
            status: r#"{"events":"full_access","reminders":"not_determined"}"#,
            reminders: true,
        }));
        refused(ready(adapter.list_task_lists()), "reminders NotAsked");
    }

    /// Minimal wire shapes for the write calls, never sent anywhere.
    const NEW_EVENT: &str = r#"{"title":"t","start":"2026-01-01T09:00:00Z","end":"2026-01-01T10:00:00Z","all_day":false,"reminders":[],"attendees":[]}"#;
    const EVENT: &str = r#"{"id":"ev","calendar_id":"cal","title":"t","start":"2026-01-01T09:00:00Z","end":"2026-01-01T10:00:00Z","all_day":false,"reminders":[],"attendees":[],"keep_fields":[],"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z"}"#;
    const NEW_TASK: &str = r#"{"title":"t","status":"open","priority":"medium","reminders":[]}"#;
    const TASK: &str = r#"{"id":"task","list_id":"list","title":"t","status":"open","priority":"medium","reminders":[],"created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z"}"#;

    #[test]
    fn maps_access_tokens() {
        assert_eq!(map_access_token("full_access"), OsAccess::Full);
        assert_eq!(map_access_token("granted"), OsAccess::Full);
        assert_eq!(map_access_token("write_only"), OsAccess::WriteOnly);
        assert_eq!(map_access_token("not_determined"), OsAccess::NotAsked);
        assert_eq!(map_access_token("denied"), OsAccess::Denied);
        assert_eq!(map_access_token("restricted"), OsAccess::Restricted);
        // Android after asking: a refusal, or a dialog it will not show again.
        assert_eq!(map_access_token("not_granted"), OsAccess::Undetermined);
        // A state a newer OS invents is never a reason to ask.
        assert_eq!(map_access_token("unknown_9"), OsAccess::Undetermined);
    }

    #[test]
    fn reads_the_access_of_both_stores() {
        let ios = AccessOnly {
            status: r#"{"events":"not_determined","reminders":"full_access"}"#,
            reminders: true,
        };
        assert_eq!(
            device_access(&ios),
            (OsAccess::NotAsked, Some(OsAccess::Full))
        );
        // No reminders store: whatever the native side says about them is not
        // a state of anything.
        let android = AccessOnly {
            status: r#"{"events":"granted","reminders":null}"#,
            reminders: false,
        };
        assert_eq!(device_access(&android), (OsAccess::Full, None));
        // Android never asked on this device (no record of Aperio's): not
        // asked, so the start check asks once (decision 172). After asking:
        // undetermined, so "Allow access…" asks and finds out.
        let android_new = AccessOnly {
            status: r#"{"events":"not_determined","reminders":null}"#,
            reminders: false,
        };
        assert_eq!(device_access(&android_new), (OsAccess::NotAsked, None));
        let android_asked = AccessOnly {
            status: r#"{"events":"not_granted","reminders":null}"#,
            reminders: false,
        };
        assert_eq!(
            device_access(&android_asked),
            (OsAccess::Undetermined, None)
        );
        // Unreadable: undetermined, never "not asked".
        let garbled = AccessOnly {
            status: "?",
            reminders: true,
        };
        assert_eq!(
            device_access(&garbled),
            (OsAccess::Undetermined, Some(OsAccess::Undetermined))
        );
    }

    #[test]
    fn maps_calendar_with_colour() {
        let c = map_calendar(DeviceCalendar {
            id: "cal-1".into(),
            name: "Work".into(),
            read_only: true,
            color_hex: Some("#4285f4".into()),
            end_zone: true,
            zone_names: None,
        });
        assert_eq!(c.id, "cal-1");
        assert_eq!(c.name, "Work");
        assert!(c.read_only);
        let color = c.color.expect("colour mapped");
        assert_eq!(color.hex, "#4285f4");
        assert!(c.color_label.is_none());
        assert!(!c.supports_event_color);
        // T8: what the bridge says of the end; every zone where it lists
        // none, none per occurrence, and never a zone taken away (A1, H3).
        assert!(c.end_zone);
        assert_eq!(c.time_zones, cal_core::CalendarZones::Every);
        assert!(!c.occurrence_zone);
        assert!(!c.clears_zone);
    }

    #[test]
    fn maps_calendar_without_colour() {
        let c = map_calendar(DeviceCalendar {
            id: "cal-2".into(),
            name: "Personal".into(),
            read_only: false,
            color_hex: None,
            end_zone: false,
            zone_names: Some(
                [
                    "Europe/Kiev",
                    "Asia/Calcutta",
                    "Europe/Berlin",
                    "America/New_York",
                    "US/Eastern",
                    "UTC",
                    "Etc/GMT",
                    "GMT+0200",
                ]
                .map(str::to_string)
                .to_vec(),
            ),
        });
        assert!(c.color.is_none());
        assert!(!c.read_only);
        assert!(!c.end_zone);
        assert!(!c.clears_zone);
        // P2: each zone the platform names, under any name, canonical and
        // once; the UTC names are no zone, and a name tzdata does not know
        // is left out.
        assert_eq!(
            c.time_zones,
            cal_core::CalendarZones::Only(
                [
                    "America/New_York",
                    "Asia/Kolkata",
                    "Europe/Berlin",
                    "Europe/Kyiv"
                ]
                .map(str::to_string)
                .to_vec()
            )
        );
    }

    fn platform(names: &[&str]) -> PlatformZones {
        PlatformZones::new(names.iter().map(|name| name.to_string()).collect())
    }

    /// P2: a create names a zone as the platform lists it: the name itself
    /// where listed, else the canonical name, tzdata's spelling, or the first
    /// listed name for the same zone; none where the platform has no name
    /// for the zone.
    #[test]
    fn spells_a_zone_as_the_platform_lists_it() {
        let zones = platform(&[
            "Europe/Uzhgorod",
            "Europe/Kiev",
            "Asia/Calcutta",
            "Europe/Berlin",
            "US/Eastern",
            "America/New_York",
        ]);
        assert_eq!(zones.spelling("Europe/Kyiv"), Some("Europe/Kiev"));
        assert_eq!(zones.spelling("Asia/Kolkata"), Some("Asia/Calcutta"));
        assert_eq!(zones.spelling("Europe/Berlin"), Some("Europe/Berlin"));
        assert_eq!(zones.spelling("europe/berlin"), Some("Europe/Berlin"));
        assert_eq!(zones.spelling("US/Eastern"), Some("US/Eastern"));
        // Not listed as written: the canonical name comes before the link.
        assert_eq!(zones.spelling("us/eastern"), Some("America/New_York"));
        assert_eq!(zones.spelling("Europe/Paris"), None);
        // Neither the name nor its zone listed: tzdata's spelling of the name
        // before the first other name for the zone.
        let merged = platform(&["Europe/Kiev", "Europe/Zaporozhye"]);
        assert_eq!(
            merged.spelling("europe/zaporozhye"),
            Some("Europe/Zaporozhye")
        );
        assert_eq!(zones.spelling("Customized Time Zone"), None);
    }

    #[test]
    fn maps_event_and_falls_back_timestamps_to_start() {
        let e = map_event(DeviceEvent {
            id: "ev-1".into(),
            calendar_id: "cal-1".into(),
            title: "Standup".into(),
            description: None,
            location: Some("Room 4".into()),
            start: "2026-06-21T09:00:00Z".into(),
            end: "2026-06-21T09:30:00Z".into(),
            all_day: false,
            created_at: None,
            updated_at: None,
            tzid: None,
            end_tzid: None,
        })
        .expect("event maps");
        assert_eq!(e.id, "ev-1");
        assert_eq!(e.title, "Standup");
        assert_eq!(e.location.as_deref(), Some("Room 4"));
        assert_eq!(e.start.to_rfc3339(), "2026-06-21T09:00:00+00:00");
        // No created/updated provided ⇒ both fall back to start.
        assert_eq!(e.created_at, e.start);
        assert_eq!(e.updated_at, e.start);
        assert!(e.recurrence.is_none());
        assert!(e.reminders.is_empty());
    }

    #[test]
    fn maps_event_with_explicit_timestamps_and_normalises_to_utc() {
        let e = map_event(DeviceEvent {
            id: "ev-2".into(),
            calendar_id: "cal-1".into(),
            title: "Review".into(),
            description: Some("notes".into()),
            location: None,
            start: "2026-06-21T14:00:00+02:00".into(),
            end: "2026-06-21T15:00:00+02:00".into(),
            all_day: false,
            created_at: Some("2026-06-01T10:00:00Z".into()),
            updated_at: Some("2026-06-10T11:00:00Z".into()),
            tzid: None,
            end_tzid: None,
        })
        .expect("event maps");
        assert_eq!(e.start.to_rfc3339(), "2026-06-21T12:00:00+00:00");
        assert_eq!(e.created_at.to_rfc3339(), "2026-06-01T10:00:00+00:00");
        assert_eq!(e.updated_at.to_rfc3339(), "2026-06-10T11:00:00+00:00");
    }

    #[test]
    fn rejects_a_bad_instant() {
        let result = map_event(DeviceEvent {
            id: "ev-3".into(),
            calendar_id: "cal-1".into(),
            title: "Bad".into(),
            description: None,
            location: None,
            start: "not-a-date".into(),
            end: "2026-06-21T09:30:00Z".into(),
            all_day: false,
            created_at: None,
            updated_at: None,
            tzid: None,
            end_tzid: None,
        });
        assert!(result.is_err());
    }

    #[test]
    fn parses_native_calendar_json_omitting_default_fields() {
        // The exact shape the native side emits — omitting the serde-default
        // fields (read_only, color_hex, end_zone) must still deserialise.
        let json = r##"[{"id":"c1","name":"Home"},
            {"id":"c2","name":"Work","read_only":true,"color_hex":"#ff0000","end_zone":true}]"##;
        let devices: Vec<DeviceCalendar> = parse(json).expect("parses");
        assert_eq!(devices.len(), 2);
        assert!(!devices[0].read_only);
        assert!(devices[0].color_hex.is_none());
        assert_eq!(devices[1].color_hex.as_deref(), Some("#ff0000"));
        // A bridge that does not say keeps no end zone: refused, never dropped.
        assert!(!devices[0].end_zone);
        assert!(devices[1].end_zone);
    }

    fn reminder(completed: bool) -> DeviceReminder {
        DeviceReminder {
            id: "r1".into(),
            list_id: "l1".into(),
            title: "Buy milk".into(),
            description: None,
            completed,
            priority: 0,
            due_date: None,
            due_time: None,
            completed_at: None,
            created_at: Some("2026-06-20T08:00:00Z".into()),
            updated_at: None,
            version: None,
            recurrence: None,
        }
    }

    #[test]
    fn maps_recurring_reminder_recurrence() {
        let mut r = reminder(false);
        r.due_date = Some("2026-06-25".into());
        r.recurrence = Some("FREQ=WEEKLY;BYDAY=MO,WE".into());
        let task = map_reminder(r).unwrap();
        let rec = task
            .recurrence
            .expect("recurrence populated from the rrule");
        assert_eq!(rec.frequency, cal_core::RecurrenceFrequency::Weekly);
        // A garbage / FREQ-less rule degrades cleanly to no recurrence.
        let mut bad = reminder(false);
        bad.recurrence = Some("not-a-rule".into());
        assert!(map_reminder(bad).unwrap().recurrence.is_none());
    }

    #[test]
    fn maps_open_reminder_with_due_date_and_time() {
        let mut r = reminder(false);
        r.due_date = Some("2026-06-25".into());
        r.due_time = Some("14:30:00".into());
        r.priority = 1;
        let task = map_reminder(r).expect("maps");
        assert_eq!(task.status, TaskStatus::Open);
        assert_eq!(task.priority, TaskPriority::High);
        assert_eq!(task.scheduled_date.unwrap().to_string(), "2026-06-25");
        assert_eq!(task.scheduled_time.unwrap().to_string(), "14:30:00");
        assert!(task.deadline_date.is_none());
        assert!(task.completed_at.is_none());
        // updated_at falls back to created_at.
        assert_eq!(task.updated_at, task.created_at);
        assert_eq!(task.created_at.to_rfc3339(), "2026-06-20T08:00:00+00:00");
    }

    #[test]
    fn maps_completed_reminder() {
        let mut r = reminder(true);
        r.completed_at = Some("2026-06-21T10:00:00Z".into());
        let task = map_reminder(r).expect("maps");
        assert_eq!(task.status, TaskStatus::Completed);
        assert_eq!(
            task.completed_at.unwrap().to_rfc3339(),
            "2026-06-21T10:00:00+00:00"
        );
    }

    #[test]
    fn reminder_priority_buckets() {
        assert_eq!(map_priority(0), TaskPriority::Medium);
        assert_eq!(map_priority(3), TaskPriority::High);
        assert_eq!(map_priority(5), TaskPriority::Medium);
        assert_eq!(map_priority(7), TaskPriority::Low);
    }

    #[test]
    fn reminder_drops_time_without_date() {
        let mut r = reminder(false);
        r.due_date = None;
        r.due_time = Some("09:00:00".into());
        let task = map_reminder(r).expect("maps");
        assert!(task.scheduled_date.is_none());
        assert!(task.scheduled_time.is_none());
    }

    #[test]
    fn reminder_timestamp_falls_back_when_absent() {
        let mut r = reminder(false);
        r.created_at = None;
        r.completed_at = Some("2026-06-19T07:00:00Z".into());
        // No created_at ⇒ fall back to completed_at.
        let task = map_reminder(r).expect("maps");
        assert_eq!(task.created_at.to_rfc3339(), "2026-06-19T07:00:00+00:00");
    }

    fn new_event() -> NewEvent {
        NewEvent {
            organized_elsewhere: false,
            organizer: None,
            title: "Meeting".into(),
            description: Some("desc".into()),
            location: Some("HQ".into()),
            start: parse_instant("2026-06-21T09:00:00Z").unwrap(),
            end: parse_instant("2026-06-21T10:00:00Z").unwrap(),
            all_day: false,
            recurrence: None,
            tzid: None,
            end_tzid: None,
            color_label: None,
            color_hex: None,
            reminders: Vec::new(),
            sound: None,
            attendees: Vec::new(),
            send_invitations: false,
            uid_to_keep: None,
            key: None,
            resumes: None,
            keeps_invitation: false,
            invites_by_file: false,
            changed_occurrences: Vec::new(),
        }
    }

    fn new_task(status: TaskStatus, priority: TaskPriority) -> NewTask {
        NewTask {
            keep_what_landed: false,
            title: "Task".into(),
            description: None,
            status,
            priority,
            effort: Default::default(),
            deadline_reminder_days: None,
            scheduled_date: None,
            scheduled_time: None,
            scheduled_end_time: None,
            deadline_date: None,
            deadline_time: None,
            recurrence: None,
            resurface_date: None,
            moved_from: Default::default(),
            series_id: None,
            parent_id: None,
            section_id: None,
            color_label: None,
            reminders: Vec::new(),
            sound: None,
            assignees: Vec::new(),
            key: None,
        }
    }

    #[test]
    fn event_write_create_has_no_id_and_maps_fields() {
        let w = event_write_create("cal-1", &new_event(), None);
        assert!(w.id.is_none());
        assert_eq!(w.calendar_id, "cal-1");
        assert_eq!(w.title, "Meeting");
        assert_eq!(w.description.as_deref(), Some("desc"));
        assert_eq!(w.start, "2026-06-21T09:00:00+00:00");
        assert!(!w.all_day);
    }

    #[test]
    fn event_write_update_carries_id() {
        let event = map_event(DeviceEvent {
            id: "ev#123".into(),
            calendar_id: "cal-1".into(),
            title: "X".into(),
            description: None,
            location: None,
            start: "2026-06-21T09:00:00Z".into(),
            end: "2026-06-21T10:00:00Z".into(),
            all_day: false,
            created_at: None,
            updated_at: None,
            tzid: None,
            end_tzid: None,
        })
        .unwrap();
        let w = event_write_update(&event, None);
        assert_eq!(w.id.as_deref(), Some("ev#123"));
        assert_eq!(w.calendar_id, "cal-1");
    }

    #[test]
    fn reminder_write_maps_priority_status_and_due() {
        let mut task = new_task(TaskStatus::Completed, TaskPriority::High);
        task.scheduled_date = NaiveDate::from_ymd_opt(2026, 6, 25);
        task.scheduled_time = NaiveTime::from_hms_opt(14, 30, 0);
        let w = reminder_write_create("l1", &task).unwrap();
        assert!(w.id.is_none());
        assert!(w.completed);
        assert_eq!(w.priority, 1);
        assert_eq!(w.due_date.as_deref(), Some("2026-06-25"));
        assert_eq!(w.due_time.as_deref(), Some("14:30:00"));
    }

    #[test]
    fn reminder_write_drops_time_without_date() {
        let mut task = new_task(TaskStatus::Open, TaskPriority::Low);
        task.scheduled_time = NaiveTime::from_hms_opt(9, 0, 0);
        let w = reminder_write_create("l1", &task).unwrap();
        assert_eq!(w.priority, 9);
        assert!(!w.completed);
        assert!(w.due_date.is_none());
        assert!(w.due_time.is_none());
    }

    #[test]
    fn priority_maps_to_ek_buckets() {
        assert_eq!(priority_to_ek(TaskPriority::High), 1);
        assert_eq!(priority_to_ek(TaskPriority::Medium), 5);
        assert_eq!(priority_to_ek(TaskPriority::Low), 9);
    }

    fn rule(rrule: &str) -> TaskRecurrence {
        rrule_to_task_recurrence(rrule).unwrap()
    }

    /// What a save says of the repeat of a reminder due on a day.
    fn said(stood: Option<&str>, asked: Option<&TaskRecurrence>) -> serde_json::Value {
        let stood = stood.map(rule);
        let day = NaiveDate::from_ymd_opt(2026, 6, 25);
        serde_json::to_value(rule_change(stood.as_ref(), asked, day).unwrap()).unwrap()
    }

    #[test]
    fn a_reminder_repeats_as_its_task() {
        let asked = |stood, rrule| said(stood, Some(&rule(rrule)));
        assert_eq!(
            asked(None, "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=5"),
            serde_json::json!({
                "change": "set", "frequency": "weekly", "interval": 2,
                "weekdays": ["MO", "WE"], "count": 5,
            })
        );
        assert_eq!(
            asked(
                Some("FREQ=DAILY"),
                "FREQ=MONTHLY;BYMONTHDAY=15;UNTIL=20261231"
            ),
            serde_json::json!({
                "change": "set", "frequency": "monthly", "interval": 1,
                "day_of_month": 15, "until": "2026-12-31",
            })
        );
        assert_eq!(
            said(Some("FREQ=DAILY"), None),
            serde_json::json!({ "change": "clear" })
        );
        assert!(said(None, None).is_null());
    }

    /// Apple's app knows rules Aperio reads in part, as the second Monday: what did not
    /// change is not sent, or it would become every month.
    #[test]
    fn a_rule_apple_made_stays_what_it_is() {
        let second_monday = Some("FREQ=MONTHLY;BYDAY=MO;COUNT=4");
        let read = rule("FREQ=MONTHLY;COUNT=4");
        assert!(said(second_monday, Some(&read)).is_null());
        let until = rule("FREQ=MONTHLY;UNTIL=20261231");
        assert_eq!(
            said(second_monday, Some(&until)),
            serde_json::json!({ "change": "end", "until": "2026-12-31" })
        );
        assert_eq!(
            said(second_monday, Some(&rule("FREQ=MONTHLY"))),
            serde_json::json!({ "change": "end" })
        );
    }

    #[test]
    fn a_repeat_reminders_cannot_hold_is_refused() {
        let day = NaiveDate::from_ymd_opt(2026, 6, 25);
        let refusal = |rule: &TaskRecurrence, day| {
            let err = rule_change(None, Some(rule), day).expect_err("refused");
            assert_eq!(err.landed(), cal_core::Landed::Never);
            err.refusal()
        };
        let weekly = rule("FREQ=WEEKLY");
        let from_completion = TaskRecurrence {
            anchor: cal_core::RecurrenceAnchor::FromCompletion,
            ..weekly.clone()
        };
        assert_eq!(
            refusal(&from_completion, day),
            Some(WriteRefusal::RuleNotStorable)
        );
        assert_eq!(refusal(&weekly, None), Some(WriteRefusal::RepeatNeedsDay));
    }

    /// The rule is compared with the one the platform holds now, whatever the caller's row
    /// says, and the save says nothing of one that stands.
    #[test]
    fn a_reminder_is_saved_over_the_rule_that_stands() {
        let stored = r#"{"id":"r1","list_id":"l1","title":"Bins","due_date":"2026-06-25",
            "recurrence":"FREQ=WEEKLY"}"#;
        let provider = std::sync::Arc::new(Recording {
            answer: stored.into(),
            ..Recording::answering(r#""tzid":null"#)
        });
        let adapter = DeviceAdapter::new(provider.clone());
        let mut task = map_reminder(parse(stored).unwrap()).unwrap();
        task.title = "Bins out".into();
        ready(adapter.update_task(task.clone())).unwrap();
        let written = provider.last_written();
        assert_eq!(written["title"], "Bins out");
        assert!(written.get("repeat").is_none(), "{written}");

        task.recurrence = None;
        ready(adapter.update_task(task.clone())).unwrap();
        assert_eq!(provider.last_written()["repeat"]["change"], "clear");

        task.recurrence = Some(rule("FREQ=DAILY"));
        task.scheduled_date = None;
        ready(adapter.update_task(task)).unwrap_err();
        assert_eq!(provider.writes(), 2, "nothing is written");
    }

    /// What was done to a reminder since Aperio read it is not taken back.
    #[test]
    fn an_older_reminder_is_not_written() {
        let stored = r#"{"id":"r1","list_id":"l1","title":"Bins","due_date":"2026-06-25",
            "recurrence":"FREQ=WEEKLY","version":"2"}"#;
        let provider = std::sync::Arc::new(Recording {
            answer: stored.into(),
            ..Recording::answering(r#""tzid":null"#)
        });
        let adapter = DeviceAdapter::new(provider.clone());
        let seen = Task {
            recurrence: None,
            etag: Some("1".into()),
            ..map_reminder(parse(stored).unwrap()).unwrap()
        };
        let refused = ready(adapter.update_task(seen.clone())).unwrap_err();
        assert!(matches!(refused, Error::Conflict(_)), "{refused:?}");
        let elsewhere = Task {
            id: "r2".into(),
            ..seen.clone()
        };
        let refused = ready(adapter.update_task(elsewhere)).unwrap_err();
        assert!(matches!(refused, Error::NotFound(_)), "{refused:?}");
        assert_eq!(provider.writes(), 0);

        let now = Task {
            etag: Some("2".into()),
            ..seen
        };
        ready(adapter.update_task(now)).unwrap();
        assert_eq!(provider.last_written()["repeat"]["change"], "clear");
    }

    /// A timed event as the native side sends it, with `zones` spliced into
    /// the JSON object (`r#""tzid":"Europe/Berlin""#`, or empty for none).
    fn native_event(zones: &str, all_day: bool) -> Event {
        let separator = if zones.is_empty() { "" } else { "," };
        let json = format!(
            r#"{{"id":"ev-1#1782032400","calendar_id":"cal-1","title":"Call",
                "start":"2026-06-21T09:00:00Z","end":"2026-06-21T10:00:00Z",
                "all_day":{all_day}{separator}{zones}}}"#
        );
        map_event(parse(&json).expect("the native shape parses")).expect("event maps")
    }

    fn zones_of(event: &Event) -> (Option<&str>, Option<&str>) {
        (event.tzid.as_deref(), event.end_tzid.as_deref())
    }

    const BERLIN: Option<&str> = Some("Europe/Berlin");

    /// 3e, T3: the zones as each platform sends them, read by the core's
    /// rule. The iPhone sends one zone; an occurrence (`base#epoch`) reads
    /// its own, as a single does (F1).
    #[test]
    fn reads_the_zones_each_platform_sends() {
        let ios = native_event(r#""tzid":"Europe/Berlin""#, false);
        assert_eq!(zones_of(&ios), (BERLIN, BERLIN));
        let flight = native_event(
            r#""tzid":"Europe/Berlin","end_tzid":"America/New_York""#,
            false,
        );
        assert_eq!(zones_of(&flight), (BERLIN, Some("America/New_York")));
        for end in [r#""""#, r#"" ""#, "null"] {
            let event = native_event(
                &format!(r#""tzid":"Europe/Berlin","end_tzid":{end}"#),
                false,
            );
            assert_eq!(zones_of(&event), (BERLIN, BERLIN), "{end}");
        }
        let utc_end = native_event(r#""tzid":"Europe/Berlin","end_tzid":"UTC""#, false);
        assert_eq!(zones_of(&utc_end), (BERLIN, None));
        for utc in ["UTC", "GMT", "Etc/UTC"] {
            let event = native_event(&format!(r#""tzid":"{utc}""#), false);
            assert_eq!(zones_of(&event), (None, None), "{utc}");
        }
        for kept in ["GMT+0200", "Customized Time Zone", "europe/berlin"] {
            let event = native_event(&format!(r#""tzid":"{kept}""#), false);
            assert_eq!(zones_of(&event), (Some(kept), Some(kept)), "{kept}");
        }
        let all_day = native_event(r#""tzid":"UTC","end_tzid":"Europe/Berlin""#, true);
        assert_eq!(zones_of(&all_day), (None, None));
        let floating = native_event("", false);
        assert_eq!(zones_of(&floating), (None, None));
        assert_eq!(ios.id, "ev-1#1782032400");
    }

    fn zoned(tzid: Option<&str>, end_tzid: Option<&str>) -> NewEvent {
        NewEvent {
            tzid: tzid.map(str::to_string),
            end_tzid: end_tzid.map(str::to_string),
            ..new_event()
        }
    }

    fn zones_written(write: &DeviceEventWrite) -> (Option<&str>, Option<&str>) {
        (write.tzid.as_deref(), write.end_tzid.as_deref())
    }

    /// A new event's zones go in tzdata's spelling (a link stays a link), a
    /// name tzdata does not know as it is; an end without a zone beside a
    /// start with one is `UTC`; the UTC names and an all-day event send none.
    #[test]
    fn a_create_writes_the_zones_in_tzdatas_spelling() {
        let write = |tzid, end_tzid| event_write_create("cal-1", &zoned(tzid, end_tzid), None);
        assert_eq!(
            zones_written(&write(Some("europe/berlin"), Some("asia/calcutta"))),
            (BERLIN, Some("Asia/Calcutta"))
        );
        assert_eq!(
            zones_written(&write(
                Some("Customized Time Zone"),
                Some("Customized Time Zone")
            )),
            (Some("Customized Time Zone"), Some("Customized Time Zone"))
        );
        assert_eq!(zones_written(&write(BERLIN, None)), (BERLIN, Some("UTC")));
        assert_eq!(
            zones_written(&write(BERLIN, Some("Etc/UTC"))),
            (BERLIN, Some("UTC"))
        );
        assert_eq!(zones_written(&write(Some("Etc/UTC"), None)), (None, None));
        assert_eq!(
            zones_written(&write(None, Some("America/New_York"))),
            (None, Some("America/New_York"))
        );
        let all_day = NewEvent {
            all_day: true,
            ..zoned(BERLIN, BERLIN)
        };
        assert_eq!(
            zones_written(&event_write_create("cal-1", &all_day, None)),
            (None, None)
        );
    }

    /// P2: where the platform's list is known, a create sends each zone as
    /// the platform spells it, and one it does not list as before; `UTC` for
    /// an end without a zone stays `UTC`.
    #[test]
    fn a_create_writes_the_zones_as_the_platform_spells_them() {
        let zones = platform(&["Europe/Kiev", "Asia/Calcutta", "UTC"]);
        let write = |tzid, end_tzid| {
            let sent = event_write_create("cal-1", &zoned(tzid, end_tzid), Some(&zones));
            (sent.tzid, sent.end_tzid)
        };
        assert_eq!(
            write(Some("Europe/Kyiv"), Some("Asia/Kolkata")),
            (Some("Europe/Kiev".into()), Some("Asia/Calcutta".into()))
        );
        assert_eq!(
            write(Some("Europe/Kyiv"), None),
            (Some("Europe/Kiev".into()), Some("UTC".into()))
        );
        assert_eq!(
            write(Some("europe/paris"), None),
            (Some("Europe/Paris".into()), Some("UTC".into()))
        );
    }

    /// An update sends each zone as it was read (3a), and null where Aperio
    /// knows none, which leaves the platform's alone (A1); the JSON always
    /// names both keys.
    #[test]
    fn an_update_sends_the_zones_as_read() {
        let read = native_event(
            r#""tzid":"europe/berlin","end_tzid":"Asia/Calcutta""#,
            false,
        );
        let write = event_write_update(&read, None);
        assert_eq!(
            zones_written(&write),
            (Some("europe/berlin"), Some("Asia/Calcutta"))
        );
        let utc_end = native_event(r#""tzid":"Europe/Berlin","end_tzid":"UTC""#, false);
        assert_eq!(
            zones_written(&event_write_update(&utc_end, None)),
            (BERLIN, None)
        );
        let all_day = Event {
            all_day: true,
            ..read.clone()
        };
        assert_eq!(
            zones_written(&event_write_update(&all_day, None)),
            (None, None)
        );
        let none = event_write_update(&native_event("", false), None);
        let json = to_json(&none).unwrap();
        assert!(json.contains(r#""tzid":null"#), "{json}");
        assert!(json.contains(r#""end_tzid":null"#), "{json}");
    }

    /// F3: an edge counts as stored under its own name or another name for
    /// the same zone; an edge sent without a zone, or as `UTC`, never counts.
    #[test]
    fn names_the_zones_the_platform_did_not_store() {
        let sent = |tzid: Option<&str>, end_tzid: Option<&str>| DeviceEventWrite {
            tzid: tzid.map(str::to_string),
            end_tzid: end_tzid.map(str::to_string),
            ..event_write_create("cal-1", &new_event(), None)
        };
        let kolkata = native_event(r#""tzid":"Asia/Kolkata""#, false);
        assert!(unkept_zones(
            &sent(Some("Asia/Calcutta"), Some("Asia/Calcutta")),
            &kolkata
        )
        .is_empty());
        let berlin = native_event(r#""tzid":"Europe/Berlin""#, false);
        assert_eq!(
            unkept_zones(&sent(BERLIN, Some("America/New_York")), &berlin),
            [(
                "end",
                "America/New_York".to_string(),
                Some("Europe/Berlin".to_string())
            )]
        );
        let none = native_event("", false);
        assert!(unkept_zones(&sent(None, Some("UTC")), &none).is_empty());
        assert_eq!(
            unkept_zones(&sent(BERLIN, BERLIN), &none),
            [
                ("start", "Europe/Berlin".to_string(), None),
                ("end", "Europe/Berlin".to_string(), None)
            ]
        );
    }

    /// A provider with full access that records what it is asked to write
    /// and answers with a canned row.
    struct Recording {
        answer: String,
        written: std::sync::Mutex<Vec<String>>,
        /// What a calendar listing answers, and how often one was asked.
        calendars: std::sync::Mutex<String>,
        listings: std::sync::atomic::AtomicUsize,
    }

    impl Recording {
        fn answering(zones: &str) -> Self {
            Self {
                answer: format!(
                    r#"{{"id":"ev-9","calendar_id":"cal-1","title":"Meeting",
                        "start":"2026-06-21T09:00:00Z","end":"2026-06-21T10:00:00Z",
                        {zones}}}"#
                ),
                written: Default::default(),
                calendars: std::sync::Mutex::new("[]".to_string()),
                listings: Default::default(),
            }
        }

        fn listing(self, calendars: &str) -> Self {
            self.relist(calendars);
            self
        }

        /// What the next listing answers, as after the platform's zone data
        /// changed.
        fn relist(&self, calendars: &str) {
            *self.calendars.lock().unwrap() = calendars.to_string();
        }

        fn listings(&self) -> usize {
            self.listings.load(std::sync::atomic::Ordering::SeqCst)
        }

        fn record(&self, json: &str) -> Result<String> {
            self.written.lock().unwrap().push(json.to_string());
            Ok(self.answer.clone())
        }

        fn writes(&self) -> usize {
            self.written.lock().unwrap().len()
        }

        fn last_written(&self) -> serde_json::Value {
            serde_json::from_str(self.written.lock().unwrap().last().expect("a write")).unwrap()
        }
    }

    impl DeviceCalendarProvider for Recording {
        fn request_access(&self, _: bool, _: bool) -> Result<bool> {
            unreachable!()
        }
        fn supports_reminders(&self) -> bool {
            true
        }
        fn access_status(&self) -> String {
            r#"{"events":"full_access","reminders":"full_access"}"#.to_string()
        }
        fn list_calendars(&self) -> Result<String> {
            self.listings
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(self.calendars.lock().unwrap().clone())
        }
        fn get_events(&self, _: &str, _: &str, _: &str) -> Result<String> {
            unreachable!()
        }
        fn create_event(&self, _: &str, json: &str) -> Result<String> {
            self.record(json)
        }
        fn update_event(&self, json: &str) -> Result<String> {
            self.record(json)
        }
        fn delete_event(&self, _: &str) -> Result<()> {
            unreachable!()
        }
        fn list_reminder_lists(&self) -> Result<String> {
            unreachable!()
        }
        fn get_reminders(&self, _: &str) -> Result<String> {
            Ok(format!("[{}]", self.answer))
        }
        fn create_reminder(&self, _: &str, _: &str) -> Result<String> {
            unreachable!()
        }
        fn update_reminder(&self, json: &str) -> Result<String> {
            self.record(json)
        }
        fn delete_reminder(&self, _: &str) -> Result<()> {
            unreachable!()
        }
    }

    /// End to end: a create and an update hand the zones to the platform, and
    /// the event they return is the platform's answer, also where it kept
    /// another zone (the iPhone keeps one zone per event).
    #[test]
    fn hands_the_zones_to_the_platform_and_keeps_its_answer() {
        let provider = std::sync::Arc::new(Recording::answering(r#""tzid":"Europe/Berlin""#));
        let adapter = DeviceAdapter::new(provider.clone());
        let flight = zoned(BERLIN, Some("America/New_York"));
        let created = ready(adapter.create_event("cal-1", flight)).unwrap();
        let written = provider.last_written();
        assert_eq!(written["tzid"], "Europe/Berlin");
        assert_eq!(written["end_tzid"], "America/New_York");
        assert_eq!(zones_of(&created), (BERLIN, BERLIN));
        let updated = ready(adapter.update_event(Event {
            tzid: None,
            end_tzid: None,
            ..created
        }))
        .unwrap();
        let written = provider.last_written();
        assert!(written["tzid"].is_null(), "{written}");
        assert!(written["end_tzid"].is_null(), "{written}");
        assert_eq!(zones_of(&updated), (BERLIN, BERLIN));
    }

    /// Decision 138: a series never becomes one appointment in silence. A
    /// create and an update that carry a rule are refused as "never landed"
    /// before the bridge is asked anything; a blank rule is no rule.
    #[test]
    fn refuses_a_series_before_the_bridge_is_asked() {
        let provider = std::sync::Arc::new(Recording::answering(r#""tzid":"Europe/Berlin""#));
        let adapter = DeviceAdapter::new(provider.clone());
        let ruled = |rrule: &str| {
            Some(EventRecurrence {
                rrule: rrule.into(),
                exceptions: Vec::new(),
            })
        };
        let series = NewEvent {
            recurrence: ruled("FREQ=WEEKLY;BYDAY=MO"),
            ..new_event()
        };
        let row = native_event(r#""tzid":"Europe/Berlin""#, false);
        let made_a_series = Event {
            recurrence: ruled("FREQ=DAILY;COUNT=3"),
            ..row.clone()
        };
        for refused in [
            ready(adapter.create_event("cal-1", series)),
            ready(adapter.update_event(made_a_series)),
        ] {
            let err = refused.expect_err("a rule must be refused");
            assert_eq!(
                err.refusal(),
                Some(WriteRefusal::SeriesNotStorable),
                "{err}"
            );
            assert_eq!(err.landed(), cal_core::Landed::Never);
        }
        assert_eq!(provider.writes(), 0);
        assert_eq!(provider.listings(), 0);

        let single = NewEvent {
            recurrence: ruled("  "),
            ..new_event()
        };
        ready(adapter.create_event("cal-1", single)).unwrap();
        ready(adapter.create_event("cal-1", new_event())).unwrap();
        ready(adapter.update_event(row)).unwrap();
        assert_eq!(provider.writes(), 3);
    }

    /// P2 end to end: a create before any listing in this run asks the bridge
    /// for one, once, and spells as the platform lists; a listing keeps the
    /// newest list for the creates after it.
    #[test]
    fn spells_a_create_as_the_last_listing_names_the_zones() {
        let provider = std::sync::Arc::new(
            Recording::answering(r#""tzid":"Europe/Kiev""#)
                .listing(r#"[{"id":"cal-1","name":"Work","zone_names":["Europe/Kiev","UTC"]}]"#),
        );
        let adapter = DeviceAdapter::new(provider.clone());
        let kyiv = zoned(Some("Europe/Kyiv"), None);
        ready(adapter.create_event("cal-1", kyiv.clone())).unwrap();
        assert_eq!(provider.last_written()["tzid"], "Europe/Kiev");
        assert_eq!(provider.last_written()["end_tzid"], "UTC");
        assert_eq!(provider.listings(), 1);
        ready(adapter.create_event("cal-1", kyiv)).unwrap();
        assert_eq!(provider.listings(), 1);
        let calendars = ready(adapter.list_calendars()).unwrap();
        assert_eq!(provider.listings(), 2);
        assert_eq!(
            calendars[0].time_zones,
            cal_core::CalendarZones::Only(vec!["Europe/Kyiv".to_string()])
        );
        assert!(!calendars[0].clears_zone);
        // Newer zone data on the phone: the next listing names Kyiv, and the
        // writes after it say so without asking again.
        provider.relist(r#"[{"id":"cal-1","name":"Work","zone_names":["Europe/Kyiv","UTC"]}]"#);
        ready(adapter.list_calendars()).unwrap();
        ready(adapter.create_event("cal-1", zoned(Some("Europe/Kyiv"), None))).unwrap();
        assert_eq!(provider.last_written()["tzid"], "Europe/Kyiv");
        assert_eq!(provider.listings(), 3);
    }

    /// 3a end to end: an update sends each zone as read, even where the
    /// listing names the zone under another name, and asks for no listing.
    #[test]
    fn an_update_sends_a_read_zone_the_platform_lists_otherwise_as_read() {
        let read = r#""tzid":"Asia/Calcutta","end_tzid":"Europe/Kiev""#;
        let provider = std::sync::Arc::new(Recording::answering(read).listing(
            r#"[{"id":"cal-1","name":"Work","zone_names":["Asia/Kolkata","Europe/Kyiv"]}]"#,
        ));
        let adapter = DeviceAdapter::new(provider.clone());
        ready(adapter.update_event(native_event(read, false))).unwrap();
        assert_eq!(provider.last_written()["tzid"], "Asia/Calcutta");
        assert_eq!(provider.last_written()["end_tzid"], "Europe/Kiev");
        assert_eq!(provider.listings(), 0);
        ready(adapter.list_calendars()).unwrap();
        ready(adapter.update_event(native_event(read, false))).unwrap();
        assert_eq!(provider.last_written()["tzid"], "Asia/Calcutta");
        assert_eq!(provider.last_written()["end_tzid"], "Europe/Kiev");
    }

    /// `event` with the host's marks for the edges whose zone the edit names
    /// anew (`event_diff::changed_zones`, 2f).
    fn marked(event: Event, start: bool, end: bool) -> Event {
        Event {
            zone_changed: start,
            end_zone_changed: end,
            ..event
        }
    }

    /// 2f: a zone the edit names anew goes out as the platform spells it, as
    /// a create's does (P2): before any listing in this run the bridge is
    /// asked once, and the writes after it use that listing.
    #[test]
    fn an_update_sends_a_chosen_zone_as_the_platform_spells_it() {
        let chosen = r#""tzid":"Europe/Kyiv","end_tzid":"Europe/Kyiv""#;
        let provider = std::sync::Arc::new(
            Recording::answering(r#""tzid":"Europe/Kiev""#)
                .listing(r#"[{"id":"cal-1","name":"Work","zone_names":["Europe/Kiev","UTC"]}]"#),
        );
        let adapter = DeviceAdapter::new(provider.clone());
        ready(adapter.update_event(marked(native_event(chosen, false), true, true))).unwrap();
        assert_eq!(provider.last_written()["tzid"], "Europe/Kiev");
        assert_eq!(provider.last_written()["end_tzid"], "Europe/Kiev");
        assert_eq!(provider.listings(), 1);
        ready(adapter.update_event(marked(native_event(chosen, false), true, false))).unwrap();
        assert_eq!(provider.last_written()["tzid"], "Europe/Kiev");
        assert_eq!(provider.listings(), 1);
        // An all-day event writes no zone, marked or not (T2).
        let all_day = Event {
            all_day: true,
            ..native_event(chosen, false)
        };
        ready(adapter.update_event(marked(all_day, true, true))).unwrap();
        assert!(provider.last_written()["tzid"].is_null());
        assert!(provider.last_written()["end_tzid"].is_null());
    }

    /// 2f with 3a: only the marked edge is respelled; the other goes back as
    /// it was read, though the platform lists its zone under another name.
    #[test]
    fn an_update_spells_only_the_edge_that_changed() {
        let named = r#""tzid":"Asia/Calcutta","end_tzid":"Europe/Kiev""#;
        let provider = std::sync::Arc::new(Recording::answering(named).listing(
            r#"[{"id":"cal-1","name":"Work","zone_names":["Asia/Kolkata","Europe/Kyiv"]}]"#,
        ));
        let adapter = DeviceAdapter::new(provider.clone());
        ready(adapter.update_event(marked(native_event(named, false), false, true))).unwrap();
        assert_eq!(provider.last_written()["tzid"], "Asia/Calcutta");
        assert_eq!(provider.last_written()["end_tzid"], "Europe/Kyiv");
        ready(adapter.update_event(marked(native_event(named, false), true, false))).unwrap();
        assert_eq!(provider.last_written()["tzid"], "Asia/Kolkata");
        assert_eq!(provider.last_written()["end_tzid"], "Europe/Kiev");
        assert_eq!(provider.listings(), 1);
    }

    /// 2f: where the bridge names no zones, a zone the edit names anew goes
    /// in tzdata's spelling (a link stays a link), as a create's does.
    #[test]
    fn an_update_without_a_listing_spells_a_chosen_zone_as_tzdata_does() {
        let read = native_event(r#""tzid":"europe/kiev","end_tzid":"asia/calcutta""#, false);
        let write = event_write_update(&marked(read.clone(), true, false), None);
        assert_eq!(
            zones_written(&write),
            (Some("Europe/Kiev"), Some("asia/calcutta"))
        );
        let write = event_write_update(&marked(read, false, true), None);
        assert_eq!(
            zones_written(&write),
            (Some("europe/kiev"), Some("Asia/Calcutta"))
        );
    }
}
