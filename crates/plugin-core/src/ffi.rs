//! Common FFI primitives shared by every vtable (DESIGN.md §20.3).
//!
//! Every async trait method on the cal-core / sync-core feature
//! traits crosses the plugin boundary as a synchronous function
//! call that takes JSON-encoded arguments and returns a
//! [`PluginCallResult`] — a status code plus a JSON-encoded
//! payload: the response, or, since ABI 6, one error object
//! (`cal_core::WriteError`, see [`decode_error`]).
//!
//! ## Why JSON
//!
//! Per the project decision recorded at P1 plan time: JSON keeps
//! the bridge language-agnostic (the canonical promise of §20.3 —
//! plugins MAY be written in Rust, C, C++, Zig, Go, Swift, …),
//! and Aperio's workload (a few hundred adapter calls per sync
//! round) makes serialisation overhead utterly irrelevant compared
//! to the network round-trips the calls actually drive.
//!
//! ## Memory ownership
//!
//! Arguments flow host → plugin: the host hands the plugin a
//! `*const u8 + usize` pair that's valid for the duration of the
//! call. The plugin copies whatever it needs before returning.
//!
//! Results flow plugin → host: the plugin returns a [`PluginBytes`]
//! whose `data` pointer was allocated by the plugin's allocator.
//! It carries its own [`PluginBytes::free`] function pointer so
//! the host can return the bytes to the plugin's allocator after
//! decoding — no assumption about cross-DLL allocator compatibility.
//!
//! ## Threading
//!
//! Vtable method invocations MAY happen concurrently from
//! different host tasks. Plugin implementations MUST be
//! thread-safe (the same way every Adapter impl already is in
//! the in-process world). The host wraps every FFI call in
//! `tokio::task::spawn_blocking` so a blocking plugin can't stall
//! the runtime.

use std::os::raw::c_int;

use cal_core::{ErrorClass, WriteError};
use serde::Deserialize;
use tracing::warn;

/// Status codes returned in the `status` field of
/// [`PluginCallResult`]. Since ABI 6 a failed call's payload is one
/// error object, `{"class": "auth", "detail": "token refused"}`,
/// and its class is what the host reads ([`decode_error`]); the
/// status names the same kind ([`status_of`]), so a host that only
/// looks at the status still knows a failure from a success.
///
/// Values stay in sync with the C header — adding a new code
/// requires the header bump.
pub const PLUGIN_CALL_OK: c_int = 0;
/// Method isn't implemented on this adapter (cal_core's
/// `Error::Unsupported` / sync_core has no direct mapping; treat
/// as `Internal` with the payload's message).
pub const PLUGIN_CALL_ERR_UNSUPPORTED: c_int = 1;
/// Argument JSON couldn't be decoded by the plugin — usually a
/// programmer error in the host. Surfaces as
/// `cal_core::Error::InvalidInput` so a buggy host gets a clear
/// pointer at the offending call site.
pub const PLUGIN_CALL_ERR_INVALID: c_int = 2;
/// Authentication failed (`cal_core::Error::Authentication`,
/// `sync_core::SyncError::Auth`).
pub const PLUGIN_CALL_ERR_AUTH: c_int = 3;
/// Network-level failure (`cal_core::Error::Network`,
/// `sync_core::SyncError::Network`).
pub const PLUGIN_CALL_ERR_NETWORK: c_int = 4;
/// Resource not found (`cal_core::Error::NotFound`,
/// `sync_core::SyncError::NotFound`).
pub const PLUGIN_CALL_ERR_NOT_FOUND: c_int = 5;
/// Protocol / parse error (`cal_core::Error::Protocol`,
/// `sync_core::SyncError::Protocol`).
pub const PLUGIN_CALL_ERR_PROTOCOL: c_int = 6;
/// IO-level failure (`sync_core::SyncError::Io`; mapped to
/// `cal_core::Error::Internal` for calendar plugins).
pub const PLUGIN_CALL_ERR_IO: c_int = 7;
/// Conflict / precondition failed (`cal_core::Error::Conflict`).
pub const PLUGIN_CALL_ERR_CONFLICT: c_int = 8;
/// Access denied (`cal_core::Error::Forbidden`).
pub const PLUGIN_CALL_ERR_FORBIDDEN: c_int = 9;
/// Catch-all internal failure. Payload carries the message.
pub const PLUGIN_CALL_ERR_INTERNAL: c_int = 10;

