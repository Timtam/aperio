//! Smoke test for the FTPS sync plugin (ABI v2).

use std::sync::Arc;

use plugin_sdk::plugin_core::{manager::PluginManager, shim::FfiSyncAdapter};

fn make_manager() -> PluginManager {
    let manager = PluginManager::new(plugin_sdk::cal_core::VERSION);
    manager
        .register_linked(adapter_ftp_plugin::linked())
        .expect("register");
    manager
}

fn open_one(manager: &PluginManager, host: &str) -> Arc<plugin_sdk::plugin_core::LoadedInstance> {
    let loaded = manager
        .get("com.aperio.sync-adapter-ftp")
        .expect("registered");
    let cfg = serde_json::json!({
        "host": host,
        "port": 21,
        "user": "tester",
        "password": "swordfish",
        "path": "/aperio",
        "mode": "explicit",
    });
    manager
        .open_instance(loaded, &cfg.to_string())
        .expect("open")
}

#[test]
fn plugin_loads_and_wraps_through_ffi_sync_adapter() {
    let manager = make_manager();
    let inst = open_one(&manager, "ftp.example.invalid");
    let _adapter: Arc<FfiSyncAdapter> =
        Arc::new(FfiSyncAdapter::new(inst).expect("vtable surface"));
}

#[test]
fn multiple_ftp_servers_get_distinct_handles() {
    let manager = make_manager();
    let a = open_one(&manager, "ftp1.example.invalid");
    let b = open_one(&manager, "ftp2.example.invalid");
    assert_ne!(a.handle() as usize, b.handle() as usize);
}
