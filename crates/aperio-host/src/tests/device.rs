use std::sync::{Arc, Mutex};

use adapter_device_calendar::{read_device_access, DeviceAdapter, DeviceCalendarProvider};
use cal_core::os_access::{AccessRepair, OsAccess, OsAccessReport};
use host_core::cache::{unbounded_window, SyncScope};

use super::events::an_event;
use super::*;

fn unavailable() -> cal_core::Error {
    cal_core::Error::Unsupported("no such store here".into())
}

/// A device store that only answers the access question.
struct AccessBridge(&'static str);

impl DeviceCalendarProvider for AccessBridge {
    fn request_access(&self, _: bool, _: bool) -> cal_core::Result<bool> {
        unreachable!("reading the access asks nobody")
    }
    /// As the real bridges have it: iOS names the reminders' access,
    /// Android has no reminders store and writes them as null.
    fn supports_reminders(&self) -> bool {
        !self.0.contains(r#""reminders":null"#)
    }
    fn list_calendars(&self) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn get_events(&self, _: &str, _: &str, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn create_event(&self, _: &str, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn update_event(&self, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn delete_event(&self, _: &str) -> cal_core::Result<()> {
        Err(unavailable())
    }
    fn list_reminder_lists(&self) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn get_reminders(&self, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn create_reminder(&self, _: &str, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn update_reminder(&self, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn delete_reminder(&self, _: &str) -> cal_core::Result<()> {
        Err(unavailable())
    }
    fn zone(&self) -> String {
        "Europe/Berlin".into()
    }
    fn get_series(&self, _: &str, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn access_status(&self) -> String {
        self.0.to_string()
    }
}

fn access_report(host: &Opened) -> OsAccessReport {
    host.ask_as("device_calendar_access", json!({})).unwrap()
}

pub(super) fn with_device_account(host: &Opened) -> String {
    AccountsRepo::new(&host.db.shared())
        .create(
            host_core::builtin_adapters::device_calendar_kind().into(),
            "Dieses Gerät",
            "{}",
        )
        .unwrap()
        .id
}

#[test]
fn a_device_delete_without_access_is_refused_not_reported_done() {
    // Without access EventKit cannot see the event, and the bridge used to
    // call an unseen event "already gone": the delete reported success,
    // and its grouping and private reminders were forgotten on every
    // device. Now the adapter refuses before the store is asked.
    let (_dir, host) = open_host();
    let account = with_device_account(&host);
    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"denied","reminders":"denied"}"#,
    )));
    host.registry.note_calendar_route("device-cal", &account);
    let kept = an_event("ev-1", "device-cal", "2026-06-15T08:00:00Z");
    let kept: cal_core::Event = serde_json::from_value(kept).unwrap();
    host.cache
        .replace_calendar_events(&account, "device-cal", unbounded_window(), &[kept])
        .unwrap();
    let left = host.delete_event("ev-1", "device-cal", None);
    assert_eq!(left["step"], "refused", "{left}");
    let why = &left["why"][0]["key"];
    assert_eq!(why, "dialogs.event.writeError.accessNotGranted");
}

#[test]
fn without_a_device_store_nothing_is_asked() {
    let (_dir, host) = open_host();
    with_device_account(&host);
    let report = access_report(&host);
    assert_eq!(report.calendar, OsAccess::Undetermined);
    assert_eq!(report.ask_now, None);
}

#[test]
fn without_a_device_account_nothing_is_asked() {
    let (_dir, host) = open_host();
    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"not_determined","reminders":"not_determined"}"#,
    )));
    let report = access_report(&host);
    assert_eq!(report.calendar, OsAccess::NotAsked);
    assert_eq!(report.ask_now, None);
    assert_eq!(report.repair, AccessRepair::None, "nothing to repair");
}

#[test]
fn a_device_account_the_os_never_asked_about_is_asked_for() {
    // Toni's phone after the move: the account came along, the grant not.
    let (_dir, host) = open_host();
    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"not_determined","reminders":"not_determined"}"#,
    )));
    with_device_account(&host);
    let report = access_report(&host);
    assert_eq!(report.account_names, vec!["Dieses Gerät".to_string()]);
    assert_eq!(
        report.ask_now,
        Some(cal_core::os_access::AskFor {
            events: true,
            reminders: true
        })
    );
    assert_eq!(report.repair, AccessRepair::Ask);
}