/// The status a plugin answers a failed call of this kind with.
pub const fn status_of(class: ErrorClass) -> c_int {
    match class {
        ErrorClass::Unsupported => PLUGIN_CALL_ERR_UNSUPPORTED,
        ErrorClass::InvalidInput => PLUGIN_CALL_ERR_INVALID,
        ErrorClass::Auth => PLUGIN_CALL_ERR_AUTH,
        ErrorClass::Network => PLUGIN_CALL_ERR_NETWORK,
        ErrorClass::NotFound => PLUGIN_CALL_ERR_NOT_FOUND,
        ErrorClass::Protocol => PLUGIN_CALL_ERR_PROTOCOL,
        ErrorClass::Io => PLUGIN_CALL_ERR_IO,
        ErrorClass::Conflict => PLUGIN_CALL_ERR_CONFLICT,
        ErrorClass::Forbidden => PLUGIN_CALL_ERR_FORBIDDEN,
        ErrorClass::Internal => PLUGIN_CALL_ERR_INTERNAL,
    }
}

/// The kind a failed call's status names; `None` for a success and for a
/// status this host does not know.
pub const fn class_of(status: c_int) -> Option<ErrorClass> {
    Some(match status {
        PLUGIN_CALL_ERR_UNSUPPORTED => ErrorClass::Unsupported,
        PLUGIN_CALL_ERR_INVALID => ErrorClass::InvalidInput,
        PLUGIN_CALL_ERR_AUTH => ErrorClass::Auth,
        PLUGIN_CALL_ERR_NETWORK => ErrorClass::Network,
        PLUGIN_CALL_ERR_NOT_FOUND => ErrorClass::NotFound,
        PLUGIN_CALL_ERR_PROTOCOL => ErrorClass::Protocol,
        PLUGIN_CALL_ERR_IO => ErrorClass::Io,
        PLUGIN_CALL_ERR_CONFLICT => ErrorClass::Conflict,
        PLUGIN_CALL_ERR_FORBIDDEN => ErrorClass::Forbidden,
        PLUGIN_CALL_ERR_INTERNAL => ErrorClass::Internal,
        _ => return None,
    })
}

/// What a failed call's payload says, as its parts: the kind its error
/// object names, if this host knows that kind, and the object's text. An
/// object of a kind this host does not know (a later revision's) still
/// gives its text, and the call's status then names the kind. A payload
/// that holds no object, from a plugin that sent bare text, gives no kind
/// and its bytes as the text. Says nothing in the log: an account that
/// fails to open reads its error here too, under a status of its own.
pub fn failure_parts(payload: &[u8]) -> (Option<ErrorClass>, String) {
    let object = match serde_json::from_slice::<serde_json::Value>(payload) {
        Ok(serde_json::Value::Object(object)) if object.contains_key("class") => object,
        _ => return (None, String::from_utf8_lossy(payload).into_owned()),
    };
    let class = object
        .get("class")
        .and_then(|class| ErrorClass::deserialize(class).ok());
    let detail = object
        .get("detail")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    (class, detail)
}

/// A failed call's payload as [`failure_parts`] reads it, under the call's
/// status. Where the kind the object names and the status disagree, the
/// kind wins, and the host says so in its log.
pub fn read_failure(status: c_int, payload: &[u8]) -> (Option<ErrorClass>, String) {
    let (class, detail) = failure_parts(payload);
    if let Some(class) = class.filter(|class| status_of(*class) != status) {
        warn!(
            status,
            class = class.code(),
            "a plugin's error names another kind than its status; the kind it names wins"
        );
    }
    (class, detail)
}

