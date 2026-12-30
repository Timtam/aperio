//! Smoke test for the iCal-feed plugin (ABI v2).

use std::sync::Arc;

use plugin_sdk::plugin_core::{
    manager::PluginManager,
    shim::{FfiCalendarAdapter, FfiContactsAdapter, FfiTasksAdapter},
};

fn register() -> PluginManager {
    let manager = PluginManager::new(plugin_sdk::cal_core::VERSION);
    manager
        .register_linked(adapter_ical_plugin::linked())
        .expect("register");
    manager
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
