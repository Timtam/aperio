//! The binding: what crosses it, and what the phone's side becomes behind it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use adapter_device_calendar::DeviceCalendarProvider;
use host_core::cache::{CacheObserver, CacheRefreshStatus, CacheUpdatedPayload};

use crate::device_store::{BridgeDeviceProvider, DeviceCalError, DeviceEventStoreBridge};
use crate::host::{host_lane, millis, Host, HostLane};
use crate::keychain::{KeychainBridge, KeychainError};
use crate::observers::{CacheObserverBridge, Later};
use crate::BridgeError;

#[test]
fn a_rule_answers_and_a_call_out_of_step_is_named() {
    let ask = |name: &str, arguments: &str| crate::core_rule(name.into(), arguments.into());
    assert_eq!(ask("is_important", r#"["high"]"#).unwrap(), "true");
    for (name, arguments) in [("is_important", "[]"), ("prioritise", "[]")] {
        let refused = ask(name, arguments).unwrap_err();
        assert!(
            matches!(&refused, BridgeError::Rule { name: named, .. } if named == name),
            "{refused:?}"
        );
    }
}

#[test]
fn a_comparison_crosses_as_a_sign() {
    let compare = |a: &str, b: &str| crate::compare_titles(a.into(), b.into(), "de".into());
    assert_eq!(compare("Kapitel 2", "Kapitel 10"), -1);
    assert_eq!(compare("Kapitel 10", "Kapitel 2"), 1);
    assert_eq!(compare("Kapitel 2", "Kapitel 2"), 0);
}

/// The phone's keychain, in memory.
#[derive(Default)]
struct Keychain(Mutex<HashMap<(String, String), String>>);

impl KeychainBridge for Keychain {
    fn store(&self, account_id: String, slot: String, value: String) -> Result<(), KeychainError> {
        self.0.lock().unwrap().insert((account_id, slot), value);
        Ok(())
    }
    fn retrieve(&self, account_id: String, slot: String) -> Result<String, KeychainError> {
        let held = self.0.lock().unwrap().get(&(account_id, slot)).cloned();
        held.ok_or(KeychainError::NotFound)
    }
    fn delete(&self, account_id: String, slot: String) -> Result<(), KeychainError> {
        self.0.lock().unwrap().remove(&(account_id, slot));
        Ok(())
    }
    fn delete_all(&self, account_id: String) -> Result<(), KeychainError> {
        self.0
            .lock()
            .unwrap()
            .retain(|(acc, _), _| *acc != account_id);
        Ok(())
    }
}

#[derive(Default)]
struct Hears(Mutex<Vec<(&'static str, String)>>);

impl Hears {
    fn heard(&self, what: &'static str, json: String) {
        self.0.lock().unwrap().push((what, json));
    }

    fn has(&self, what: &str) -> bool {
        self.0.lock().unwrap().iter().any(|(kind, _)| *kind == what)
    }
}

impl CacheObserverBridge for Hears {
    fn cache_updated(&self, payload_json: String) {
        self.heard("updated", payload_json);
    }
    fn refresh_status(&self, status_json: String) {
        self.heard("status", status_json);
    }
    fn pending_changed(&self) {
        self.heard("pending", String::new());
    }
}

/// The phone's own host: its keychain holds the credentials, its observer hears
/// what goes on, and a call is waited for.
#[test]
fn the_host_opens_over_what_the_phone_brings() {
    let dir = tempfile::tempdir().unwrap();
    let keychain = Arc::new(Keychain::default());
    let db_path = dir.path().join("aperio.sqlite");
    let host = Host::open(
        db_path.to_string_lossy().into_owned(),
        Arc::clone(&keychain) as _,
    )
    .unwrap();
    let hears = Arc::new(Hears::default());
    host.set_cache_observer(Arc::clone(&hears) as _);

    let added = host.call(
        "connect_account".into(),
        serde_json::json!({ "request": {
            "adapter_kind": "vikunja",
            "display_name": "Tasks",
            "values": { "server_url": "https://vikunja.example.invalid/", "token": "tok_123" },
        }})
        .to_string(),
    );
    let added: serde_json::Value = serde_json::from_str(&added).unwrap();
    let id = added["ok"]["id"].as_str().unwrap().to_string();
    let token = keychain.retrieve(id.clone(), "api_token".into());
    assert_eq!(token.unwrap(), "tok_123");

    let refused = host.call("delete_account".into(), r#"{"id":"local"}"#.into());
    let refused: serde_json::Value = serde_json::from_str(&refused).unwrap();
    assert_eq!(refused["error"]["code"], "forbidden");

    assert!(!hears.has("status"));
    host.call("refresh_external_cache".into(), "{}".into());
    let heard = (0..600).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(50));
        hears.has("status")
    });
    assert!(heard, "nobody was told of the pass");

    host.call("delete_account".into(), by_id(&id));
    assert!(keychain.0.lock().unwrap().is_empty(), "its token stayed");

    assert_eq!(host.next_pending_in().unwrap(), None);
    assert_eq!(host.send_pending_within(10_000).unwrap(), None);
}

fn by_id(id: &str) -> String {
    serde_json::json!({ "id": id }).to_string()
}

/// What is said by itself keeps its kind on the way to JavaScript.
#[test]
fn each_thing_the_host_tells_arrives_as_what_it_is() {
    let later = Later::<dyn CacheObserverBridge>::new();
    // Nobody is there yet.
    later.pending_changed();
    let hears = Arc::new(Hears::default());
    later.set(Arc::clone(&hears) as _);
    later.cache_updated(&CacheUpdatedPayload {
        scope: "events".into(),
        account_id: "a".into(),
        container_id: "c".into(),
    });
    later.refresh_status(&CacheRefreshStatus {
        refreshing: false,
        last_refreshed_at: None,
        total_targets: None,
        fetched_targets: None,
        outcome: None,
    });
    later.pending_changed();
    let heard = hears.0.lock().unwrap();
    let kinds: Vec<_> = heard.iter().map(|(kind, _)| *kind).collect();
    assert_eq!(kinds, ["updated", "status", "pending"]);
    assert!(heard[0].1.contains(r#""container_id":"c""#), "{heard:?}");
    assert!(heard[1].1.contains(r#""refreshing":false"#), "{heard:?}");
}

/// Android plans its next job with it, in milliseconds.
#[test]
fn the_wait_until_the_next_change_goes_is_told_in_milliseconds() {
    use std::time::Duration;
    assert_eq!(millis(Some(Duration::from_secs(30))), Some(30_000));
    assert_eq!(millis(Some(Duration::MAX)), Some(u64::MAX));
    assert_eq!(millis(None), None);
}

/// iOS may open a second host in one process, to look where the database is.
/// The log is the process's and there is one: the second neither makes it anew,
/// which would panic, nor is without it.
#[test]
fn a_second_host_opens_on_the_log_that_is_there() {
    let dirs = [(); 2].map(|()| tempfile::tempdir().unwrap());
    let hosts = dirs.each_ref().map(|dir| {
        let db_path = dir.path().join("aperio.sqlite");
        let db_path = db_path.to_string_lossy().into_owned();
        Host::open(db_path, Arc::new(Keychain::default())).unwrap()
    });
    assert!(crate::logging::logs_dir().is_some());
    for host in &hosts {
        let level = host.call("set_log_level".into(), r#"{"level":"info"}"#.into());
        assert_eq!(level, r#"{"ok":null}"#);
        let recent = host.call("get_recent_logs".into(), "{}".into());
        assert!(recent.starts_with(r#"{"ok":"#), "{recent}");
    }
}

#[test]
fn a_call_has_the_queue_of_its_lane() {
    assert_eq!(host_lane("get_events".into()), HostLane::Read);
    assert_eq!(host_lane("create_event".into()), HostLane::Send);
}

/// A native store that notes what it is asked, and is closed to Aperio where it
/// is asked for a list.
#[derive(Default)]
struct Store(Mutex<Vec<String>>);

impl Store {
    fn noted(&self, asked: &[&str]) -> Result<String, DeviceCalError> {
        self.0.lock().unwrap().push(asked.join(" "));
        Ok(format!("{} answered", asked[0]))
    }
}

impl DeviceEventStoreBridge for Store {
    fn request_access(&self, events: bool, reminders: bool) -> Result<bool, DeviceCalError> {
        self.noted(&["access", &events.to_string(), &reminders.to_string()])?;
        Ok(events)
    }
    fn supports_reminders(&self) -> bool {
        true
    }
    fn list_calendars(&self) -> Result<String, DeviceCalError> {
        Err(DeviceCalError::PermissionDenied)
    }
    fn get_events(&self, id: String, from: String, to: String) -> Result<String, DeviceCalError> {
        self.noted(&["events", &id, &from, &to])
    }
    fn create_event(&self, calendar: String, event: String) -> Result<String, DeviceCalError> {
        self.noted(&["create_event", &calendar, &event])
    }
    fn update_event(&self, event: String) -> Result<String, DeviceCalError> {
        self.noted(&["update_event", &event])
    }
    fn delete_event(&self, id: String) -> Result<(), DeviceCalError> {
        self.noted(&["delete_event", &id]).map(drop)
    }
    fn list_reminder_lists(&self) -> Result<String, DeviceCalError> {
        Err(DeviceCalError::Unavailable)
    }
    fn get_reminders(&self, list: String) -> Result<String, DeviceCalError> {
        self.noted(&["reminders", &list])
    }
    fn create_reminder(&self, list: String, task: String) -> Result<String, DeviceCalError> {
        self.noted(&["create_reminder", &list, &task])
    }
    fn update_reminder(&self, task: String) -> Result<String, DeviceCalError> {
        self.noted(&["update_reminder", &task])
    }
    fn delete_reminder(&self, id: String) -> Result<(), DeviceCalError> {
        self.noted(&["delete_reminder", &id]).map(drop)
    }
    fn access_status(&self) -> String {
        "status".into()
    }
}

/// Most of what crosses is text beside text, and two of them swapped compile.
#[test]
fn the_phones_store_is_asked_what_the_adapter_asks() {
    let store = Arc::new(Store::default());
    let provider = BridgeDeviceProvider {
        bridge: Arc::clone(&store) as _,
    };
    let answered = |got: cal_core::Result<String>, by: &str| {
        assert_eq!(got.unwrap(), format!("{by} answered"));
    };
    assert!(provider.request_access(true, false).unwrap());
    assert!(provider.supports_reminders());
    assert_eq!(provider.access_status(), "status");
    answered(provider.get_events("cal", "from", "to"), "events");
    answered(provider.create_event("cal", "new"), "create_event");
    answered(provider.update_event("event"), "update_event");
    provider.delete_event("event-id").unwrap();
    answered(provider.get_reminders("list"), "reminders");
    answered(provider.create_reminder("list", "new"), "create_reminder");
    answered(provider.update_reminder("task"), "update_reminder");
    provider.delete_reminder("task-id").unwrap();
    assert_eq!(
        *store.0.lock().unwrap(),
        [
            "access true false",
            "events cal from to",
            "create_event cal new",
            "update_event event",
            "delete_event event-id",
            "reminders list",
            "create_reminder list new",
            "update_reminder task",
            "delete_reminder task-id",
        ]
    );
}

/// A withheld permission is a refusal, not "unsupported": that reads as "no
/// delta" in the cache and as "read-only" elsewhere.
#[test]
fn a_withheld_permission_is_an_access_refusal() {
    let provider = BridgeDeviceProvider {
        bridge: Arc::new(Store::default()),
    };
    assert!(matches!(
        provider.list_calendars(),
        Err(cal_core::Error::AccessNotGranted(_))
    ));
    assert!(matches!(
        provider.list_reminder_lists(),
        Err(cal_core::Error::Unsupported(_))
    ));
}
