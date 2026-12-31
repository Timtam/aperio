//! Smoke test for the WebDAV sync plugin (ABI v2).

use std::sync::Arc;

use plugin_sdk::plugin_core::{manager::PluginManager, shim::FfiSyncAdapter};
use plugin_sdk::sync_core::SyncAdapter;

fn make_manager() -> PluginManager {
    let manager = PluginManager::new(plugin_sdk::cal_core::VERSION);
    manager
        .register_linked(adapter_webdav_plugin::linked())
        .expect("register");
    manager
}

fn open_one(manager: &PluginManager, url: &str) -> Arc<plugin_sdk::plugin_core::LoadedInstance> {
    let loaded = manager
        .get("com.aperio.sync-adapter-webdav")
        .expect("registered");
    let cfg = serde_json::json!({
        "url": url,
        "user": "tester",
        "password": "swordfish",
    });
    manager
        .open_instance(loaded, &cfg.to_string())
        .expect("open")
}

fn make_adapter() -> (PluginManager, Arc<FfiSyncAdapter>) {
    let manager = make_manager();
    let inst = open_one(&manager, "https://example.invalid/aperio/");
    let adapter = FfiSyncAdapter::new(inst).expect("vtable surface");
    (manager, Arc::new(adapter))
}

#[test]
fn plugin_loads_and_wraps_through_ffi_sync_adapter() {
    let (_m, _a) = make_adapter();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_connection_against_bogus_url_surfaces_network_error() {
    let (_m, adapter) = make_adapter();
    let err = adapter
        .test_connection()
        .await
        .expect_err("bogus URL must fail");
    match err {
        plugin_sdk::sync_core::SyncError::Network(_)
        | plugin_sdk::sync_core::SyncError::NotFound(_)
        | plugin_sdk::sync_core::SyncError::Io(_) => {}
        other => panic!("unexpected error variant: {other:?}"),
    }
}

#[test]
fn rejects_empty_url_at_open() {
    let manager = make_manager();
    let loaded = manager
        .get("com.aperio.sync-adapter-webdav")
        .expect("registered");
    let bad = serde_json::json!({ "url": "", "user": "", "password": "" });
    let err = manager.open_instance(loaded, &bad.to_string()).unwrap_err();
    assert!(matches!(
        err,
        plugin_sdk::plugin_core::error::PluginError::InstanceOpen { .. }
    ));
}

#[test]
fn multiple_webdav_servers_get_distinct_handles() {
    let manager = make_manager();
    let nextcloud = open_one(&manager, "https://cloud.example.invalid/dav/");
    let owncloud = open_one(&manager, "https://owncloud.example.invalid/dav/");
    assert_ne!(nextcloud.handle() as usize, owncloud.handle() as usize);
}