#[test]
fn only_the_entity_never_asked_about_is_asked_for() {
    let (_dir, host) = open_host();
    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"full_access","reminders":"not_determined"}"#,
    )));
    with_device_account(&host);
    assert_eq!(
        access_report(&host).ask_now,
        Some(cal_core::os_access::AskFor {
            events: false,
            reminders: true
        })
    );
}

#[test]
fn an_answer_is_never_asked_again() {
    let (_dir, host) = open_host();
    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"denied","reminders":"write_only"}"#,
    )));
    with_device_account(&host);
    let report = access_report(&host);
    assert_eq!(report.calendar, OsAccess::Denied);
    assert_eq!(report.tasks, Some(OsAccess::WriteOnly));
    assert_eq!(report.ask_now, None);
    assert_eq!(report.repair, AccessRepair::OpenSettings);
}

#[test]
fn a_grant_from_the_settings_restores_a_withheld_store() {
    // The user allowed access in the iOS settings and came back: the
    // cache still withholds the calendars, and only this says to read
    // the account again now.
    let withheld = cal_core::Error::AccessNotGranted("calendars: Denied".into());
    let (_dir, host) = open_host();
    let account = with_device_account(&host);
    host.cache
        .mark_failure(
            &account,
            SyncScope::Events,
            "device-cal",
            &withheld,
            host_core::cache::Attempt::Background { generation: 0 },
        )
        .unwrap();

    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"denied","reminders":"full_access"}"#,
    )));
    assert!(!access_report(&host).restorable, "still denied");

    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"full_access","reminders":"full_access"}"#,
    )));
    let report = access_report(&host);
    assert!(report.restorable);
    assert_eq!(report.repair, AccessRepair::None);
}

#[test]
fn reads_the_access_status_contract() {
    // The shapes both native bridges write, read through the adapter. Here
    // and not beside the adapter: that may leave this repository, the
    // contract does not. check-ffi-bridges.mjs
    // holds the writers' key paths to the same samples; a key Rust does
    // not read is ignored without a word, so this is where a renamed one
    // shows on the reading side.
    const CONTRACT: &str = include_str!("../../../../shared/contracts/deviceAccessStatus.json");
    let contract: Value = serde_json::from_str(CONTRACT).unwrap();
    let samples = contract["samples"].as_array().unwrap();
    assert!(samples.len() >= 12, "the contract lost its samples");
    for sample in samples {
        let name = sample["name"].as_str().unwrap();
        let platform = sample["platform"].as_str();
        assert!(
            matches!(platform, Some("ios" | "android")),
            "{name}: platform {platform:?}"
        );
        let status: &'static str = Box::leak(sample["status"].to_string().into_boxed_str());
        let provider = AccessBridge(status);
        assert_eq!(
            provider.supports_reminders(),
            platform == Some("ios"),
            "{name}: only iOS has a reminders store"
        );
        let calendar: OsAccess = serde_json::from_value(sample["calendar"].clone()).unwrap();
        let tasks: Option<OsAccess> = serde_json::from_value(sample["tasks"].clone()).unwrap();
        let settled: Vec<String> =
            serde_json::from_value(sample["settledByGrant"].clone()).unwrap();
        let read = read_device_access(&provider);
        assert_eq!(read.calendar, calendar, "{name}");
        assert_eq!(read.tasks, tasks, "{name}");
        assert_eq!(read.settled_by_grant(), settled, "{name}");
        assert_eq!(
            adapter_device_calendar::device_access(&provider),
            (calendar, tasks),
            "{name}"
        );
    }
}

/// A bridge with full access that answers every read, create and update
/// with one canned event row and records the JSON a create or an update
/// hands it.
struct RowBridge {
    row: String,
    /// The calendar listing the bridge answers; empty, none.
    calendars: String,
    written: Mutex<Vec<String>>,
}

