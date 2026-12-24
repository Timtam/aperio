//! Smoke test for the Vikunja plugin (ABI v2).

use std::sync::Arc;

use plugin_sdk::cal_core::TasksFeature;
use plugin_sdk::plugin_core::{
    abi::AperioPlugin,
    manager::PluginManager,
    manifest::PluginManifest,
    shim::{FfiCalendarAdapter, FfiContactsAdapter, FfiTasksAdapter},
    Capability, PluginType, ABI_VERSION,
};

fn manifest() -> PluginManifest {
    PluginManifest {
        id: "com.aperio.cal-adapter-vikunja".into(),
        name: "Aperio Vikunja".into(),
        version: "0.1.0".into(),
        plugin_type: PluginType::Adapter,
        capabilities: vec![Capability::Tasks],
        abi_version: ABI_VERSION,
        min_app_version: "0.1.0".into(),
        author: Some("Aperio Contributors".into()),
        description: Some("Bundled".into()),
        signed: false,
        recurrence: Default::default(),
        reminders: Default::default(),
        tasks: Default::default(),
        account: None,
        adapter_kind: None,
        single_instance: false,
        min_call_gap_ms: 0,
        adopts_adapter_kinds: Vec::new(),
        kind_names: Default::default(),
        file_imports: Vec::new(),
        strings: Default::default(),
    }
}

fn register() -> PluginManager {
    let m = PluginManager::new("0.1.0");
    let d: *mut AperioPlugin = unsafe { adapter_vikunja_plugin::build_descriptor() };
    assert!(!d.is_null());
    let dx: unsafe extern "C" fn(*mut AperioPlugin) = adapter_vikunja_plugin::DESTROY_FN;
    m.register_static(manifest(), d, dx).unwrap();
    m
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
