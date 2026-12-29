//! Shared call infrastructure for every FFI shim.
//!
//! - [`encode_args`]: serialise typed args to JSON bytes.
//! - [`call_method`]: dispatch one vtable call through
//!   `spawn_blocking`, return the payload of a success or the
//!   error object of a failure ([`crate::ffi::decode_error`]).
//! - [`decode_payload`]: deserialise bytes into the typed
//!   response.
//!
//! The shims themselves turn the error object into their family's
//! error (`cal_core::Error`, `SyncError`), so this
//! module stays type-agnostic + reusable by every shim family.

use std::sync::Arc;

use cal_core::{ErrorClass, WriteError};
use serde::Serialize;
use tokio::task::JoinError;
use tracing::warn;

use crate::ffi::{PluginCallResult, PLUGIN_CALL_OK};
use crate::manager::{InFlightGuard, LoadedInstance};
use crate::vtables::VtableMethodFn;

/// A finished FFI call: the payload of a success (JSON, may be empty) or the
/// error it failed with, boxed as the core error boxes it (`Carried`): the
/// object is too large to travel inline in every `Result`. Each shim unboxes
/// it into its family's error.
pub(crate) type CallOutcome = Result<Vec<u8>, Box<WriteError>>;

/// Serialise `args` to JSON bytes. The shim feeds the resulting
/// `Vec<u8>` straight into [`call_method`].
///
/// `()` and unit-shaped args end up as a 4-byte `"null"` payload,
/// which every JSON-aware plugin trivially handles.
pub(crate) fn encode_args<T: Serialize>(args: &T) -> Result<Vec<u8>, String> {
    serde_json::to_vec(args).map_err(|e| format!("encode args: {e}"))
}

/// Run `call`, a function of a plugin, through
/// `tokio::task::spawn_blocking`, so that a slow plugin can't tie up the async
/// reactor, and answer its status and a copy of its payload.
///
/// `held` is what has to be there while it runs: the plugin, or an instance of
/// it. It goes along, because the call ends when the plugin is done, not when
/// its caller stops waiting — a timeout, a pass that is given up, the app that
/// closes. Held by the caller alone, an account deleted meanwhile took its
/// instance away under the running call.
pub(crate) async fn run<H: Send + 'static>(
    held: H,
    call: impl FnOnce(&H) -> PluginCallResult + Send + 'static,
) -> Result<(i32, Vec<u8>), JoinError> {
    tokio::task::spawn_blocking(move || {
        // `PluginCallResult` isn't `Send` because of its raw pointer, so its
        // bytes are copied out and handed back in here.
        let mut result = call(&held);
        // SAFETY: the payload is the plugin's until `free_in_place`, and is
        // copied before that.
        let bytes = unsafe { result.payload.as_slice().to_vec() };
        unsafe { result.payload.free_in_place() };
        (result.status, bytes)
    })
    .await
}

/// An instance while one of its methods runs: counted, so that its plugin is
/// not unloaded, and only then let go.
struct Running {
    instance: Arc<LoadedInstance>,
    _counted: InFlightGuard,
}

/// Run one vtable call ([`run`]); the caller awaits it like any other async
/// method. `method` is the `Option<VtableMethodFn>` slot from the relevant
/// vtable struct — a `None` slot fails as unsupported, so the shim's error
/// mapping does the right thing without bespoke branching at each call site.
pub(crate) async fn call_method(
    method: Option<VtableMethodFn>,
    instance: &Arc<LoadedInstance>,
    args: Vec<u8>,
) -> CallOutcome {
    let Some(method) = method else {
        return Err(Box::new(WriteError::new(
            ErrorClass::Unsupported,
            "method not implemented by plugin",
        )));
    };

    let running = Running {
        instance: Arc::clone(instance),
        _counted: InFlightGuard::enter(Arc::clone(instance.plugin().in_flight_handle())),
    };
    let join = run(running, move |running| {
        // SAFETY: the vtable's method is there as long as the plugin is, which
        // `running` holds; the handle is the instance's own, NULL for a plugin
        // without instances; `args` is owned here and outlives the call.
        unsafe { method(running.instance.handle(), args.as_ptr(), args.len()) }
    })
    .await;

    match join {
        Ok((PLUGIN_CALL_OK, bytes)) => Ok(bytes),
        Ok((status, bytes)) => Err(Box::new(crate::ffi::decode_error(status, &bytes))),
        Err(join_err) => {
            warn!(?join_err, "plugin call panicked or was cancelled");
            Err(Box::new(WriteError::new(
                ErrorClass::Internal,
                format!("plugin task: {join_err}"),
            )))
        }
    }
}

/// Decode the OK payload into a typed value. Empty payload is
/// interpreted as JSON `null` so void-returning methods can keep
/// their FFI shape trivial.
pub(crate) fn decode_payload<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    if bytes.is_empty() {
        // serde_json's null handles all the Option, (), and Vec
        // shapes our shims need to deserialise.
        return serde_json::from_slice::<T>(b"null")
            .map_err(|e| format!("decode empty payload: {e}"));
    }
    serde_json::from_slice(bytes).map_err(|e| format!("decode payload: {e}"))
}