impl DeviceCalendarProvider for RowBridge {
    fn request_access(&self, _: bool, _: bool) -> cal_core::Result<bool> {
        unreachable!("reading events asks nobody")
    }
    fn supports_reminders(&self) -> bool {
        false
    }
    fn list_calendars(&self) -> cal_core::Result<String> {
        if self.calendars.is_empty() {
            return Err(unavailable());
        }
        Ok(self.calendars.clone())
    }
    fn get_events(&self, _: &str, _: &str, _: &str) -> cal_core::Result<String> {
        Ok(format!("[{}]", self.row))
    }
    fn create_event(&self, _: &str, json: &str) -> cal_core::Result<String> {
        self.written.lock().unwrap().push(json.to_string());
        Ok(self.row.clone())
    }
    fn update_event(&self, json: &str) -> cal_core::Result<String> {
        self.written.lock().unwrap().push(json.to_string());
        Ok(self.row.clone())
    }
    fn delete_event(&self, _: &str) -> cal_core::Result<()> {
        Err(unavailable())
    }
    fn list_reminder_lists(&self) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn get_reminders(&self, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn create_reminder(&self, _: &str, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn update_reminder(&self, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn delete_reminder(&self, _: &str) -> cal_core::Result<()> {
        Err(unavailable())
    }
    fn zone(&self) -> String {
        "Europe/Berlin".into()
    }
    fn get_series(&self, _: &str, _: &str) -> cal_core::Result<String> {
        Err(unavailable())
    }
    fn access_status(&self) -> String {
        r#"{"events":"granted","reminders":null}"#.to_string()
    }
}

#[test]
fn reads_the_event_zones_contract() {
    // The zone keys both native bridges write into an event row and read
    // from a write (3e), through the adapter. Here and not beside it, as for
    // the access status.
    // check-ffi-bridges.mjs holds each bridge's keys to the same file.
    use cal_core::CalendarFeature;
    const CONTRACT: &str = include_str!("../../../../shared/contracts/deviceEventZones.json");
    let contract: Value = serde_json::from_str(CONTRACT).unwrap();
    let samples = contract["samples"].as_array().unwrap();
    assert!(samples.len() >= 9, "the contract lost its samples");
    let keys = |platform: &str, use_: &str| -> Vec<String> {
        serde_json::from_value(contract["keys"][platform][use_].clone()).unwrap()
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let range = cal_core::DateRange::new(
        "2026-06-01T00:00:00Z".parse().unwrap(),
        "2026-07-01T00:00:00Z".parse().unwrap(),
    );
    for sample in samples {
        let name = sample["name"].as_str().unwrap();
        let platform = sample["platform"].as_str().unwrap();
        assert!(matches!(platform, "ios" | "android"), "{name}: {platform}");
        let row_keys = sample["row"].as_object().unwrap();
        for key in row_keys.keys() {
            assert!(
                keys(platform, "read").contains(key),
                "{name}: {key} is no key the {platform} bridge reads"
            );
        }
        let mut row = json!({
            "id": "41#1782032400",
            "calendar_id": "7",
            "title": "Call",
            "start": "2026-06-21T09:00:00Z",
            "end": "2026-06-21T10:00:00Z",
            "all_day": sample["allDay"].as_bool().unwrap(),
        });
        row.as_object_mut().unwrap().extend(row_keys.clone());
        let bridge = Arc::new(RowBridge {
            row: row.to_string(),
            calendars: String::new(),
            written: Mutex::new(Vec::new()),
        });
        let adapter = DeviceAdapter::new(bridge.clone());
        let read = runtime
            .block_on(adapter.get_events("7", range))
            .unwrap()
            .remove(0);
        assert_eq!(read.tzid.as_deref(), sample["tzid"].as_str(), "{name}");
        assert_eq!(
            read.end_tzid.as_deref(),
            sample["endTzid"].as_str(),
            "{name}"
        );
        // A save names every key the bridge reads from a write, null or
        // not: a key it does not find reads as "no zone".
        runtime.block_on(adapter.update_event(read)).unwrap();
        let written: Value = serde_json::from_str(&bridge.written.lock().unwrap()[0]).unwrap();
        for key in keys(platform, "write") {
            assert!(
                written.get(&key).is_some(),
                "{name}: a save does not name {key}: {written}"
            );
        }
    }
}

#[test]
fn reads_the_calendar_zone_facts_of_the_contract() {
    // What each bridge's listCalendars says of a calendar's zones (T8,
    // DESIGN-event-time-zone.md), read through the provider the host
    // builds: the end zone and the zone names are the platform's own
    // statement (P2), no occurrence zone and no zone taken away the
    // adapter's (T9, A1, H3). A bridge that leaves the keys out keeps no
    // end zone and every zone. check-ffi-bridges.mjs holds each bridge's
    // listing to the same file.
    use cal_core::CalendarFeature;
    const CONTRACT: &str = include_str!("../../../../shared/contracts/deviceEventZones.json");
    let contract: Value = serde_json::from_str(CONTRACT).unwrap();
    let facts = contract["calendar"]["facts"].as_object().unwrap();
    assert_eq!(
        facts.keys().map(String::as_str).collect::<Vec<_>>(),
        ["android", "ios"]
    );
    let names = &contract["calendar"]["zoneNames"];
    let key = names["key"].as_str().unwrap();
    let keeps: Vec<String> = serde_json::from_value(names["keeps"].clone()).unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let row_said = |said: &serde_json::Map<String, Value>| {
        let mut row = json!({ "id": "7", "name": "Kalender" });
        row.as_object_mut().unwrap().extend(said.clone());
        row
    };
    let listed = |said: &serde_json::Map<String, Value>| {
        let row = row_said(said);
        let bridge = Arc::new(RowBridge {
            row: String::new(),
            calendars: format!("[{row}]"),
            written: Mutex::new(Vec::new()),
        });
        let adapter = DeviceAdapter::new(bridge);
        runtime
            .block_on(adapter.list_calendars())
            .unwrap()
            .remove(0)
    };
    for (platform, said) in facts {
        let mut said = said.as_object().unwrap().clone();
        said.insert(key.to_string(), names["sample"].clone());
        let calendar = listed(&said);
        assert_eq!(
            calendar.end_zone,
            said["end_zone"].as_bool().unwrap(),
            "{platform}"
        );
        assert_eq!(
            calendar.time_zones,
            cal_core::CalendarZones::Only(keeps.clone()),
            "{platform}"
        );
        assert!(!calendar.occurrence_zone, "{platform}");
        assert!(!calendar.clears_zone, "{platform}");
    }
    let bare = listed(&serde_json::Map::new());
    assert!(!bare.end_zone);
    assert_eq!(bare.time_zones, cal_core::CalendarZones::Every);
    // A new event's zone goes out as the platform lists it; an update
    // sends a read zone as read (3a), though the list names it otherwise,
    // and a zone it names anew as a create does (2f).
    let mut said = serde_json::Map::new();
    said.insert(key.to_string(), names["sample"].clone());
    let event = json!({
        "id": "41", "calendar_id": "7", "title": "Call",
        "start": "2026-06-21T09:00:00Z", "end": "2026-06-21T10:00:00Z",
        "all_day": false, "tzid": "Europe/Berlin"
    });
    let range = cal_core::DateRange::new(
        "2026-06-01T00:00:00Z".parse().unwrap(),
        "2026-07-01T00:00:00Z".parse().unwrap(),
    );
    let bridge_for = |row: &Value| {
        let bridge = Arc::new(RowBridge {
            row: row.to_string(),
            calendars: format!("[{}]", row_said(&said)),
            written: Mutex::new(Vec::new()),
        });
        let adapter = DeviceAdapter::new(bridge.clone());
        (bridge, adapter)
    };
    let last_written = |bridge: &RowBridge| -> Value {
        serde_json::from_str(bridge.written.lock().unwrap().last().unwrap()).unwrap()
    };
    for (chosen, sent) in names["writes"].as_object().unwrap() {
        let (bridge, adapter) = bridge_for(&event);
        let read = runtime
            .block_on(adapter.get_events("7", range))
            .unwrap()
            .remove(0);
        runtime
            .block_on(adapter.create_event(
                "7",
                cal_core::NewEvent {
                    title: read.title.clone(),
                    description: None,
                    location: None,
                    start: read.start,
                    end: read.end,
                    all_day: false,
                    recurrence: None,
                    tzid: Some(chosen.clone()),
                    end_tzid: None,
                    color_label: None,
                    color_hex: None,
                    reminders: Vec::new(),
                    sound: None,
                    attendees: Vec::new(),
                    send_invitations: false,
                    organizer: None,
                    organized_elsewhere: false,
                    uid_to_keep: None,
                    key: None,
                    resumes: None,
                    keeps_invitation: false,
                    invites_by_file: false,
                    changed_occurrences: Vec::new(),
                },
            ))
            .unwrap();
        assert_eq!(&last_written(&bridge)["tzid"], sent, "{chosen}");
        let mut stored = event.clone();
        stored["tzid"] = json!(chosen);
        let (bridge, adapter) = bridge_for(&stored);
        let read = runtime
            .block_on(adapter.get_events("7", range))
            .unwrap()
            .remove(0);
        runtime
            .block_on(adapter.update_event(read.clone()))
            .unwrap();
        assert_eq!(last_written(&bridge)["tzid"], json!(chosen), "{chosen}");
        // A zone the edit names anew (the host marks it, 2f) goes out
        // as a create's does.
        runtime
            .block_on(adapter.update_event(cal_core::Event {
                zone_changed: true,
                ..read
            }))
            .unwrap();
        assert_eq!(&last_written(&bridge)["tzid"], sent, "{chosen}");
    }
}

#[test]
fn a_grant_this_run_settles_reminders_stated_as_never_asked() {
    // The field case (decision 187): both granted at the start prompt,
    // then iOS stated "never asked" for the reminders for the rest of the
    // run. The reminders were withheld on the strength of that status;
    // the grant makes them full, nothing is asked or repaired, and the
    // withheld family is read again.
    let withheld = cal_core::Error::AccessNotGranted("reminders: NotAsked".into());
    let (_dir, host) = open_host();
    let account = with_device_account(&host);
    host.cache
        .mark_failure(
            &account,
            SyncScope::TaskLists,
            "",
            &withheld,
            host_core::cache::Attempt::Background { generation: 0 },
        )
        .unwrap();
    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"full_access","reminders":"not_determined","granted_this_run":{"events":true,"reminders":true}}"#,
    )));
    let report = access_report(&host);
    assert_eq!(report.tasks, Some(OsAccess::Full));
    assert_eq!(report.ask_now, None);
    assert_eq!(report.repair, AccessRepair::None);
    assert!(report.restorable);

