//! The binding: what crosses it, and what the phone's side becomes behind it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use adapter_device_calendar::DeviceCalendarProvider;

use crate::device_store::{BridgeDeviceProvider, DeviceCalError, DeviceEventStoreBridge};
use crate::host::{host_lane, Host, HostLane};
use crate::keychain::{KeychainBridge, KeychainError};
use crate::observers::CacheObserverBridge;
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
struct Hears(Mutex<Vec<String>>);

impl CacheObserverBridge for Hears {
    fn cache_updated(&self, payload_json: String) {
        self.0.lock().unwrap().push(payload_json);
    }
    fn refresh_status(&self, _: String) {}
    fn pending_changed(&self) {}
}

/// The phone's own host: its keychain holds the credentials, its observer hears
/// what changed, and a call is waited for.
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
    assert_eq!(refused["error"]["code"], "invalid_input");

    assert_eq!(host.next_pending_in().unwrap(), None);
    assert_eq!(host.send_pending_within(10_000).unwrap(), None);
}

#[test]
fn a_call_has_the_queue_of_its_lane() {
    assert_eq!(host_lane("get_events".into()), HostLane::Read);
    assert_eq!(host_lane("create_event".into()), HostLane::Send);
}

/// A native store that is closed to Aperio.
struct Denied;

impl DeviceEventStoreBridge for Denied {
    fn request_access(&self, _: bool, _: bool) -> Result<bool, DeviceCalError> {
        Ok(false)
    }
    fn supports_reminders(&self) -> bool {
        true
    }
    fn list_calendars(&self) -> Result<String, DeviceCalError> {
        Err(DeviceCalError::PermissionDenied)
    }
    fn get_events(&self, _: String, _: String, _: String) -> Result<String, DeviceCalError> {
        Err(DeviceCalError::Unavailable)
    }
    fn create_event(&self, _: String, _: String) -> Result<String, DeviceCalError> {
        Err(DeviceCalError::PermissionDenied)
    }
    fn update_event(&self, _: String) -> Result<String, DeviceCalError> {
        Err(DeviceCalError::PermissionDenied)
    }
    fn delete_event(&self, _: String) -> Result<(), DeviceCalError> {
        Err(DeviceCalError::PermissionDenied)
    }
    fn list_reminder_lists(&self) -> Result<String, DeviceCalError> {
        Err(DeviceCalError::PermissionDenied)
    }
    fn get_reminders(&self, _: String) -> Result<String, DeviceCalError> {
        Err(DeviceCalError::PermissionDenied)
    }
    fn create_reminder(&self, _: String, _: String) -> Result<String, DeviceCalError> {
        Err(DeviceCalError::PermissionDenied)
    }
    fn update_reminder(&self, _: String) -> Result<String, DeviceCalError> {
        Err(DeviceCalError::PermissionDenied)
    }
    fn delete_reminder(&self, _: String) -> Result<(), DeviceCalError> {
        Err(DeviceCalError::PermissionDenied)
    }
    fn access_status(&self) -> String {
        "{}".into()
    }
}

/// A withheld permission is a refusal, not "unsupported": that reads as "no
/// delta" in the cache and as "read-only" elsewhere.
#[test]
fn a_withheld_permission_is_an_access_refusal() {
    let provider = BridgeDeviceProvider {
        bridge: Arc::new(Denied),
    };
    assert!(matches!(
        provider.list_calendars(),
        Err(cal_core::Error::AccessNotGranted(_))
    ));
    assert!(matches!(
        provider.get_events("7", "", ""),
        Err(cal_core::Error::Unsupported(_))
    ));
}
