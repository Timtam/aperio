//! What the host reads from a plugin built without this SDK's encoders, as a
//! C plugin is: payloads written by hand, through the real shims and the
//! plugin manager of a statically registered plugin (plugin ABI 6,
//! `abi-reference.md` "When a call fails"). The kind an error object names
//! wins over its status, a kind this host does not know keeps its text, a
//! payload that is no object is the text of its status, and a moved event's
//! read error arrives as the object it went as.

use std::os::raw::{c_char, c_int, c_void};
use std::sync::{Arc, Mutex};

use plugin_sdk::cal_core::{
    self, CalendarFeature, ContactsFeature, ErrorClass, TasksFeature, WriteError,
};
use plugin_sdk::plugin_core::{
    manager::{ImportFileError, LinkedPlugin, StaticHooks},
    AdapterVtable, CalendarVtable, ContactsVtable, DiscoverError, FfiCalendarAdapter,
    FfiContactsAdapter, FfiSyncAdapter, FfiTasksAdapter, FfiVcAdapter, InteractiveAuthError,
    LoadedInstance, OpenInstanceResult, PluginCallResult, PluginError, PluginManager,
    ProbeHostKeyError, SyncVtable, TasksVtable, VcVtable, ABI_VERSION, PLUGIN_ERR_INIT,
};
use plugin_sdk::sync_core::{SyncAdapter, SyncError};
use plugin_sdk::vc_core::{MeetingChange, MeetingWindow, Repeats, VcAdapter};

/// A status and the bytes a slot answers with next. One per family and
/// hook, so tests running side by side never take each other's.
type Answer = Mutex<Option<(c_int, Vec<u8>)>>;

static CAL_NEXT: Answer = Mutex::new(None);
static MOVE_NEXT: Answer = Mutex::new(None);
static TASKS_NEXT: Answer = Mutex::new(None);
static CONTACTS_NEXT: Answer = Mutex::new(None);
static VC_NEXT: Answer = Mutex::new(None);
/// What `update_meeting` answers with next, and what it was handed last.
static VC_CHANGE_NEXT: Answer = Mutex::new(None);
static VC_CHANGE: Mutex<String> = Mutex::new(String::new());
static SYNC_NEXT: Answer = Mutex::new(None);
static AUTH_NEXT: Answer = Mutex::new(None);
static DISCOVER_NEXT: Answer = Mutex::new(None);
static PROBE_NEXT: Answer = Mutex::new(None);
static IMPORT_NEXT: Answer = Mutex::new(None);

/// The answer set for a slot, taken. A slot asked with none set answers a
/// failure that names it, so the test fails on its own assertion: a panic
/// here would cross an `extern "C"` function and abort every test.
fn answer(slot: &Answer) -> PluginCallResult {
    let next = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    let (status, bytes) = next.unwrap_or_else(|| (10, b"no answer was set".to_vec()));
    plugin_sdk::bytes_to_response(status, bytes)
}

fn set(slot: &Answer, status: c_int, bytes: &[u8]) {
    *slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((status, bytes.to_vec()));
}

unsafe extern "C" fn cal_answers(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    answer(&CAL_NEXT)
}

unsafe extern "C" fn move_answers(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    answer(&MOVE_NEXT)
}

unsafe extern "C" fn tasks_answer(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    answer(&TASKS_NEXT)
}

unsafe extern "C" fn contacts_answer(
    _h: *mut c_void,
    _a: *const u8,
    _l: usize,
) -> PluginCallResult {
    answer(&CONTACTS_NEXT)
}

unsafe extern "C" fn vc_answers(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    answer(&VC_NEXT)
}

unsafe extern "C" fn vc_changes(_h: *mut c_void, a: *const u8, l: usize) -> PluginCallResult {
    // SAFETY: the host hands `l` bytes at `a`, which live through the call.
    let handed = unsafe { std::slice::from_raw_parts(a, l) };
    *VC_CHANGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) =
        String::from_utf8_lossy(handed).into_owned();
    answer(&VC_CHANGE_NEXT)
}

unsafe extern "C" fn sync_answers(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    answer(&SYNC_NEXT)
}

