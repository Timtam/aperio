//! Smoke test for the Dropbox sync plugin (ABI v2).

use std::sync::Arc;

use plugin_sdk::plugin_core::{manager::PluginManager, shim::FfiSyncAdapter};

fn make_manager() -> PluginManager {
    let manager = PluginManager::new(plugin_sdk::cal_core::VERSION);
    manager
        .register_linked(adapter_dropbox_plugin::linked())
        .expect("register");
    manager
}

fn open_one(
    manager: &PluginManager,
    refresh_token: &str,
) -> Arc<plugin_sdk::plugin_core::LoadedInstance> {
    let loaded = manager
        .get("com.aperio.sync-adapter-dropbox")
        .expect("registered");
    let cfg = serde_json::json!({
        "client_id": "test-client-id",
        "client_secret": "",
        "base_path": "/aperio",
        "refresh_token": refresh_token,
    });
    manager
        .open_instance(loaded, &cfg.to_string())
        .expect("open")
}

#[test]
fn plugin_loads_and_wraps_through_ffi_sync_adapter() {
    let manager = make_manager();
    let inst = open_one(&manager, "test-refresh-token");
    let _adapter: Arc<FfiSyncAdapter> =
        Arc::new(FfiSyncAdapter::new(inst).expect("vtable surface"));
}

#[test]
fn multiple_dropbox_accounts_get_distinct_handles() {
    let manager = make_manager();
    let a = open_one(&manager, "refresh-account-a");
    let b = open_one(&manager, "refresh-account-b");
    assert_ne!(a.handle() as usize, b.handle() as usize);
}
