//! Smoke test for the Microsoft Graph plugin.

use std::sync::Arc;

use plugin_sdk::plugin_core::{
    manager::PluginManager,
    shim::{FfiCalendarAdapter, FfiContactsAdapter, FfiTasksAdapter},
};

fn register() -> PluginManager {
    let manager = PluginManager::new(plugin_sdk::cal_core::VERSION);
    manager
        .register_linked(adapter_microsoft_graph_plugin::linked())
        .expect("register");
    manager
}

fn open_one(manager: &PluginManager, access: &str) -> Arc<plugin_sdk::plugin_core::LoadedInstance> {
    let loaded = manager
        .get("com.aperio.cal-adapter-microsoft-graph")
        .unwrap();
    let cfg = serde_json::json!({
        "client_id": "test-client",
        "authority": "common",
        "access_token": access,
        "refresh_token": "M.C5.test",
        "expires_at": "2099-01-01T00:00:00Z",
        "scope": null,
    });
    manager
        .open_instance(loaded, &cfg.to_string())
        .expect("open")
}

#[test]
fn graph_plugin_exposes_calendars_and_contacts_only() {
    let manager = register();
    let inst = open_one(&manager, "eyJ.first");
    let _cal: Arc<FfiCalendarAdapter> =
        Arc::new(FfiCalendarAdapter::new(inst.clone()).expect("calendar slot present"));
    let _contacts: Arc<FfiContactsAdapter> =
        Arc::new(FfiContactsAdapter::new(inst.clone()).expect("contacts slot present"));
    // Microsoft To Do was dropped (2026-11): no tasks slot.
    assert!(FfiTasksAdapter::new(inst).is_none(), "no tasks slot");
}

#[test]
fn multiple_outlook_accounts_get_distinct_handles() {
    let manager = register();
    let work = open_one(&manager, "eyJ.work");
    let personal = open_one(&manager, "eyJ.personal");
    assert_ne!(work.handle() as usize, personal.handle() as usize);
}
