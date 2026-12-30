//! Smoke test for the EWS plugin (ABI v2).

use std::sync::Arc;

use plugin_sdk::plugin_core::{
    manager::PluginManager,
    shim::{FfiCalendarAdapter, FfiContactsAdapter, FfiTasksAdapter},
};

fn register() -> PluginManager {
    let manager = PluginManager::new(plugin_sdk::cal_core::VERSION);
    manager
        .register_linked(adapter_ews_plugin::linked())
        .expect("register");
    manager
}

fn open_one(
    manager: &PluginManager,
    endpoint: &str,
) -> Arc<plugin_sdk::plugin_core::LoadedInstance> {
    let loaded = manager.get("com.aperio.cal-adapter-ews").unwrap();
    let cfg = serde_json::json!({
        "endpoint": endpoint,
        "username": "alice@example.invalid",
        "password": "hunter2",
    });
    manager
        .open_instance(loaded, &cfg.to_string())
        .expect("open")
}

#[test]
fn ews_plugin_exposes_all_three_surfaces() {
    let manager = register();
    let inst = open_one(&manager, "https://mail.example.invalid/EWS/Exchange.asmx");
    let _cal: Arc<FfiCalendarAdapter> =
        Arc::new(FfiCalendarAdapter::new(inst.clone()).expect("calendar slot present"));
    let _tasks: Arc<FfiTasksAdapter> =
        Arc::new(FfiTasksAdapter::new(inst.clone()).expect("tasks slot present"));
    let _contacts: Arc<FfiContactsAdapter> =
        Arc::new(FfiContactsAdapter::new(inst).expect("contacts slot present"));
}

#[test]
fn multiple_ews_servers_get_distinct_handles() {
    let manager = register();
    let on_prem = open_one(
        &manager,
        "https://exchange.intern.invalid/EWS/Exchange.asmx",
    );
    let kerio = open_one(&manager, "https://kerio.intern.invalid/EWS/Exchange.asmx");
    assert_ne!(on_prem.handle() as usize, kerio.handle() as usize);
}
