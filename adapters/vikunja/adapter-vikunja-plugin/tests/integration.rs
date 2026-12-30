//! Smoke test for the Vikunja plugin (ABI v2).

use std::sync::Arc;

use plugin_sdk::cal_core::TasksFeature;
use plugin_sdk::plugin_core::{
    manager::PluginManager,
    shim::{FfiCalendarAdapter, FfiContactsAdapter, FfiTasksAdapter},
};

fn register() -> PluginManager {
    let manager = PluginManager::new(plugin_sdk::cal_core::VERSION);
    manager
        .register_linked(adapter_vikunja_plugin::linked())
        .expect("register");
    manager
}

fn open_one(
    manager: &PluginManager,
    server_url: &str,
    token: &str,
) -> Arc<plugin_sdk::plugin_core::LoadedInstance> {
    let loaded = manager.get("com.aperio.cal-adapter-vikunja").unwrap();
    let cfg = serde_json::json!({ "server_url": server_url, "token": token });
    manager
        .open_instance(loaded, &cfg.to_string())
        .expect("open")
}

#[test]
fn vikunja_plugin_wraps_through_ffi_tasks_adapter() {
    let manager = register();
    let inst = open_one(&manager, "https://a.example.invalid", "tok-a");
    let adapter = FfiTasksAdapter::new(inst).expect("tasks slot present");
    // What it leaves empty is not asked (stage 4-4).
    assert!(!adapter.offers_changes());
    assert!(adapter.offers_sections());
    assert!(adapter.offers_current_user());
}

#[test]
fn vikunja_plugin_has_no_calendar_or_contacts_slots() {
    let manager = register();
    let inst = open_one(&manager, "https://b.example.invalid", "tok-b");
    assert!(FfiCalendarAdapter::new(inst.clone()).is_none());
    assert!(FfiContactsAdapter::new(inst).is_none());
}

#[test]
fn multiple_vikunja_instances_get_distinct_handles() {
    let manager = register();
    let a = open_one(&manager, "https://server-a.example.invalid", "tok-a");
    let b = open_one(&manager, "https://server-b.example.invalid", "tok-b");
    assert_ne!(a.handle() as usize, b.handle() as usize);
}