/// The error a failed call answered with ([`read_failure`]): the kind its
/// error object names, else the kind its status names, with its text. A
/// status this host does not know is an internal error that names it.
pub fn decode_error(status: c_int, payload: &[u8]) -> WriteError {
    let (class, detail) = read_failure(status, payload);
    match class.or(class_of(status)) {
        Some(class) => WriteError::new(class, detail),
        None => WriteError::new(
            ErrorClass::Internal,
            format!("plugin status {status}: {detail}"),
        ),
    }
}

/// Plugin-owned byte buffer crossing the FFI boundary.
///
/// `data` is allocated by the plugin's allocator. The host MUST
/// call `free(data, len)` once it's done with the bytes —
/// typically immediately after decoding the JSON payload. The
/// double-pointer pattern (data + free function pointer) avoids
/// any assumption that the host and plugin share an allocator.
///
/// A `PluginBytes` with `data == NULL` and `len == 0` is the
/// "no payload" sentinel — used for void-returning methods that
/// only need to signal status.
#[repr(C)]
#[derive(Debug)]
pub struct PluginBytes {
    pub data: *mut u8,
    pub len: usize,
    /// Releases `data` back to the plugin's allocator. MAY be
    /// `None` when `data == NULL` — i.e. a status-only response
    /// with no payload doesn't need a free function.
    pub free: Option<unsafe extern "C" fn(data: *mut u8, len: usize)>,
}

impl PluginBytes {
    /// Empty sentinel — no payload, no free function needed.
    pub const fn empty() -> Self {
        Self {
            data: std::ptr::null_mut(),
            len: 0,
            free: None,
        }
    }

    /// True iff this is the empty sentinel.
    pub fn is_empty(&self) -> bool {
        self.data.is_null() || self.len == 0
    }

    /// Borrow the bytes as a slice WITHOUT taking ownership. The
    /// returned slice is valid until [`Self::free_in_place`] is
    /// called. Returns an empty slice for the [`Self::empty`]
    /// sentinel.
    ///
    /// # Safety
    ///
    /// The pointer must have been produced by a plugin's vtable
    /// call and not yet freed. In practice the shim wrappers
    /// always go `as_slice` → decode → free in a tight sequence
    /// inside one stack frame.
    pub unsafe fn as_slice(&self) -> &[u8] {
        if self.is_empty() {
            &[]
        } else {
            std::slice::from_raw_parts(self.data, self.len)
        }
    }

    /// Release the buffer via the plugin-supplied free function.
    /// Safe to call multiple times — the no-op branch handles
    /// already-released / empty buffers.
    ///
    /// # Safety
    ///
    /// Caller must not have given the bytes to another consumer
    /// that may try to read them after this call.
    pub unsafe fn free_in_place(&mut self) {
        if let (false, Some(free)) = (self.is_empty(), self.free) {
            free(self.data, self.len);
        }
        self.data = std::ptr::null_mut();
        self.len = 0;
        self.free = None;
    }
}

/// Standard return type for every vtable method.
///
/// `status` is one of the `PLUGIN_CALL_*` constants. On
/// [`PLUGIN_CALL_OK`] the payload is the JSON-encoded response
/// (an empty buffer for `()` returns). On any non-zero status the
/// payload is one JSON error object, `{"class": …, "detail": …}`
/// (plugin ABI 6, [`decode_error`]); the shim wrappers turn it into
/// the matching variant of the host-side error type.
#[repr(C)]
#[derive(Debug)]
pub struct PluginCallResult {
    pub status: c_int,
    pub payload: PluginBytes,
}