/// The core error a calendar, tasks, contacts or meeting plugin failed with: the
/// variant of its kind with its text, or the facts it carries
/// (`cal_core::Error::from`). A storage failure, which only a sync backend
/// should have, is an internal error that says it came from the plugin's IO.
pub(crate) fn cal_error(err: WriteError) -> cal_core::Error {
    match err.class {
        ErrorClass::Io => cal_core::Error::from(WriteError {
            class: ErrorClass::Internal,
            detail: format!("plugin IO: {}", err.detail),
            ..err
        }),
        _ => cal_core::Error::from(err),
    }
}

#[cfg(test)]
mod tests {
    use std::os::raw::c_void;
    use std::sync::atomic::Ordering;
    use std::sync::{mpsc, Mutex};
    use std::time::Duration;

    use super::*;
    use crate::ffi::PluginBytes;
    use crate::manager::test_support::{loaded_instance_for_tests, loaded_plugin_for_tests};

    /// Every kind a calendar, tasks or contacts plugin fails with is the
    /// core error of that kind, its text unchanged; a storage failure says
    /// it came from the plugin's IO.
    #[test]
    fn a_core_plugin_error_is_the_core_error_of_its_kind() {
        use cal_core::Error as E;
        for (class, expected) in [
            (ErrorClass::Auth, E::Authentication("t".into())),
            (ErrorClass::Forbidden, E::Forbidden("t".into())),
            (ErrorClass::NotFound, E::NotFound("t".into())),
            (ErrorClass::Conflict, E::Conflict("t".into())),
            (ErrorClass::Network, E::Network("t".into())),
            (ErrorClass::Protocol, E::Protocol("t".into())),
            (ErrorClass::InvalidInput, E::InvalidInput("t".into())),
            (ErrorClass::Unsupported, E::Unsupported("t".into())),
            (ErrorClass::Internal, E::Internal("t".into())),
            (ErrorClass::Io, E::Internal("plugin IO: t".into())),
        ] {
            assert_eq!(
                format!("{:?}", cal_error(WriteError::new(class, "t"))),
                format!("{expected:?}"),
                "{class:?}"
            );
        }
    }

    /// An instance whose method takes until the test lets it go on.
    struct Slow {
        began: mpsc::Sender<()>,
        goes_on: Mutex<mpsc::Receiver<()>>,
        seen: Mutex<Vec<&'static str>>,
    }

    impl Slow {
        /// # Safety
        /// `instance` is the handle the test made, and the test still holds it.
        unsafe fn of<'a>(instance: *mut c_void) -> &'a Self {
            &*(instance as *const Self)
        }
    }

    extern "C" fn slow_method(
        instance: *mut c_void,
        _args: *const u8,
        _len: usize,
    ) -> PluginCallResult {
        let slow = unsafe { Slow::of(instance) };
        slow.began.send(()).unwrap();
        let _ = slow
            .goes_on
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(10));
        slow.seen.lock().unwrap().push("returned");
        PluginCallResult {
            status: PLUGIN_CALL_OK,
            payload: PluginBytes::empty(),
        }
    }

    unsafe extern "C" fn close(instance: *mut c_void) {
        Slow::of(instance).seen.lock().unwrap().push("closed");
    }

    /// Whoever waits for a call may give it up, and the account may be gone right
    /// after: its instance is closed once the plugin is done with it, and the
    /// plugin is in use until then.
    #[tokio::test]
    async fn a_call_nobody_waits_for_any_more_keeps_its_instance() {
        unsafe extern "C" fn noop_destroy(_: *mut crate::abi::AperioPlugin) {}
        let manifest = serde_json::json!({
            "id": "test.slow", "name": "Slow", "version": "0.1.0", "plugin_type": "adapter",
            "capabilities": ["calendar"], "abi_version": crate::ABI_VERSION,
            "min_app_version": "0.1.0"
        });
        let plugin = Arc::new(loaded_plugin_for_tests(
            serde_json::from_value(manifest).expect("a manifest"),
            std::ptr::null_mut(),
            noop_destroy,
        ));
        let running = Arc::clone(plugin.in_flight_handle());
        let (began, begins) = mpsc::channel();
        let (go_on, goes_on) = mpsc::channel();
        let slow = Arc::new(Slow {
            began,
            goes_on: Mutex::new(goes_on),
            seen: Mutex::default(),
        });
        let handle = Arc::as_ptr(&slow) as *mut c_void;
        let instance = loaded_instance_for_tests(plugin, handle, Some(close));

        let call =
            tokio::spawn(async move { call_method(Some(slow_method), &instance, vec![]).await });
        while begins.try_recv().is_err() {
            tokio::task::yield_now().await;
        }
        call.abort();
        assert!(call.await.unwrap_err().is_cancelled());
        assert_eq!(*slow.seen.lock().unwrap(), [] as [&str; 0]);
        assert_eq!(running.load(Ordering::SeqCst), 1);

        go_on.send(()).unwrap();
        while running.load(Ordering::SeqCst) > 0 {
            tokio::task::yield_now().await;
        }
        assert_eq!(*slow.seen.lock().unwrap(), ["returned", "closed"]);
    }
}
