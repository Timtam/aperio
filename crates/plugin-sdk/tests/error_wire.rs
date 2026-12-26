//! What a plugin's error turns into on the host, end to end: the SDK's own
//! encoders on the plugin side, the real shims and the plugin manager on the
//! host side, through a statically registered plugin. Whatever the wire carries
//! (DESIGN-write-operations.md §9.5, stage 2-2b), the host reads the same
//! error, byte for byte, as it did before the wire changed.

use std::os::raw::{c_char, c_void};
use std::sync::{Arc, Mutex};

use plugin_sdk::cal_core::{self, CalendarFeature, ContactsFeature, TasksFeature};
use plugin_sdk::plugin_core::{
    manager::{ImportFileError, StaticHooks},
    AdapterVtable, CalendarVtable, ContactsVtable, DiscoverError, FfiCalendarAdapter,
    FfiContactsAdapter, FfiSyncAdapter, FfiTasksAdapter, FfiVcAdapter, InteractiveAuthError,
    LoadedInstance, OpenInstanceResult, PluginCallResult, PluginError, PluginManager,
    PluginManifest, ProbeHostKeyError, SyncVtable, TasksVtable, VcVtable, ABI_VERSION,
    PLUGIN_ERR_INVALID_CONFIG,
};
use plugin_sdk::sync_core::{SyncAdapter, SyncError};
use plugin_sdk::vc_core::{VcAdapter, VcError};

/// The error the next call of each family answers with. One slot per family,
/// so tests running side by side never take each other's.
static CAL_NEXT: Mutex<Option<cal_core::Error>> = Mutex::new(None);
static TASKS_NEXT: Mutex<Option<cal_core::Error>> = Mutex::new(None);
static CONTACTS_NEXT: Mutex<Option<cal_core::Error>> = Mutex::new(None);
static VC_NEXT: Mutex<Option<VcError>> = Mutex::new(None);
static SYNC_NEXT: Mutex<Option<SyncError>> = Mutex::new(None);

/// The error set for a slot, taken; `None` where none was set.
fn take<T>(slot: &Mutex<Option<T>>) -> Option<T> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
}

/// What a slot asked with no error set answers: a failure that names it, so
/// the test fails on its own assertion. A panic in a slot would cross an
/// `extern "C"` function and abort every test.
fn unset() -> PluginCallResult {
    plugin_sdk::bytes_to_response(10, b"no error was set".to_vec())
}

unsafe extern "C" fn cal_fails(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    take(&CAL_NEXT).map_or_else(unset, plugin_sdk::cal_error_to_response)
}

unsafe extern "C" fn tasks_fails(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    take(&TASKS_NEXT).map_or_else(unset, plugin_sdk::cal_error_to_response)
}

unsafe extern "C" fn contacts_fails(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    take(&CONTACTS_NEXT).map_or_else(unset, plugin_sdk::cal_error_to_response)
}

unsafe extern "C" fn vc_fails(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    take(&VC_NEXT).map_or_else(unset, plugin_sdk::vc_error_to_response)
}

unsafe extern "C" fn sync_fails(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    take(&SYNC_NEXT).map_or_else(unset, plugin_sdk::sync_error_to_response)
}

static CALENDAR_VTABLE: CalendarVtable = CalendarVtable {
    list_calendars: Some(cal_fails),
    get_events: Some(cal_fails),
    ..CalendarVtable::empty()
};

static TASKS_VTABLE: TasksVtable = TasksVtable {
    list_task_lists: Some(tasks_fails),
    get_tasks: Some(tasks_fails),
    ..TasksVtable::empty()
};

static CONTACTS_VTABLE: ContactsVtable = ContactsVtable {
    list_contact_lists: Some(contacts_fails),
    get_contacts: Some(contacts_fails),
    ..ContactsVtable::empty()
};

