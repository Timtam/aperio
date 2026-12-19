//! Build [`PluginCallResult`]s that the host can decode.
//!
//! The host side of the FFI bridge expects:
//!   - On success: status = [`PLUGIN_CALL_OK`] + payload = JSON
//!     bytes of the response value (or empty for void methods).
//!   - On error: status = one of the `PLUGIN_CALL_ERR_*` codes
//!     + payload = one JSON error object (`cal_core::WriteError`,
//!     plugin ABI 6), built by [`write_error_response`] alone.
//!
//! Plugin authors construct one of these per FFI fn call. The
//! response builders all use the same memory ownership trick:
//! the `Vec<u8>` is converted to a `Box<[u8]>`, the box is leaked,
//! and a [`free_boxed_slice`] function pointer is attached to
//! the [`PluginBytes`] so the host can hand the buffer back to
//! the plugin's allocator when it's done with it.

use cal_core::{ErrorClass, WriteError};
use plugin_core::ffi::{PluginBytes, PluginCallResult, PLUGIN_CALL_ERR_INTERNAL, PLUGIN_CALL_OK};
use serde::Serialize;
use std::os::raw::c_int;

/// Plugin-side free fn used by [`bytes_to_response`] for every
/// payload allocation. Reconstructs the `Box<[u8]>` that
/// [`bytes_to_response`] leaked, lets it drop, returning the
/// memory to the plugin's allocator. The host calls this through
/// [`PluginBytes::free`] after decoding the JSON.
///
/// # Safety
///
/// `data` must be the exact pointer returned by an
/// [`bytes_to_response`] in this same shared library, and `len`
/// must be the length passed alongside it. Calling with anything
/// else is undefined behaviour. The host only ever round-trips
/// our own bytes back to us, so the contract holds.
pub unsafe extern "C" fn free_boxed_slice(data: *mut u8, len: usize) {
    if data.is_null() || len == 0 {
        return;
    }
    // SAFETY: matches the layout bytes_to_response produced via
    // Box::into_raw on the Box<[u8]>. We rebuild the fat pointer
    // with the same length so the allocator's bookkeeping
    // matches the original allocation.
    let _ = unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(data, len)) };
}

/// Wrap raw bytes + status into a [`PluginCallResult`]. Used by
/// both the OK + error response builders so the leak/free
/// dance lives in exactly one place. Empty `bytes` becomes the
/// empty-payload sentinel.
pub fn bytes_to_response(status: c_int, bytes: Vec<u8>) -> PluginCallResult {
    if bytes.is_empty() {
        return PluginCallResult {
            status,
            payload: PluginBytes::empty(),
        };
    }
    let mut boxed = bytes.into_boxed_slice();
    let data = boxed.as_mut_ptr();
    let len = boxed.len();
    std::mem::forget(boxed);
    PluginCallResult {
        status,
        payload: PluginBytes {
            data,
            len,
            free: Some(free_boxed_slice),
        },
    }
}

/// Build a successful [`PluginCallResult`] from a `Serialize`-able
/// value. Serialisation failure is genuinely unexpected (the
/// trait methods only ever return types we control), but if it
/// happens we surface an `Internal` error rather than panicking
/// across the FFI boundary.
pub fn ok_response<T: Serialize>(value: &T) -> PluginCallResult {
    match serde_json::to_vec(value) {
        Ok(bytes) => bytes_to_response(PLUGIN_CALL_OK, bytes),
        Err(err) => error_response(PLUGIN_CALL_ERR_INTERNAL, &format!("encode response: {err}")),
    }
}

/// Shortcut for `Result<()>`-shaped trait methods. Same as
/// `ok_response(&())` but skips the serde step entirely.
pub fn ok_empty_response() -> PluginCallResult {
    PluginCallResult::ok_empty()
}

/// A failed call's response: the error object, under the status of its
/// kind (`plugin_core::ffi::status_of`). The one place a plugin built on
/// this SDK writes a failed call's answer, so every failure crosses in the
/// same shape; a failed `open_instance` carries the same object
/// (`crate::error_result`).
pub fn write_error_response(err: &WriteError) -> PluginCallResult {
    bytes_to_response(plugin_core::ffi::status_of(err.class), error_bytes(err))
}

