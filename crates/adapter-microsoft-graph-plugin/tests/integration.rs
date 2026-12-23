//! Smoke test for the Microsoft Graph plugin.

use std::sync::Arc;

use plugin_sdk::plugin_core::{
    abi::AperioPlugin,
    manager::PluginManager,
    manifest::PluginManifest,
    shim::{FfiCalendarAdapter, FfiContactsAdapter, FfiTasksAdapter},
    Capability, PluginType, ABI_VERSION,
};

fn manifest() -> PluginManifest {
    PluginManifest {
        id: "com.aperio.cal-adapter-microsoft-graph".into(),
        name: "Aperio Microsoft 365".into(),
        version: "0.1.0".into(),
        plugin_type: PluginType::Adapter,
        capabilities: vec![Capability::Calendar, Capability::Contacts],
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
    let d: *mut AperioPlugin = unsafe { adapter_microsoft_graph_plugin::build_descriptor() };
    assert!(!d.is_null());
    let dx: unsafe extern "C" fn(*mut AperioPlugin) = adapter_microsoft_graph_plugin::DESTROY_FN;
    m.register_static(manifest(), d, dx).unwrap();
    m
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

#[test]
fn manifest_capabilities_match_vtable() {
    // The shipped plugin.json, not the hand-built copy above: it is what the
    // host reads, so it is what has to agree with the vtable.
    let m = PluginManifest::from_bytes(adapter_microsoft_graph_plugin::MANIFEST)
        .expect("plugin.json parses");
    assert!(m.has_capability(&Capability::Calendar));
    assert!(!m.has_capability(&Capability::Tasks));
    assert!(m.has_capability(&Capability::Contacts));
}