static VC_VTABLE: VcVtable = VcVtable {
    create_meeting: Some(vc_fails),
    get_meeting: Some(vc_fails),
    delete_meeting: Some(vc_fails),
    update_meeting: Some(vc_fails),
    ..VcVtable::empty()
};

static SYNC_VTABLE: SyncVtable = SyncVtable {
    test_connection: Some(sync_fails),
    fetch_meta: Some(sync_fails),
    push_meta: Some(sync_fails),
    fetch_new_logs: Some(sync_fails),
    push_log: Some(sync_fails),
    fetch_snapshot: Some(sync_fails),
    push_snapshot: Some(sync_fails),
    ..SyncVtable::empty()
};

static ADAPTER_VTABLE: AdapterVtable = AdapterVtable {
    calendar: &CALENDAR_VTABLE,
    tasks: &TASKS_VTABLE,
    contacts: &CONTACTS_VTABLE,
    sync: &SYNC_VTABLE,
    videoconference: &VC_VTABLE,
    ..AdapterVtable::empty()
};

mod global {
    plugin_sdk::declare_lifecycle! {
        id: "test.error-wire",
        name: "Error wire",
        version: "0.1.0",
        plugin_type: "adapter",
        vtable: super::ADAPTER_VTABLE,
        open_instance: none,
        close_instance: none,
    }
}

/// A plugin whose every account fails to open.
mod refusing {
    use super::*;

    pub unsafe extern "C" fn open_fails(config: *const c_char) -> OpenInstanceResult {
        plugin_sdk::open_instance_with::<(), _>(config, |json| {
            Err(format!("malformed init config: {json}"))
        })
    }

    plugin_sdk::declare_lifecycle! {
        id: "test.error-wire-open",
        name: "Error wire, open",
        version: "0.1.0",
        plugin_type: "adapter",
        vtable: super::ADAPTER_VTABLE,
        open_instance: open_fails,
        close_instance: none,
    }
}

/// What the sign-in, discover, probe and import hooks answer with next.
static AUTH_NEXT: Mutex<Option<cal_core::Error>> = Mutex::new(None);
static DISCOVER_NEXT: Mutex<Option<String>> = Mutex::new(None);
static PROBE_NEXT: Mutex<Option<String>> = Mutex::new(None);
static IMPORT_NEXT: Mutex<Option<String>> = Mutex::new(None);

unsafe extern "C" fn auth_fails(args: *const u8, len: usize) -> PluginCallResult {
    let Some(message) = take(&AUTH_NEXT) else {
        return unset();
    };
    plugin_sdk::interactive_auth_with(args, len, |_| async move { Err(message.into()) })
}

unsafe extern "C" fn discover_fails(args: *const u8, len: usize) -> PluginCallResult {
    let Some(message) = take(&DISCOVER_NEXT) else {
        return unset();
    };
    plugin_sdk::discover_with(args, len, |_| async move { Err(message) })
}

unsafe extern "C" fn probe_fails(args: *const u8, len: usize) -> PluginCallResult {
    let Some(message) = take(&PROBE_NEXT) else {
        return unset();
    };
    plugin_sdk::probe_host_key_with(args, len, |_| async move { Err(message) })
}

unsafe extern "C" fn import_fails(args: *const u8, len: usize) -> PluginCallResult {
    let Some(message) = take(&IMPORT_NEXT) else {
        return unset();
    };
    plugin_sdk::import_file_with(args, len, |_| Err(message))
}

fn manifest(id: &str) -> PluginManifest {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "name": "Error wire",
        "version": "0.1.0",
        "plugin_type": "adapter",
        "capabilities": ["calendar", "tasks", "contacts", "sync", "videoconference"],
        "abi_version": ABI_VERSION,
        "min_app_version": "0.1.0",
        "file_imports": [{
            "id": "ics",
            "name": "Calendar file",
            "extensions": ["ics"],
            "yields": ["events"],
        }],
    }))
    .expect("a valid manifest")
}

