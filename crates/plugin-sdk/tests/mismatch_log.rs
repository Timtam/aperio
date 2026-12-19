//! What the host says in its log about a plugin's error (plugin ABI 6): a
//! kind that disagrees with the call's status, once, and nothing else.
//!
//! ONE test in this file, on purpose. `tracing` keeps the interest of each
//! log line and the highest enabled level process-wide; a test elsewhere in
//! the same binary that reaches the same line while this one installs its
//! capture can leave the line cached as unheard, and the capture then reads
//! nothing. Alone in its binary, nothing runs beside it.

use std::os::raw::c_char;
use std::sync::{Arc, Mutex};

use plugin_sdk::plugin_core::ffi::{PLUGIN_CALL_ERR_FORBIDDEN, PLUGIN_CALL_ERR_INTERNAL};
use plugin_sdk::plugin_core::{
    decode_error, AdapterVtable, CalendarVtable, OpenInstanceResult, PluginError, PluginManager,
    PluginManifest, ABI_VERSION, PLUGIN_ERR_INIT,
};

static CALENDAR_VTABLE: CalendarVtable = CalendarVtable::empty();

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

fn manifest() -> PluginManifest {
    serde_json::from_value(serde_json::json!({
        "id": "test.mismatch-log-open",
        "name": "Mismatch log, open",
        "version": "0.1.0",
        "plugin_type": "adapter",
        "capabilities": ["calendar"],
        "abi_version": ABI_VERSION,
        "min_app_version": "0.1.0",
    }))
    .expect("a valid manifest")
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

/// A kind against its status is said once, with both; a kind that agrees,
/// bare text, a kind this host does not know and an account's open error
/// under its lifecycle status are not.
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
        decode_error(PLUGIN_CALL_ERR_INTERNAL, br#"{"class":"unreached"}"#);
    });
    assert!(!quiet.contains(MISMATCH), "{quiet}");

    let manager = PluginManager::new("0.1.0");
    manager
        .register_static(
            manifest(),
            unsafe { refusing::build_descriptor() },
            refusing::DESTROY_FN,
        )
        .expect("registers");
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
