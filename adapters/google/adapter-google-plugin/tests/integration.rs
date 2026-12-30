//! Smoke test for the Google plugin (ABI v2).

use std::sync::Arc;

use plugin_sdk::cal_core::{CalendarFeature, TasksFeature};
use plugin_sdk::plugin_core::{
    manager::PluginManager,
    shim::{FfiCalendarAdapter, FfiContactsAdapter, FfiTasksAdapter},
};

fn register() -> PluginManager {
    let manager = PluginManager::new(plugin_sdk::cal_core::VERSION);
    manager
        .register_linked(adapter_google_plugin::linked())
        .expect("register");
    manager
}

fn open_one(manager: &PluginManager, access: &str) -> Arc<plugin_sdk::plugin_core::LoadedInstance> {
    let loaded = manager.get("com.aperio.cal-adapter-google").unwrap();
    let cfg = serde_json::json!({
        "client_id": "test-client",
        "client_secret": "test-secret",
        "access_token": access,
        "refresh_token": "1//test-refresh",
        "expires_at": "2099-01-01T00:00:00Z",
        "scope": null,
    });
    manager
        .open_instance(loaded, &cfg.to_string())
        .expect("open")
}

#[test]
fn google_plugin_exposes_all_three_surfaces() {
    let manager = register();
    let inst = open_one(&manager, "ya29.first");
    let calendars = FfiCalendarAdapter::new(inst.clone()).expect("calendar slot present");
    let tasks = FfiTasksAdapter::new(inst.clone()).expect("tasks slot present");
    // What it leaves empty is not asked (stage 4-4).
    assert!(calendars.offers_changes());
    assert!(!tasks.offers_changes());
    assert!(!tasks.offers_sections());
    assert!(!tasks.offers_current_user());
    let _contacts: Arc<FfiContactsAdapter> =
        Arc::new(FfiContactsAdapter::new(inst).expect("contacts slot present"));
}

#[test]
fn multiple_google_accounts_get_distinct_handles() {
    let manager = register();
    let work = open_one(&manager, "ya29.work");
    let private = open_one(&manager, "ya29.private");
    assert_ne!(work.handle() as usize, private.handle() as usize);
}