fn manager() -> PluginManager {
    let manager = PluginManager::new("0.1.0");
    manager
        .register_static_with_hooks(
            manifest("test.error-wire"),
            unsafe { global::build_descriptor() },
            global::DESTROY_FN,
            StaticHooks {
                interactive_auth_fn: Some(auth_fails),
                discover_fn: Some(discover_fails),
                probe_host_key_fn: Some(probe_fails),
                strings_fn: None,
                import_file_fn: Some(import_fails),
            },
        )
        .expect("registers");
    manager
        .register_static(
            manifest("test.error-wire-open"),
            unsafe { refusing::build_descriptor() },
            refusing::DESTROY_FN,
        )
        .expect("registers");
    manager
}

fn instance(manager: &PluginManager) -> Arc<LoadedInstance> {
    let plugin = manager.get("test.error-wire").expect("registered");
    manager
        .open_instance(plugin, "{}")
        .expect("a global plugin opens")
}

/// The core error a host holds under `code` with `message`.
fn from_code(code: &str, message: &str) -> cal_core::Error {
    use cal_core::Error;
    let message = message.to_string();
    match code {
        "auth" => Error::Authentication(message),
        "forbidden" => Error::Forbidden(message),
        "not_found" => Error::NotFound(message),
        "conflict" => Error::Conflict(message),
        "network" => Error::Network(message),
        "protocol" => Error::Protocol(message),
        "invalid_input" => Error::InvalidInput(message),
        "unsupported" => Error::Unsupported(message),
        "internal" => Error::Internal(message),
        other => panic!("unknown code {other}"),
    }
}

/// Every (code, text) the shared outcome rows name — each error's log text
/// and the wire it crosses to a shell as, both sides of each after-landed
/// row, a host's own words — and texts a wire could mangle.
fn cal_samples() -> Vec<(String, String)> {
    let rows: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cal-core/tests/fixtures/writeOutcome.json"
    )))
    .unwrap();
    let mut samples = Vec::new();
    for row in rows["rows"].as_array().unwrap() {
        for key in ["log", "wire"] {
            let text = row[key].as_str().unwrap();
            samples.push(("forbidden".to_string(), text.to_string()));
            samples.push(("network".to_string(), text.to_string()));
        }
    }
    let pair = |row: &serde_json::Value, key: &str| {
        (
            row["code"].as_str().unwrap().to_string(),
            row[key].as_str().unwrap().to_string(),
        )
    };
    for section in ["landed", "after_landed", "status_landed"] {
        for row in rows[section].as_array().unwrap() {
            samples.push(pair(row, "log"));
            samples.push(pair(row, "wire"));
        }
    }
    for row in rows["after_landed"].as_array().unwrap() {
        let after = row["after_log"].as_str().unwrap();
        samples.push(("network".to_string(), after.to_string()));
    }
    for row in rows["host_errors"].as_array().unwrap() {
        let message = row["message"].as_str().unwrap();
        samples.push(("internal".to_string(), message.to_string()));
    }
    for code in [
        "auth",
        "forbidden",
        "not_found",
        "conflict",
        "network",
        "protocol",
        "invalid_input",
        "unsupported",
        "internal",
    ] {
        for message in [
            "",
            "Kalender „Büro“ — nicht erreichbar",
            r#"quoted "text" with \ backslash"#,
            "two\nlines",
            "outer → Caused by: inner",
        ] {
            samples.push((code.to_string(), message.to_string()));
        }
    }
    samples
}

/// What the host reads, as one comparable line.
fn read(err: &cal_core::Error) -> String {
    format!("{err:?} / {err}")
}

