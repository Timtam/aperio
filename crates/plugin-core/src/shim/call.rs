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
//! error (`cal_core::Error`, `VcError`, `SyncError`), so this
//! module stays type-agnostic + reusable by every shim family.

use std::os::raw::c_void;

use cal_core::{ErrorClass, WriteError};
use serde::Serialize;
use tracing::warn;

use crate::ffi::PLUGIN_CALL_OK;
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

/// Run one vtable call. Wraps the FFI invocation in
/// `tokio::task::spawn_blocking` so a blocking plugin can't tie
/// up the async reactor; the caller still awaits the resulting
/// future like any other async method.
///
/// `instance_addr` is the opaque per-account handle the host got
/// from the plugin's `open_instance` hook, passed as `usize` so
/// it crosses the await boundary cleanly (raw pointers are not
/// `Send`). May be `0` for process-global plugins. `method` is
/// the `Option<VtableMethodFn>` slot from the relevant vtable
/// struct — a `None` slot fails as unsupported, so the shim's
/// error mapping does the right thing without bespoke branching
/// at each call site.
pub(crate) async fn call_method(
    method: Option<VtableMethodFn>,
    instance_addr: usize,
    args: Vec<u8>,
) -> CallOutcome {
    let Some(method) = method else {
        return Err(Box::new(WriteError::new(
            ErrorClass::Unsupported,
            "method not implemented by plugin",
        )));
    };

    // Move the args into the blocking closure so the lifetime
    // story is trivially correct: the plugin sees a pointer to
    // bytes owned by the closure, and the closure outlives the
    // call. We extract status + payload bytes + free the plugin
    // buffer INSIDE the closure so what crosses the await
    // boundary is a plain (i32, Vec<u8>) — `PluginCallResult`
    // itself isn't `Send` because of its raw-pointer field.
    let join: Result<(i32, Vec<u8>), _> = tokio::task::spawn_blocking(move || {
        let instance = instance_addr as *mut c_void;
        // SAFETY: vtable method pointer is valid for the lifetime
        // of the LoadedPlugin we got it from; the caller keeps an
        // Arc<LoadedInstance> alive across this await (see the
        // FfiCalendarAdapter struct field for the canonical
        // pattern), which in turn keeps the LoadedPlugin Arc + the
        // library alive. args is a Vec<u8> we own; the pointer is
        // valid for the duration of the synchronous call.
        let result = unsafe { method(instance, args.as_ptr(), args.len()) };
        // SAFETY: result.payload is owned by the plugin; we copy
        // the bytes BEFORE returning the buffer to the plugin's
        // allocator. After free_in_place runs the original
        // pointer is invalidated, which is fine because we've
        // already taken a Vec<u8> copy.
        let bytes = unsafe { result.payload.as_slice().to_vec() };
        let status = result.status;
        let mut payload = result.payload;
        unsafe { payload.free_in_place() };
        (status, bytes)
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

/// The core error a calendar, tasks or contacts plugin failed with: the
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
    use super::*;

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
}