impl PluginCallResult {
    /// Convenience for the no-payload OK case.
    pub const fn ok_empty() -> Self {
        Self {
            status: PLUGIN_CALL_OK,
            payload: PluginBytes::empty(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_bytes_have_null_data() {
        let b = PluginBytes::empty();
        assert!(b.is_empty());
        assert!(b.data.is_null());
        assert_eq!(b.len, 0);
        assert!(b.free.is_none());
    }

    #[test]
    fn empty_bytes_slice_is_empty() {
        let b = PluginBytes::empty();
        let s = unsafe { b.as_slice() };
        assert!(s.is_empty());
    }

    #[test]
    fn free_in_place_is_idempotent_on_empty() {
        let mut b = PluginBytes::empty();
        unsafe { b.free_in_place() };
        unsafe { b.free_in_place() };
        assert!(b.is_empty());
    }

    #[test]
    fn status_codes_are_distinct() {
        let codes = [
            PLUGIN_CALL_OK,
            PLUGIN_CALL_ERR_UNSUPPORTED,
            PLUGIN_CALL_ERR_INVALID,
            PLUGIN_CALL_ERR_AUTH,
            PLUGIN_CALL_ERR_NETWORK,
            PLUGIN_CALL_ERR_NOT_FOUND,
            PLUGIN_CALL_ERR_PROTOCOL,
            PLUGIN_CALL_ERR_IO,
            PLUGIN_CALL_ERR_CONFLICT,
            PLUGIN_CALL_ERR_FORBIDDEN,
            PLUGIN_CALL_ERR_INTERNAL,
        ];
        for (i, a) in codes.iter().enumerate() {
            for b in &codes[i + 1..] {
                assert_ne!(a, b, "duplicate status codes");
            }
        }
    }

    const CLASSES: [ErrorClass; 10] = [
        ErrorClass::Unsupported,
        ErrorClass::InvalidInput,
        ErrorClass::Auth,
        ErrorClass::Network,
        ErrorClass::NotFound,
        ErrorClass::Protocol,
        ErrorClass::Io,
        ErrorClass::Conflict,
        ErrorClass::Forbidden,
        ErrorClass::Internal,
    ];

    /// Every kind has its own status, the one it always had, and reads back
    /// from it; a success and an unknown status name no kind.
    #[test]
    fn every_kind_has_its_status_and_back() {
        let expected = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        for (class, status) in CLASSES.into_iter().zip(expected) {
            assert_eq!(status_of(class), status, "{class:?}");
            assert_eq!(class_of(status), Some(class), "{class:?}");
        }
        assert_eq!(class_of(PLUGIN_CALL_OK), None);
        assert_eq!(class_of(11), None);
        assert_eq!(class_of(-1), None);
    }

    /// An error object is read as it went, whatever text it carries.
    #[test]
    fn an_error_object_is_read_as_it_went() {
        for class in CLASSES {
            for detail in ["", "provider-busy: http-429 wait=120", "Kalender „Büro“"] {
                let err = WriteError::new(class, detail);
                let wire = serde_json::to_vec(&err).unwrap();
                assert_eq!(decode_error(status_of(class), &wire), err);
                assert_eq!(failure_parts(&wire), (Some(class), detail.to_string()));
            }
        }
        let spaced = b" \n{\"class\":\"not_found\",\"detail\":\"gone\"} ";
        assert_eq!(
            decode_error(PLUGIN_CALL_ERR_NOT_FOUND, spaced),
            WriteError::new(ErrorClass::NotFound, "gone")
        );
    }

    /// Where the status and the object disagree, the object's kind wins.
    #[test]
    fn the_kind_the_object_names_wins_over_the_status() {
        let wire = br#"{"class":"forbidden","detail":"provider-busy: rate-limit"}"#;
        assert_eq!(
            decode_error(PLUGIN_CALL_ERR_INTERNAL, wire),
            WriteError::new(ErrorClass::Forbidden, "provider-busy: rate-limit")
        );
        assert_eq!(
            decode_error(42, wire),
            WriteError::new(ErrorClass::Forbidden, "provider-busy: rate-limit")
        );
    }

    /// An object of a kind this host does not know, a later revision's,
    /// still gives its text, under the kind its status names; one whose text
    /// is no string, the kind alone.
    #[test]
    fn an_unknown_kind_keeps_its_text_under_the_status() {
        let wire = br#"{"class":"unreached","detail":"queued"}"#;
        assert_eq!(
            decode_error(PLUGIN_CALL_ERR_INTERNAL, wire),
            WriteError::new(ErrorClass::Internal, "queued")
        );
        assert_eq!(failure_parts(wire), (None, "queued".to_string()));
        assert_eq!(
            decode_error(42, wire),
            WriteError::new(ErrorClass::Internal, "plugin status 42: queued")
        );
        for wire in [
            r#"{"class":"auth","detail":null}"#,
            r#"{"class":"auth","detail":5}"#,
            r#"{"class":"auth"}"#,
        ] {
            assert_eq!(
                decode_error(PLUGIN_CALL_ERR_INTERNAL, wire.as_bytes()),
                WriteError::new(ErrorClass::Auth, ""),
                "{wire}"
            );
        }
    }

    /// A plugin that sends no error object is still read: its payload is the
    /// text, its status the kind, an unknown status an internal error that
    /// names it. A body that only looks like JSON stays text, byte for byte.
    #[test]
    fn a_payload_without_an_object_is_the_text_of_its_status() {
        for class in CLASSES {
            assert_eq!(
                decode_error(status_of(class), b"token refused"),
                WriteError::new(class, "token refused"),
                "{class:?}"
            );
        }
        assert_eq!(
            decode_error(42, b"odd"),
            WriteError::new(ErrorClass::Internal, "plugin status 42: odd")
        );
        for body in [
            r#"{"error":"invalid_grant"}"#,
            r#"{"detail":"no kind"}"#,
            r#"["auth","an array"]"#,
            r#""auth""#,
            "",
        ] {
            assert_eq!(
                decode_error(PLUGIN_CALL_ERR_AUTH, body.as_bytes()),
                WriteError::new(ErrorClass::Auth, body),
                "{body}"
            );
            assert_eq!(failure_parts(body.as_bytes()), (None, body.to_string()));
        }
        assert_eq!(
            decode_error(PLUGIN_CALL_ERR_NETWORK, &[0xff, b'x']),
            WriteError::new(ErrorClass::Network, "\u{fffd}x")
        );
    }

    /// Everything `run` logged, as text.
    fn logged(run: impl FnOnce()) -> String {
        use std::io::Write;
        use std::sync::{Arc, Mutex};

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

    /// A kind that disagrees with its status is said in the log, once; a
    /// kind that agrees, bare text, an unknown kind and an account's open
    /// error are not.
    #[test]
    fn a_kind_against_its_status_is_logged_and_nothing_else() {
        let forbidden = br#"{"class":"forbidden","detail":"x"}"#;
        let log = logged(|| {
            decode_error(PLUGIN_CALL_ERR_INTERNAL, forbidden);
        });
        assert_eq!(log.matches("names another kind").count(), 1, "{log}");
        assert!(log.contains("status=10"), "{log}");
        assert!(log.contains("class=\"forbidden\""), "{log}");
        let quiet = logged(|| {
            decode_error(PLUGIN_CALL_ERR_FORBIDDEN, forbidden);
            decode_error(PLUGIN_CALL_ERR_INTERNAL, b"bare text");
            decode_error(PLUGIN_CALL_ERR_INTERNAL, br#"{"class":"unreached"}"#);
            failure_parts(forbidden);
        });
        assert_eq!(quiet, "");
    }

    #[test]
    fn ok_empty_helper_matches_shape() {
        let r = PluginCallResult::ok_empty();
        assert_eq!(r.status, PLUGIN_CALL_OK);
        assert!(r.payload.is_empty());
    }
}