/// The error objects of the shared outcome rows (`writeOutcome.json`): the
/// facts a core error says beyond its kind, a save that stands in part with
/// its cause inside it, and a request never sent.
fn fact_samples() -> Vec<cal_core::WriteError> {
    let rows: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cal-core/tests/fixtures/writeOutcome.json"
    )))
    .unwrap();
    let mut samples: Vec<cal_core::WriteError> = Vec::new();
    for section in [
        "rows",
        "landed",
        "after_landed",
        "host_errors",
        "status_landed",
    ] {
        for row in rows[section].as_array().unwrap() {
            for key in ["error", "after_error"] {
                if !row[key].is_null() {
                    samples.push(serde_json::from_value(row[key].clone()).unwrap());
                }
            }
        }
    }
    assert!(samples.len() >= 70, "the fixture lost its objects");
    assert!(
        samples
            .iter()
            .any(|sample| sample.cause.is_some() && sample.step.is_some()),
        "the fixture lost its saves that stand in part"
    );
    assert!(
        samples
            .iter()
            .any(|sample| sample.class == cal_core::ErrorClass::Unreached),
        "the fixture lost its requests never sent"
    );
    samples
}

/// Every core error a plugin's calendar, tasks or contacts method answers
/// with reaches the host as the same error: the same variant with the same
/// text, an OS refusal as the refusal, and every fact it carries.
#[tokio::test]
async fn a_core_error_crosses_every_family_as_it_was_sent() {
    let manager = manager();
    let calendar = FfiCalendarAdapter::new(instance(&manager)).expect("calendar slot");
    let tasks = FfiTasksAdapter::new(instance(&manager)).expect("tasks slot");
    let contacts = FfiContactsAdapter::new(instance(&manager)).expect("contacts slot");
    let mut samples: Vec<(String, String, Option<cal_core::WriteError>)> = cal_samples()
        .into_iter()
        .map(|(code, message)| (code, message, None))
        .collect();
    samples.push((
        "access_not_granted".into(),
        "calendars: Denied".into(),
        None,
    ));
    samples.extend(
        fact_samples()
            .into_iter()
            .map(|object| ("facts".into(), object.to_string(), Some(object))),
    );
    for (code, message, object) in samples {
        let sent = || match &object {
            Some(object) => cal_core::Error::from(object.clone()),
            None if code == "access_not_granted" => {
                cal_core::Error::AccessNotGranted(message.clone())
            }
            None => from_code(&code, &message),
        };
        let expected = sent();
        *CAL_NEXT.lock().unwrap() = Some(sent());
        let got = calendar.list_calendars().await.unwrap_err();
        assert_eq!(read(&got), read(&expected), "calendar {code}: {message:?}");
        *TASKS_NEXT.lock().unwrap() = Some(sent());
        let got = tasks.list_task_lists().await.unwrap_err();
        assert_eq!(read(&got), read(&expected), "tasks {code}: {message:?}");
        *CONTACTS_NEXT.lock().unwrap() = Some(sent());
        let got = contacts.list_contact_lists().await.unwrap_err();
        assert_eq!(read(&got), read(&expected), "contacts {code}: {message:?}");
    }
}

