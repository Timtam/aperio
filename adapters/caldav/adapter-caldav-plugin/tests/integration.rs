//! Smoke test for the CalDAV plugin (ABI v2).

use std::sync::Arc;

use plugin_sdk::plugin_core::{
    manager::PluginManager,
    shim::{FfiCalendarAdapter, FfiContactsAdapter, FfiTasksAdapter},
};

fn register() -> PluginManager {
    let manager = PluginManager::new(plugin_sdk::cal_core::VERSION);
    manager
        .register_linked(adapter_caldav_plugin::linked())
        .expect("register");
    manager
}

fn open_one(
    manager: &PluginManager,
    server: &str,
    user: &str,
) -> Arc<plugin_sdk::plugin_core::LoadedInstance> {
    let loaded = manager.get("com.aperio.cal-adapter-caldav").unwrap();
    let cfg = serde_json::json!({
        "server_url": server,
        "username": user,
        "auth_kind": "basic",
        "secret": "hunter2",
    });
    manager
        .open_instance(loaded, &cfg.to_string())
        .expect("open")
}

#[test]
fn caldav_plugin_exposes_all_three_surfaces() {
    let manager = register();
    let inst = open_one(&manager, "https://caldav.example.invalid/", "alice");
    let _cal: Arc<FfiCalendarAdapter> =
        Arc::new(FfiCalendarAdapter::new(inst.clone()).expect("calendar slot present"));
    let _tasks: Arc<FfiTasksAdapter> =
        Arc::new(FfiTasksAdapter::new(inst.clone()).expect("tasks slot present"));
    let _contacts: Arc<FfiContactsAdapter> =
        Arc::new(FfiContactsAdapter::new(inst).expect("contacts slot present"));
}

#[test]
fn multiple_caldav_accounts_get_distinct_handles() {
    let manager = register();
    let icloud = open_one(&manager, "https://caldav.icloud.com/", "user@icloud.com");
    let nextcloud = open_one(&manager, "https://cloud.example.org/", "alice");
    assert_ne!(icloud.handle() as usize, nextcloud.handle() as usize);
}