static CALENDAR_VTABLE: CalendarVtable = CalendarVtable {
    list_calendars: Some(cal_answers),
    move_event: Some(move_answers),
    ..CalendarVtable::empty()
};

static TASKS_VTABLE: TasksVtable = TasksVtable {
    list_task_lists: Some(tasks_answer),
    ..TasksVtable::empty()
};

static CONTACTS_VTABLE: ContactsVtable = ContactsVtable {
    list_contact_lists: Some(contacts_answer),
    ..ContactsVtable::empty()
};

static VC_VTABLE: VcVtable = VcVtable {
    create_meeting: Some(vc_answers),
    get_meeting: Some(vc_answers),
    delete_meeting: Some(vc_answers),
    update_meeting: Some(vc_changes),
    ..VcVtable::empty()
};

static SYNC_VTABLE: SyncVtable = SyncVtable {
    test_connection: Some(sync_answers),
    fetch_meta: Some(sync_answers),
    push_meta: Some(sync_answers),
    fetch_new_logs: Some(sync_answers),
    push_log: Some(sync_answers),
    fetch_snapshot: Some(sync_answers),
    push_snapshot: Some(sync_answers),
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
        id: "test.hand-built",
        name: "Hand-built wire",
        version: "0.1.0",
        plugin_type: "adapter",
        vtable: super::ADAPTER_VTABLE,
        open_instance: none,
        close_instance: none,
    }
}

/// A plugin whose every account fails to open, under a lifecycle status
/// whose number a call status of another kind has.
mod refusing {
    use super::*;

    pub unsafe extern "C" fn open_fails(_config: *const c_char) -> OpenInstanceResult {
        let error = plugin_sdk::bytes_to_response(
            PLUGIN_ERR_INIT,
            br#"{"class":"internal","detail":"no such server"}"#.to_vec(),
        )
        .payload;
        OpenInstanceResult {
            instance: std::ptr::null_mut(),
            status: PLUGIN_ERR_INIT,
            error,
        }
    }

    plugin_sdk::declare_lifecycle! {
        id: "test.hand-built-open",
        name: "Hand-built wire, open",
        version: "0.1.0",
        plugin_type: "adapter",
        vtable: super::ADAPTER_VTABLE,
        open_instance: open_fails,
        close_instance: none,
    }
}

unsafe extern "C" fn auth_answers(_args: *const u8, _len: usize) -> PluginCallResult {
    answer(&AUTH_NEXT)
}

unsafe extern "C" fn discover_answers(_args: *const u8, _len: usize) -> PluginCallResult {
    answer(&DISCOVER_NEXT)
}

unsafe extern "C" fn probe_answers(_args: *const u8, _len: usize) -> PluginCallResult {
    answer(&PROBE_NEXT)
}

unsafe extern "C" fn import_answers(_args: *const u8, _len: usize) -> PluginCallResult {
    answer(&IMPORT_NEXT)
}

fn manifest(id: &str) -> &'static [u8] {
    let manifest = serde_json::json!({
        "id": id,
        "name": "Hand-built wire",
        "version": "0.1.0",
        "plugin_type": "adapter",
        "capabilities": ["calendar", "tasks", "contacts", "sync", "videoconference"],
        "abi_version": ABI_VERSION,
        "min_app_version": "0.1.0",
        "file_imports": [{
            "id": "ics",
            "name": "Calendar file",
            "extensions": ["ics"],
        }],
    });
    manifest.to_string().into_bytes().leak()
}

fn manager() -> PluginManager {
    let manager = PluginManager::new("0.1.0");
    manager
        .register_linked(unsafe {
            LinkedPlugin::new(
                manifest("test.hand-built"),
                global::build_descriptor,
                global::DESTROY_FN,
                StaticHooks {
                    interactive_auth_fn: Some(auth_answers),
                    discover_fn: Some(discover_answers),
                    probe_host_key_fn: Some(probe_answers),
                    strings_fn: None,
                    import_file_fn: Some(import_answers),
                },
            )
        })
        .expect("registers");
    manager
        .register_linked(unsafe {
            LinkedPlugin::new(
                manifest("test.hand-built-open"),
                refusing::build_descriptor,
                refusing::DESTROY_FN,
                StaticHooks::default(),
            )
        })
        .expect("registers");
    manager
}

