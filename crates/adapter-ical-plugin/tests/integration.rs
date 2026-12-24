//! Smoke test for the iCal-feed plugin (ABI v2).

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
        id: "com.aperio.cal-adapter-ical".into(),
        name: "Aperio iCal Feed".into(),
        version: "0.1.0".into(),
        plugin_type: PluginType::Adapter,
        capabilities: vec![Capability::Calendar],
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
    let d: *mut AperioPlugin = unsafe { adapter_ical_plugin::build_descriptor() };
    assert!(!d.is_null());
    let dx: unsafe extern "C" fn(*mut AperioPlugin) = adapter_ical_plugin::DESTROY_FN;
    m.register_static(manifest(), d, dx).unwrap();
    m
}

fn open_one(
    manager: &PluginManager,
    feed_url: &str,
) -> Arc<plugin_sdk::plugin_core::LoadedInstance> {
    let loaded = manager.get("com.aperio.cal-adapter-ical").unwrap();
    let cfg = serde_json::json!({
        "feed_url": feed_url,
        "username": null,
        "password": null,
    });
    manager
        .open_instance(loaded, &cfg.to_string())
        .expect("open")
}

#[test]
fn ical_plugin_wraps_through_ffi_calendar_adapter() {
    let manager = register();
    let inst = open_one(&manager, "https://example.invalid/holidays.ics");
    let _adapter: Arc<FfiCalendarAdapter> =
        Arc::new(FfiCalendarAdapter::new(inst).expect("calendar slot present"));
}

#[test]
fn ical_plugin_has_no_tasks_or_contacts_slots() {
    let manager = register();
    let inst = open_one(&manager, "https://example.invalid/feed.ics");
    assert!(FfiTasksAdapter::new(inst.clone()).is_none());
    assert!(FfiContactsAdapter::new(inst).is_none());
}

#[test]
fn multiple_ical_feeds_get_distinct_handles() {
    let manager = register();
    let a = open_one(&manager, "https://a.invalid/feed.ics");
    let b = open_one(&manager, "https://b.invalid/feed.ics");
    assert_ne!(a.handle() as usize, b.handle() as usize);
}

#[test]
fn manifest_capabilities_match_vtable() {
    let m = manifest();
    assert_eq!(m.capabilities, vec![Capability::Calendar]);
    assert!(m.has_capability(&Capability::Calendar));
    assert!(!m.has_capability(&Capability::Tasks));
    assert!(!m.has_capability(&Capability::Contacts));
}

/// A feed server that asks to slow down reaches the host through the plugin
/// as the busy provider the adapter read, with the wait it named: what the
/// host decides on (a refusal it holds back, the wait it keeps) never depends
/// on how the plugin boundary carries it.
#[tokio::test(flavor = "multi_thread")]
async fn a_busy_feed_reaches_the_host_with_its_wait() {
    use plugin_sdk::cal_core::CalendarFeature;
    let mut server = mockito::Server::new_async().await;
    let _mock = server
        .mock("GET", "/cal.ics")
        .with_status(429)
        .with_header("retry-after", "120")
        .create_async()
        .await;
    let manager = register();
    let inst = open_one(&manager, &format!("{}/cal.ics", server.url()));
    let adapter = FfiCalendarAdapter::new(inst).expect("calendar slot present");
    let err = adapter.list_calendars().await.unwrap_err();
    assert_eq!(
        err.to_string(),
        "access denied: provider-busy: http-429 wait=120"
    );
    assert!(err.is_provider_busy());
    assert_eq!(
        err.provider_wait(),
        Some(std::time::Duration::from_secs(120))
    );
}