/// A meeting provider's error reaches the host as the variant of its status,
/// with the words the host has always put in front of some; Webex's busy
/// answer keeps its token and its wait.
#[tokio::test]
async fn a_meeting_error_crosses_as_the_host_has_always_read_it() {
    let manager = manager();
    let vc = FfiVcAdapter::new(instance(&manager)).expect("vc slot");
    let cases = [
        (
            VcError::Authentication("expired".into()),
            VcError::Authentication("expired".into()),
        ),
        (
            VcError::Forbidden("room locked".into()),
            VcError::Forbidden("room locked".into()),
        ),
        (
            VcError::NotFound("gone".into()),
            VcError::NotFound("gone".into()),
        ),
        (
            VcError::Network("reset".into()),
            VcError::Network("reset".into()),
        ),
        (
            VcError::Protocol("unreadable".into()),
            VcError::Protocol("unreadable".into()),
        ),
        (
            VcError::InvalidInput("bad".into()),
            VcError::InvalidInput("plugin rejected args: bad".into()),
        ),
        (
            VcError::Unsupported("no rooms".into()),
            VcError::Unsupported("plugin missing method: no rooms".into()),
        ),
        (
            VcError::Internal("oops".into()),
            VcError::Internal("oops".into()),
        ),
        (
            VcError::Internal(String::new()),
            VcError::Internal(String::new()),
        ),
    ];
    for (sent, expected) in cases {
        let was = format!("{sent:?}");
        *VC_NEXT.lock().unwrap() = Some(sent);
        let got = vc.get_meeting(&"m-1".to_string()).await.unwrap_err();
        assert_eq!(format!("{got:?}"), format!("{expected:?}"), "{was}");
    }
    // A busy provider crosses as the core error it carries, facts and all.
    let busy = || {
        VcError::from_core(cal_core::Error::provider_busy_waiting(
            cal_core::BusyDetail::TooManyRequests,
            cal_core::BusyReach::Account,
            Some(std::time::Duration::from_secs(30)),
        ))
    };
    *VC_NEXT.lock().unwrap() = Some(busy());
    let got = vc.get_meeting(&"m-1".to_string()).await.unwrap_err();
    assert_eq!(format!("{got:?}"), format!("{:?}", busy()));
    assert_eq!(
        got.to_string(),
        "forbidden: provider-busy: http-429 wait=30"
    );
    // A request never sent crosses as the core error it carries, under a
    // network error's code.
    let never_sent = || VcError::from_core(cal_core::Error::unreached("reset"));
    *VC_NEXT.lock().unwrap() = Some(never_sent());
    let got = vc.get_meeting(&"m-1".to_string()).await.unwrap_err();
    assert_eq!(format!("{got:?}"), format!("{:?}", never_sent()));
    assert!(
        matches!(&got, VcError::Provider(core)
            if core.code() == "network" && core.to_write_error().text() == "reset"),
        "{got:?}"
    );
}

/// A sync backend's error reaches the host as the variant of its status,
/// folded where the sync error has no variant of its own.
#[tokio::test]
async fn a_sync_error_crosses_as_the_host_has_always_read_it() {
    let manager = manager();
    let sync = FfiSyncAdapter::new(instance(&manager)).expect("sync slot");
    let cases = [
        (
            SyncError::Auth("nope".into()),
            SyncError::Auth("nope".into()),
        ),
        (
            SyncError::Network("reset".into()),
            SyncError::Network("reset".into()),
        ),
        (
            SyncError::NotFound("meta.json".into()),
            SyncError::NotFound("meta.json".into()),
        ),
        (
            SyncError::Protocol("bad xml".into()),
            SyncError::Protocol("bad xml".into()),
        ),
        (SyncError::Io("disk".into()), SyncError::Io("disk".into())),
        (
            SyncError::Internal("oops".into()),
            SyncError::Internal("oops".into()),
        ),
        (
            SyncError::EncryptionRequired,
            SyncError::Protocol("encryption required but no key is configured".into()),
        ),
        (
            SyncError::DecryptionFailed("wrong passphrase".into()),
            SyncError::Protocol("decryption failed: wrong passphrase".into()),
        ),
        (
            SyncError::SchemaTooOld {
                required: "3".into(),
                running: "2".into(),
            },
            SyncError::Protocol("schema too old: dataset needs 3; running 2".into()),
        ),
        (
            SyncError::StaleDevice {
                snapshot_at: "2026-12-01".into(),
            },
            SyncError::Protocol("stale device; snapshot at 2026-12-01".into()),
        ),
    ];
    for (sent, expected) in cases {
        let was = format!("{sent:?}");
        *SYNC_NEXT.lock().unwrap() = Some(sent);
        let got = sync.test_connection().await.unwrap_err();
        assert_eq!(format!("{got:?}"), format!("{expected:?}"), "{was}");
    }
}