fn instance(manager: &PluginManager) -> Arc<LoadedInstance> {
    let plugin = manager.get("test.hand-built").expect("registered");
    manager
        .open_instance(plugin, "{}")
        .expect("a global plugin opens")
}

/// What the host reads, as one comparable line.
fn read(err: &cal_core::Error) -> String {
    format!("{err:?} / {err}")
}

/// A calendar, tasks or contacts slot's failure, written by hand: the kind
/// the object names wins over the status, an io failure is a plugin's IO
/// failure, a kind this host does not know keeps its text under the status,
/// and a payload that is no object is the text of its status.
#[tokio::test]
async fn a_hand_written_error_reads_alike_in_every_family() {
    use cal_core::Error;
    let manager = manager();
    let calendar = FfiCalendarAdapter::new(instance(&manager)).expect("calendar slot");
    let tasks = FfiTasksAdapter::new(instance(&manager)).expect("tasks slot");
    let contacts = FfiContactsAdapter::new(instance(&manager)).expect("contacts slot");
    let cases: [(c_int, &[u8], Error); 8] = [
        (
            10,
            br#"{"class":"forbidden","detail":"no access"}"#,
            Error::Forbidden("no access".into()),
        ),
        (
            7,
            br#"{"class":"io","detail":"disk"}"#,
            Error::Internal("plugin IO: disk".into()),
        ),
        (7, b"disk", Error::Internal("plugin IO: disk".into())),
        (
            42,
            br#"{"class":"not_found","detail":"gone"}"#,
            Error::NotFound("gone".into()),
        ),
        (42, b"odd", Error::Internal("plugin status 42: odd".into())),
        (
            3,
            br#"{"class":"postponed","detail":"queued"}"#,
            Error::Authentication("queued".into()),
        ),
        (
            5,
            br#"["not_found","gone"]"#,
            Error::NotFound(r#"["not_found","gone"]"#.into()),
        ),
        (
            8,
            b" \n{\"class\":\"conflict\",\"detail\":\"etag\"}\n",
            Error::Conflict("etag".into()),
        ),
    ];
    for (status, bytes, expected) in cases {
        let was = String::from_utf8_lossy(bytes).into_owned();
        set(&CAL_NEXT, status, bytes);
        let got = calendar.list_calendars().await.unwrap_err();
        assert_eq!(read(&got), read(&expected), "calendar {status} {was}");
        set(&TASKS_NEXT, status, bytes);
        let got = tasks.list_task_lists().await.unwrap_err();
        assert_eq!(read(&got), read(&expected), "tasks {status} {was}");
        set(&CONTACTS_NEXT, status, bytes);
        let got = contacts.list_contact_lists().await.unwrap_err();
        assert_eq!(read(&got), read(&expected), "contacts {status} {was}");
    }
    set(
        &CAL_NEXT,
        10,
        br#"{"class":"forbidden","busy":{"detail":"http-429"},"wait_ms":30000}"#,
    );
    let busy = calendar.list_calendars().await.unwrap_err();
    assert!(busy.is_provider_busy(), "{busy:?}");
    assert_eq!(
        busy.provider_wait(),
        Some(std::time::Duration::from_secs(30))
    );
    // A series written step by step names the answer behind its wait,
    // which never makes it a busy answer; without the wait it is dropped.
    set(
        &CAL_NEXT,
        4,
        br#"{"class":"network","leftover":"created-may-stand","why":"busy","wait_ms":30000,"wait_busy":{"detail":"server-busy","reach":"account"}}"#,
    );
    let step_run = calendar.list_calendars().await.unwrap_err();
    assert!(!step_run.is_provider_busy(), "{step_run:?}");
    assert_eq!(
        step_run.wait_busy(),
        Some(cal_core::Busy {
            detail: cal_core::BusyDetail::ServerBusy,
            reach: cal_core::BusyReach::Account,
        })
    );
    set(
        &CAL_NEXT,
        4,
        br#"{"class":"network","leftover":"created-may-stand","why":"busy","wait_busy":{"detail":"server-busy"}}"#,
    );
    let unnamed = calendar.list_calendars().await.unwrap_err();
    assert_eq!(unnamed.wait_busy(), None, "{unnamed:?}");
    // A text that merely spells the token is no busy answer.
    set(
        &CAL_NEXT,
        10,
        br#"{"class":"forbidden","detail":"provider-busy: http-429 wait=30"}"#,
    );
    let text = calendar.list_calendars().await.unwrap_err();
    assert!(!text.is_provider_busy(), "{text:?}");
    assert_eq!(text.provider_wait(), None);
}

/// A meeting that takes the title or the time of its event: only what became
/// different is there, and the answer to it is that of its own slot.
#[tokio::test]
async fn a_changed_meeting_reaches_a_slot_of_its_own() {
    let manager = manager();
    let vc = FfiVcAdapter::new(instance(&manager)).expect("vc slot");
    let window = MeetingWindow {
        start_time: "2099-08-03T10:00:00Z".parse().unwrap(),
        end_time: "2099-08-03T11:00:00Z".parse().unwrap(),
        repeat: Repeats::Once,
    };
    let mut change = MeetingChange {
        id: "m-1".into(),
        title: None,
        window: Some(window),
        occurrences: Vec::new(),
        notify_attendees: true,
    };
    let handed =
        || -> serde_json::Value { serde_json::from_str(&VC_CHANGE.lock().unwrap()).expect("JSON") };
    set(&VC_CHANGE_NEXT, 0, b"null");
    vc.update_meeting(change.clone()).await.unwrap();
    assert_eq!(
        handed(),
        serde_json::json!({
            "id": "m-1",
            "window": {
                "start_time": "2099-08-03T10:00:00Z",
                "end_time": "2099-08-03T11:00:00Z",
            },
            "notify_attendees": true,
        })
    );
    change.window = None;
    change.title = Some("Review".into());
    set(
        &VC_CHANGE_NEXT,
        10,
        br#"{"class":"not_found","detail":"gone"}"#,
    );
    let got = vc.update_meeting(change).await.unwrap_err();
    assert!(matches!(got, cal_core::Error::NotFound(_)), "{got:?}");
    assert_eq!(handed()["title"], "Review");
}

/// A meeting provider's and a sync backend's failure, written by hand: the
/// kind the object names wins over the status here too.
#[tokio::test]
async fn a_hand_written_meeting_and_sync_error_take_the_kind_they_name() {
    let manager = manager();
    let vc = FfiVcAdapter::new(instance(&manager)).expect("vc slot");
    set(&VC_NEXT, 10, br#"{"class":"invalid_input","detail":"bad"}"#);
    let got = vc.get_meeting(&"m-1".to_string()).await.unwrap_err();
    assert_eq!(
        format!("{got:?}"),
        format!("{:?}", cal_core::Error::InvalidInput("bad".into()))
    );
    let sync = FfiSyncAdapter::new(instance(&manager)).expect("sync slot");
    set(&SYNC_NEXT, 10, br#"{"class":"io","detail":"disk"}"#);
    let got = sync.test_connection().await.unwrap_err();
    assert_eq!(
        format!("{got:?}"),
        format!("{:?}", SyncError::Io("disk".into()))
    );
}

/// The hooks name the status of the kind the object names, and a kind this
/// host does not know takes the kind the status names: with facts, a sign-in
/// or a discovery hands it on as that core error; without, it keeps its text
/// under the status the plugin gave. Any fact counts, not only a busy one; a
/// request never sent keeps its text.
#[tokio::test]
async fn a_hand_written_hook_failure_names_the_kind_it_names() {
    let manager = manager();
    let id = "test.hand-built";

    set(
        &AUTH_NEXT,
        10,
        br#"{"class":"forbidden","busy":{"detail":"rate-limit"}}"#,
    );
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
    // A later revision's kind, with facts: the kind the status names, as on
    // a call (`decode_error`), not internal.
    set(
        &AUTH_NEXT,
        9,
        br#"{"class":"throttled","busy":{"detail":"rate-limit"}}"#,
    );
    match manager.interactive_auth(id, "{}").await {
        Err(InteractiveAuthError::Provider(err)) => {
            assert!(err.busy().is_some(), "{err:?}");
            assert_eq!(
                (err.code(), err.to_write_error().text().as_str()),
                ("forbidden", "provider-busy: rate-limit")
            )
        }
        other => panic!("busy sign-in of a later kind: {other:?}"),
    }
    set(
        &AUTH_NEXT,
        9,
        br#"{"class":"forbidden","refusal":"access-not-granted","detail":"calendars"}"#,
    );
    match manager.interactive_auth(id, "{}").await {
        Err(InteractiveAuthError::Provider(err)) => assert_eq!(
            (err.code(), err.to_write_error().text().as_str()),
            ("forbidden", "access-not-granted: calendars")
        ),
        other => panic!("refused sign-in with its token: {other:?}"),
    }
    // The same words as a bare detail are no fact: they keep the status.
    set(
        &AUTH_NEXT,
        10,
        br#"{"class":"forbidden","detail":"provider-busy: rate-limit"}"#,
    );
    match manager.interactive_auth(id, "{}").await {
        Err(InteractiveAuthError::Plugin(text)) => {
            assert_eq!(text, "plugin status 9: provider-busy: rate-limit")
        }
        other => panic!("busy words as text: {other:?}"),
    }
    set(
        &AUTH_NEXT,
        2,
        br#"{"class":"auth","detail":"invalid_grant"}"#,
    );
    match manager.interactive_auth(id, "{}").await {
        Err(InteractiveAuthError::Plugin(text)) => {
            assert_eq!(text, "plugin status 3: invalid_grant")
        }
        other => panic!("refused sign-in: {other:?}"),
    }

    // A discovery says a busy provider by its facts too; the SDK's own
    // `discover_with` sends only a text, so only a hand-built object can.
    set(
        &DISCOVER_NEXT,
        10,
        br#"{"class":"forbidden","busy":{"detail":"rate-limit"}}"#,
    );
    match manager.discover(id, "{}").await {
        Err(DiscoverError::Provider(err)) => {
            assert!(err.busy().is_some(), "{err:?}");
            assert_eq!(
                (err.code(), err.to_write_error().text().as_str()),
                ("forbidden", "provider-busy: rate-limit")
            )
        }
        other => panic!("busy discover: {other:?}"),
    }
    set(
        &DISCOVER_NEXT,
        9,
        br#"{"class":"throttled","busy":{"detail":"rate-limit"}}"#,
    );
    match manager.discover(id, "{}").await {
        Err(DiscoverError::Provider(err)) => assert_eq!(
            (err.code(), err.to_write_error().text().as_str()),
            ("forbidden", "provider-busy: rate-limit")
        ),
        other => panic!("busy discover of a later kind: {other:?}"),
    }
    set(
        &DISCOVER_NEXT,
        9,
        br#"{"class":"forbidden","refusal":"access-not-granted","detail":"calendars"}"#,
    );
    match manager.discover(id, "{}").await {
        Err(DiscoverError::Provider(err)) => assert_eq!(
            (err.code(), err.to_write_error().text().as_str()),
            ("forbidden", "access-not-granted: calendars")
        ),
        other => panic!("refused discover with its token: {other:?}"),
    }
    set(&DISCOVER_NEXT, 4, br#"{"class":"unreached","detail":"x"}"#);
    match manager.discover(id, "{}").await {
        Err(DiscoverError::Plugin(text)) => assert_eq!(text, "plugin status 4: x"),
        other => panic!("discover never sent: {other:?}"),
    }
    set(&DISCOVER_NEXT, 5, br#"{"class":"network","detail":"x"}"#);
    match manager.discover(id, "{}").await {
        Err(DiscoverError::Plugin(text)) => assert_eq!(text, "plugin status 4: x"),
        other => panic!("discover: {other:?}"),
    }

    set(
        &PROBE_NEXT,
        6,
        br#"{"class":"postponed","detail":"refused"}"#,
    );
    match manager.probe_host_key(id, "{}").await {
        Err(ProbeHostKeyError::Plugin(text)) => assert_eq!(text, "plugin status 6: refused"),
        other => panic!("probe: {other:?}"),
    }

    set(
        &IMPORT_NEXT,
        10,
        br#"{"class":"invalid_input","detail":"no file"}"#,
    );
    match manager.import_file(id, "ics", "a.ics", b"x").await {
        Err(ImportFileError::Plugin(text)) => assert_eq!(text, "no file"),
        other => panic!("import: {other:?}"),
    }
}

/// An account that fails to open says why in its words, under the
/// lifecycle status it gave. (That this says nothing in the log:
/// `tests/mismatch_log.rs`.)
#[test]
fn an_instance_that_fails_to_open_keeps_its_words() {
    let manager = manager();
    let plugin = manager.get("test.hand-built-open").expect("registered");
    match manager.open_instance(plugin, "{}") {
        Err(PluginError::InstanceOpen { status, message }) => {
            assert_eq!(status, PLUGIN_ERR_INIT);
            assert_eq!(message, "no such server");
        }
        Err(other) => panic!("open: {other:?}"),
        Ok(_) => panic!("open: it opened"),
    }
}

/// A moved event whose read back failed arrives with that failure as the
/// object it went as, and the host says it trimmed; a busy read as busy; a
/// kind this host does not know as internal. A `read_error` still written
/// as text, as before ABI 6, fails the whole answer: why a v5 plugin no
/// longer loads.
#[tokio::test]
async fn a_moved_event_brings_its_read_error_as_an_object() {
    let manager = manager();
    let calendar = FfiCalendarAdapter::new(instance(&manager)).expect("calendar slot");

    set(
        &MOVE_NEXT,
        0,
        br#"{"id":"ev-1","calendar_id":"cal-b","read_error":{"class":"not_found","detail":" event gone\n"}}"#,
    );
    let moved = calendar
        .move_event("ev-1", "cal-a", "cal-b")
        .await
        .expect("the move landed");
    assert_eq!(moved.calendar_id, "cal-b");
    assert!(moved.event.is_none());
    assert_eq!(
        moved.read_error,
        Some(WriteError::new(ErrorClass::NotFound, " event gone\n"))
    );
    let held = cal_core::Error::read_back_failed(moved.read_error.as_ref());
    assert!(held.is_partly_saved(), "{held:?}");
    assert_eq!(
        held.message(),
        "partly-saved: read-back not_found: event gone"
    );

    set(
        &MOVE_NEXT,
        0,
        br#"{"id":"ev-1","calendar_id":"cal-b","read_error":{"class":"forbidden","busy":{"detail":"http-429"}}}"#,
    );
    let moved = calendar
        .move_event("ev-1", "cal-a", "cal-b")
        .await
        .expect("the move landed");
    let held = cal_core::Error::read_back_failed(moved.read_error.as_ref());
    assert_eq!(held.message(), "partly-saved: read-back");

    // A later revision's kind, or a text that is no string, still lets the
    // move stand.
    set(
        &MOVE_NEXT,
        0,
        br#"{"id":"ev-1","calendar_id":"cal-b","read_error":{"class":"postponed","detail":"queued"}}"#,
    );
    let moved = calendar
        .move_event("ev-1", "cal-a", "cal-b")
        .await
        .expect("the move landed");
    let held = cal_core::Error::read_back_failed(moved.read_error.as_ref());
    assert_eq!(held.message(), "partly-saved: read-back internal: queued");
    set(
        &MOVE_NEXT,
        0,
        br#"{"id":"ev-1","calendar_id":"cal-b","read_error":{"class":"not_found","detail":null}}"#,
    );
    let moved = calendar
        .move_event("ev-1", "cal-a", "cal-b")
        .await
        .expect("the move landed");
    assert_eq!(
        moved.read_error,
        Some(WriteError::new(ErrorClass::NotFound, ""))
    );

    set(
        &MOVE_NEXT,
        0,
        br#"{"id":"ev-1","calendar_id":"cal-b","read_error":"not_found: event gone"}"#,
    );
    let err = calendar
        .move_event("ev-1", "cal-a", "cal-b")
        .await
        .unwrap_err();
    assert!(matches!(err, cal_core::Error::Protocol(_)), "{err:?}");
}