/// Error response with the given status + UTF-8 message: an error object
/// of the kind the status names, the message its text. A status no kind
/// has, a success among them, is an internal error whose text names it,
/// as a host reads such a status from a plugin that sends no object
/// (`plugin_core::ffi::decode_error`).
pub fn error_response(status: c_int, msg: &str) -> PluginCallResult {
    let err = match plugin_core::ffi::class_of(status) {
        Some(class) => WriteError::new(class, msg),
        None => WriteError::new(
            ErrorClass::Internal,
            format!("plugin status {status}: {msg}"),
        ),
    };
    write_error_response(&err)
}

/// An error object as the bytes that cross. Two strings cannot fail to
/// serialise; were it ever to, the text alone still crosses.
pub(crate) fn error_bytes(err: &WriteError) -> Vec<u8> {
    serde_json::to_vec(err).unwrap_or_else(|_| err.detail.as_bytes().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugin_core::ffi::PLUGIN_CALL_ERR_AUTH;

    #[test]
    fn ok_empty_has_empty_payload() {
        let r = ok_empty_response();
        assert_eq!(r.status, PLUGIN_CALL_OK);
        assert!(r.payload.is_empty());
    }

    #[test]
    fn ok_response_serialises_value() {
        let r = ok_response(&vec![1u32, 2, 3]);
        assert_eq!(r.status, PLUGIN_CALL_OK);
        // SAFETY: payload was allocated by us via the free
        // function attached below.
        let slice = unsafe { r.payload.as_slice() };
        assert_eq!(slice, b"[1,2,3]");
        // Round-trip free so we don't leak in the test process.
        let mut payload = r.payload;
        unsafe { payload.free_in_place() };
    }

    #[test]
    fn error_response_carries_an_error_object() {
        let r = error_response(PLUGIN_CALL_ERR_AUTH, "creds rejected");
        assert_eq!(r.status, PLUGIN_CALL_ERR_AUTH);
        let slice = unsafe { r.payload.as_slice() };
        assert_eq!(slice, br#"{"class":"auth","detail":"creds rejected"}"#);
        let mut payload = r.payload;
        unsafe { payload.free_in_place() };
    }

    /// Every status crosses as the object of its kind, under its own
    /// status; a status no kind has, a success among them, as an internal
    /// error that names it.
    #[test]
    fn every_status_crosses_as_the_object_of_its_kind() {
        let kinds = [
            "unsupported",
            "invalid_input",
            "auth",
            "network",
            "not_found",
            "protocol",
            "io",
            "conflict",
            "forbidden",
            "internal",
        ];
        for (status, kind) in (1..=10).zip(kinds) {
            let r = error_response(status, "x");
            assert_eq!(r.status, status);
            let slice = unsafe { r.payload.as_slice() };
            let expected = format!(r#"{{"class":"{kind}","detail":"x"}}"#);
            assert_eq!(slice, expected.as_bytes(), "status {status}");
            let mut payload = r.payload;
            unsafe { payload.free_in_place() };
        }
        for (status, expected) in [
            (
                42,
                &br#"{"class":"internal","detail":"plugin status 42: odd"}"#[..],
            ),
            (
                PLUGIN_CALL_OK,
                br#"{"class":"internal","detail":"plugin status 0: odd"}"#,
            ),
        ] {
            let r = error_response(status, "odd");
            assert_eq!(r.status, PLUGIN_CALL_ERR_INTERNAL);
            assert_eq!(unsafe { r.payload.as_slice() }, expected, "status {status}");
            let read = plugin_core::ffi::decode_error(r.status, unsafe { r.payload.as_slice() });
            assert_eq!(
                read,
                WriteError::new(ErrorClass::Internal, format!("plugin status {status}: odd"))
            );
            let mut payload = r.payload;
            unsafe { payload.free_in_place() };
        }
    }

    /// An empty text is left out of the object.
    #[test]
    fn an_empty_text_is_left_out() {
        let r = write_error_response(&WriteError::new(ErrorClass::NotFound, ""));
        let slice = unsafe { r.payload.as_slice() };
        assert_eq!(slice, br#"{"class":"not_found"}"#);
        let mut payload = r.payload;
        unsafe { payload.free_in_place() };
    }

    #[test]
    fn bytes_to_response_empty_input_yields_empty_sentinel() {
        let r = bytes_to_response(PLUGIN_CALL_OK, Vec::new());
        assert!(r.payload.is_empty());
    }
}