/// The sign-in, discover, probe and import hooks: what the host says for a
/// plugin's failure, a busy token endpoint first. A busy provider is told by
/// its facts (stage 2-2c) and crosses as the core error it is (2-3b): the
/// same words as a bare text are a refused sign-in under the status the
/// plugin gave.
#[tokio::test]
async fn a_hook_failure_reads_as_the_host_has_always_said_it() {
    let manager = manager();
    let id = "test.error-wire";

    *AUTH_NEXT.lock().unwrap() = Some(cal_core::Error::provider_busy(
        cal_core::BusyDetail::RateLimit,
        cal_core::BusyReach::Account,
    ));
    match manager.interactive_auth(id, "{}").await {
        Err(InteractiveAuthError::Provider(err)) => {
            assert!(err.busy().is_some(), "{err:?}");
            assert_eq!(
                (err.code(), err.to_write_error().text().as_str()),
                ("forbidden", "provider-busy: rate-limit")
            )
        }
        other => panic!("busy sign-in: {other:?}"),
    }
    // The wait a token endpoint named crosses with it, the token still first.
    *AUTH_NEXT.lock().unwrap() = Some(cal_core::Error::provider_busy_waiting(
        cal_core::BusyDetail::TooManyRequests,
        cal_core::BusyReach::Account,
        Some(std::time::Duration::from_secs(30)),
    ));
    match manager.interactive_auth(id, "{}").await {
        Err(InteractiveAuthError::Provider(err)) => {
            assert_eq!(
                err.provider_wait(),
                Some(std::time::Duration::from_secs(30))
            );
            assert_eq!(
                (err.code(), err.to_write_error().text().as_str()),
                ("forbidden", "provider-busy: http-429 wait=30")
            )
        }
        other => panic!("busy sign-in with a wait: {other:?}"),
    }
    *AUTH_NEXT.lock().unwrap() = Some(cal_core::Error::Authentication(
        "provider-busy: rate-limit".into(),
    ));
    match manager.interactive_auth(id, "{}").await {
        Err(InteractiveAuthError::Plugin(text)) => {
            assert_eq!(text, "plugin status 3: provider-busy: rate-limit")
        }
        other => panic!("busy words as text: {other:?}"),
    }
    *AUTH_NEXT.lock().unwrap() = Some(cal_core::Error::Authentication(
        "Google exchange: authentication failed: invalid_grant".into(),
    ));
    match manager.interactive_auth(id, "{}").await {
        Err(InteractiveAuthError::Plugin(text)) => assert_eq!(
            text,
            "plugin status 3: Google exchange: authentication failed: invalid_grant"
        ),
        other => panic!("refused sign-in: {other:?}"),
    }

    *DISCOVER_NEXT.lock().unwrap() = Some("no endpoint for example.org".into());
    match manager.discover(id, "{}").await {
        Err(DiscoverError::Plugin(text)) => {
            assert_eq!(text, "plugin status 5: no endpoint for example.org")
        }
        other => panic!("discover: {other:?}"),
    }

    *PROBE_NEXT.lock().unwrap() = Some("connection refused".into());
    match manager.probe_host_key(id, "{}").await {
        Err(ProbeHostKeyError::Plugin(text)) => {
            assert_eq!(text, "plugin status 4: connection refused")
        }
        other => panic!("probe: {other:?}"),
    }

    *IMPORT_NEXT.lock().unwrap() = Some("not a calendar file".into());
    match manager.import_file(id, "ics", "a.ics", b"x").await {
        Err(ImportFileError::Plugin(text)) => assert_eq!(text, "not a calendar file"),
        other => panic!("import: {other:?}"),
    }
}

/// An account that fails to open says why, with the status the plugin gave.
#[test]
fn an_instance_that_fails_to_open_says_why() {
    let manager = manager();
    let plugin = manager.get("test.error-wire-open").expect("registered");
    match manager.open_instance(plugin, "{}") {
        Err(PluginError::InstanceOpen { status, message }) => {
            assert_eq!(status, PLUGIN_ERR_INVALID_CONFIG);
            assert_eq!(message, "malformed init config: {}");
        }
        Err(other) => panic!("open: {other:?}"),
        Ok(_) => panic!("open: it opened"),
    }
}