    // Without the grant the same status is asked about, as before.
    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"full_access","reminders":"not_determined"}"#,
    )));
    let report = access_report(&host);
    assert_eq!(report.tasks, Some(OsAccess::NotAsked));
    assert_eq!(report.repair, AccessRepair::Ask);
    assert!(!report.restorable);
}

#[test]
fn full_access_without_a_withheld_store_restores_nothing() {
    let (_dir, host) = open_host();
    with_device_account(&host);
    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"full_access","reminders":"full_access"}"#,
    )));
    assert!(!access_report(&host).restorable);
}

#[test]
fn a_second_device_account_is_refused() {
    // Two "This device" accounts showed every device calendar twice, and
    // a write landed in whichever account last claimed the calendar
    // (decision 183). The screen leads to the existing one; the core
    // refuses regardless.
    let (_dir, host) = open_host();
    host.set_device_provider(Arc::new(AccessBridge(
        r#"{"events":"full_access","reminders":"full_access"}"#,
    )));
    let add = || {
        host.ask(
            "add_device_calendar",
            json!({ "display_name": "Dieses Gerät" }),
        )
    };
    add().expect("the first one");
    let read = || !host.told("cache_refresh").is_empty();
    assert!(within(Duration::from_secs(30), read), "added, and not read");
    let refused = add().unwrap_err();
    assert_eq!(refused.code, "conflict");
    assert!(refused.message.contains("device_calendar"), "{refused:?}");
    assert_eq!(host.device_accounts().len(), 1);
}
