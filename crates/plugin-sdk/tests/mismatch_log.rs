//! What the host says in its log about a plugin's error (plugin ABI 6): a
//! kind that disagrees with the call's status, once, and nothing else.
//!
//! ONE test in this file, on purpose. `tracing` keeps the interest of each
//! log line and the highest enabled level process-wide; a test elsewhere in
//! the same binary that reaches the same line while this one installs its
//! capture can leave the line cached as unheard, and the capture then reads
//! nothing. Alone in its binary, nothing runs beside it.

use std::os::raw::{c_char, c_void};
use std::sync::{Arc, Mutex};

use plugin_sdk::cal_core::CalendarFeature;
use plugin_sdk::plugin_core::ffi::{PLUGIN_CALL_ERR_FORBIDDEN, PLUGIN_CALL_ERR_INTERNAL};
use plugin_sdk::plugin_core::{
    decode_error,
    manager::{LinkedPlugin, StaticHooks},
    AdapterVtable, CalendarVtable, DiscoverError, FfiCalendarAdapter, OpenInstanceResult,
    PluginCallResult, PluginError, PluginManager, ABI_VERSION, PLUGIN_ERR_INIT,
};

/// A forbidden error under the status of an internal one, as a hand-built
/// plugin might send it.
fn forbidden_as_internal() -> PluginCallResult {
    plugin_sdk::bytes_to_response(
        PLUGIN_CALL_ERR_INTERNAL,
        br#"{"class":"forbidden","detail":"x"}"#.to_vec(),
    )
}

unsafe extern "C" fn calendars_fail(_h: *mut c_void, _a: *const u8, _l: usize) -> PluginCallResult {
    forbidden_as_internal()
}

unsafe extern "C" fn discover_fails(_args: *const u8, _len: usize) -> PluginCallResult {
    forbidden_as_internal()
}

static CALENDAR_VTABLE: CalendarVtable = CalendarVtable {
    list_calendars: Some(calendars_fail),
    ..CalendarVtable::empty()
};

static ADAPTER_VTABLE: AdapterVtable = AdapterVtable {
    calendar: &CALENDAR_VTABLE,
    ..AdapterVtable::empty()
};

/// A plugin whose every account fails to open: an internal error under
/// `PLUGIN_ERR_INIT`, a lifecycle status whose number (1) a call status of
/// another kind has.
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
        id: "test.mismatch-log-open",
        name: "Mismatch log, open",
        version: "0.1.0",
        plugin_type: "adapter",
        vtable: super::ADAPTER_VTABLE,
        open_instance: open_fails,
        close_instance: none,
    }
}

/// A plugin whose account opens, and whose calls and discover hook fail.
mod global {
    plugin_sdk::declare_lifecycle! {
        id: "test.mismatch-log",
        name: "Mismatch log",
        version: "0.1.0",
        plugin_type: "adapter",
        vtable: super::ADAPTER_VTABLE,
        open_instance: none,
        close_instance: none,
    }
}

fn manifest(id: &str) -> &'static [u8] {
    let manifest = serde_json::json!({
        "id": id,
        "name": "Mismatch log",
        "version": "0.1.0",
        "plugin_type": "adapter",
        "capabilities": ["calendar"],
        "abi_version": ABI_VERSION,
        "min_app_version": "0.1.0",
    });
    manifest.to_string().into_bytes().leak()
}

/// Everything `run` logged, as text.
fn logged(run: impl FnOnce()) -> String {
    use std::io::Write;

    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);
    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let sink = Sink::default();
    let writer = sink.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, run);
    let bytes = sink.0.lock().unwrap().clone();
    String::from_utf8(bytes).unwrap()
}

const MISMATCH: &str = "names another kind";

/// A kind against its status is said once, with both, by the reader and on
/// the real paths of a call and a hook; a kind that agrees, bare text, a
/// kind this host does not know and an account's open error under its
/// lifecycle status are not.
#[test]
fn only_a_kind_against_its_status_is_logged() {
    let forbidden = br#"{"class":"forbidden","detail":"x"}"#;
    let log = logged(|| {
        decode_error(PLUGIN_CALL_ERR_INTERNAL, forbidden);
    });
    assert_eq!(log.matches(MISMATCH).count(), 1, "{log}");
    assert!(log.contains("status=10"), "{log}");
    assert!(log.contains("class=\"forbidden\""), "{log}");

    let quiet = logged(|| {
        decode_error(PLUGIN_CALL_ERR_FORBIDDEN, forbidden);
        decode_error(PLUGIN_CALL_ERR_INTERNAL, b"bare text");
        decode_error(PLUGIN_CALL_ERR_INTERNAL, br#"{"class":"postponed"}"#);
    });
    assert!(!quiet.contains(MISMATCH), "{quiet}");

    let manager = PluginManager::new("0.1.0");
    manager
        .register_linked(unsafe {
            LinkedPlugin::new(
                manifest("test.mismatch-log"),
                global::build_descriptor,
                global::DESTROY_FN,
                StaticHooks {
                    interactive_auth_fn: None,
                    discover_fn: Some(discover_fails),
                    probe_host_key_fn: None,
                    strings_fn: None,
                    import_file_fn: None,
                },
            )
        })
        .expect("registers");
    manager
        .register_linked(unsafe {
            LinkedPlugin::new(
                manifest("test.mismatch-log-open"),
                refusing::build_descriptor,
                refusing::DESTROY_FN,
                StaticHooks::default(),
            )
        })
        .expect("registers");

    // The real paths: the shim's call and the manager's hook read their
    // failure on this thread, after the plugin answered on a blocking one.
    let plugin = manager.get("test.mismatch-log").expect("registered");
    let calendar =
        FfiCalendarAdapter::new(manager.open_instance(plugin, "{}").expect("opens")).expect("slot");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let paths = logged(|| {
        runtime.block_on(async {
            let err = calendar.list_calendars().await.unwrap_err();
            assert!(
                matches!(err, plugin_sdk::cal_core::Error::Forbidden(_)),
                "{err:?}"
            );
            match manager.discover("test.mismatch-log", "{}").await {
                Err(DiscoverError::Plugin(text)) => assert_eq!(text, "plugin status 9: x"),
                other => panic!("discover: {other:?}"),
            }
        })
    });
    assert_eq!(paths.matches(MISMATCH).count(), 2, "{paths}");

    let plugin = manager.get("test.mismatch-log-open").expect("registered");
    let opening = logged(|| match manager.open_instance(plugin, "{}") {
        Err(PluginError::InstanceOpen { status, message }) => {
            assert_eq!(status, PLUGIN_ERR_INIT);
            assert_eq!(message, "no such server");
        }
        Err(other) => panic!("open: {other:?}"),
        Ok(_) => panic!("open: it opened"),
    });
    assert!(!opening.contains(MISMATCH), "{opening}");
}
